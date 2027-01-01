"""Ferron FunctionGemma LoRA pilot. No tools are executed."""
import json
import os
import random
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parent
BASE = "google/functiongemma-270m-it"
SYSTEM = "You are a model that can do function calling with the following functions. Return one Ferron function call using the supplied desktop state."
FIELDS = {
    "app": ("string", "Installed desktop ID"),
    "id": ("integer", "Window ID"),
    "enabled": ("boolean", "True to enable, false to disable"),
    "left": ("integer", "Left window ID"),
    "right": ("integer", "Right window ID"),
}
ACTIONS = {
    "open": ("Launch an installed application", ["app"]),
    "close": ("Request normal window close", ["id"]),
    "focus": ("Focus or restore a window", ["id"]),
    "minimize": ("Minimize a window", ["id"]),
    "maximize": ("Set maximization", ["id", "enabled"]),
    "fullscreen": ("Set full screen mode", ["id", "enabled"]),
    "floating": ("Enable floating or return to tiling", ["id", "enabled"]),
    "split": ("Tile two windows side by side", ["left", "right"]),
}
TOOLS = [
    {"type": "function", "function": {
        "name": name, "description": desc,
        "parameters": {"type": "object", "required": keys,
                       "properties": {k: {"type": FIELDS[k][0], "description": FIELDS[k][1]}
                                      for k in keys}}}}
    for name, (desc, keys) in ACTIONS.items()
]

def read(split):
    rows = [json.loads(line) for line in (ROOT / (split + ".jsonl")).read_text().splitlines() if line.strip()]
    if not rows:
        raise ValueError("Empty dataset")
    for row in rows:
        act = row["expected_action"]
        if act is None:
            continue
        assert set(act) == {"action", *ACTIONS[act["action"]][1]}
    return rows

def messages(row):
    state = json.dumps(row["context"], separators=(",", ":"))
    return [{"role": "developer", "content": SYSTEM},
            {"role": "user", "content": "Desktop: " + state + "\nCommand: " + row["instruction"]}]

def example(tokenizer, row):
    if row["expected_action"] is None:
        # Keep the action template identical to production. No invented tool is executable.
        prompt = tokenizer.apply_chat_template(messages(row), tools=TOOLS, tokenize=False,
                                               add_generation_prompt=True)
        ids = tokenizer.encode(prompt, add_special_tokens=False)
        target = tokenizer.encode("NO_ACTION<end_of_turn>", add_special_tokens=False)
        assert len(ids) + len(target) <= 2048
        return ids, ids + target, "NO_ACTION"
    args = dict(row["expected_action"])
    name = args.pop("action")
    answer = {"role": "assistant", "content": "", "tool_calls": [
        {"type": "function", "function": {"name": name, "arguments": args}}]}
    def render(msgs, prompt):
        return tokenizer.apply_chat_template(msgs, tools=TOOLS, tokenize=False,
                                             add_generation_prompt=prompt)
    prompt = render(messages(row), True)
    full = render(messages(row) + [answer], False)
    marker = "<start_function_call>"
    if marker not in full or not full.startswith(prompt):
        raise ValueError("Check FunctionGemma chat template: prompt/answer mismatch")
    if "declaration:open" not in prompt or "call:" + name + "{" not in full:
        raise ValueError("Function declaration or answer missing")
    question = tokenizer.encode(prompt, add_special_tokens=False)
    ids = tokenizer.encode(full, add_special_tokens=False)
    if ids[:len(question)] != question or len(ids) > 2048 or len(ids) == len(question):
        raise ValueError("Invalid prompt boundary or example too long")
    return question, ids, full[full.index(marker):].split("<end_function_call>")[0] + "<end_function_call>"

def call_text(text):
    # Strict template comparison, including argument order. Reject extra calls.
    return text.strip().removesuffix("<eos>").strip().removesuffix("<end_of_turn>").strip().removesuffix("<start_function_response>").strip()

def main():
    import torch
    from transformers import AutoTokenizer, AutoModelForCausalLM, set_seed
    from peft import LoraConfig, get_peft_model
    if not torch.cuda.is_available():
        raise RuntimeError("Select a GPU runtime in Colab and rerun the notebook.")
    set_seed(42)
    train, valid = read("train"), read("validation")
    assert not {r["instruction"].lower() for r in train} & {r["instruction"].lower() for r in valid}
    token = os.environ.get("HF_TOKEN")
    tok = AutoTokenizer.from_pretrained(BASE, token=token)
    examples = [example(tok, r) for r in train]
    checks = [example(tok, r) for r in valid]
    print("Training / validation:", len(train), len(valid), "GPU:", torch.cuda.get_device_name())
    print("First target:", examples[0][2])
    base = AutoModelForCausalLM.from_pretrained(BASE, token=token, dtype=torch.float32).to("cuda")
    out = ROOT / "ferron-adapter"
    out.mkdir(exist_ok=True)
    def tensor(ids):
        return torch.tensor([ids], dtype=torch.long, device="cuda")
    @torch.no_grad()
    def evaluate(model):
        model.eval()
        report = []
        for row, (prompt, _, target) in zip(valid, checks):
            x = tensor(prompt)
            y = model.generate(input_ids=x, attention_mask=torch.ones_like(x),
                               do_sample=False, max_new_tokens=64, pad_token_id=tok.pad_token_id)
            raw = tok.decode(y[0, len(prompt):], skip_special_tokens=False)
            report.append(dict(instruction=row["instruction"], expected=target, generated=raw,
                               exact=call_text(raw) == target))
        print("Exact responses:", sum(r["exact"] for r in report), "/", len(report))
        return report
    print("Base model")
    report = {"baseline": evaluate(base)}
    model = get_peft_model(base, LoraConfig(task_type="CAUSAL_LM", r=16, lora_alpha=32,
                           lora_dropout=0.05, target_modules=["q_proj", "k_proj", "v_proj", "o_proj"]))
    model.print_trainable_parameters()
    opt = torch.optim.AdamW((p for p in model.parameters() if p.requires_grad), lr=0.0002)
    best = -1
    for epoch in range(1, 4):
        model.train()
        random.shuffle(examples)
        losses = []
        for i in range(0, len(examples), 4):
            batch = examples[i:i+4]
            opt.zero_grad(set_to_none=True)
            for prompt, ids, _ in batch:
                labels = [-100]*len(prompt) + ids[len(prompt):]
                loss = model(input_ids=tensor(ids), labels=tensor(labels), use_cache=False).loss
                if not torch.isfinite(loss):
                    raise RuntimeError("Non-finite training loss")
                (loss / len(batch)).backward()
                losses.append(loss.item())
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            opt.step()
        print("Epoch", epoch, "mean loss", round(sum(losses)/len(losses), 4))
        results = evaluate(model)
        report[str(epoch)] = results
        score = sum(r["exact"] for r in results)
        if score > best:
            best = score
            report["best_epoch"] = epoch
            model.save_pretrained(out, safe_serialization=True)
            tok.save_pretrained(out)
        (out/"evaluation.json").write_text(json.dumps(report, indent=2))
        (out/"interface.json").write_text(json.dumps(dict(base=BASE, system=SYSTEM, tools=TOOLS), indent=2))
        shutil.make_archive(str(out), "zip", out)
    print("Best epoch:", report["best_epoch"], "Adapter:", str(out)+".zip")
    if best <= sum(r["exact"] for r in report["baseline"]):
        print("No improvement over baseline. Review evaluation.json before further training.")

if __name__ == "__main__":
    main()
