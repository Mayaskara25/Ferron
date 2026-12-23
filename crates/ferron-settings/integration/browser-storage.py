"""Route Chromium desktop launches to the session Secret Service via libsecret."""
from pathlib import Path
import os
import re
from shutil import copy2

home = Path.home()
config = Path(os.getenv("XDG_CONFIG_HOME", home / ".config"))
apps = Path(os.getenv("XDG_DATA_HOME", home / ".local/share")) / "applications"
backup = config / "ferron" / "before-libsecret"
flag = "--password-store=gnome-libsecret"
store = re.compile(r"--password-store=\S+")

def update(path, original, replacement):
    if original == replacement:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        backup.mkdir(parents=True, exist_ok=True, mode=0o700)
        if not (backup / path.name).exists():
            copy2(path, backup / path.name)
    path.write_text(replacement)

def launch(match):
    cmd, args = match.groups()
    if store.search(args):
        return cmd + store.sub(flag, args)
    return cmd + " " + flag + args

names = {"brave-browser.desktop", "com.brave.Browser.desktop", "google-chrome.desktop"}
names.update(p.name for p in apps.glob("brave-*-*.desktop"))
for name in names:
    path = apps / name
    source = path if path.is_file() else Path("/usr/share/applications") / name
    if source.is_file():
        text = source.read_text()
        update(path, text, re.sub(r"^(Exec=/(?:usr/bin/|opt/brave.com/brave/)(?:brave-browser(?:-stable)?|google-chrome-stable))(?= |$)(.*)$", launch, text, flags=re.M))
for name in ("brave-flags.conf", "chrome-flags.conf"):
    path = config / name
    if path.is_file():
        original = path.read_text()
        update(path, original, store.sub(flag, original))
