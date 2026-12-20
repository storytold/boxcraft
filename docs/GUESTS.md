# Guest compatibility

What was actually booted, on which host, and how far it got. Each section is one host on one date and one commit. A result covers only the media and the steps named in its row: an installer that reached its first screen says nothing about a finished installation. See [host setup](HOSTS.md) for what each host needs.

| Result | Meaning |
| --- | --- |
| Works | Reached a usable prompt or desktop with BoxCraft's defaults. |
| Works with settings | Reached one after a step BoxCraft does not offer by itself, named in the notes. |
| Partial | Booted, but something in the row could not be used or checked. |
| Does not boot | Never reached a usable screen. |
| Not tested | Needs media the owner supplies, or is not possible on this host. |

In the columns, **yes** means seen working, **no** means seen failing and **–** means not checked.

## macOS on Apple silicon

Tested on 2026-12-20 at commit 2d117cd on macOS 27.4, Apple silicon, with Apple Virtualization.framework. Every guest had 2 CPUs, 2 GiB of memory (4 GiB for openSUSE and Rocky), a 30 GiB managed disk made by `boxcraft-cli disk` and NAT. The guests ran in the helper's `disk-console` mode, which is the one the desktop's embedded console uses: frames were saved as PNG and read, and keys, pointer events and power commands were sent over the same channel by a test driver. The desktop window itself was not looked at. Downloads came from each project's own site and matched the published SHA-256 or SHA-512 unless the notes say otherwise.

| Guest | Media | Result | Display | Keys | Pointer | Disk | NAT address | Shutdown | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Alpine Linux 3.25.1 | `alpine-virt-3.25.1-aarch64.iso` | Works | yes | yes | – | yes | yes | yes, `poweroff` | Kernel 7.3.9. The kernel lists the pointer device. Text console, so no pointer test. |
| Debian 13.8 | `debian-13.8.0-arm64-netinst.iso` | Works | yes | yes | yes | yes | – | yes, `poweroff` | Graphical installer. A click selected a language row. The installer loads its network driver at a later step than was reached. |
| Rocky Linux 10.3 | `Rocky-10.3-20261112.0-aarch64-boot.iso` | Works | yes | yes | yes | yes | yes | yes, **Shut down** | Anaconda installer with 4 GiB. |
| openSUSE Tumbleweed 20261216 | `openSUSE-Tumbleweed-NET-aarch64-Snapshot20261216-Media.iso` | Works | yes | yes | yes | yes | yes | – | YaST installer with 4 GiB. The installer ignores the **Shut down** request, so the guest was powered off. |
| Void Linux 20250202 (musl) | `void-live-aarch64-musl-20250202-base.iso` | Works | yes | yes | – | yes | yes | yes, **Shut down** | Live system, root login. |
| GNU Guix System 1.5.0 | `guix-system-install-1.5.0.aarch64-linux.iso` | Works | yes | yes | – | yes | yes | – | Installer and its root shell. Only a signature is published and it was not checked. The installer ignores the **Shut down** request. |
| OpenBSD 8.0 | `cd80.iso` | Works | yes | yes | no | yes | yes | yes, `halt -p` | Installer and its shell. The installer kernel has no driver for the pointer device. A full kernel was not tried. |
| OpenWrt 25.12.7 | `openwrt-25.12.7-armsr-armv8-generic-ext4-combined-efi.img.gz` | Works with settings | yes | yes | – | yes | yes | yes, `poweroff` | A ready-made disk image. BoxCraft cannot import one on macOS, so it was written over the managed disk by hand. OpenWrt serves DHCP on its only port by default: stop that before leaving it on NAT. |
| Ubuntu 26.04.1 minimal cloud image | `ubuntu-26.04-minimal-cloudimg-arm64.img` | Partial | yes | yes | – | yes | – | yes, **Shut down** | A ready-made disk image, converted to raw on another computer and written over the managed disk by hand. It booted from the disk to a login prompt. The image has no password and the cloud-init seed disc was not picked up, so nobody logged in. |
| FreeBSD 15.2 | `FreeBSD-15.2-RELEASE-arm64-aarch64-bootonly.iso` | Does not boot | no | – | – | – | – | – | The loader menu shows and takes keys. The picture stops when the kernel starts, and the virtual CPUs stay busy. Same with 1 CPU and 4 GiB. |
| NetBSD 11.1 | `NetBSD-11.1-evbarm-aarch64.iso` | Does not boot | no | – | – | – | – | – | The boot menu shows, then `GOP: PixelBltOnly pixel format not supported`. The picture stops and the virtual CPUs stay busy. |
| Redox OS 2026-11-18 | `redox_server_aarch64_2026-11-18_589_harddrive.img.zst` | Does not boot | no | – | – | – | – | – | Written over the managed disk by hand. The bootloader loads the kernel, then the picture stops. |
| Haiku hrev59642 | `haiku-master-hrev59642-arm64-mmc.zip` | Does not boot | no | – | – | – | – | – | Written over the managed disk by hand. The screen stays black. |
| 9front 11952 | `9front-11952.arm64.qcow2.gz` | Does not boot | no | – | – | – | – | – | Converted to raw on another computer and written over the managed disk by hand. No checksum was found to check. The machine stops within a second and the helper reports no error. |
| Debian 9.13 (2017, kernel 4.9) | `debian-9.13.0-arm64-netinst.iso` | Does not boot | no | – | – | – | – | – | GRUB shows. Starting the kernel ends the machine with "Internal Virtualization error. The virtual machine stopped unexpectedly." |

Not tested on this host:

| Guest | Why |
| --- | --- |
| Fedora 45, NixOS 26.11, Chimera Linux, Ubuntu installer discs | The test Mac had about 2 GiB free and these discs are 1.4 to 4.6 GiB. Rocky Linux stands in for the Anaconda installer. |
| OmniOS aarch64 preview (illumos) | The image starts from its own U-Boot firmware file. Virtualization.framework only starts its built-in UEFI. |
| postmarketOS | No generic UEFI Arm64 image was found on the project's site. |
| macOS guests | Need Apple's restore image and Virtualization.framework's separate macOS guest mode, which BoxCraft does not use. Media the owner supplies. |
| Windows 11 on Arm | Media the owner supplies. See [Windows 11 as a guest](HOSTS.md#windows-11-as-a-guest). |
| OS/2 Warp, classic Mac OS, old Windows | Proprietary media the owner supplies, and none of them is an Arm64 UEFI system. |
| ReactOS, FreeDOS, Haiku x86 and other x86 systems | Need [software emulation](HOSTS.md#cross-architecture-software-emulation) with a QEMU the user installs. None was installed on the test Mac, and none was installed for the test. On macOS that path also opens QEMU's own window. |

### What stops the guests that fail

- **No picture after the bootloader.** FreeBSD, NetBSD and Redox draw their boot menu through the firmware and lose the screen when the kernel takes over. Haiku never draws. The firmware's display can only be drawn through firmware calls and has no framebuffer a kernel can keep writing to, as NetBSD's message says. The only display device Virtualization.framework gives a generic guest is VirtIO graphics, so a guest needs its own VirtIO graphics driver, working this early, to show anything. Linux and OpenBSD have one.
- **No serial port to fall back on.** The framework offers a VirtIO console port and no UART. A test build of the helper logged that port to a file: FreeBSD wrote nothing to it. BoxCraft therefore has no way to show why such a guest stopped.
- **Old kernels.** Debian 9 ends the machine with a framework error as soon as its kernel starts. The framework's sentence goes to the helper's error output. Read from the code and not seen: once a frame has been drawn, the desktop reports only that the console ended.
- **Ready-made disk images.** Several systems ship only as a disk image. Disk import is Linux only, so on macOS there is no supported way to start one.
