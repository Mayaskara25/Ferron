"""Route Chromium desktop launches to the session Secret Service via libsecret."""
from pathlib import Path
import os
import sys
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

guard = home / ".local/bin/ferron-unlock"
guarded = "--wait-for-login" in sys.argv
if guarded and not os.access(guard, os.X_OK):
    raise SystemExit("Install ferron-unlock before enabling guarded browser launches")

# xdg-utils splits Exec at the first space without unquoting it. Keep
# ordinary absolute paths bare and use env for paths requiring quotes.
def guard_command(path):
    if re.fullmatch(r"/[A-Za-z0-9_./+-]+", str(path)):
        return str(path)
    escaped = re.sub(r'(["`$\\])', lambda m: "\\" + m.group(), str(path))
    return '/usr/bin/env "' + escaped.replace("\\", "\\\\").replace("%", "%%") + '"'

def launch(match):
    cmd, args = match.groups()
    if guarded:
        cmd = "Exec=" + guard_command(guard) + " " + cmd.removeprefix("Exec=")
    if store.search(args):
        return cmd + store.sub(flag, args)
    return cmd + " " + flag + args

if "--code-only" not in sys.argv:
    names = {"brave-browser.desktop", "com.brave.Browser.desktop", "google-chrome.desktop"}
    names.update(p.name for p in apps.glob("brave-*-*.desktop"))
    names.update(p.name for p in apps.glob("chrome-*-*.desktop"))
    for name in names:
        path = apps / name
        source = path if path.is_file() else Path("/usr/share/applications") / name
        if source.is_file():
            text = source.read_text()
            original = text
            if guarded or "--repair-launchers" in sys.argv:
                text = re.sub(r'^Exec="' + re.escape(str(guard)) + r'" ', lambda _: "Exec=" + guard_command(guard) + " ", text, flags=re.M)
            if "--repair-launchers" in sys.argv:
                update(path, original, text)
                continue
            update(path, original, re.sub(r"^(Exec=/(?:usr/bin/|opt/brave\.com/brave/|opt/google/chrome/)(?:brave-browser(?:-stable)?|google-chrome(?:-stable)?))(?= |$)(.*)$", launch, text, flags=re.M))
    if "--repair-launchers" in sys.argv:
        sys.exit(0)
    for name in ("brave-flags.conf", "chrome-flags.conf"):
        path = config / name
        if path.is_file():
            original = path.read_text()
            update(path, original, store.sub(flag, original))

if "--browsers-only" in sys.argv:
    sys.exit(0)

# VS Code reads this JSONC setting even when started via its real binary or CLI.
# Preserve comments, other switches and existing profile directories.
for profile in (".vscode", ".vscode-insiders"):
    path = home / profile / "argv.json"
    if not path.is_file():
        continue
    original = path.read_text()
    replacement = re.sub(
        r'(?m)^(\s*"password-store"\s*:\s*)"(?:kwallet(?:5|6)?|basic|gnome|gnome-keyring)"',
        r'\1"gnome-libsecret"', original,
    )
    if replacement != original:
        backup.mkdir(parents=True, exist_ok=True, mode=0o700)
        saved = backup / (profile.lstrip(".") + "-argv.json")
        if not saved.exists():
            copy2(path, saved)
        path.write_text(replacement)
