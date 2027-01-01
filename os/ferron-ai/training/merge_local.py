"""Merge the Ferron 270M LoRA into a copy of the local Q8_0 FunctionGemma base."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import tempfile
import zipfile

import gguf
import numpy as np
from safetensors.numpy import load
from train_functiongemma import BASE, SYSTEM, TOOLS

BASE_SHA = "415f8f959d807bd4d4da891f01225d7b330416947fb011a8473080ae4fd07885"


def merge(archive, base, template, output):
    # The Ollama GGUF has two surplus tokenizer entries and fails llama.cpp's
    # embedding shape check. Use the HF-exported v2 layout and frozen tensors.
    # Every v2 LoRA projection is replaced from the clean base, never stacked.
    with template.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != "c0841730bab942f764db021bdb493d36a8c3ac913d25dfc702aae540c73ec0b1":
            raise ValueError("Expected the original Ferron v2 export")
    original = {t.name: t for t in gguf.GGUFReader(str(base)).tensors}
    with base.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != BASE_SHA:
            raise ValueError("Expected the original FunctionGemma 270M Q8_0 GGUF")
    with zipfile.ZipFile(archive) as z:
        cfg = json.loads(z.read("adapter_config.json"))
        if json.loads(z.read("interface.json")) != dict(base=BASE, system=SYSTEM, tools=TOOLS):
            raise ValueError("Incompatible Ferron interface")
        if (cfg["peft_type"] != "LORA" or cfg["base_model_name_or_path"] != BASE
                or any(cfg.get(k) for k in ("rank_pattern", "alpha_pattern", "use_rslora",
                                             "use_dora", "fan_in_fan_out", "modules_to_save"))):
            raise ValueError("Incompatible LoRA configuration")
        weights = load(z.read("adapter_model.safetensors"))
    scale = cfg["lora_alpha"] / cfg["r"]
    with tempfile.TemporaryDirectory(dir=output.parent) as d:
        candidate = Path(d) / "candidate.gguf"
        shutil.copyfile(template, candidate)
        reader = gguf.GGUFReader(str(candidate), "r+")
        tensors = {t.name: t for t in reader.tensors}
        for layer in range(18):
            for proj, name in (("q", "q"), ("k", "k"), ("v", "v"), ("o", "output")):
                prefix = f"base_model.model.model.layers.{layer}.self_attn.{proj}_proj"
                a, b = [weights.pop(f"{prefix}.lora_{part}.weight").astype(np.float32)
                        for part in ("A", "B")]
                t = tensors[f"blk.{layer}.attn_{name}.weight"]
                if t.tensor_type != gguf.GGMLQuantizationType.Q8_0:
                    raise ValueError(t.name)
                w = gguf.dequantize(original[t.name].data, original[t.name].tensor_type)
                if a.shape != (cfg["r"], w.shape[1]) or b.shape != (w.shape[0], cfg["r"]):
                    raise ValueError("Adapter shape mismatch")
                w = w + scale * (b @ a)
                if not np.isfinite(w).all():
                    raise ValueError("Non-finite weights")
                t.data[:] = gguf.quantize(w, t.tensor_type)
        if weights:
            raise ValueError("Unexpected adapter weights")
        reader.data.flush()
        candidate.chmod(0o600)
        output.hardlink_to(candidate)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("archive", "base", "template", "output"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    merge(args.archive, args.base, args.template, args.output)
