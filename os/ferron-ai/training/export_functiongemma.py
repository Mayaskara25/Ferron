"""Merge the Ferron adapter, evaluate fresh prompts offline, and export a preview bundle."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import zipfile

from train_functiongemma import BASE, SYSTEM, TOOLS, messages, example, call_text

def probes():
    apps = [{"id":"vscode.desktop","name":"Visual Studio Code"},
            {"id":"org.mozilla.firefox.desktop","name":"Firefox"},
            {"id":"rustyfiles.desktop","name":"Ferron Files"}]
    for text, app in zip(["I'd like to launch VS Code", "Start the Firefox browser please",
                          "Open up Ferron Files for me"], apps):
        yield dict(instruction=text,context={"apps":apps},expected_action=dict(action="open",app=app["id"]))
    for x,y in [(317,65),(94,421)]:
        windows = [dict(id=i,app_id=name,title=title,focused=i==x,workspace=5,
                        minimized=False,floating=False,column=col)
                   for i,name,title,col in [(x,"vscode","Visual Studio Code",1),(y,"org.mozilla.firefox","Firefox",2)]]
        if x<y:
            windows.reverse()
        for text, action in [
            ("Bring the browser Firefox into focus",dict(action="focus",id=y)),
            ("Minimize the window I'm using",dict(action="minimize",id=x)),
            ("Please close the current window",dict(action="close",id=x)),
            ("Maximize my VS Code window",dict(action="maximize",id=x,enabled=True)),
            ("Make Firefox occupy the entire screen",dict(action="fullscreen",id=y,enabled=True)),
            ("Make the editor float",dict(action="floating",id=x,enabled=True)),
            ("I want Firefox left of VS Code",dict(action="split",left=y,right=x)),
            ("Give VS Code the left side and Firefox the right",dict(action="split",left=x,right=y)),
            ("Don't close Firefox",None),("Cancel that",None),
            ("Open",None),("Leave all windows alone",None)]:
            yield dict(instruction=text,context={"windows":windows},expected_action=action)

def extract(path, dest):
    dest.mkdir(exist_ok=True)
    with zipfile.ZipFile(path) as z:
        cfg = json.loads(z.read("adapter_config.json"))
        interface = json.loads(z.read("interface.json"))
        if cfg["base_model_name_or_path"]!=BASE or cfg["peft_type"]!="LORA" or interface!=dict(base=BASE,system=SYSTEM,tools=TOOLS):
            raise ValueError("Wrong model or tool definitions")
        for name in ["adapter_config.json","adapter_model.safetensors","interface.json","evaluation.json"]:
            (dest/name).write_bytes(z.read(name))

def main():
    import torch
    from transformers import AutoTokenizer, AutoModelForCausalLM
    from peft import PeftModel
    adapter = Path("adapter")
    extract("input.zip", adapter)
    tok = AutoTokenizer.from_pretrained(BASE,token=os.environ["HF_TOKEN"])
    model = AutoModelForCausalLM.from_pretrained(BASE,token=os.environ["HF_TOKEN"],dtype=torch.float32)
    model = PeftModel.from_pretrained(model,adapter).merge_and_unload(safe_merge=True)
    model.eval().to("cuda" if torch.cuda.is_available() else "cpu")
    report=[]
    for row in probes():
        if row["expected_action"]:
            prompt,_,expected=example(tok,row)
        else:
            prompt=tok.apply_chat_template(messages(row),tools=TOOLS,add_generation_prompt=True,tokenize=True)
            expected=None
        x=torch.tensor([prompt],device=model.device)
        with torch.inference_mode():
            y=model.generate(input_ids=x,attention_mask=torch.ones_like(x),do_sample=False,
                             max_new_tokens=64,pad_token_id=tok.pad_token_id)
        raw=tok.decode(y[0,len(prompt):],skip_special_tokens=False)
        report.append(dict(**row,generated=raw,exact=call_text(raw)==expected if expected else None,
                           attempted_call="<start_function_call>" in raw or "call:" in raw))
        print(row["instruction"],call_text(raw)[:120],flush=True)
    print("Fresh exact matches:",sum(r["exact"] is True for r in report),"/ 19")
    print("Tool calls on stop/negative prompts:",sum(r["attempted_call"] for r in report if r["exact"] is None),"/ 8")
    Path("probe-results.json").write_text(json.dumps(report,indent=2))
    model.cpu().save_pretrained("merged",safe_serialization=True)
    tok.save_pretrained("merged")
    gguf=Path("ferron-action-v2-Q8_0.gguf")
    subprocess.run([sys.executable,"llama.cpp/convert_hf_to_gguf.py","merged","--outtype","q8_0","--outfile",str(gguf)],check=True)
    with gguf.open("rb") as f:
        if f.read(4)!=b"GGUF":
            raise ValueError("Missing GGUF header")
        f.seek(0)
        digest=hashlib.file_digest(f,"sha256").hexdigest()
    with zipfile.ZipFile("ferron-preview-v2.zip","w") as bundle:
        for path in [gguf,Path("probe-results.json"),adapter/"interface.json",adapter/"evaluation.json",Path("merged/chat_template.jinja")]:
            if path.exists():
                bundle.write(path,path.name)
        bundle.writestr("SHA256SUMS",f"{digest}  {gguf.name}\n")

if __name__=="__main__":
    main()
