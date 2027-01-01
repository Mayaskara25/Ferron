# Ferron welcome preview

Run these commands from the Ferron repository root. This standalone CPUI workspace uses its own lockfile because the main GPUI workspace pins a conflicting unicode-properties release.

## Preview on the desktop

```sh
rtk cargo run --locked --manifest-path os/ferron-installer/Cargo.toml
```

Add `-- --fullscreen` for kiosk sizing. Select **Install Ferron OS** to preview English keyboard layouts. The choice stays in memory and does not change the system keyboard or write to disk.

## Wi-Fi

Choose **Continue** on Keyboard layout to open Wi-Fi. The live ISO uses iwd for open and personal password networks. Select a network, enter its password if requested, then choose **Connect**. **Rescan** refreshes the list. A connected status indicates Wi-Fi association. DHCP runs separately. The keyboard selection is still a preview, so passwords use the active system layout.

Desktop preview shows a live-ISO notice. In virt-manager, the default virtual NIC provides Ethernet. Pass through a USB Wi-Fi adapter to test scanning and joining a network.

## Disk configuration

Click **Continue** on Wi-Fi, even when offline. The installer reads drive sizes and partitions using `lsblk` from util-linux. Select a drive and choose **Current partitions** or preview a whole-drive ext4 or Btrfs layout. The estimate includes an EFI system partition on UEFI machines or a BIOS boot partition on BIOS machines. Mounted, USB, removable and read-only drives are view-only.

**Rescan drives** refreshes the inventory and clears the proposed layout. The preview never formats, mounts or writes to a drive.

### Custom partitions

Choose **Custom partitions · Whole disk** to model a replacement GPT layout.
Select ext4 or Btrfs and enter whole GiB for a separate `/home` and swap.
Zero or blank omits that partition. Root uses the remainder after boot,
alignment and GPT space. The planner rejects oversized entries and reserves
at least 1 GiB for the root estimate. This is an arithmetic check, not an
installation space requirement. Choose **Current partitions** to leave the
drive unchanged in the plan. Rescan after hardware changes.

## Create account

Choose **Continue** on Disk configuration. You can preview account setup without a disk. Enter your full name, then accept the suggested username or edit it. Start with a lowercase letter and use up to 32 lowercase ASCII letters, digits, hyphens or underscores.

Use a test password of at least 8 characters and repeat it. **Continue** validates the form locally. Successful validation and **Back** both clear the password fields. **Edit details** returns to the form. The preview does not check username availability on a target system or create a Linux account.

## Personalize and review

Choose a Light or Dark desktop preview and search the system time zone list.
The installer keeps its white card in both modes. These choices remain in memory.

- **Profile** previews your display name and an initials avatar.
- **Mail** checks the format of an email address and optional IMAP and SMTP hostnames. It never requests mail credentials or contacts a provider.
- **Skip** clears the current optional step without affecting the other.
- **Review** shows the selections and disk estimates without passwords. Choose **Edit** and then **Continue** to return to the summary. There is no install action.

## Create an x86_64 ISO

Use an Arch builder with archiso and grub, or a Fedora builder with Podman. Install ImageMagick 7, Rust, a C compiler, pkg-config and the fontconfig, Wayland and xkbcommon development packages. On Fedora:

```sh
sudo dnf install ImageMagick podman gcc pkgconf-pkg-config fontconfig-devel wayland-devel libxkbcommon-devel \
    libinput-devel libdisplay-info-devel libseat-devel mesa-libgbm-devel \
    systemd-devel pipewire-devel pango-devel clang-devel
./scripts/build-welcome-iso.sh
```

Run the script as a normal user. Cargo builds on the host. On Fedora the packaging step starts a privileged Arch container with host device access. Only use trusted images and profiles on a trusted build machine. An Arch build VM with archiso is an alternative. Internet access is needed for packages. The default output directory is `~/Ferron-ISO`. Set `FERRON_ISO_OUT` to override it.

## Test in virt-manager

1. Connect to QEMU/KVM and choose **Create a new virtual machine → Local install media (ISO image or CDROM)**.
2. Browse to the generated ISO. If the system connection cannot read your home directory, import the ISO into the default libvirt storage pool. Select Arch Linux manually if detection fails.
3. Allocate 2 CPUs and 4096 MiB of memory. Attach a blank virtual disk to test the layout previews. Select **Customize configuration before install**.
4. Use **Video → Virtio** with 3D acceleration and **Display Spice → OpenGL** on a supported host to test Ferron. Disable 3D to test the software fallback. Keep the CD-ROM first in Boot Options. BIOS or UEFI without Secure Boot works with the profile. Start the VM and select **Ferron OS**.
5. Check the splash in both UEFI (GRUB) and BIOS (Syslinux). Choose **Install Ferron OS**, select a layout, then go back and verify that reopening the page preserves the selection. Power off the VM when finished.

The default boot entry selects `ferron.welcome`. The live session starts Ferron on tty1 with a dedicated installer configuration and no desktop shell. The fullscreen CPUI client draws a cached, blurred Vernazza wallpaper behind the setup card. Software-only machines or failed compositor starts fall back to Cage with Pixman. The speech entry retains the Arch rescue console. For a black screen, use the virt-manager Send Key menu for Ctrl+Alt+F2 and inspect `journalctl -b -u ferron-welcome.service` from the live console. Check that the selected boot entry has `ferron.welcome` in `/proc/cmdline`. No disk is needed.
