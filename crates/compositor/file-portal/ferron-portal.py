#!/usr/bin/python3
"""Handle directory selection in Ferron Files, passing other dialogs to GTK."""
import os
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


def selected_paths(data, multiple):
    if not data or not data.endswith(b"\0"):
        return []
    paths = data[:-1].split(b"\0")
    if len(paths) > 1 and not multiple:
        return []
    if not all(os.path.isabs(p) and os.path.isdir(p) for p in paths):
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
        if (self.method != "OpenFile" or not self.options.get("directory")
                or self.options.get("choices")):
            return self.forward()
        threading.Thread(target=self.pick, daemon=True).start()

    def pick(self):
        try:
            directory = os.fsdecode(bytes(self.options.get("current_folder", b"")).rstrip(b"\0"))
            if (not os.path.isabs(directory) or not os.path.isdir(directory)
                    or any(0xDC80 <= ord(c) <= 0xDCFF for c in directory)):
                directory = str(Path.home())
            env = dict(os.environ, RUSTYFILES_MULTI_INSTANCE="1",
                       FERRON_TITLE=self.title[:100] or "Open Folder")
            multiple = self.options.get("multiple", False)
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
            uris = selected_paths(data, multiple)
            if code and not uris:
                GLib.idle_add(self.forward)
            elif uris:
                GLib.idle_add(self.finish, 0, {"uris": GLib.Variant("as", uris)})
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
