# Important Freedesktop/Linux Services

These are the important services worth knowing when building Aether.

## 1. Hardware and Power

| Service | D-Bus Name | Purpose |
|---|---|---|
| UPower | `org.freedesktop.UPower` | Battery, charging, power devices |
| udev | Device events | Detect USB, keyboards, mice, hardware |
| power-profiles-daemon | `net.hadess.PowerProfiles` | Performance, balanced, power saver |
| systemd-logind | `org.freedesktop.login1` | Login sessions, suspend, shutdown, lid events |
| Switcheroo Control | `net.hadess.SwitcherooControl` | Hybrid graphics information |

## 2. Network and Connectivity

| Service | D-Bus Name | Purpose |
|---|---|---|
| NetworkManager | `org.freedesktop.NetworkManager` | Wi-Fi, Ethernet, connections |
| BlueZ | `org.bluez` | Bluetooth |
| ModemManager | `org.freedesktop.ModemManager1` | Mobile broadband |
| Avahi | `org.freedesktop.Avahi` | Local network device discovery |

## 3. Audio and Multimedia

| Service | D-Bus Name / Protocol | Purpose |
|---|---|---|
| PipeWire | PipeWire | Audio and video processing |
| WirePlumber | PipeWire session manager | Audio device and routing policy |
| MPRIS | `org.mpris.MediaPlayer2.*` | Media player controls |
| RealtimeKit | `org.freedesktop.RealtimeKit1` | Real-time scheduling privileges |

## 4. Desktop Integration

| Service | D-Bus Name | Purpose |
|---|---|---|
| D-Bus | `org.freedesktop.DBus` | Communication between applications |
| Polkit | `org.freedesktop.PolicyKit1` | Permission and authentication |
| XDG Desktop Portal | `org.freedesktop.portal.Desktop` | File picker, screenshots, screen sharing |
| AccountsService | `org.freedesktop.Accounts` | User account information |
| GeoClue | `org.freedesktop.GeoClue2` | Location information |
| UDisks2 | `org.freedesktop.UDisks2` | Disks, partitions, mounting |
| CUPS | `org.cups.cupsd` | Printer management |


org.kde.StatusNotifierWatcher
org.kde.StatusNotifierItem