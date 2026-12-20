# Boot modes and host testing

Live media opens without a persistent guest disk or a configured network adapter. On Linux x86-64, [managed disk sessions](STORAGE.md) can keep an installed OS and use NAT. Windows can keep an installed OS on a [managed VHDX](STORAGE.md#install-on-windows), without a network. The selected firmware and architecture are saved on the definition. **Auto** defaults to BIOS on Linux and UEFI for native 64-bit guests on Windows and macOS. The 32-bit x86 profile selects BIOS. Use native images with the default providers. An explicit CLI-started [QEMU preview](#cross-architecture-software-emulation) can run x86 BIOS media on other hosts.

| Host | Provider and display | Status |
| --- | --- | --- |
| Linux x86-64 | KVM with QEMU. The desktop draws every guest in its [embedded console](CONSOLE.md). CLI live runs with no window and can be reconnected there. | Booted FreeDOS 1.4 through legacy BIOS, Alpine x86 through BIOS and Debian 13.8 through both BIOS and UEFI. CLI live with no window ran FreeDOS and Debian under BIOS; UEFI from the CLI was not rerun. |
| Linux Arm64 | KVM | Probe only, live boot pending. |
| Windows x64 | Hyper-V with VMConnect. Generation 1 for BIOS and Generation 2 for UEFI. | Rust host code cross-checked. Windows execution, cleanup and console handoff pending. On Windows 11 Pro, FreeDOS 1.4 was installed to a managed BIOS disk and booted from it, and a UEFI disk booted through its fallback loader, each with saved data intact. [Snapshots and clones](STORAGE.md#snapshots-and-clones-on-windows) were checked there with a marker file written from the host: a restore brought the earlier marker back, a change to a clone left the original alone, and both disks then ran at once in temporary VMs. No guest OS was booted from a restored or cloned disk. |
| macOS 13+ | Apple Virtualization.framework. The desktop has the [embedded console](CONSOLE.md). The CLI opens a native window. EFI, native architecture only. | On macOS 27 with Apple silicon, Alpine 3.25 Arm64 booted from an ISO and from a writable disk without any helper window. Frames, keyboard, pointer, pause, reset and power-off went through the helper. The desktop window itself has not been inspected on a Mac. |

## Linux

Install QEMU with x86 system emulation, VGA, VNC and KVM support. No QEMU display front end such as GTK or SDL is needed, because BoxCraft never lets QEMU open a window. Install qemu-img for disk operations. [Guided setup](GUIDED-SETUP.md) uses xorriso and OpenSSL. Use SeaBIOS for ordinary or legacy boot. For UEFI install the distribution's OVMF package. Detection checks the Fedora stateless firmware and raw code/variable pairs in /usr/share/OVMF. Live boot uses a temporary overlay for writable variables. A persistent UEFI guest needs raw code and variable templates and receives a private writable copy of the variables. 32-bit UEFI, Secure Boot, floppy images, suspend and TPM are pending. Booting a 16-bit DOS payload uses a legacy PC profile on the 64-bit host.

We installed 32-bit Alpine Linux 3.25.1 with BIOS on an 8 GiB managed disk. The installed guest booted without the ISO. We logged in, saved a file, cloned the disk and checked that a change in the clone stayed there. An offline snapshot restore brought back the original file. With NAT, a TCP message sent to the host’s loopback port reached a listener inside Alpine. Debian 13.8 also reached the UEFI installer from an optical drive alongside a writable disk.

The FreeDOS 1.4 LiveCD uses a fallback RAM-disk driver on QEMU. Its startup script warns that some packages are unavailable even with 1 GiB RAM. The default 512 MiB preset reaches a working shell with the CD mounted. Use the live environment option. BoxCraft has no installation disk in this mode.

Run `boxcraft-cli devices` or choose **USB & GPU** in the selected machine. Physical devices are opt-in for a single boot. The desktop rechecks the selected identifiers at launch. The CLI accepts one `--usb` and one `--gpu` argument with identifiers from that command. USB uses the Linux bus, address, vendor and product. Host input, hub and storage interfaces are excluded. A display adapter must be a spare, non-boot device previously assigned to vfio-pci, see [GPU passthrough preparation](#gpu-passthrough-preparation). No host driver, permissions, binding, group or boot settings are changed. The guest retains its emulated VGA. A passed-through GPU may output on a physical monitor. Hardware assignment and release remain unverified. See [QEMU USB](https://www.qemu.org/docs/master/system/devices/usb.html) and the [Linux VFIO group model](https://www.kernel.org/doc/html/latest/driver-api/vfio.html).

### GPU passthrough preparation

GPU passthrough is experimental and has not been run on physical hardware. BoxCraft only reads the host and passes an already prepared card to QEMU for one boot. You prepare the host yourself. BoxCraft never binds or unbinds a driver, loads a module, edits kernel parameters or changes permissions.

Run `boxcraft-cli gpu-readiness` for a read-only JSON report. It says whether IOMMU groups exist, which IOMMU switches are on the kernel command line and whether vfio-pci is loaded, available or missing. Each display adapter lists its PCI address, IDs, name from the system pci.ids when installed, driver, boot display state and every device in its IOMMU group. `blocked` gives the reason it cannot be used and `steps` gives the commands still to run by hand, in order. The **USB & GPU** panel shows the same reason and steps under each adapter.

1. Use a second GPU. The adapter the host booted on is always refused, as is a VGA adapter whose boot state cannot be read.
2. Enable VT-d or the AMD IOMMU in firmware setup. If `/sys/kernel/iommu_groups` stays empty, add `intel_iommu=on` on Intel and reboot.
3. Check the group. BoxCraft accepts a group that holds only functions of the GPU's own PCI slot, usually the GPU and its HDMI audio function. A group with any other device is refused. BoxCraft does not split groups, so the ACS override patch is not supported.
4. Stop every program and guest that uses the card, then bind every function in the group to vfio-pci with the `driverctl set-override` or sysfs commands from the report. Unbinding a driver that is still in use can hang the host session. `sudo driverctl unset-override ADDRESS` returns a function to its host driver.
5. Make `/dev/vfio/GROUP` readable and writable for your user, for example with a udev rule. The report only checks that the node exists. QEMU reports a permission error at start otherwise.

When every function is on vfio-pci, selecting the GPU passes all functions of the group to the guest together, each as its own QEMU vfio-pci device. The group is read again at launch and the start is refused if anything changed. Reset behavior, vendor driver quirks, ROM handling, handback to the host and guest slot layout for multifunction cards are unverified.

## Cross-architecture software emulation

The default providers stay hardware accelerated. An explicit `live --emulate-with` path uses [QEMU's TCG accelerator](https://www.qemu.org/docs/master/system/introduction.html#virtualisation-accelerators) instead. Software CPU emulation is slower than native virtualization, but can run a 32-bit or 64-bit x86 BIOS guest on an Arm host. It is not a fallback when a native VM fails.

Use a current, trusted installation of QEMU with its x86 system emulator. Linux x86-64 needs VNC support and no display front end. macOS needs the Cocoa display and Windows needs SDL. BoxCraft does not install, bundle or elevate QEMU. On a scratch library, select a trusted BIOS ISO such as FreeDOS:

```sh
boxcraft-cli --library ./scratch.json create FreeDOS --architecture x86 --firmware bios
boxcraft-cli --library ./scratch.json live MACHINE_ID ./FD14LIVE.iso --emulate-with /path/to/qemu-system-x86_64
```

Use the UUID printed by `create`. A preview never adds a writable disk, a guest NIC, device passthrough or a network-reachable display. On Linux x86-64 it runs with no window, like any CLI live boot: open the same library in the desktop and choose **Reconnect** to use it in the embedded console, which labels it **Software emulation**, or use `capture`, `send-key` and `power`. On macOS and Windows it still opens QEMU's own console window, and other Linux hosts refuse it until BoxCraft can draw it. This first slice does not support Arm guests, UEFI, Windows 11 Setup, persistent disks or starting an emulated guest from the desktop. Use only trusted media: running a guest is not a way to make an untrusted image safe.

## Windows 11 as a guest

BoxCraft recognizes stock Windows 11 and locally built Tiny11 media as setup hints. It does not yet support a complete Windows 11 installation on any host. A setup hint is not evidence that an image is signed, bootable or licensed.

| Host | Current limitation | What to validate next |
| --- | --- | --- |
| Apple silicon macOS | The native Apple backend only offers a diskless EFI preview. Apple documents Linux and macOS guests for this framework. | Choose and validate a Windows-capable Arm64 provider with persistent disk, Secure Boot and vTPM. An x64 installer is not native on Apple silicon. |
| Linux x86-64 | QEMU/KVM can retain a guest disk and EFI variables, but BoxCraft does not configure Secure Boot or a vTPM. | Use Secure Boot-capable OVMF and QEMU's TPM emulator integration. Persist and restore TPM state together with the disk and firmware variables. |
| Windows x64 | Hyper-V Gen 2 runs live media and managed disks in a temporary VM with Secure Boot off and no vTPM. | Provision a managed Gen 2 VM that keeps its firmware variables, with Secure Boot and vTPM. Verify cleanup and permissions without automatically elevating. |

Start with Microsoft's [stock Arm64](https://www.microsoft.com/en-us/software-download/windows11arm64) or [stock x64](https://www.microsoft.com/en-us/software-download/windows11) ISO, check the published SHA-256 for that edition and language, and use a disposable VM. The acceptance test is completing Setup, rebooting from the disk with the ISO detached, and checking graphics, input, storage and networking. Verify Secure Boot and TPM are still available after reboot. A VM that reaches only the installer is a boot smoke, not installation support.

[Tiny11](https://github.com/ntdevlabs/tiny11builder) is an additional test, not the stock baseline. Build the regular, serviceable Tiny11 image locally from verified Microsoft media. Do not distribute the resulting ISO or depend on prebuilt third-party images. Tiny11 Core is not a substitute for testing updates, recovery or everyday Windows compatibility.

## Windows handoff test

Use an existing Hyper-V installation with management tools, Windows PowerShell, VMConnect and an account allowed to manage local Hyper-V VMs. No auto-elevation. If the Hyper-V feature is off, the desktop explains the three steps and **Open Windows Features** starts the system dialog, where Windows asks for consent. If Hyper-V is on but the account may not manage it, which is the normal state for a standard session, the desktop explains how to join the Hyper-V Administrators group and **Users and Groups** opens that tool. BoxCraft itself never enables the feature, changes group membership or restarts the computer. The [PowerShell adapter](../crates/host/native/hyper-v.ps1) uses an invocation-specific name and the object returned by [New-VM](https://learn.microsoft.com/en-us/powershell/module/hyper-v/new-vm). It removes network adapters and automatic checkpoints. UEFI live boot disables Secure Boot only for this temporary VM. Media must be readable by the Hyper-V service. Closing VMConnect ends the temporary run. The desktop does not open VMConnect: it draws the guest in its own console from Hyper-V's thumbnail interface and sends keys to the virtual keyboard, with pause, reset and power-off from the same toolbar as Linux. Pointer position, the left, middle and right buttons and the wheel go to Hyper-V's synthetic mouse (`Msvm_SyntheticMouse`) with absolute coordinates. A guest opens that device only after its Hyper-V mouse driver loads: `hid_hyperv` on Linux, integration services on Windows. Until then, and for the whole session in firmware and boot menus, FreeDOS and other guests without the driver, the first click shows "No pointer" in the console's status line and the keyboard keeps working. The notice clears when a driver appears. The PS/2 mouse of a Generation 1 VM takes only relative moves and is not driven. The CLI live command still opens VMConnect. A [managed disk](STORAGE.md#install-on-windows) boots the same way: the temporary VM attaches the machine's VHDX to the IDE controller for BIOS or the SCSI controller for UEFI, with the installer ISO first in the boot order when one is given, and removing the VM leaves the disk in place. When a guest powers itself off, the adapter removes the VM and exits so the session ends. Cleanup uses the original VM ID in a finally block. An abrupt host or PowerShell termination may leave an entry. Inspect its ID and storage before manual cleanup.

1. Record existing VM IDs. Build the workspace and run the CLI host and check commands. The diagnostic creates and removes a diskless Gen 2 VM without starting it.
2. Try a local x64 EFI ISO and a BIOS-compatible x86 Linux ISO. Verify [generation limits](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/plan/should-i-create-a-generation-1-or-2-virtual-machine-in-hyper-v), startup, media access and the absence of a connected NIC. Legacy OS support depends on the guest and virtual hardware.
3. Test inaccessible media, a non-admin account, closing VMConnect and guest shutdown. Confirm the initial set of VM IDs remains. Save errors without host names or guest paths.

## macOS handoff test

Run `cargo build --workspace --locked` and `scripts/build-apple.sh` with Xcode command line tools. For a release build use `scripts/build-apple.sh release`. The Rust adapter looks for the helper beside the executable. The script signs that helper locally with the virtualization entitlement. Distribution signing and notarization are separate work.

For a local app bundle with the BoxCraft icon in Finder and the Dock, run `scripts/bundle-macos.sh` after those builds, then `open target/debug/BoxCraft.app`. For release-profile builds, pass `release` to both scripts and open the bundle under `target/release`. The bundle includes the CLI and signed virtualization helper. It does not install or replace an app in Applications.

The desktop does not open a helper window. It starts the helper with `console` or `disk-console`, and the helper keeps its `VZVirtualMachineView` in a window that is never shown. Virtualization still attaches the guest framebuffer to one of the view's layers as an IOSurface, and the helper copies changed frames from it about twenty times a second. This uses public AppKit, Core Animation and IOSurface calls only, and needs no Screen Recording permission. It does depend on how the view arranges its layers, which Apple does not document. If a macOS release changes that, the console reports that it has no guest display instead of showing a blank picture, and the CLI window still works. Frames and command lines share one socket inherited as the helper's standard output, because standard input carries the disk lease. Keys and pointer events are delivered to the view as ordinary AppKit events. Closing the socket powers the guest off and removes the temporary EFI store. The CLI `live` and `start` commands keep the separate window.

Build the helper, place a copy beside the test binary and run the opt-in transport test with a trusted Arm64 EFI Linux image that boots to a text login:

```sh
scripts/build-apple.sh && cp target/debug/boxcraft-vz target/debug/deps/
BOXCRAFT_TEST_ISO=/path/to/arm64.iso cargo test --locked -p boxcraft-host apple_console_roundtrip -- --ignored
```

Run host and check before starting a native Linux EFI ISO. The [Swift helper](../crates/host/native/main.swift) uses [Apple's Linux VM model](https://developer.apple.com/documentation/virtualization/running-gui-linux-in-a-virtual-machine-on-a-mac), read-only USB mass storage, temporary EFI variables, Virtio graphics and virtual input. Verify unsupported hosts, wrong architecture, CPU/memory limits, focus, shutdown, closing the window and removal of temporary storage. x86 BIOS on Apple silicon requires a different provider.
