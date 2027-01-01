# Ferron OS

Ferron OS is an Arch-based Linux distribution in development. It brings
[Ferron Desktop](../README.md) together with a live boot image, a graphical
installer and system defaults that we can test together.

![Ferron OS welcome card on the blurred Vernazza coastline](../docs/ferron-docs/public/screenshots/os.png)

**Current milestone · x86_64 live preview**
The installer ends with a review of your choices. It does not partition drives, install
packages onto a target disk or create an installed user account.

[Desktop guide](../README.md#install-ferron-desktop) ·
[Installer dependencies](ferron-installer/README.md) ·
[Online guide](https://jeganxthan.github.io/Ferron/docs/ferron-os)

## What the OS adds

Ferron Desktop aims to work across Linux distributions. Ferron OS gives us
control over the parts outside the desktop session, from boot artwork and
hardware services to the setup screens. The longer-term goal is to carry
setup choices into a ready-to-use Ferron desktop.

## Preview the interface

From the repository root, run the CPUI application in a window.

```sh
rtk cargo run --locked --manifest-path os/ferron-installer/Cargo.toml
```

Choose **Install Ferron OS**, preview an English keyboard layout, then click
**Continue**. The layout stays in memory. Wi-Fi scanning requires the live ISO.

Choose **Continue** on Wi-Fi to review drives and partitions, even offline.
Preview an ext4 or Btrfs layout on an unused virtual disk without writing to it.

Continue to **Create account** with or without a virtual disk. Use a test password
and select **Continue** to validate the form. No user is created.
Choose a desktop appearance and time zone, then optionally add profile and
mail details. The final review lets you revisit each step. Custom disk plans
show the estimated sizes for boot, root, home and swap without writing them.

## Boot the live image

1. Install the [build dependencies](ferron-installer/README.md#create-an-x86_64-iso).
   On Fedora, packaging uses a privileged Podman container with host device
   access. Use a trusted build machine, profile and image.
2. Run the following command from the repository root as a regular user.

   ```sh
   ./scripts/build-welcome-iso.sh
   ```

3. In virt-manager, create a VM from the ISO in `~/Ferron-ISO/`. Allocate
   2 CPUs and 4 GiB RAM. Add a blank virtual disk for layout previews. Choose UEFI with Secure
   Boot disabled for GRUB, or BIOS for Syslinux.
4. Select Virtio video with 3D acceleration and Spice OpenGL to test the
   Ferron compositor. A software-only VM uses Cage with the same installer.
5. Boot **Ferron OS**. The welcome card opens over Vernazza. For Wi-Fi tests,
   pass through a USB wireless adapter. The default virtual NIC provides Ethernet.
   Power off the VM when done.

## Find the code

| Path | What it controls |
| --- | --- |
| [archiso/](archiso/) | Live packages, boot menus, splash and system services |
| [installer.kdl](archiso/airootfs/etc/ferron/installer.kdl) | Fullscreen compositor session for setup |
| [ferron-installer/](ferron-installer/) | Welcome, keyboard, Wi-Fi, disk and account previews |
| [build-welcome-iso.sh](../scripts/build-welcome-iso.sh) | Staging and ISO packaging |

If the screen stays black, send **Ctrl+Alt+F2** through virt-manager and
run `journalctl -b -u ferron-welcome.service` in the live console.
