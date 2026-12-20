# Feature matrix

This is the scope ledger for [the product spec](SPEC.md). **Every Workstation Pro feature is in scope.** The rows group related behaviors and identify one useful acceptance test per group. They do not certify exhaustive sub-option coverage or equivalent behavior on every host. Split a group when implementation starts. Keep the original ID or link its successors. Any newly identified Workstation behavior goes into the backlog even if it is absent below.

The [desktop reference audit](REFERENCE-AUDIT.md) separates hands-on observations, exercised operations and workflows that still need live comparison.

**Reading the tables.** The reference column names the source of the requirement. V means the [VirtualBox 7.2 guide](https://docs.oracle.com/en/virtualization/virtualbox/7.2/user/EN-VBOX-7-2-USER.pdf). W1 through W19 are chapters in Broadcom's [Using VMware Workstation Pro 17](https://internet-lab.ru/sites/internet-lab.ru/files/2024-09/workstation-pro-17-user-guide.pdf) (archived copy). Markers 25, 26a and 26b refer to the [25H2 changes](https://blogs.vmware.com/cloud-foundation/2025/10/14/vmware-workstation-fusion-25h2-embracing-calendar-versioning-and-new-features/), [26H1 changes](https://blogs.vmware.com/cloud-foundation/2026/05/14/announcing-vmware-workstation-and-fusion-26h1/) and [26H2 announcement](https://community.broadcom.com/vmware-cloud-foundation/browse/announcements?AnnouncementKey=e64b6031-c648-45a3-a757-01a285472e94). This baseline was reviewed on 2026-12-19. Historical and optional features stay in scope without implying availability in current editions. A missing reference marker is not a claim of absence.

**Status.** Working means the narrow behavior stated is available in this experiment. Partial names the missing part or the boundary. Planned means there is no implementation claim. The stage is the target for the row's acceptance test. See [milestones](../ROADMAP.md). Run `cargo xtask parity` to check IDs, references and stage/status values and print counts.

## Installation, platform and library

| ID | Reference | Behavior and acceptance example | Stage | Status |
| --- | --- | --- | --- | --- |
| HOST01 | V W1 | Open and query KVM on Linux x86-64 or arm64. Missing access gives an explanation while the library remains usable. | M0 | Working |
| HOST02 | Craft | Explicitly create and release an empty KVM VM with no vCPU or disk. Propagate failures to the caller. | M0 | Working |
| HOST03 | V W5 25 | Hyper-V management, Gen 1 BIOS, Gen 2 EFI and VMConnect adapter added. Validate on Windows. WHP and VBS coexistence pending. With the Hyper-V feature off, the host reports why, and the desktop lists the steps and opens Windows Features on request. Probe and empty-VM creation ran on Windows 11 Pro. The desktop shows a live Hyper-V guest in its own console with keyboard, pause, reset and power-off. Pointer position, three buttons and the wheel reach guests that load a Hyper-V mouse driver; other guests get a "No pointer" notice on the first click. FreeDOS, Alpine and Debian booted there under BIOS and UEFI, and closing or killing the app removed the temporary VM. Through the console helper, the Debian 13 graphical installer under UEFI took a click, a scrollbar drag and wheel steps, and FreeDOS under BIOS reported no pointer. Verify the pointer from the desktop window, on a Windows guest and after a guest resolution change. | M2 | Partial |
| HOST04 | V | Apple silicon boots an Arm64 EFI guest with optional read-only ISO, writable disk and NAT. The desktop draws it in its own console with no helper window: on macOS 27 an Alpine guest showed frames, took typed text, modifiers, pointer buttons and wheel, paused, reset and powered off, and a write to its disk was on the host image afterwards. The CLI keeps the native console window. Guest data survived restart without the ISO in an Alpine test. Inspecting the desktop window on a Mac, graphical guests, full installer and other guest validation remain. | M2 | Partial |
| HOST05 | Craft | FreeBSD bhyve provider. Report missing host support independently of inventory availability. | M4 | Planned |
| HOST06 | V W1 25 26a 26b | Versioned CPU, host and guest support tables. Exercise Intel hybrid CPUs, AMD, Arm, Windows 11 through 26H2, Linux including Fedora 45, BSD and nested ESX. | M2 | Planned |
| HOST07 | V W2 26a | 64-bit builds, interactive and unattended install, component choice, repair, upgrade, rollback and uninstall. Preserve user VMs after removal. | M2 | Planned |
| HOST08 | V W2 W10 | Signed update and guest-tools channels, proxies, offline packages, release notes and privacy choices. An offline startup still succeeds. | M3 | Planned |
| HOST09 | V W2 | Local help, web links, keyboard help, locales, accessibility and high DPI. Complete setup with keyboard and screen reader. | M2 | Planned |
| LIB01 | V W2 W3 W11 | Create, list, edit and forget local definitions with stable UUIDs. On Linux x86-64, separately confirm moving a stopped managed disk to BoxCraft Trash. Reject a second stale writer and preserve the original file. In an empty library, start with New machine or Download ISO. | M0 | Working |
| LIB02 | V W2 W4 | Search names and guest labels, select and view details. Sorting, favorites, recents and inventory scanning remain. | M1 | Partial |
| LIB03 | V W2 W4 26a | Groups, nested folders, folder notes, metadata, creation and last-start times. Move a VM between groups without moving its disk. | M2 | Planned |
| LIB04 | V W2 W4 | The manager previews one attached console and shows background disk guests. Detach and reconnect to the selected guest. Add tabs, detachable windows, reordered thumbnails, shortcuts and batch operations. | M2 | Partial |
| LIB05 | V W3 W4 W6 | Forget a definition without deleting files. A full clone receives fresh IDs and a derived MAC (SNAP05). Add registration of existing machines, relocation with stable identity and explicit file deletion. | M1 | Partial |
| LIB06 | W4 | Group startup order, delays, power actions, team conversion. Resume a failed group without starting running members twice. | M3 | Planned |
| LIB07 | V W10 | Global defaults for working folders, screenshots, exit behavior, compatibility, display, taskbar previews, themes and hotkeys. Search settings across categories. Per-VM overrides survive restart. | M2 | Planned |
| LIB08 | V W10 W11 | RAM reservation, overcommit policy, swap and page settings, priority by focus, background jobs. Reject unsafe launch plans with a resource explanation. | M2 | Planned |
| CFG01 | Craft | View one machine's library entry as JSON and replace its settings and forwarding rules from edited JSON, in the CLI (`config`) and the desktop (Machine, Edit configuration). Unknown fields, a changed ID, disk entry or shared folder list, values fixed by an attached disk, invalid settings, a stale library and a running machine are refused and leave the file unchanged. On Linux x86-64 a read-only preview lists the QEMU arguments for a start from disk without launching. The preview omits installer media, passthrough devices and the per-start token. QEMU arguments themselves cannot be edited. | M1 | Working |

## Creation, migration and lifecycle

| ID | Reference | Behavior and acceptance example | Stage | Status |
| --- | --- | --- | --- | --- |
| VM01 | V W3 W12 | Typical and custom creation, OS detection and editable hardware summary. Review a blank disk, a manual installer or a guided install before writing. Verify that switching modes preserves hardware overrides. | M1 | Partial |
| VM02 | V W3 | [Guided setup](GUIDED-SETUP.md) picks a recipe from the verified image and names it in the review. Recipes: pinned Ubuntu Server 24.04.5 amd64 (autoinstall seed disc) and Debian 13.8 amd64 netinst (preseed in the initrd), both offline on a fresh BIOS disk. Other media keeps Guided setup disabled; manual and deferred paths remain available. Verify first login, cleanup and recovery across interruptions for each recipe. | M1 | Partial |
| VM11 | Craft | [ISO catalog](CATALOG.md) with pinned downloads, integrity checks, local reuse and setup suggestions. Verify an archived FreeDOS image and keep an existing destination intact. | M0 | Working |
| VM10 | V W3 | Complete the unattended recipe matrix with edition, locale, product key, account and tools setup from image, physical media or network. | M2 | Planned |
| VM03 | V W3 W11 | Windows 11 suggestions and persistent UEFI variables on Linux. Secure Boot, vTPM and guest VBS pending. Reboot through setup without losing keys or firmware variables. | M2 | Partial |
| VM04 | V W3 W6 25 | Versioned virtual hardware, including version 22 input and older profiles. Preview loss on downgrade and allow a reversible upgrade. | M3 | Planned |
| VM05 | V W3 W6 | Read-only OVF and descriptor-first OVA preview. Count systems, disks and networks without resolving external files. | M0 | Working |
| VM06 | V W3 W6 | Import one trusted raw-disk [OVF or OVA](STORAGE.md#import-a-local-appliance) on Linux x86-64; compare guest-visible sectors and keep the source unchanged. VMDK, export, manifest verification and multi-VM mappings are pending. | M2 | Partial |
| VM07 | W3 W11 | Appliance properties and vCenter Server Appliance deployment. Validate required network values before initial boot. | M4 | Planned |
| VM08 | V W3 W6 25 | Read and migrate VBOX, VMX, metadata and disk chains. Keep unknown keys and report unconvertible settings, snapshots and suspended states. | M2 | Planned |
| VM09 | V W3 W12 | Physical-to-virtual migration, partitions and physical disk installation. Require exclusion, ownership checks, backup and explicit confirmation. | M4 | Planned |
| RUN01 | V W4 | Linux x86-64 KVM boots BIOS or UEFI optical media with an embedded desktop display or external CLI console. Guest changes are disposable. | M0 | Working |
| RUN02 | V W4 W11 | Request ACPI shutdown, reset or power-off in the console and control disk guests from the CLI. On Linux, pause, resume, shut down, reset or power off a detached disk guest from the manager without reconnecting. Confirm destructive actions and check observed state. Add firmware entry and guest-aware restart. | M1 | Partial |
| RUN03 | V W4 W5 | Pause and resume CPUs in the console or on a detached disk guest. Suspend to disk and restore CPU, devices and memory pending. Reject incompatible host modes. | M2 | Partial |
| RUN04 | V W4 W10 | Return to the manager during a live boot or leave a persistent guest running across client restarts (RUN07). Cancel close on a paused guest. Add autostart, startup delay and recovery after supervisor failure. | M2 | Partial |
| RUN05 | V W4 W11 | Soft and hard button preferences, guest power scripts, autologin, time sync and host sleep. A failed script leaves a recoverable state. | M3 | Planned |
| RUN06 | V W4 W6 | Check QEMU instance identity and reject active image writers. Recover an interrupted allocation (DISK07). A per-machine troubleshooting log keeps start requests, start failures with QEMU's startup messages, stop requests and observed exits, capped at two 64 KiB files, with host paths outside the machine folder hidden. Read it with `log UUID` or the machine menu and copy it from the desktop. QEMU output after startup, a save action, MCP access and repair without touching unrelated sessions remain. | M1 | Partial |
| RUN07 | Craft | Start a Linux disk guest headlessly and reconnect to its private console. Refuse a second writer while paused. Capture the paused frame after detaching, then resume from a new CLI process. | M1 | Working |

## Snapshots, disks and hardware

| ID | Reference | Behavior and acceptance example | Stage | Status |
| --- | --- | --- | --- | --- |
| SNAP01 | V W4 | Named BIOS snapshots are available offline (SNAP04) and with memory on a running guest (SNAP06). Add a tree, descriptions, previews and UEFI. Branch, revert and delete an ancestor without losing descendants. | M2 | Partial |
| SNAP02 | W4 W10 W11 | Timed snapshots, retention, background operations, power-off policies, exclusions and low-space recovery. Prune only eligible checkpoints. | M3 | Planned |
| SNAP03 | V W3 | Full clones from the current powered-off disk are available (SNAP05). Add linked clones, snapshot sources and template protection. Prevent removal of referenced parents. | M2 | Partial |
| SNAP04 | V W4 | Create, list, restore, delete and rename [offline BIOS disk snapshots](STORAGE.md). Restore a known sector after overwriting it, restore it again after a rename with the current disk unchanged, and reject changes on an active guest. | M1 | Working |
| SNAP05 | V W3 | Clone a powered-off managed disk independently. Compare guest-visible sectors and verify separate UEFI variables, new identities, no inherited port rules and no snapshot history. | M1 | Working |
| SNAP06 | V W4 | Snapshot a running or paused BIOS disk guest [with memory and device state](STORAGE.md) and restore it in place on Linux x86-64. A guest that changed its screen after the snapshot shows the earlier screen again and keeps running or stays paused. Refuse UEFI, guided setup, disk-only snapshots on a running guest and duplicate names. Power the guest off when a load fails. | M2 | Working |
| DISK01 | V W3 W7 W12 | Create a new sparse persistent volume (DISK07), boot an installer once and reboot from the disk. Add existing, split and fixed volumes and independent disposable writes. | M1 | Partial |
| DISK02 | V W7 | Standalone QCOW2 v3 management and verified standalone VDI, VHD, and VMDK export on Linux x86-64. Import fixed and dynamically allocated standalone VDI and VHD on Linux x86-64. Direct attachment, additional VMDK variants, legacy chains, VHDX, raw and host-native image support remain open. | M2 | Partial |
| DISK03 | V W6 W7 W12 | Lease and validate each managed disk and reject backing files. Settings shows capacity and host usage, the CLI status reports the bytes, and the desktop reveals the disk folder. Add a media registry, attach, detach, move, relink, inspect and clone actions. Detect cyclic or missing parents before attach. | M1 | Partial |
| DISK04 | V W6 W7 W12 | [Grow](STORAGE.md#grow-a-disk) a powered-off Linux x86-64 disk without snapshots from the CLI or Settings. Reject a smaller size, keep the last sector and finish an interrupted resize by repeating it. Compact, trim, zero, defragment, check, repair a copy and reclaim host space remain. Keep the source after interrupted maintenance. | M3 | Partial |
| DISK05 | V W7 W12 | Fixed QEMU disk and optical slots on the PC or Q35 machine. Add controller selection, IDE, SATA, SCSI variants, SAS, NVMe, virtio, editable bus addresses, cache and I/O limits. Detect duplicate slots and honor flush. | M2 | Partial |
| DISK06 | V W7 | Read-only mounts, disk mapping, iSCSI, immutable, multiattach, shareable and write-through modes. Reject conflicting writers. | M3 | Planned |
| DISK07 | Craft | Allocate one private sparse QCOW2 image on Linux or sparse raw image on Apple silicon. Never replace an existing directory. Recover a completed allocation after a failed inventory commit and reject mismatched metadata. | M1 | Working |
| DEV01 | V W1 W7 W12 | SMP topology, cores and sockets, CPU profiles, feature masks, limits, nested virtualization, PMU, IOMMU and paravirtual interfaces. Verify guest-visible topology. | M2 | Planned |
| DEV02 | V W7 W12 | RAM allocation, hot-add, ballooning, shared pages and NUMA. Exercise pressure and verify requested versus committed RAM. | M3 | Planned |
| DEV03 | V W3 W11 | Legacy PC BIOS for 32-bit x86 and DOS, BIOS or UEFI for x86-64 on Linux. Verify private persistent UEFI variables. Add chipset, boot order, APIC, RTC, watchdog and NVRAM options. | M1 | Partial |
| DEV04 | V W7 W12 | Read-only live and installer ISOs. Request ejection of manual installation media and verify disk boot. Add physical drives, floppy devices, legacy mode, connect at power-on and media swap. | M1 | Partial |
| DEV05 | V W4 W7 W10 25 | Explicit single-session Linux USB attachment for eligible devices, pending hardware validation. USB through 3.2, filters, auto-connect, HID, isochronous traffic, sharing and arbitration pending. | M3 | Partial |
| DEV06 | V W4 W7 W12 | Smart cards, Bluetooth workflows, webcams, tablet sensors and host device permissions. Revoke a shared device without stopping the VM. | M3 | Planned |
| DEV07 | V W6 W7 W12 | Serial and parallel ports to devices, files, pipes or sockets, speed and debug settings, generic SCSI and hardware passthrough. Prevent dual ownership. | M3 | Planned |
| DEV08 | V W6 W12 | Sound card models, ALSA and native output, input permission, hotplug and mute. Guest capture respects microphone denial. | M2 | Planned |
| DEV10 | Craft | Experimental VFIO attachment for a pre-bound spare GPU. `gpu-readiness` and the USB & GPU panel report the IOMMU, vfio-pci, each adapter's group, the blocking reason and the manual steps, and never bind a device. A group holding only functions of the GPU's slot is passed whole when all are on vfio-pci. A boot display, a foreign device in the group or an unbound function is refused. Checked with synthetic sysfs trees only. Validate DMA isolation, reset, permission failures and handback on physical hardware. | M3 | Partial |
| DEV09 | V W7 W12 | Toggle the NAT cable and request ejection of a manual installer at runtime. Add guest-safe hotplug, removal, reconnection and pending cold edits. Roll back a rejected change. | M2 | Partial |

## Console and guest integration

| ID | Reference | Behavior and acceptance example | Stage | Status |
| --- | --- | --- | --- | --- |
| VIEW01 | V W4 W6 | [Embedded console](CONSOLE.md) with aspect fit, actual pixels, pan, recenter and full screen. Verify pointer alignment after panning at fractional host scale. On Linux, **Resize guest to window** asks a guest's VirtIO display for the console's size after the window settles. **Settings → Display** and `--display` choose Automatic, Standard VGA or VirtIO per machine for QEMU guests. Verify each choice by the QEMU device of a started guest, and that an untouched library has no `display` key. Verify a Linux guest changes to the requested size, and that a VGA guest or a guest that keeps its size produces a note below the display. Checked with BIOS and UEFI Linux guests. A guest that follows late clears the note. Windows guests on the virtio display are untested. Add automatic resize in desktop guests that need an agent, stretch, exclusive input, color depth and broader high-DPI coverage. | M1 | Partial |
| VIEW02 | V W4 W10 | Multiple displays, multiple VMs per display, resolution layouts, host topology changes and fullscreen toolbar. Recover after unplugging a monitor. | M2 | Planned |
| VIEW03 | V W4 W6 W12 | Configurable GPU, VRAM, 2D and 3D acceleration, Direct3D and OpenGL workload targets and software fallback. Show the effective renderer. | M3 | Planned |
| VIEW04 | V W4 W7 W10 | Click to capture, Ctrl+Alt to release, US keyboard, pointer and guest key combinations including Ctrl+Alt+Del and Ctrl+Alt+F1–F12. Verify release on focus loss. Add layouts, scan codes, remote X, relative input and custom hotkeys. | M1 | Partial |
| VIEW05 | V W4 W6 | Seamless application windows including historical Unity workflows. Launch, switch and close guest apps from the host. | M3 | Planned |
| VIEW06 | V W4 | Save PNGs from the viewer, CLI or MCP while the guest is attached, detached or paused. Show a live preview. Add clipboard, audio/video recording, monitor selection, quality and size limits. Play back a finalized recording. | M2 | Partial |
| GUEST01 | V W3 W11 | Guest tools install, upgrade, start, repair, disable and uninstall. Negotiate versions and present a fallback for unsupported guests. On Linux the machine details and `boxcraft-cli guest-tools UUID` name qemu-guest-agent and spice-vdagent and give copyable install commands chosen from the guest OS label for Debian and Ubuntu, Fedora and RHEL family, Arch, Alpine, openSUSE and Windows via the virtio-win guest tools. Other labels get no commands. BoxCraft ships no tools of its own and does not install or detect them. | M2 | Partial |
| GUEST02 | V W4 W11 | On Linux x86-64, drop one host file of up to 64 MiB on a running disk guest's console, or use `send-file` in the CLI, to copy it to a new guest path through the QEMU guest agent. The guest must run qemu-guest-agent. An existing guest path, an oversized file and a silent agent are refused with a reason. Add guest-to-host transfer, clipboard, text and images, folders, disabled directions, quotas and cancellation. | M2 | Partial |
| GUEST03 | V W4 W10 | On Linux x86-64, save up to 8 host folders per machine, each with a mount tag and read-only unless made writable, and offer them to a disk guest over virtio-9p. Reject unsafe or duplicate tags, duplicate or missing folders and a folder that changed since it was saved. The desktop and CLI show the mount command for a Linux guest, which a test guest ran to read a read-only share and fail to write to it. Nothing mounts automatically. Add automount, guest tools, Windows guests and drive letters, temporary and other-user shares, ownership mapping and other hosts. | M2 | Partial |
| GUEST04 | V W6 W16 | Guest processes, environments, dual-pane host and guest file transfer, directory operations, variables, guest properties, IP discovery and SSH profiles. Expire credentials on disconnect. | M3 | Planned |
| GUEST05 | V W4 | Read QEMU session state, CPU count, RAM allocation, media presence and system disk counters via CLI and MCP. Add guest notifications, tools status, clocks and heartbeat. Mark stale samples after suspend. | M2 | Partial |

## Networking, security and remote management

| ID | Reference | Behavior and acceptance example | Stage | Status |
| --- | --- | --- | --- | --- |
| NET01 | V W8 W12 | A disk guest can use one e1000 adapter with a MAC derived from its machine UUID. Toggle its link without changing the saved mode. Add adapter models, multiple NICs, host changes, promiscuous policy and jumbo frames. | M1 | Partial |
| NET02 | V W8 W13 | Per-machine user-mode NAT with local TCP and UDP mappings (NET08). Test host port conflicts and guest reachability. Add shared NAT, DNS proxy settings, IPv6, source port controls, NetLogon and PXE. | M1 | Partial |
| NET03 | V W8 W13 | Bridging, wired and wireless uplinks, automatic selection and exclusion list. Reconnect after host interface changes. | M2 | Planned |
| NET04 | V W8 W13 | Host-only, internal, custom switches and isolated LAN segments, host adapters and routing. Prove no unintended outside route. | M2 | Planned |
| NET05 | V W8 W13 | Visual network editor with create, rename, remove, reset, import and export, DHCP ranges, DDNS, subnets and reservations. Reject overlapping pools. | M2 | Planned |
| NET06 | V W8 | Per-direction bandwidth, latency and loss simulation, packet capture and inspection. Compare guest throughput and loss with configured values. | M3 | Planned |
| NET07 | V W8 | UDP tunnels, VDE, cloud networks, custom lab topologies, Samba and file sharing on isolated hosts. Restore a saved two-subnet lab. | M4 | Planned |
| NET08 | V W8 W13 | Save up to 32 loopback TCP or UDP rules for NAT. Reject duplicate protocol and host port pairs, preserve inactive rules while disconnected and generate only IPv4 loopback bindings. | M1 | Working |
| SEC01 | V W6 W11 | Full and partial VM encryption, change or remove passphrase, unattended unlock policies and native secret storage. No secrets in inventory or logs. | M3 | Planned |
| SEC02 | V W7 W11 | TPM 2.0 add, remove, reset, clone and migration, firmware signatures and key custody. Validate guest recovery after restore. | M2 | Planned |
| SEC03 | W6 W9 W11 26a | Restricted machines, expiration and policy controls, isolation, saved login cleanup and recognizable credential entries. Deny prohibited commands through all clients. | M3 | Planned |
| REM01 | V W6 W11 | VNC server and client settings, keyboard maps, connection list, RDP-compatible display, remote USB and authentication. Require explicit listen policy. | M3 | Planned |
| REM02 | W9 26a | Connect to ESXi and vCenter, including Arm preview targets. Navigate hosts, clusters, pools, datastores, vApps and VMs and handle certificate changes. | M4 | Planned |
| REM03 | W9 | Create, configure, upload, download, power, view console and monitor remote jobs. Cancel transfer and keep source intact. | M4 | Planned |
| REM04 | W9 | Roles, privileges, users, sessions, privacy and stored exceptions. Clone a role and confirm denied actions stay denied after reconnect. | M4 | Planned |
| REM05 | V W9 | Shared VM service and remote inventory. [SSH provider](REMOTE.md) reports host, inventory and status in the CLI and desktop; disk start and power controls are opt-in on Linux x86-64. The desktop excludes force-off and reset. Verify one trusted connection and reject an untrusted host key. Sharing, cloud profiles and transfer remain planned. | M4 | Partial |
| REM06 | V | Live migration and teleportation. Preflight storage, CPU and device compatibility and abort without losing the source. | M4 | Planned |

## Automation and operations

| ID | Reference | Behavior and acceptance example | Stage | Status |
| --- | --- | --- | --- | --- |
| API01 | Craft | Machine CRUD, host report, check, live launch and appliance preview via CLI. Invalid commands fail with nonzero exit. | M0 | Working |
| API02 | Craft | Bounded read-only JSON-RPC over stdio. Return inventory and host info, reject unknown methods and ignore notifications. | M0 | Working |
| API03 | V W16 | CLI power, snapshots, full clones, link control, installer ejection, named guest keys and PNG capture for disk guests. Complete vmrun and VBoxManage workflows including guest commands, devices, shares, files and variables. Run a lab entirely headless. | M3 | Partial |
| API04 | W17 W18 25 | Startup flags and shortcuts, UI suppression, vmcli device and config operations, dictTool-style preferences and VMX edits. Change one key without dropping unknowns. | M3 | Planned |
| API05 | V W19 | Authenticated local REST service, inventory, hardware, network, port forwarding and encrypted power actions. Verify authorization and bind defaults. | M3 | Planned |
| API06 | Craft | [MCP tools and resources](MCP.md) run locally with library or machine scope (API07). Add authenticated local IPC, control protocol, scoped file roots and per-action grants. Deny ungranted guest and host operations. | M3 | Partial |
| API07 | Craft | Serve a library or one VM over MCP stdio with read-only defaults. Verify both resources and tools respect machine scope. Test independent write, screenshot and named-key grants. Limit input to one running guest. Reject file paths, unconfirmed destructive operations and batches. | M1 | Working |
| OPS01 | W14 W11 | Logs, debug levels, diagnostics, redacted support bundles from desktop and CLI, help and support links. Preview contents before any transfer. | M2 | Planned |
| OPS02 | V W6 | Serial debugging, remote guest debug, tracing, metrics, activity overview, performance tuning and troubleshooting mode. Remove debug endpoints on stop. | M3 | Planned |
| OPS03 | W15 | Container engine lifecycle, registry authentication, pull, build, push, inspect, run, exec, logs, networking, storage and cleanup. Run an isolated local image. | M4 | Planned |
| OPS04 | W15 | Kubernetes clusters with container nodes, contexts, resource limits and cleanup. Create a multi-node cluster and remove only its own resources. | M4 | Planned |
| OPS05 | V | Extension management, headless service, SDK and event subscriptions. Inspect permissions, update an extension and revoke it. | M4 | Planned |

## Maintaining breadth

At each reference release compare the guide index, CLI help and release notes with this ledger. Attach new options to an ID, capture defaults and platform conditions, and record a regression case before marking them working. Track removed workflows separately from current vendor support. Chapter coverage checks are a reminder to review the source, never a numerical percentage of parity.
