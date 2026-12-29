# Ferron folder chooser

Applications such as VS Code use the desktop portal to open files, select folders or save downloads.
FileManager1 handles the separate Show in Folder action.

Run these commands in a Ferron session from the repository root. This uses the
Ferron Files build dependencies, Python 3 with PyGObject, the desktop portal
interface XML files and the GTK portal.

```sh
crates/compositor/file-portal/build.sh
crates/compositor/file-portal/install.sh
```

The build stages the committed Ferron Files source under target and enables the
picker workspace in a dedicated binary. The usual file manager is unchanged.
The user service launches a fresh picker for each OpenFile or SaveFile request. Only a
confirmed selection returns local file or folder URIs. Existing files require a second confirmation. Closing the window cancels
the request. Batch SaveFiles and requests with extra choice controls pass
through to GTK. Apps using their own dialogs bypass the desktop portal.

The installer routes portal-aware GTK and Qt applications launched from the dock,
compositor or D-Bus through the desktop portal. It sets Ferron Files
(`rustyfiles.desktop`) as the directory handler when installed. Restart open
applications to pick up the environment changes.

The installer preserves the other portal preferences, links the installed
system providers into the broker's descriptor directory, and adds a floating
window rule. Rerun the installer after adding a system portal provider.
Restarting the broker can interrupt open dialogs and screencasts.

To revert, restore the previous ferron-portals.conf from its .before-ferron
backup or remove the generated configuration if it was new. Remove the
ferron-chooser.conf drop-in for xdg-desktop-portal.service, reload the user
manager and restart xdg-desktop-portal.service. The helper is D-Bus activated
and does not need to be enabled at login.
