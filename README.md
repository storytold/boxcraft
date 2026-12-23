<p align="center">
  <a href="https://getartcraft.com/">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="docs/brand/artcraft-logo-white.svg">
      <img alt="ArtCraft" src="docs/brand/artcraft-logo.svg" width="200">
    </picture>
  </a>
</p>

<p align="center">
  <img src="assets/app-icon/hicolor/256x256/apps/ai.storyteller.boxcraft.png" width="128" height="128" alt="BoxCraft icon: an engraved tortoise on a blue tile">
</p>

<h1 align="center">BoxCraft</h1>

<p align="center">
  <b>Virtual machines; a modern virtual machine manager with a Craft interface, built in Rust.</b>
</p>

<p align="center">
  A Rust alternative to VirtualBox for people who want to keep their VMs on their own machines:
  a familiar machine manager, a short path from ISO to desktop and a scriptable engine. It uses the
  virtualization your computer already has: KVM with QEMU on Linux, Hyper-V on Windows and
  Apple's Virtualization framework on macOS.
</p>

<p align="center">
  <a href="#status"><img alt="Status: experimental" src="https://img.shields.io/badge/status-experimental-c2571a?style=flat-square"></a>
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-b83a24?style=flat-square&logo=rust&logoColor=white">
  <a href="#status"><img alt="Hosts: Linux, Windows and macOS, each with its own limits" src="https://img.shields.io/badge/hosts-Linux%20%C2%B7%20Windows%20%C2%B7%20macOS-555555?style=flat-square"></a>
  <a href="docs/MCP.md"><img alt="MCP server for agents" src="https://img.shields.io/badge/agents-MCP%20server-555555?style=flat-square"></a>
  <a href="#license-and-credits"><img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-555555?style=flat-square"></a>
  <br>
  <a href="https://github.com/storytold/boxcraft/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/storytold/boxcraft/ci.yml?branch=main&style=flat-square&label=CI"></a>
  <a href="https://sonarcloud.io/project/overview?id=storytold_boxcraft"><img alt="Scanned by SonarCloud" src="https://img.shields.io/badge/Scanned_by-SonarCloud-4b9fd5?style=flat-square&logo=sonarqubecloud&logoColor=white"></a>
  <a href="https://coderabbit.ai"><img alt="Reviewed by CodeRabbit" src="https://img.shields.io/coderabbit/prs/github/storytold/boxcraft?style=flat-square&label=Reviewed%20by%20CodeRabbit&logo=coderabbit"></a>
</p>

<p align="center">
  <a href="https://discord.gg/artcraft"><img alt="Join the ArtCraft community on Discord" src="https://img.shields.io/badge/Join%20us%20on%20Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white" height="40"></a>
</p>

<p align="center">
  <a href="#quick-start"><b>Try BoxCraft</b></a> ·
  <a href="#why-boxcraft">Why BoxCraft</a> ·
  <a href="#what-works-today">What works today</a> ·
  <a href="#cli-mcp-and-remote-providers">CLI and MCP</a> ·
  <a href="#status">Status</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="#license-and-credits">License</a>
</p>

<p align="center">
  <img alt="Debian 13 installer boot menu running in BoxCraft with guest input captured and the Ctrl+Alt release hint visible" src="docs/guest-debian.png" width="900">
  <br><sub>The Debian 13 installer in BoxCraft's own console on Linux. Click inside the guest to type. Press Ctrl+Alt to get back out.</sub>
</p>

> [!NOTE]
> **BoxCraft is an experiment.** There are no releases or installers yet, so you
> [build it from source](#quick-start). Linux x86-64 does the most. Windows and macOS do less: see
> [Status](#status). Use trusted media, and do not rely on BoxCraft to contain a hostile guest:
> read the [security notes](SECURITY.md) first.

## Why BoxCraft

**Oracle can change its plans. Your lab should keep running.** You spent years building a lab. A
Windows guest for one stubborn app. A Linux box you can break before lunch. A whole network on a
laptop. You shouldn't need a roadmap from Oracle to know whether you can keep using it.

In December 2026, [reports raised questions about Oracle's commitment to VirtualBox](https://www.phoronix.com/news/Oracle-VirtualBox-Apparent-End).
[Former VirtualBox developers are exploring a future under a new name](https://github.com/VirtualBox/virtualbox/issues/1053#issuecomment-7803905138).
Oracle hasn't announced an end-of-life date in those reports. We're building an independent way
forward: a familiar machine manager, a short path from ISO to desktop and the freedom to move a
lab between hosts.

- **Familiar.** A library on the left, hardware settings grouped by kind, and the guest console
  with its controls in the same window. Double-click a machine, or press Enter on it, to start it
  or open its console, and right-click it, or press Shift+F10, for everything else. **Start in background**
  starts a disk machine without opening its console, on Linux and on an Apple silicon Mac. The manager's keys are the ones VirtualBox users know,
  with Ctrl, or Command on a Mac: N new machine, S settings, I inspect an appliance to import,
  O clone, L troubleshooting log, R remove, B start in the background, and for a guest in the
  background P pause or resume and T reset. **File → Disks and media…** lists every disk and disc the library keeps or points
  at, with its size, the machine that uses it and what can be deleted, and is where Trash is
  emptied ([storage guide](docs/STORAGE.md#see-every-disk-and-disc)). A control that is off says
  why when you point at it. BoxCraft is an independent
  clean-room project that works from public behavior and published formats; the rules are in
  [AGENTS.md](AGENTS.md).
- **Native virtualization.** BoxCraft drives the hypervisor your computer already has and reports
  the backend's actual state instead of guessing from the operating system. A package can carry an
  unmodified QEMU as a separate program, with its source published beside the release
  ([bundled software](docs/BUNDLED-SOFTWARE.md)); otherwise BoxCraft uses the one installed. It
  bundles no guest tools or OS installers.
- **Yours.** No BoxCraft account. No cloud service between you and the Start button. The installer
  catalog contacts the network only when you ask it to.
- **Careful with your data.** Inspecting an ISO or an appliance never launches, mounts, extracts
  or installs anything. An existing disk folder is never replaced, an import leaves its source
  unchanged, and Reset and Power off ask first.
- **One engine, three clients.** The desktop, the CLI and the [MCP server](docs/MCP.md) call the
  same Rust engine, so a lab you build by hand can be scripted, and the CLI prints JSON.
- **Layered Rust workspace.** UI dependencies stay out of the model, host, I/O, engine and CLI,
  enforced by `cargo xtask layers`. Every package forbids unsafe code. See the
  [architecture](docs/ARCHITECTURE.md).

## What works today

**Build a new lab today.** Install Ubuntu Server unattended, boot another OS from an ISO, or take a
snapshot before an experiment. What follows is checked on Linux x86-64 unless it names another
host; the [Status](#status) table says what Windows and macOS can do.

- **From an ISO to a working machine.** Choose **Download ISO** to browse
  [verified installers and vendor links](docs/CATALOG.md), including the operating systems
  recommended by GNOME Boxes. BoxCraft checks the download against a pinned SHA-256 digest. Already
  have an installer? Choose **New → Choose ISO**. Review the suggested OS, architecture and
  resources, or open **Customize hardware**. Then choose how you want to start:
  - **Install OS → Guided setup** creates a new disk and installs the verified Ubuntu Server
    24.04.5, 26.04.1 or 26.10 amd64, Ubuntu Desktop 24.04.5.1, 26.04.1 or 26.10 amd64, Debian 13.8
    amd64 netinst, Alpine Linux 3.25.1 Extended, openSUSE Leap 16.1 or 16.0 offline installer,
    Fedora Server 45 DVD, Rocky Linux 10.3 minimal, AlmaLinux 10.3 minimal or FreeBSD 15.2 or 15.1
    amd64 disc1 image offline. Arch Linux 2026.12.01 has no offline installer, so its recipe asks
    first and then downloads packages during setup. Enter a username, hostname and password. When
    setup powers off, choose **Start from disk** and sign in. Guided setup needs a Linux x86-64
    host, except on an Apple silicon Mac with QEMU, where it installs the
    [Arm64 images](docs/GUIDED-SETUP.md#install-linux-on-an-apple-silicon-mac) of Debian 13.8,
    Ubuntu Server and Ubuntu Desktop 24.04.5 and 26.04.1 and Fedora Server 45; Ubuntu Desktop
    24.04.5 asks first and then downloads its kernel during setup. There `boxcraft-cli install`,
    and Guided setup in the desktop, also installs Windows 11 on Arm from Microsoft's Arm64 image, with a TPM and with Setup's Secure Boot check skipped. Windows
    on Arm has no network driver for the machine's adapter, so that install first tells you and
    then downloads the Fedora Project's VirtIO driver disc, checks it and adds its network driver
    during setup; `--no-virtio-drivers` declines, and the desktop installs without that disc
    and says so. It also installs Windows 11 from Microsoft's English (United States) x64 image, which
    BoxCraft cannot verify: the review shows the file's SHA-256 for you to compare with Microsoft's
    value and asks you to confirm it. On a UEFI machine with Secure Boot firmware and a TPM,
    Windows Setup runs its own checks. On a BIOS machine the install skips Setup's TPM and
    Secure Boot checks. Without a product key Windows is not activated. See
    [guided setup](docs/GUIDED-SETUP.md).
  - **Install OS → Manual install** boots the installer with a writable disk. The guest installer
    controls partitioning. Choose this for other media, including older systems.
  - **Create machine → Start live ISO** tries the ISO with no disk or network. Powering off
    discards the session.
- **A console you can get out of.** Click inside the guest to type. Press Ctrl+Alt to get back
  out. The toolbar stays within reach. Pause and resume, send Ctrl+Alt+Del, save a full-resolution
  PNG or request a shutdown. Reset and power-off ask for confirmation. Open **Keys** to send
  shortcuts the host would intercept. Choose **View** to fit the window, pan at actual size or, on
  Linux and macOS 14 or later, ask the guest to resize its display to the window. With input released, F11 toggles full
  screen. See the [console guide](docs/CONSOLE.md).
- **Guests that keep running.** **Manager** leaves your guest running and shows a live preview.
  Choose **Show console** to return. On Linux, with a disk guest you can also choose **Keep
  running** when closing the app, then **Reconnect** after reopening it, or pause, shut down or
  power off the background guest from the manager.
- **A remote display, off by default.** On Linux, and on a Mac for a disk QEMU runs, **Machine → Remote display** can let another VNC
  client view and control a running disk guest. It is weakly protected, so read
  [its limits](docs/CONSOLE.md#remote-display) first.
- **Managed disks** keep changes between boots. On Linux x86-64, BoxCraft uses sparse QCOW2,
  supports BIOS snapshots shown as a tree, with memory when the guest is running, and full clones,
  can grow a disk, add data disks and encrypt the system disk with LUKS, and can take an opt-in
  automatic snapshot before each start. On Windows a
  machine has one VHDX, and snapshots and clones are full copies of a powered-off disk. On Apple
  silicon a machine has a private sparse disk, without snapshots or clones. See
  [storage and networking](docs/STORAGE.md).
- **Networking.** A machine starts disconnected. On Linux a disk guest can use NAT with TCP and
  UDP port forwards on the host's loopback address, Host-only, or an Internal segment shared with
  the library's other Internal guests. On Windows NAT uses Hyper-V's Default Switch, without port
  forwarding. On Apple silicon NAT is optional, and a QEMU disk guest also gets loopback port
  forwards as on Linux. Bridged networking does not start on any host. On
  Linux a running disk guest's traffic can be recorded to a pcap file for Wireshark or tcpdump.
- **Guest integration, off until you turn it on.** On Linux a disk guest can mount host folders
  with a printed command, exchange clipboard text in the directions you allow, receive a file
  dropped on its console, play sound through the host, write its serial port to a log or a private
  socket, and have a TPM 2.0 device. A UEFI guest can use the Secure Boot firmware your
  distribution installs, which enforces signatures only when it comes with keys enrolled.
  Clipboard text needs spice-vdagent in the guest and file
  transfer needs qemu-guest-agent, which BoxCraft names but does not install. On Windows the
  console can type the host clipboard's text into any guest as key presses. On Apple silicon a
  disk guest can mount the same folders, over virtiofs on an Apple disk and over 9p on a QEMU
  disk. On an Apple disk it can also follow the console's size and share the Mac's clipboard in
  both directions at once. A QEMU disk guest there exchanges clipboard text as on Linux.
- **Bring machines in, take disks out.** Every desktop host can preview OVF and descriptor-first
  OVA metadata. On Linux x86-64, BoxCraft can also import a trusted appliance with one raw or
  stream-optimized VMDK disk. It can import a standalone VDI, VHD or sparse VMDK, or
  a cold VirtualBox or VMware machine with one disk beside its settings file, and export a stopped
  disk as VDI, VHD or VMDK or a powered-off machine as OVA or OVF: BIOS or UEFI, x86, x86-64 or
  Arm64. An appliance carries the firmware, architecture and guest label, so importing it into
  another BoxCraft library moves the machine. It never carries the UEFI variables or TPM state:
  the export and the import list what is left out, a copy starts through the fallback loader on
  its disk only, and a machine with a TPM is exported only when you agree to leave the TPM
  behind. In the desktop these are
  **File → Add existing machine or disk…**, which shows what the file holds before anything is
  copied, and **Machine → Export…**; the CLI has a command for each. On a Mac and on Windows the
  desktop exports QEMU disks and does not import yet, and says so. The copy is compared with
  the source, and the source stays unchanged. Snapshots, linked clones, split and multi-disk
  machines are refused, and the VMware path has only met hand-written fixtures, so keep existing
  machines where they are until you have tested the copy. See the
  [migration coverage](docs/STORAGE.md#virtualbox-migration-coverage).
- **Shared library** in the Craft desktop and CLI. Create, search, group and edit machines, mark
  favorites, keep notes, or view and replace a machine's settings as JSON. Inventory is also
  available over read-only JSON-RPC, and a lab can be automated over [MCP](docs/MCP.md).
- **Preferences of your own.** **BoxCraft → Settings…** on a Mac, or **File → Preferences…**
  elsewhere, holds what applies to every machine: the network and hardware a new machine starts
  with, whether closing the window asks about a guest that could keep running, whether a click on
  the guest display captures input, whether a reset or a power cut asks first, which library
  opens, and whether BoxCraft checks for updates when it starts. That check is off unless you turn
  it on. `boxcraft-cli preferences` prints and changes the same values.
- **Help when something breaks.** Each disk guest keeps a small troubleshooting log, and **Help →
  Support bundle** or `support-bundle` writes a redacted ZIP that you can preview first. Nothing is
  sent anywhere.

<table>
  <tr>
    <td width="50%" valign="top"><img alt="BoxCraft manager showing the selected machine, hardware summary and a live preview of the Debian installer" src="docs/manager.png"><br><sub>The manager: library, hardware summary and a live preview of the running guest</sub></td>
    <td width="50%" valign="top"><img alt="BoxCraft proposing editable hardware for a verified Debian installer based on its ISO volume label" src="docs/guided-setup.png"><br><sub>Suggested hardware for a verified installer, before anything is written</sub></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img alt="An installed Ubuntu Server guest showing the persistent file after a restart, with the Console menu and host shortcuts visible" src="docs/guest-ubuntu.png"><br><sub>An Ubuntu Server guest installed by guided setup, after a restart from disk</sub></td>
    <td width="50%" valign="top"><img alt="FreeDOS 1.4 LiveCD running in BoxCraft on the legacy x86 BIOS profile" src="docs/guest-freedos.png"><br><sub>The FreeDOS 1.4 LiveCD on the legacy x86 BIOS profile</sub></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img alt="The context menu of a powered-off machine in the BoxCraft manager on Linux, from Start VM and Settings to Snapshots, Clone, Disk encryption and Remove" src="docs/machine-menu.png"><br><sub>Right-click a machine for everything it can do</sub></td>
    <td width="50%" valign="top"><img alt="The Snapshots page on Linux with a name field, the automatic snapshot choices and one disk snapshot offering Restore, Rename and Delete" src="docs/snapshots.png"><br><sub>Snapshots, with automatic ones before each start if you want them</sub></td>
  </tr>
</table>

### What the Screenshot button saves

Only the guest display goes into the PNG. Click either image for the original resolution.

| Debian 13.8 installer · 1280 × 800 | FreeDOS 1.4 shell · 720 × 400 |
| --- | --- |
| [![Language selection in the graphical Debian installer](docs/debian-installer.png)](docs/debian-installer.png) | [![FreeDOS shell after running ver and dir](docs/freedos-shell.png)](docs/freedos-shell.png) |

## Quick start

BoxCraft is built from source. There are no installers or packages yet. Use
[Rust 1.95 or newer](https://rustup.rs/) with Cargo, [Git](https://git-scm.com/) and a native
linker. The first build fetches the pinned Craft libraries and desktop forks.

```sh
git clone https://github.com/storytold/boxcraft.git
cd boxcraft
cargo run --locked
# Or open guided setup with an installer you already have
cargo run --locked -- --iso /path/to/installer.iso
# Or preview a local OVF or OVA via Inspect appliance
cargo run --locked -- --inspect /path/to/appliance.ova
```

A graphical session is needed for the desktop. The CLI and normal tests run without a display or
hypervisor, and the manager itself needs no hypervisor. To boot a guest, the host needs:

| Host | To boot a guest |
| --- | --- |
| Linux x86-64 | An account that can access `/dev/kvm`, and `qemu-system-x86_64` with VNC support and SeaBIOS. Install `qemu-img` for disk operations and, for UEFI, OVMF when QEMU did not bring [its own firmware](docs/HOSTS.md#uefi-firmware). Guided setup also needs xorriso, OpenSSL and temporary space for a verified copy of the installer. |
| Windows x64 | Hyper-V turned on, with its management tools, and an account allowed to manage local Hyper-V VMs. BoxCraft never enables the feature or elevates itself. |
| macOS 13 or newer | Xcode command line tools. The build compiles the virtualization helper and signs it locally, so nothing else is needed. |

On Linux, QEMU never opens a window of its own. The desktop renders every guest in its console
over a private socket. A CLI live ISO session runs with no window and can be opened in the desktop
console while it runs. Managed VMs run in the background and expose a reconnectable console. ISO selection
lasts for the current window, so choose media again after reopening a definition; on Linux x86-64
a machine can instead [keep a disc in its optical drive](docs/STORAGE.md#keep-a-disc-in-the-optical-drive).
See [host setup](docs/HOSTS.md) for each host's details and limits.

## CLI, MCP and remote providers

```sh
cargo build --locked -p boxcraft-cli
cli=target/debug/boxcraft-cli
"$cli" host
"$cli" check
"$cli" catalog
"$cli" download alpine-32 ./Media
"$cli" devices
"$cli" gpu-readiness --steps
"$cli" 3d-readiness
"$cli" plan /path/to/installer.iso
"$cli" create "Linux lab" --iso /path/to/installer.iso --cpus 4
"$cli" list
"$cli" edit UUID --memory-mib 8192
"$cli" guest-tools UUID
# Every saved setting in plain words, with where to change it
"$cli" config UUID --explain
# Advanced: print the stored definition, then save an edited copy
"$cli" config UUID > machine.json
"$cli" config UUID --set machine.json
"$cli" live UUID /path/to/installer.iso
"$cli" inspect /path/to/appliance.ova
printf '%s\n' '{"jsonrpc":"2.0","method":"machine.list","id":1}' | "$cli" rpc
```

Replace `UUID` with the ID returned by `create`. Use `--library PATH` in either client to work
with a separate inventory. `"$cli" preferences` prints your preferences, and
`"$cli" preferences set new_machines.network disconnected` changes one. Commands emit JSON on stdout, and `"$cli" --help` lists them all. A
command whose reader closes the pipe early, as in `"$cli" catalog | head`, stops without a message. On
Linux the live command starts the guest with no window and waits for it to stop. While it waits,
open the same library in the desktop and choose **Reconnect**, or use `capture`, `send-key` and
`power` with the same UUID. Ctrl+C stops the guest. On Windows and macOS a live ISO that QEMU runs
has no window either; without QEMU the command opens VMConnect on Windows and a native window for
an Arm64 ISO on macOS. See [architecture and protocol details](docs/ARCHITECTURE.md), and
[install manually and boot from disk](docs/STORAGE.md#install-manually-and-boot-from-disk) for a
whole install, snapshot and support bundle session from the CLI.

**Connect an MCP client.** Build the CLI above, then configure a local stdio server with the
absolute path to `boxcraft-cli` and the arguments `mcp --automation-read-root DIR
--automation-write-root DIR`. The server does not start without those two folders: they are the
only places a tool may read an installer ISO from or download one to. For a dedicated lab put
`--library /absolute/path/to/lab.json` before `mcp`. The eleven default tools let a client inspect
host capabilities, machines, power and setup status, activity, snapshots, the troubleshooting log, explained settings, guest tools advice and the ISO
catalog, and plan a machine from a local ISO. Two JSON resources expose the library and catalog. Add
`--allow-capture` to share guest screens or `--allow-write` to allow creating, editing, cloning and
removing machines, disk allocation and growth, data disks, optical and floppy media, port rules,
shared folders, catalog downloads, booting a disk, an installer or a live ISO, guided setup, guest
clock sync, disk export, support bundles, power and snapshot operations.
Each grant covers the selected library unless you limit the server to one VM with
`--machine UUID`. To operate a guest, combine `--machine UUID` with `--allow-input` for keys,
typed text, clicks, drags and the wheel, or pass `--allow-library-input` to operate every machine
of the library, including one the session just created. `wait_for_display`, under `--allow-capture`, waits for a guest's screen to change or settle in
place of polling screenshots. `--allow-guest-agent`, or `--allow-library-guest-agent` for the
whole library, lets a client run commands and copy files in a guest that runs `qemu-guest-agent`.
Only grant these permissions to a client you trust. See the
[client configuration and tool list](docs/MCP.md).

**Use another computer as a provider.** Build the standalone server with
`cargo build --locked -p boxcraft-server`. The [SSH provider guide](docs/REMOTE.md) explains
connecting the CLI to another computer, supported controls, Windows setup and host-key
verification. A host without BoxCraft that answers `pvesh`, the command line of Proxmox VE, can be
[listed and powered over the same SSH setup](docs/REMOTE.md#a-host-without-boxcraft-that-answers-pvesh).
That part was written from the published documentation and has not been run against a real node.

## Status

BoxCraft is an experiment. Milestone M1, a first installed guest on Linux x86-64, is in progress. Each host has its own provider and its own limits:

| Host | Provider and display | Works today | Not there |
| --- | --- | --- | --- |
| **Linux x86-64** | KVM through QEMU, drawn in BoxCraft's console | Everything under [What works today](#what-works-today). We installed Ubuntu Server unattended and 32-bit Alpine manually, then signed in again after a cold boot. We also booted Debian 13.8 with BIOS and UEFI and reached the FreeDOS 1.4 shell. | USB and spare VFIO GPU assignment and 3D displays need physical hardware tests. Secure Boot, suspend to disk and UEFI snapshots are pending. |
| **Windows x64** | QEMU with the Windows Hypervisor Platform for live ISOs when both are present, otherwise and for every disk Hyper-V. The desktop draws the guest in BoxCraft's own console. The CLI runs a QEMU guest with no window and shows a Hyper-V guest in VMConnect. | Experimental. Live ISO boot, managed VHDX disks with BIOS or UEFI, snapshots and clones of a powered-off disk, and NAT through the Default Switch. | Guided setup, port forwarding, appliance and disk import and export, device passthrough and background running. The guest runs only while its console is open. No Secure Boot or TPM. |
| **macOS, Apple silicon** | Apple's Virtualization framework, drawn in BoxCraft's own console in the desktop. With QEMU installed, live ISOs of x86 machines run under software emulation and Arm64 live ISOs on Apple's hypervisor, in the same console. The CLI starts a disk guest in the background with no window. With QEMU installed a new disk belongs to QEMU, from the desktop and the CLI, and the desktop's review page or `disk --engine` picks Apple's engine instead. | Arm64 EFI guests from an ISO or a persistent disk, with optional NAT. x86 live ISOs and disks under slow software emulation. A QEMU disk has clone, resize, export, Trash, suspend, a serial port to a log or a socket, data disks, a kept disc, a floppy drive for x86 machines, automatic snapshots, a remote display, shared folders over 9p, clipboard text in the directions you allow, port forwarding, a guest that keeps running in the background, offline snapshots, and imports of other products' machines and disks. An Apple disk has shared folders and a shared clipboard. Windows 11 on Arm through guided setup on a QEMU disk. [macOS guests](docs/HOSTS.md#macos-guests-on-a-mac-with-apple-silicon) from Apple's restore image, with Apple's paravirtualized GPU and Metal, installed from the CLI or the desktop. | Other guided setup and snapshots with memory. Everything in the QEMU list for an Apple disk. A disk never changes its engine. |
| **Linux Arm64** | KVM | Host probe only. | Booting a guest. |

**What's missing everywhere:**

- a Windows 11 installation that passes Setup's own TPM and Secure Boot checks, on any host
  (guided setup on Linux skips them, and on a Mac it skips the Secure Boot check);
- releases, installers, signed updates and guest tools of BoxCraft's own;
- suspend to disk and linked clones;
- bridged networking, multiple network adapters and a network editor;
- more than two displays, 3D acceleration off Linux and seamless windows. On Linux, 3D displays exist but have not been run on a real GPU.

Disk encryption and a second monitor exist on Linux only.

The [product spec](docs/SPEC.md), [feature matrix](docs/FEATURES.md),
[hands-on reference audit](docs/REFERENCE-AUDIT.md) and [roadmap](ROADMAP.md) track the full scope
and what remains.

## Documentation

| Page | What it covers |
| --- | --- |
| [Guided setup](docs/GUIDED-SETUP.md) | Creating a machine from an ISO, the unattended recipes and their requirements |
| [Installer catalog](docs/CATALOG.md) | Pinned downloads, checksums and vendor links |
| [Console](docs/CONSOLE.md) | Input capture, keys, view modes, devices, clipboard, sound and detaching |
| [Storage and networking](docs/STORAGE.md) | Disks, snapshots, clones, NAT and port forwarding, shared folders, TPM, import, export and recovery |
| [Host setup](docs/HOSTS.md) | Linux, Windows and macOS requirements, limits and test notes, USB and GPU passthrough, software emulation |
| [GPUs and 3D](docs/GPU.md) | What each host can give a guest for graphics, and what BoxCraft offers |
| [Guest compatibility](docs/GUESTS.md) | Which operating systems were booted on which host, and how far each got |
| [MCP server](docs/MCP.md) | Client configuration, tools and grants |
| [REST API](docs/REST.md) | Opt-in loopback HTTP API: token, routes, grants and errors |
| [SSH provider](docs/REMOTE.md) | Using another computer's library and guests |
| [Security](SECURITY.md) | What a guest, a share, a log and a support bundle can expose |
| [Architecture](docs/ARCHITECTURE.md) | Workspace layers, session ownership, inventory and protocols |
| [Spec](docs/SPEC.md), [feature matrix](docs/FEATURES.md), [reference audit](docs/REFERENCE-AUDIT.md) and [roadmap](ROADMAP.md) | Scope, status of every feature group and milestones |

## Development

```sh
cargo fmt --all --check
cargo xtask layers
cargo xtask parity
cargo xtask widgets
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
```

Hardware tests are opt-in: see the [smoke tests](docs/HOSTS.md#smoke-tests) that boot a test guest
through KVM and QEMU, and [the test requirements](docs/GUIDED-SETUP.md#repeat-the-full-test) for an
actual unattended install. The [screenshot guide](docs/SCREENSHOTS.md) explains how to refresh the
images when the interface changes. The [shared-library map](docs/CRAFT-LIBS.md) distinguishes
integrated Craft dependencies from proposed protocol, format and codec integrations. Contributor
rules are in [AGENTS.md](AGENTS.md).

## Downloads

There are no published releases yet. Until then, [build from source](#quick-start).

## License and credits

BoxCraft is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Copyright (c) 2026 BoxCraft contributors.

Bundled icons, catalog data and other assets keep their own terms; each one is listed with its
source in [ATTRIBUTION.md](ATTRIBUTION.md), along with the project references.

Oracle VirtualBox and VMware Workstation Pro are independent reference products. BoxCraft is
independent of Oracle and Broadcom, and bundles no guest tools or OS installers. A bundled QEMU,
its firmware and libraries keep their own licences, listed in [NOTICE](NOTICE),
[bundled software](docs/BUNDLED-SOFTWARE.md) and the app's **Third-party software** page.

<p align="center">
  <sub>BoxCraft is built with the <a href="https://github.com/storytold/craft-libs">Craft libraries</a>.</sub>
</p>
