"""One live-session iwd operation per invocation."""
import sys
import time

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

IWD = "net.connman.iwd"
STATION = IWD + ".Station"
NETWORK = IWD + ".Network"
AGENT = IWD + ".Agent"
PATH = "/org/ferron/InstallerAgent"


class Agent(dbus.service.Object):
    @dbus.service.method(AGENT, in_signature="o", out_signature="s", sender_keyword="sender")
    def RequestPassphrase(self, network, sender=None):
        if sender != self.owner or network != self.target or not self.secret:
            raise dbus.exceptions.DBusException("Canceled", name=IWD + ".Error.Canceled")
        secret, self.secret = self.secret, None
        return secret

    @dbus.service.method(AGENT, in_signature="s")
    def Cancel(self, reason):
        self.secret = None

    @dbus.service.method(AGENT)
    def Release(self):
        self.secret = None


def connect(bus, target):
    agent = Agent(bus, PATH)
    agent.owner = bus.get_name_owner(IWD)
    agent.target = target
    agent.secret = sys.stdin.read()
    manager = dbus.Interface(bus.get_object(IWD, "/net/connman/iwd"), IWD + ".AgentManager")
    if agent.secret:
        manager.RegisterAgent(dbus.ObjectPath(PATH))
    loop = GLib.MainLoop()
    result = []

    def done(error=None):
        result.append(error)
        loop.quit()

    network = dbus.Interface(bus.get_object(IWD, target), NETWORK)
    network.Connect(reply_handler=done, error_handler=done, timeout=35)
    loop.run()
    # Closing this process's private bus connection also unregisters the agent.
    return 0 if result[0] is None else 4


def scan(bus):
    manager = dbus.Interface(bus.get_object(IWD, "/"), "org.freedesktop.DBus.ObjectManager")
    objects = manager.GetManagedObjects()
    path = next((p for p in objects if STATION in objects[p]), None)
    if not path:
        return 2
    device = bus.get_object(IWD, path)
    station = dbus.Interface(device, STATION)
    props = dbus.Interface(device, dbus.PROPERTIES_IFACE)
    if not props.Get(STATION, "Scanning"):
        station.Scan()
    for _ in range(60):
        time.sleep(0.15)
        if not props.Get(STATION, "Scanning"):
            break
    objects = manager.GetManagedObjects()
    for path, strength in station.GetOrderedNetworks():
        info = objects.get(path, {}).get(NETWORK)
        if not info or not info["Name"]:
            continue
        name = "".join(c if c.isprintable() else "�" for c in info["Name"])
        print(path, info["Type"], int(info["Connected"]), int(strength) // 100, name, sep="\t")
    return 0


if __name__ == "__main__":
    DBusGMainLoop(set_as_default=True)
    try:
        bus = dbus.SystemBus(private=True)
        sys.exit(scan(bus) if len(sys.argv) == 1 else connect(bus, sys.argv[1]))
    except dbus.DBusException:
        sys.exit(3)
