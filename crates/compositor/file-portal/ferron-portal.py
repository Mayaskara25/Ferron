#!/usr/bin/python3
"""Open files, folders and save destinations in Ferron Files."""
import mimetypes
import os
import re
from pathlib import Path
import socket
import subprocess
import threading
from urllib.parse import quote_from_bytes

from gi.repository import Gio, GLib

BACKEND = "org.freedesktop.impl.portal.desktop.ferron"
GTK = "org.freedesktop.impl.portal.desktop.gtk"
CHOOSER = "org.freedesktop.impl.portal.FileChooser"
REQUEST = "org.freedesktop.impl.portal.Request"
OBJECT = "/org/freedesktop/portal/desktop"
PICKER = Path(__file__).resolve().with_name("ferron-folder-picker")
RESULT = GLib.VariantType.new("(ua{sv})")


def interface(name):
    xml = Path("/usr/share/dbus-1/interfaces", name + ".xml").read_text()
    return Gio.DBusNodeInfo.new_for_xml(xml).lookup_interface(name)


def picker_glob(pattern):
    # Chromium expands extensions to [pP][dD][fF]. Ferron already folds
    # case and only understands * and ?, so collapse equivalent pairs.
    def pair(match):
        a, b = match.groups()
        return a.lower() if a.lower() == b.lower() else match.group()

    pattern = re.sub(r"\[([a-zA-Z])([a-zA-Z])\]", pair, pattern)
    if any(c in pattern for c in "[;\\"):
        # Never turn an unsupported browser glob into an impossible literal.
        return "*"
    return pattern


def filter_patterns(options):
    active = options.get("current_filter")
    filters = [active] if active else options.get("filters", [])
    patterns = []
    for _, rules in filters:
        # Without a filter selector, combine the offered file types. An
        # explicit All Files selection still disables filtering.
        if not active and rules == [(0, "*")] and len(filters) > 1:
            continue
        for kind, value in rules:
            if kind == 0:
                pattern = picker_glob(value)
                if pattern in ("*", "*.*"):
                    return ""
                patterns.append(pattern)
            elif kind == 1:
                extensions = mimetypes.guess_all_extensions(value, strict=False)
                if not extensions:
                    return ""
                patterns.extend("*" + ext for ext in extensions)
    return ";".join(dict.fromkeys(patterns))


def valid_path(path, mode):
    if not os.path.isabs(path):
        return False
    if mode == "folder":
        return os.path.isdir(path)
    if mode == "open":
        return os.path.isfile(path)
    return (mode == "save" and os.path.basename(path) not in (b"", b".", b"..")
            and os.path.isdir(os.path.dirname(path)) and not os.path.islink(path)
            and (not os.path.lexists(path) or os.path.isfile(path)))


def selected_paths(data, multiple, mode="folder"):
    if not data or not data.endswith(b"\0"):
        return []
    paths = data[:-1].split(b"\0")
    if len(paths) > 1 and (not multiple or mode == "save"):
        return []
    if not all(valid_path(p, mode) for p in paths):
        return []
    return ["file://" + quote_from_bytes(p) for p in paths]


class Dialog:
    def __init__(self, bus, method, args, invocation):
        self.bus = bus
        self.method = method
        self.args = args
        self.invocation = invocation
        self.handle, _, _, self.title, self.options = args.unpack()
        self.child = None
        self.registration = bus.register_object(self.handle, interface(REQUEST), self.close)
        self.forwarded = False

    def start(self):
        if self.method == "SaveFiles" or self.options.get("choices"):
            return self.forward()
        threading.Thread(target=self.pick, daemon=True).start()

    def pick(self):
        try:
            mode = "save" if self.method == "SaveFile" else (
                "folder" if self.options.get("directory") else "open")
            current = os.fsdecode(bytes(self.options.get("current_file", b"")).rstrip(b"\0"))
            directory = os.fsdecode(bytes(self.options.get("current_folder", b"")).rstrip(b"\0"))
            if not directory and current:
                directory = os.path.dirname(current)
            if (not os.path.isabs(directory) or not os.path.isdir(directory)
                    or any(0xDC80 <= ord(c) <= 0xDCFF for c in directory)):
                directory = str(Path.home())
            name = self.options.get("current_name") or os.path.basename(current)
            env = dict(os.environ, RUSTYFILES_MULTI_INSTANCE="1", FERRON_MODE=mode,
                       FERRON_FILENAME=os.path.basename(name) if mode == "save" else "",
                       FERRON_PATTERNS=filter_patterns(self.options) if mode == "open" else "",
                       FERRON_TITLE=self.title[:100] or ("Open Folder" if mode == "folder" else "Open"))
            multiple = mode != "save" and self.options.get("multiple", False)
            if multiple:
                env["FERRON_MULTIPLE"] = "1"
            else:
                env.pop("FERRON_MULTIPLE", None)
            reader, writer = socket.socketpair()
            with reader, writer:
                if self.invocation is None:
                    return
                self.child = subprocess.Popen([PICKER, "--pick", directory], stdin=writer,
                                              env=env, stdout=subprocess.DEVNULL)
                writer.close()
                if self.invocation is None and self.child.poll() is None:
                    self.child.terminate()
                with reader.makefile("rb") as stream:
                    data = stream.read(1024 * 1024)
                code = self.child.wait()
            uris = selected_paths(data, multiple, mode)
            if code and not uris:
                GLib.idle_add(self.forward)
            elif uris:
                results = {"uris": GLib.Variant("as", uris)}
                filters = self.options.get("filters", [])
                active = self.options.get("current_filter")
                if not active and filters and (len(filters) == 1 or mode == "save"):
                    active = filters[0]
                if active and mode != "folder":
                    results["current_filter"] = GLib.Variant("(sa(us))", active)
                GLib.idle_add(self.finish, 0, results)
            else:
                GLib.idle_add(self.finish, 1, {})
        except (OSError, ValueError):
            GLib.idle_add(self.forward)

    def forward(self):
        if self.invocation is not None:
            self.forwarded = True
            self.bus.call(GTK, OBJECT, CHOOSER, self.method, self.args, RESULT,
                          Gio.DBusCallFlags.NONE, 2147483647, None, self.forward_done)
        return False

    def forward_done(self, bus, result):
        try:
            value = bus.call_finish(result)
        except GLib.Error:
            self.finish(2, {})
        else:
            self.complete(value)

    def close(self, bus, sender, path, iface, method, args, invocation):
        if sender != self.invocation.get_sender():
            invocation.return_dbus_error("org.freedesktop.DBus.Error.AccessDenied", "Wrong sender")
            return
        if self.forwarded:
            bus.call(GTK, path, REQUEST, "Close", None, None, Gio.DBusCallFlags.NONE,
                     5000, None, None)
        if self.child is not None and self.child.poll() is None:
            self.child.terminate()
        invocation.return_value(None)
        self.finish(1, {})

    def complete(self, value):
        if self.invocation is not None:
            self.bus.unregister_object(self.registration)
            self.invocation.return_value(value)
            self.invocation = None

    def finish(self, status, results):
        self.complete(GLib.Variant("(ua{sv})", (status, results)))
        return False


def dispatch(bus, sender, path, iface, method, args, invocation):
    try:
        dialog = Dialog(bus, method, args, invocation)
        dialog.start()
    except (GLib.Error, ValueError):
        invocation.return_value(GLib.Variant("(ua{sv})", (2, {})))


if __name__ == "__main__":
    loop = GLib.MainLoop()
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    bus.register_object(OBJECT, interface(CHOOSER), dispatch)
    Gio.bus_own_name_on_connection(bus, BACKEND, Gio.BusNameOwnerFlags.NONE,
                                   None, lambda *_: loop.quit())
    loop.run()
