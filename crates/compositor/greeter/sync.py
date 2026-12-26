#!/usr/bin/python3
"""Publish small greeter images as the desktop user. Never run as root."""
import os
from pathlib import Path
import pwd
import subprocess
import sys
import tempfile
import tomllib

if os.geteuid() == 0:
    sys.exit("Run as the Ferron desktop user.")
home = Path.home()
user = os.environ.get("USER") or pwd.getpwuid(os.getuid()).pw_name
target = Path(sys.argv[1])
config = Path(os.environ.get("XDG_CONFIG_HOME") or home / ".config") / "ferron/settings.toml"
data_home = Path(os.environ.get("XDG_DATA_HOME") or home / ".local/share")
current = None
if config.is_file():
    try:
        raw_current = tomllib.loads(config.read_text()).get("wallpaper", {}).get("current")
        if isinstance(raw_current, str) and raw_current.strip():
            current = raw_current
    except (OSError, tomllib.TOMLDecodeError) as err:
        print(f"Ignoring unreadable settings file {config}: {err}", file=sys.stderr)
photo = next((p for p in (data_home / "ferron/profile.png",
                          Path("/var/lib/AccountsService/icons") / user,
                          home / ".face") if p.is_file()), None)

def render(source, filename, filters):
    output = target / filename
    stamp = target / (filename + ".stamp")
    if not source or not source.is_file():
        output.unlink(missing_ok=True)
        stamp.unlink(missing_ok=True)
        return
    stat = source.stat()
    key = f"{stat.st_dev}:{stat.st_ino}:{stat.st_mtime_ns}:{stat.st_size}:{filters}"
    if output.is_file() and stamp.is_file() and stamp.read_text() == key:
        return
    with tempfile.TemporaryDirectory(dir=target) as work:
        temp = Path(work) / filename
        subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-threads", "1",
                        "-protocol_whitelist", "file", "-i", str(source.absolute()),
                        "-map_metadata", "-1", "-filter_threads", "1", "-vf", filters,
                        "-frames:v", "1", "-threads", "1", "-q:v", "3", str(temp)], check=True)
        temp.chmod(0o640)
        temp.replace(output)
        new_stamp = Path(work) / "stamp"
        new_stamp.write_text(key)
        new_stamp.chmod(0o600)
        new_stamp.replace(stamp)

render(Path(current).expanduser() if current else None, "wallpaper.jpg",
       "scale=1440:900:force_original_aspect_ratio=decrease:force_divisible_by=2,gblur=sigma=4")
render(photo, "profile.png",
       "scale=160:160:force_original_aspect_ratio=increase,crop=160:160,format=rgba,"
       "geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='clip(80-hypot(X-79.5,Y-79.5),0,1)*alpha(X,Y)'")
