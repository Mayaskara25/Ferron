"""Regenerate the standalone notebook after editing the training script or data."""
import sys
import json
from pathlib import Path

root = Path(__file__).resolve().parent
v4 = "--v4" in sys.argv
v3 = "--v3" in sys.argv
v2 = "--v2" in sys.argv or v3
cells = []

def add(kind, text):
    cell = dict(cell_type=kind, metadata={}, source=text.splitlines(keepends=True))
    if kind == "code":
        cell.update(execution_count=None, outputs=[])
    cells.append(cell)

add("markdown", """# Ferron · FunctionGemma 270M
Select **Runtime → Change runtime type → T4 GPU**. Accept the [Gemma terms](https://huggingface.co/google/functiongemma-270m-it) and grant this notebook access to a Colab secret named `HF_TOKEN` with read access. If unavailable, the training cell asks privately.

The dataset is embedded. Training uses 40 examples, 10 validation examples and three LoRA epochs. No OS actions are executed. Download the adapter before disconnecting.""")
add("code", """%pip -q install transformers==4.57.6 peft==0.18.1 accelerate==1.12.0 sentencepiece
!nvidia-smi --query-gpu=name,memory.total --format=csv""")
add("markdown", "## Prepare data and training code")
files = {n: (root/n).read_text() for n in ('train.jsonl','validation.jsonl','train_functiongemma.py')}
if v4:
    from v4 import generate
    generate(files)
    for cell in cells:
        cell["source"] = [line.replace("40 examples, 10 validation","5,200 examples, 120 validation").replace("270M", "270M · Pilot 4") for line in cell["source"]]
    add("markdown", "Aether v4 includes 14 tools and 1,000 no-action rows. Monitor numbers run left to right. Terminal, power and web requests stay with Ferron’s native handlers. The IPC inventory is reference data, not permission to execute. Validation holds out wording prefixes, not all templates. The v4 adapter needs a matching v4 runtime before activation.")
if v2:
    from augment import augment
    files["train.jsonl"] = augment(files["train.jsonl"], files["validation.jsonl"])
    if v3:
        from augment import with_abstentions
        files["train.jsonl"], files["validation.jsonl"] = with_abstentions(
            files["train.jsonl"], files["validation.jsonl"])
    for cell in cells:
        cell["source"] = [line.replace("40 examples", "552 examples").replace("270M", "270M · Pilot 2") for line in cell["source"]]
add("code", """from pathlib import Path
work = Path('/content/ferron')
work.mkdir(exist_ok=True)
assets = """ + repr(files) + """
for name, text in assets.items():
    (work/name).write_text(text)
    print(name, len(text.splitlines()), 'lines')
""")
add("markdown", "## Train and evaluate\nThe token is passed only to the training process. A read token must have permission to access this gated repository.")
add("code", """import os, subprocess, sys
from getpass import getpass
from google.colab import userdata

def train():
    try:
        token = userdata.get('HF_TOKEN')
    except (userdata.SecretNotFoundError, userdata.NotebookAccessError):
        token = getpass('Hugging Face read token: ')
    if not token:
        raise ValueError('Supply a Hugging Face read token.')
    subprocess.run([sys.executable, '-u', 'train_functiongemma.py'], cwd=work,
                   env=dict(os.environ, HF_TOKEN=token.strip()), check=True)
train()""")
add("markdown", "## Inspect predictions and download\nExact matches require the same argument order. Check errors manually. These ten validation examples are used for checkpoint selection, so they are not an independent test.")
add("code", """import json
from google.colab import files
report = json.loads((work/'ferron-adapter/evaluation.json').read_text())
for item in report[str(report['best_epoch'])]:
    print('OK' if item['exact'] else 'CHECK', item['instruction'])
    if not item['exact']:
        print('Expected:', item['expected'], '\\nReceived:', item['generated'])
files.download(str(work/'ferron-adapter.zip'))""")
nb = dict(nbformat=4, nbformat_minor=4, cells=cells, metadata=dict(
    accelerator='GPU', kernelspec=dict(name='python3',display_name='Python 3',language='python')))
if v2:
    for cell in cells:
        cell["source"] = [line.replace("/content/ferron'", "/content/ferron-v2'").replace("ferron-adapter", "ferron-adapter-v2") for line in cell["source"]]
name = "Ferron-FunctionGemma-v2.ipynb" if v2 else "Ferron-FunctionGemma.ipynb"
if v3:
    name = "Ferron-FunctionGemma-v3.ipynb"
    for cell in cells:
        cell["source"] = [line.replace("ferron-v2", "ferron-v3").replace("adapter-v2", "adapter-v3")
                          .replace("Pilot 2", "Pilot 3").replace("552 examples", "663 examples")
                          .replace("10 validation", "20 validation").replace("These ten", "These twenty")
                          for line in cell["source"]]
if v4:
    import base64, zlib
    name = "Ferron-FunctionGemma-v4.ipynb"
    files["train_functiongemma.py"] = files["train_functiongemma.py"].replace("ferron-adapter", "ferron-adapter-v4")
    if "--fast" in sys.argv:
        name = "Ferron-FunctionGemma-v4-fast.ipynb"
        files["fast_v4.py"] = (root/"fast_v4.py").read_text()
        src = files["train_functiongemma.py"]
        begin = src.index("        losses = []")
        end = src.index('        print("Epoch"', begin)
        src = src[:begin] + "        losses = train_epoch(model, examples, opt, scaler, epoch, tok.pad_token_id)\n" + src[end:]
        src = src.replace("    best = -1", """    from fast_v4 import train_epoch
    scaler = torch.amp.GradScaler("cuda", init_scale=1024)
    best = -1""")
        src = src.replace("            x = tensor(prompt)", """            if len(report) % 10 == 0:
                print("Evaluating", len(report), "/", len(valid))
            x = tensor(prompt)""")
        src = src.replace('        shutil.make_archive(str(out), "zip", out)', """        shutil.make_archive(str(out), "zip", out)
        print("Checkpoint ready:", str(out)+".zip")""")
        files["train_functiongemma.py"] = src
        for cell in cells:
            cell["source"] = [line.replace("/content/ferron'", "/content/ferron-v4-fast'")
                              .replace("Pilot 4", "Pilot 4 Fast") for line in cell["source"]]
    data = base64.b64encode(zlib.compress(json.dumps(files).encode(),9)).decode()
    for cell in cells:
        for i,line in enumerate(cell["source"]):
            if line.startswith("assets = "):
                cell["source"][i] = f"import base64, json, zlib\nassets = json.loads(zlib.decompress(base64.b64decode({data!r})))\n"
            else:
                if "--fast" in sys.argv:
                    line = line.replace("subprocess.run(", "proc = subprocess.Popen(").replace(
                        "check=True)", """stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    for message in proc.stdout:
        print(message, end='', flush=True)
    if proc.wait():
        raise RuntimeError("Training failed. Check the output above.")""")
                cell["source"][i] = line.replace("/content/ferron'", "/content/ferron-v4'").replace("ferron-adapter", "ferron-adapter-v4").replace("These ten", "These 120")
(root/name).write_text(json.dumps(nb, indent=1)+'\n')
