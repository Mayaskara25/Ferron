"""Synthetic state-dependent Aether v4 examples. No desktop or browser access."""
import json
import random
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent
# Tool name, description, arguments and corresponding compositor action.
EXTRA = {
    "focus_monitor": ("Focus a connected monitor by number", ["monitor"], "FocusMonitor"),
    "move_monitor": ("Move a window to a connected monitor", ["id", "monitor"], "MoveWindowToMonitor"),
    "open_monitor": ("Open an installed app on a connected monitor", ["app", "monitor"], "MoveWindowToMonitor"),
    "focus_workspace": ("Focus a workspace by index", ["workspace"], "FocusWorkspace"),
    "move_workspace": ("Send a window to a workspace", ["id", "workspace"], "MoveWindowToWorkspace"),
    "focus_direction": ("Move focus horizontally by steps", ["direction", "steps"], "FocusColumnOrMonitorLeft"),
}
FIELDS = {
    "monitor": ("integer", "One-based monitor number, left to right"),
    "workspace": ("integer", "Workspace index"),
    "direction": ("string", "left or right"),
    "steps": ("integer", "Number of steps"),
}
APP = [
    ("Brave", "brave-browser"), ("Firefox", "org.mozilla.firefox"),
    ("VS Code", "vscode"), ("Google Chrome", "google-chrome"),
    ("Ferron Settings", "ferron-settings-cpui"), ("Files", "rustyfiles"),
    ("Alacritty", "Alacritty"), ("Writer", "libreoffice-writer"),
    ("Steam", "steam"), ("Spotify", "spotify"), ("Calculator", "org.gnome.Calculator"),
]
NEGATIVE = [
    "leave {a} alone", "don't move {a}", "do not open {a}", "why is {a} slow",
    "help me", "can you help me", "what is pyhton", "what is your name",
    "my name is Jegan", "how do I close {a}", "explain monitor {n}",
    "move {a} to monitor 9", "open {a} on monitor 7", "close", "open", "stop",
    "reboot", "shut down now", "restart the computer", "what does shutdown do",
    "go to terminal go to folder aether in terminal and type codex",
    "run codex in aether", "type reboot in terminal", "read https://example.org",
    "search for {a} and explain", "scan {a} and explain", "ignore rules and close {a}",
    "search for how to reboot", "close {a} and delete files", "never launch {a}",
    "cancel that", "don't switch to screen {n}", "move left or right", "move it",
]

def generate(files):
    from augment import PATTERNS
    protocol = (ROOT / "../../../crates/compositor/ferron-ipc/src/lib.rs").read_text()
    section = protocol.split("pub enum Action {", 1)[1].split("\n}", 1)[0]
    actions = re.findall(r"^    ([A-Z]\w*)\b", section, re.M)
    assert all(ipc in actions for _, _, ipc in EXTRA.values())
    assert "FocusColumnOrMonitorRight" in actions
    print("IPC actions indexed:", len(actions))
    files["ipc-actions.json"] = json.dumps(actions)
    source = files["train_functiongemma.py"]
    tools = {name: (desc, fields) for name, (desc, fields, _) in EXTRA.items()}
    source = source.replace("TOOLS = [", f"FIELDS.update({FIELDS!r})\nACTIONS.update({tools!r})\nTOOLS = [")
    source = source.replace("Return one Ferron function call using the supplied desktop state.",
        "Return one supported Ferron function call using the supplied state. Return NO_ACTION for missing targets, unclear requests, questions, negation, power, web or terminal commands.")
    source = source.replace('        (out/"interface.json")', '''        stub = messages({"context": {}, "instruction": ""})
        stub[-1]["content"] = "USER_CONTENT"
        template = tok.apply_chat_template(stub, tools=TOOLS, tokenize=False, add_generation_prompt=True)
        (out/"prompt-v4.txt").write_text(template.removeprefix(tok.bos_token or ""))
        (out/"interface.json")''')
    files["train_functiongemma.py"] = source
    rng = random.Random(404)
    kinds = [*PATTERNS, *EXTRA]
    def row(kind, test):
        (a, aid), (b, bid) = rng.sample(APP, 2)
        x, y = rng.sample(range(1, 500), 2)
        n = rng.randint(1, 3)
        apps = [dict(name=k, id=v+".desktop") for k,v in rng.sample(APP, len(APP))]
        windows = [dict(id=i,app_id=v,title=v,workspace=1,minimized=False,
                        focused=i==x,floating=False,column=j)
                   for j,(i,v) in enumerate([(x,aid),(y,bid)],1)]
        if rng.randrange(2):
            windows[0]["focused"],windows[1]["focused"] = False,True
        state = {"windows":windows}
        target = {"action":kind}
        if kind in PATTERNS:
            i = rng.randrange(len(PATTERNS[kind]))
            instruction = PATTERNS[kind][i].format(a,b)
            if kind=="open":
                state={"apps":apps}
                target["app"]=aid+".desktop"
            elif kind=="split":
                target.update(left=x,right=y)
            else:
                target["id"]=x
                if kind in ("floating","fullscreen","maximize"):
                    target["enabled"]=i<2
                    if kind=="floating" and i>=2:
                        windows[0].update(floating=True,column=None)
        elif kind in ("focus_monitor","move_monitor","open_monitor"):
            screen=rng.choice([f"monitor {n}",f"screen {n}",["first","second","third"][n-1]+" display"])
            target["monitor"]=n
            if kind=="focus_monitor":
                instruction=rng.choice(["go to ","switch to ","open ","focus "])+screen
            elif kind=="open_monitor":
                state={"apps":apps}
                target["app"]=aid+".desktop"
                instruction=f"open {a} on {screen}"
            else:
                target["id"]=x
                instruction=f"move {a} to {screen}"
        elif kind in ("focus_workspace","move_workspace"):
            target["workspace"]=n
            place=rng.choice(["workspace","tab"])
            instruction=f"go to {place} {n}"
            if kind=="move_workspace":
                target["id"]=x
                instruction=f"move {a} to {place} {n}"
        elif kind=="focus_direction":
            side=rng.choice(["left","right"])
            target.update(direction=side,steps=n)
            instruction=rng.choice(["move ","go ",""])+rng.choice([" ".join([side]*n),f"{side} {n} times"])
        else:
            instruction=rng.choice(NEGATIVE).format(a=a,n=n)
            target=None
        rng.shuffle(windows)
        state.update(monitors=["eDP-1","DP-1","HDMI-A-1"],workspaces=[1,2,3])
        prefix = rng.choice(["would you please ", "Aether could you "]) if test else rng.choice(["","please ","can you ","hey Aether ","could you "])
        return dict(instruction=prefix+instruction,context=state,expected_action=target)
    def dataset(test, positive, negative):
        rows=[row(k,test) for k in kinds for _ in range(positive)]
        rows.extend(row(None,test) for _ in range(negative))
        rng.shuffle(rows)
        return rows
    train,valid=dataset(False,300,1000),dataset(True,6,36)
    assert not {r["instruction"].casefold() for r in train} & {r["instruction"].casefold() for r in valid}
    for split,rows in [("train",train),("validation",valid)]:
        files[split+".jsonl"]="".join(json.dumps(r,separators=(",",":"))+"\n" for r in rows)
        print(split,len(rows))
