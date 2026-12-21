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

## Windows host, QEMU

Tested on 2026-12-20 on Windows 11 Pro with an Intel Xeon E3-1245 v5, QEMU 11.2.0 from the 2026-12-18 installer for Windows and the Windows Hypervisor Platform (`-accel whpx`), as [live ISOs](HOSTS.md#windows): read-only media, no disk and no network. Each guest ran through the same code the desktop's embedded console uses, driven by a test harness that sent keys and pointer events and saved the frames, which were then read. FreeDOS and Alpine also ran from `boxcraft-cli live` and were checked with `capture`, `send-key`, `power`, `status` and `activity`. 64-bit guests got 2 CPUs on Q35 with a USB tablet. 32-bit guests got 1 CPU on the legacy PC, whose only pointer was a PS/2 mouse then. The legacy PC has since gained a USB tablet and the console a held pointer, see [the pointer on the 32-bit profile](#the-pointer-on-the-32-bit-profile). The Pointer column of the 32-bit rows has not been rechecked on Windows. Downloads came from each project's own site and matched the published SHA-256 unless the notes say otherwise.

| Guest | Media | Firmware | Result | Display | Keys | Pointer | Shutdown | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| FreeDOS 1.4 | `FD14LIVE.iso` | BIOS, 32-bit | Works | yes | yes | – | – | Boot menu, then the live shell. `ver` typed after a reconnect to the CLI session. Powered off from the CLI. |
| Alpine Linux 3.25.1 | `alpine-standard-3.25.1-x86_64.iso` | BIOS | Works | yes | yes | – | yes, `poweroff` | Root login. `/proc/cpuinfo` names the host CPU and `nproc` says 2. Text console. |
| Alpine Linux 3.25.1 | same | UEFI | Works | yes | yes | – | yes, `poweroff` | `/sys/firmware/efi` exists. Also run from the CLI, where killing the CLI ended QEMU. |
| Debian 13.8 | `debian-13.8.0-amd64-netinst.iso` | BIOS | Works | yes | yes | – | – | Graphical installer's language list. Arrow keys moved the selection. |
| Debian 13.8 | same | UEFI | Works | yes | yes | yes | – | UEFI installer menu, then the graphical installer. A click selected a language row. |
| ReactOS 0.4.16 | `ReactOS-0.4.16-i386.iso` from `ReactOS-0.4.16-i386.zip` | BIOS, 32-bit | Works | yes | yes | no | – | LiveCD language page, and Enter went on to Run or Install. The PS/2 mouse moved by the console's pointer motion but not to the console's pointer position. |
| Haiku R1/beta6 | `haiku-r1beta6-x86_64-anyboot.iso` | BIOS | Works | yes | – | yes | – | **Welcome to Haiku!** after about 90 seconds. A click on **Try Haiku** opened the desktop. |
| KolibriOS 0.7.7.0-9282 | `kolibrios-0.7.7.0-9282-g2a21165b-en_US.iso` | BIOS, 32-bit | Works | yes | yes | – | – | Boot settings screen, then Enter reached the desktop. No checksum is published for these builds. A click without pointer motion does not move a PS/2 mouse, and motion was not tried. |
| Windows 11 Setup | `Windows11_Client_x64_en-us_26300_9457.iso` | UEFI, 4 GiB | Partial | yes | yes | yes | – | Enter at "Press any key to boot from CD or DVD", then **Select language settings** after about two minutes. A click on **Next** opened the keyboard page. Not taken further: the machine has no TPM or Secure Boot, which Setup checks later. |

Not tested on this host: installing to a disk, which QEMU on Windows does not offer yet, networking, sound and Arm guests.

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
| ReactOS, FreeDOS, Haiku x86 and other x86 systems | Not Arm64 systems. See [x86 guests under software emulation](#x86-guests-under-software-emulation-on-macos). |

### What stops the guests that fail

- **No picture after the bootloader.** FreeBSD, NetBSD and Redox draw their boot menu through the firmware and lose the screen when the kernel takes over. Haiku never draws. The firmware's display can only be drawn through firmware calls and has no framebuffer a kernel can keep writing to, as NetBSD's message says. The only display device Virtualization.framework gives a generic guest is VirtIO graphics, so a guest needs its own VirtIO graphics driver, working this early, to show anything. Linux and OpenBSD have one.
- **No serial port to fall back on.** The framework offers a VirtIO console port and no UART. A test build of the helper logged that port to a file: FreeBSD wrote nothing to it. BoxCraft therefore has no way to show why such a guest stopped.
- **Old kernels.** Debian 9 ends the machine with a framework error as soon as its kernel starts. The framework's sentence goes to the helper's error output. Read from the code and not seen: once a frame has been drawn, the desktop reports only that the console ended.
- **Ready-made disk images.** Several systems ship only as a disk image. Disk import is Linux only, so on macOS there is no supported way to start one.

## Linux x86-64: unusual and old systems

In this section *Works with settings* means a setting other than the profile's default was needed, and it is named in the Settings column. Mainstream Linux and FreeDOS LiveCD runs are in [host setup](HOSTS.md#linux).

**Profiles.** *32-bit* is the legacy PC: i440FX chipset, IDE disk and CD, PS/2 keyboard and mouse, a USB tablet on a UHCI controller, Standard VGA, a 32-bit processor. The tablet was added after these runs. *64-bit* is Q35: SATA disk and CD, a USB tablet for the pointer, the VirtIO display. Both have an Intel e1000 network card when the machine is set to NAT. See [the gaps](#hardware-gaps-on-linux) for what that fixed set costs.

Tested 2026-12-20 with BoxCraft 0.1.0 (commit `c7ffc69`, or `dc611fa` for the runs without a floppy), QEMU 11.1.1 with KVM, SeaBIOS 1.17.0 and QEMU's bundled edk2 firmware. Guests were created and driven from the CLI and watched through `capture`. "Disk" and "network" mean the guest listed the virtual disk or got an address from NAT. "Shut down" is the ACPI request from `power ID shutdown`. A dash means not checked.

| System and version | Settings | Result | Display | Disk | Network | Shut down | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ReactOS 0.4.15 | 32-bit, BIOS, 1024 MiB | Works | 800 × 600 | Installed to it and booted from it | Address from NAT | Powers off | Live CD and boot CD. The installed system opens a New Hardware wizard for the guest agent channel, which it has no driver for. |
| Haiku R1/beta5, x86-64 | 64-bit, UEFI, 2048 MiB, 2 processors | Works | 1280 × 800 | - | - | Powers off | Booted to the desktop from the installer disc. Pointer exact. Not installed. BIOS not tried. |
| Haiku R1/beta5, 32-bit | 32-bit, BIOS, 1024 MiB | Works | 1280 × 800 | - | - | Powers off | Reached the installer's first window. Not installed. |
| KolibriOS 0.7.7.0+8930 | 32-bit, BIOS, 256 MiB | Works | 1024 × 768 | - | - | Ignored | Desktop from the live disc, with and without a disk attached. |
| AROS nightly 2026-12-14, pc-i386 | 32-bit, BIOS, 512 MiB | Works | 1024 × 768 | Listed, unformatted | - | Ignored | Wanderer desktop from the live disc. Not installed. |
| Redox OS 0.9.0 demo | 64-bit, UEFI, 2048 MiB | Works | 1280 × 800 | - | - | Ignored | Desktop, pointer exact, terminal opened. |
| 9front 11952, amd64 | 64-bit, BIOS, 1024 MiB | Works | 1024 × 768 | Listed | Address from NAT | Ignored | rio desktop from the disc. Pointer exact. Not installed. |
| OpenBSD 7.8, i386 | 32-bit, BIOS, 512 MiB | Works | Text | Listed | Address from NAT | Ignored | Installer shell from `cd78.iso`. Not installed. |
| DragonFly BSD 6.4.1 | 64-bit, BIOS, 1024 MiB | Works | Text | Listed | Address from NAT | Powers off | Root shell from the live disc. Not installed. |
| OmniOS r151060 (illumos) | 64-bit, BIOS, 2048 MiB | Partial | Text | Offered by the installer | - | Ignored | Text installer reached disk selection. Not installed. |
| Debian GNU/Hurd, ports netinst of 2026-03 | 32-bit, BIOS, 1024 MiB | Partial | Text | - | - | - | Boot menu and the installer's language screen only. |
| Minix 3.3.0 | 32-bit, BIOS, 512 MiB | Partial | Text | - | - | - | The live ISO reaches a login prompt. Started as an installer with a disk attached, it hangs at "Loading ramdisk". On the 64-bit profile the default menu entry panics for want of an IDE controller, and the AHCI entry was not tried. |
| TempleOS 5.03 | 64-bit, then 32-bit | Does not boot | Text | - | - | - | It needs a 64-bit processor and a CD on the legacy IDE ports. The 64-bit profile has SATA only and the 32-bit profile hides 64-bit mode. |
| Debian 3.1r8 "sarge", kernel 2.4.27 | 32-bit, BIOS, 256 MiB | Works | Text | Installed to it and booted from it | Address from NAT | Ignored | Installed from the netinst disc and started from the disk into its first-boot setup. |
| Tiny Core 17 | 32-bit, BIOS, 512 MiB | Works | 1024 × 768 | - | - | Ignored | Desktop from the disc. |
| SliTaz rolling | 32-bit, BIOS, 512 MiB | Works | 1920 × 1200 | - | - | - | Desktop from the disc, live session. |
| Puppy BookwormPup64 10.0.12 | 64-bit, BIOS, 2048 MiB, 2 processors | Works | 1280 × 800 | Listed | Card listed | Powers off | Desktop from the disc. Pointer exact. |
| FreeDOS 1.4 Floppy Edition | 32-bit, BIOS, 32 MiB, [floppy drive](STORAGE.md#use-floppy-images) | Partial | Text | Partitioned and formatted | - | - | Booted from the boot floppy and read the package disks, changed while it ran. The run ended with the installer reporting a missing file, most likely a disk changed too early by the test. |
| MS-DOS 6.22 (user-supplied media) | 32-bit, BIOS, 32 MiB, floppy drive | Works with settings | Text | Installed to it and booted from it | - | - | Installed from three floppies, each changed on the running guest. Network off. |
| Windows 3.1 on MS-DOS 6.22 (user-supplied media) | Same machine | Works with settings | 640 × 480, 16 colors | Installed to it | - | - | Installed from six floppies. In the desktop console the guest's pointer does not follow the host's, see below. |
| OS/2 Warp 4 (user-supplied media) | 32-bit, BIOS, 64 MiB, floppy drive, host and baseline processor | Does not boot | Text | - | - | - | The Installation Diskette and Diskette 1 load with the CD attached. At the prompt for Diskette 2 nothing happens after Enter, with a write-protected or a writable floppy. Not explained. |

Sound was not tried on any of them. Only Haiku x86-64 and Redox were started under UEFI.

### Not tested on Linux

| System | Why | Settings to try first |
| --- | --- | --- |
| Windows 95, 98 SE | Needs media | 32-bit, BIOS, 64 to 256 MiB, baseline processor, a disk of 8 GiB or less, the boot floppy for editions whose CD does not boot |
| Windows NT 4, 2000, XP | Needs media | 32-bit, BIOS, 128 to 1024 MiB, baseline processor for NT 4 with a 4 GiB disk |
| BeOS 5, NeXTSTEP or OPENSTEP for Intel, Novell NetWare, Solaris x86 before 10 | Needs media | 32-bit, BIOS, 64 to 256 MiB, baseline processor, boot and driver floppies where the CD does not boot |
| NetBSD 10.1 | The download failed twice | 32-bit or 64-bit, BIOS |
| MenuetOS, Visopsys, SerenityOS | No directly downloadable image was found on the project's own site | MenuetOS ships a floppy image: 64-bit, BIOS, floppy drive |

None of the old Windows systems, OS/2, DOS or NetWare ship a driver for the e1000 card, so expect no network there even when setup completes.

### Hardware gaps on Linux

Ordered by how many of the systems above each one touches.

1. **The pointer on the 32-bit profile.** At the time of these runs that profile had a PS/2 mouse only, and the console sent the host pointer's position, which a PS/2 mouse can only take as movement. Under Windows 3.1 the guest's pointer ended far from the host's and left the screen on a jump. This is addressed, see [the pointer on the 32-bit profile](#the-pointer-on-the-32-bit-profile) below. Haiku 32-bit, AROS, SliTaz, Windows 3.1, OS/2 and old Windows have not been tried since.
2. **One network card.** The e1000 got an address in ReactOS, OpenBSD, DragonFly BSD, 9front and Debian 3.1. Systems older than about 2001 have no driver for it. A choice of older cards is the setting most likely to matter for old Windows, OS/2 and DOS, and was not added because no such guest was installed here to prove it.
3. **Legacy disk controller tied to a 32-bit processor.** TempleOS cannot start on either profile. Minix 3.3.0 wants IDE as well.
4. **The guest agent channel is always present.** ReactOS asks for a driver for it at first start. Old Windows would too.
5. **Shut down.** The request was ignored by KolibriOS, AROS, Redox, 9front, Tiny Core, Debian 3.1 and every installer environment. That is the guest's choice, and the console's Power off still works.
6. **Floppy speed.** The drive runs at the speed of a real one: about a minute for each full disk.

### The pointer on the 32-bit profile

Retested on 2026-12-20 on Linux with QEMU 11.1.1 and KVM, as live ISOs on the 32-bit profile, in the real desktop on a private X display with pointer input injected through XTest. The profile now has a USB tablet on a UHCI controller beside the PS/2 mouse, and the console [holds the pointer](CONSOLE.md#operating-the-embedded-console) for a guest that takes movement only. ReactOS matched the SHA-256 GitHub publishes for the release, FreeDOS the catalog's pin and Tiny Core its published MD5. KolibriOS came from its own build server, which publishes no checksum.

| Guest | Media | Pointer | How it was measured |
| --- | --- | --- | --- |
| ReactOS 0.4.16 | `ReactOS-0.4.16-i386.iso` | Exact, through the tablet | One click on **Next** advanced the LiveCD page and one on **Start** opened the menu. The guest's pointer was drawn within a pixel of the clicked spot, at (506, 447) and (31, 588) of 800 × 600. |
| KolibriOS 0.7.7.0+8930 | `kolibri.iso` from `latest-iso.7z` | Exact, through the tablet | A click on **Menu** opened it and a double click on the SHELL icon opened the shell, with the guest's pointer on the clicked spot. The click that also took the keyboard into the guest moved the pointer there but did not press the button. |
| FreeDOS 1.4 with CuteMouse | `FD14LIVE.iso` | Held by the console, chosen by itself | The guest uses the PS/2 mouse only. The first click hid the host pointer and the status line named Ctrl+Alt. Moving the mouse steered FreeDOS Edit's pointer to **File**, and a click opened that menu. The host pointer was back where it had been after Ctrl+Alt. |
| Tiny Core 17.1 | `TinyCore-current.iso` | Wrong until **View → Hold pointer in guest** is ticked | Its kernel drives the tablet but its X server reads every pointer as a mouse, so positions arrive as movement: a click at (512, 284) put the guest's pointer at (827, 0). With the pointer held, the mouse steered the guest's pointer onto the Terminal icon and a click opened a terminal. |

Windows 3.1 was not retried. It has no USB driver, so it is in FreeDOS's position. A guest that speeds the pointer up, as Tiny Core's X server does, moves its pointer further than the hand: that is the guest's setting.

## Arm64 guests through QEMU on macOS

Tested on 2026-12-20 on macOS 27.4, Apple silicon (M5 Max), with Homebrew's QEMU 11.1.4 on Apple's hypervisor ([how](HOSTS.md#arm64-live-isos-through-qemu-on-a-mac)), with the changes of the same pull request as this section. Live ISOs only, 2 CPUs, 1 or 2 GiB, UEFI, VirtIO graphics, no disk and no network. Frames came from `boxcraft-cli capture` and keys from `send-key`, except where the notes name the desktop's console in an [offscreen walk](SCREENSHOTS.md#look-at-the-desktop-without-a-screen). Every download matched its published SHA-256 or SHA-512. Every guest was ended with **Power off**. Haiku and Redox for Arm64 ship only as disk images, and QEMU disks on a Mac are not done yet, so they were not tried again.

| Guest | Media | Result | Display | Keys | Pointer | Disk | NAT address | Shutdown | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| FreeBSD 15.2 | `FreeBSD-15.2-RELEASE-arm64-aarch64-bootonly.iso` | Works | yes | yes | – | – | – | – | Installer welcome in about 25 s with VirtIO graphics, and with the plain framebuffer in a manual QEMU run. Enter chose Install and reached the keymap list. Did not boot under Virtualization.framework. |
| NetBSD 11.1 | `NetBSD-11.1-evbarm-aarch64.iso` | Works | yes | yes | – | – | – | – | Boot menu in under 30 s, then the installer's language menu. Enter reached the install menu. VirtIO graphics. Under Virtualization.framework it stopped at "GOP: PixelBltOnly pixel format not supported". |
| Alpine Linux 3.25.1 | `alpine-virt-3.25.1-aarch64.iso` | Works | yes | yes | – | – | – | – | Started from the desktop with **Start from ISO**. Login prompt in under 25 s. `root` and `uname -m` typed in the console answered `aarch64`. Power off ended the session. |

**Disk machines.** From the CLI on 2026-12-21, Alpine 3.25.1 Arm64 (`alpine-standard-3.25.1-aarch64.iso`, 2 CPUs, 1 GiB, NAT) was installed to a 4 GiB [QEMU disk](HOSTS.md#qemu-disk-machines-on-a-mac) with `setup-disk` in under a minute. It booted from the disk with its marker file and `nproc` said 2, and a clone ran beside the original with its own variables file. A UEFI disk has no snapshots, as on Linux.

## x86 guests under software emulation on macOS

Tested on 2026-12-20 on top of commit 48b11a2 with the emulation changes of the same pull request as this section, on macOS 27.4, Apple silicon (M5 Max), with Homebrew's QEMU 11.1.4 under TCG. An Apple silicon Mac has no x86 hardware virtualization, so these guests run with every x86 instruction emulated. Each guest was a live ISO with BIOS firmware unless the notes say otherwise, with no disk and no network, which is all BoxCraft offers for an emulated machine so far. Frames were read with `boxcraft-cli capture` and keys sent with `send-key`, and the pointer and typed text went through the desktop's own console in an [offscreen walk](SCREENSHOTS.md#look-at-the-desktop-without-a-screen). No QEMU window opened. Times run from **Start from ISO** or `live`, or from the key that left the boot menu, to the screen named. Alpine and Haiku matched their published SHA-256. The ReactOS, KolibriOS and Tiny Core downloads were not checked against a checksum, and FreeDOS was a copy already on hand. The Shutdown column is about the guest's own shutdown: every guest here was ended with **Power off**.

| Guest | Media | Result | Display | Keys | Pointer | Disk | NAT address | Shutdown | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| FreeDOS 1.4 | `FD14LIVE.iso` | Works | yes | yes | – | – | – | – | Live environment shell about a minute after Enter. `ver` typed in the desktop's console answered. Pause, reset and power off worked. 1 CPU, 2 GiB. |
| ReactOS 0.4.16 (x86) | `ReactOS-0.4.16-i386.iso` | Partial | yes | yes | no | – | – | – | The live CD's language page in about 40 s. Tab and Enter moved the focus and opened the quit question. A click in the console moved the guest pointer away but did not press Next: a 32-bit machine had only a PS/2 mouse. With the tablet added since, clicks land, see the note below. 1 CPU, 1 GiB. |
| Haiku R1/beta6 (x86-64) | `haiku-r1beta6-x86_64-anyboot.iso` | Works | yes | – | yes | – | – | – | The Welcome window in about 25 s. A click on Try Haiku in the desktop's console opened the desktop. 2 CPUs, 2 GiB, BIOS. |
| KolibriOS (nightly, September 2025) | `kolibri.iso` from `latest-iso.7z` | Works | yes | – | – | – | – | – | Desktop in about 15 s with no key needed. 1 CPU, 512 MiB. |
| Alpine Linux 3.25.1 (x86-64) | `alpine-standard-3.25.1-x86_64.iso` | Works | yes | – | – | – | – | – | Login prompt in about 18 s under BIOS and about 20 s under UEFI. Text console, so no pointer test. 2 CPUs, 1 GiB. |
| Tiny Core Linux 17 (x86, 32-bit) | `TinyCore-current.iso` | Partial | yes | yes | no | – | – | – | Boot menu, then the desktop in under 25 s after Enter. A click in the console did not move the guest pointer: a 32-bit machine has only a PS/2 mouse. 1 CPU, 512 MiB. |

<<<<<<< HEAD
- **The pointer in 32-bit guests.** In these runs a 32-bit x86 machine was QEMU's `pc` model with a PS/2 mouse only. The console sent absolute positions, which a relative PS/2 mouse cannot follow, so clicks landed in the wrong place. 64-bit machines get a USB tablet and their clicks land where they are drawn. The `pc` model now has a tablet too and the console holds the pointer for a guest on the PS/2 mouse, as [measured on Linux](#the-pointer-on-the-32-bit-profile). On this Mac, with the same QEMU under emulation and the desktop's console in an offscreen walk, ReactOS 0.4.16 then took a click on **Next**, one on **Run ReactOS Live CD** and one on **Start**, each where it was drawn. Tiny Core was not tried again here, and a hand has not tried the held pointer in a Mac window.
=======
- **The pointer in 32-bit guests.** A 32-bit x86 machine is QEMU's `pc` model with a PS/2 mouse only, as on Linux. The console sends absolute positions, which a relative PS/2 mouse cannot follow, so clicks land in the wrong place. 64-bit machines get a USB tablet and their clicks land where they are drawn.
- **Disk machines.** From the CLI on 2026-12-21, Alpine 3.24 x86-64 (`alpine-virt-3.24.1-x86_64.iso`, 2 CPUs, 1 GiB, NAT) was installed to a 4 GiB [QEMU disk](HOSTS.md#qemu-disk-machines-on-a-mac) under BIOS with `setup-disk`, which took about three minutes with its packages fetched through NAT. It booted from the disk in about 45 s with its marker file, an offline snapshot restore brought the earlier file back, and a clone ran beside the original. The same ISO reached its login prompt on a UEFI disk, with `efivarfs` mounted.
>>>>>>> 1748432 (Run QCOW2 disk machines in QEMU on an Apple silicon Mac from the CLI)
- **Speed.** These boot times are far shorter than the minutes TCG usually needs: the guests are small, and a recent Apple silicon CPU emulates one x86 core quickly. A full graphical desktop or an installer will be slower.
