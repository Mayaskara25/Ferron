"""Deterministic command variations for the second Ferron pilot."""
import json
import random

PATTERNS = {
    "open": ["Open {}", "Launch {}", "Start {}", "Run {}", "Please launch {}", "Start up {}"],
    "focus": ["Focus {}", "Switch to {}", "Go back to {}", "Activate {}", "Bring {} forward"],
    "close": ["Close {}", "Close the {} window", "Please close {}", "Close {} for me"],
    "minimize": ["Minimize {}", "Minimize the {} window", "Send {} to the dock", "Hide {} by minimizing it"],
    "maximize": ["Maximize {}", "Maximize the {} window", "Unmaximize {}", "Restore {} from maximized mode"],
    "fullscreen": ["Put {} in fullscreen", "Make {} full screen", "Exit fullscreen in {}", "Take {} out of full screen"],
    "floating": ["Float {}", "Switch {} to floating mode", "Tile {}", "Put {} back in tiling mode"],
    "split": ["Put {0} left of {1}", "Put {1} right of {0}", "Split with {0} left and {1} right",
              "Tile {0} beside {1} with {0} on the left", "Show {1} on the right and {0} on the left"],
}

def augment(train, validation):
    rng = random.Random(270)
    rows = [json.loads(line) for line in train.splitlines()]
    excluded = {json.loads(line)["instruction"].casefold() for line in validation.splitlines()}
    apps = sorted(rows[0]["context"]["apps"], key=lambda a: a["id"])
    names = ["Brave", "Ferron Settings", "Chrome", "Writer", "Firefox", "Ferron Files", "VS Code"]
    assert [a["id"].removesuffix(".desktop") for a in apps] == [
        "brave-browser", "ferron-settings-cpui", "google-chrome", "libreoffice-writer",
        "org.mozilla.firefox", "rustyfiles", "vscode"]
    for action, patterns in PATTERNS.items():
        for i in range(64):
            while True:
                a, b = rng.sample(range(len(apps)), 2)
                label = lambda k: rng.choice([names[k], apps[k]["name"]])
                pattern = i % len(patterns)
                focused = rng.choice([a, b])
                ref = label(a)
                if focused == a and action not in ("focus", "open") and rng.random() < 0.3:
                    ref = "this window"
                text = patterns[pattern].format(ref, label(b))
                if text.casefold() not in excluded:
                    break
            target = {"action": action}
            if action == "open":
                context = {"apps": rng.sample(apps, len(apps))}
                target["app"] = apps[a]["id"]
            else:
                ids = dict(zip([a,b], rng.sample(range(1, 300), 2)))
                if action == "split":
                    target.update(left=ids[a], right=ids[b])
                else:
                    target["id"] = ids[a]
                if action in ("maximize", "floating", "fullscreen"):
                    target["enabled"] = pattern < 2
                windows = []
                for k, col in zip([a,b], rng.sample([1,2],2)):
                    floating = action == "floating" and k == a and not target["enabled"]
                    windows.append(dict(id=ids[k], app_id=apps[k]["id"].removesuffix(".desktop"),
                        title=apps[k]["name"], focused=k == focused, workspace=2,
                        minimized=False, floating=floating, column=None if floating else col))
                rng.shuffle(windows)
                context = {"windows": windows}
            rows.append(dict(instruction=text, context=context, expected_action=target))
    rng.shuffle(rows)
    return "".join(json.dumps(row, separators=(",",":"))+"\n" for row in rows)
