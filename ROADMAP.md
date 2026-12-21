# BoxCraft roadmap

The [feature matrix](docs/FEATURES.md) tracks scope. A milestone is complete only when its acceptance tests run on the named hardware. Sequence by what a user can finish.

| Milestone | User outcome | Exit demonstration |
| --- | --- | --- |
| M0 · experiment | Plan a VM, save a definition and try a trusted ISO. | Create in the Craft UI, verify via CLI, reopen with the same ID, and boot read-only x86 live media on Linux KVM. Show a useful diagnostic when KVM is missing. |
| M1 · first installed guest | Guided setup takes Ubuntu Server from ISO to login. | On a clean Linux x86-64 host, create a private disk, install unattended, reconnect after manager restart, eject, reboot and confirm a persistent guest marker. Also complete a manual install. |
| M2 · everyday workstation | Run persistent desktops on native providers and move a lab between hosts. | Test Windows 11 and Linux guest setup, macOS Arm guests where supported, console, networking, snapshots, clones, guest tools and appliance exchange. Publish supported combinations and losses. |
| M3 · advanced labs | Operate, protect and automate several interacting machines. | Exercise network shaping, specialist peripherals, accelerated rendering, protected VMs, recordings, background jobs, guest automation and API access. |
| M4 · connected environments | Move workloads across managed hosts, clouds and local clusters. | Test remote inventory and roles, transfers, cloud workflows, shared services, physical migration, containers and Kubernetes. Repeat the reference audit including historical workflows. |

## M1 progress and release checks

On a Linux x86-64 development host we installed Ubuntu Server 24.04.5 automatically and 32-bit Alpine 3.25.1 manually. Both accepted a login from disk and retained a marker across a cold boot. We restored the Alpine marker from a snapshot, booted an independent clone and delivered a TCP message from a host loopback port to the guest. Closing the manager with Keep running and reconnecting preserved a paused guest. These runs are development evidence. The clean-host and interruption cases below remain release checks.

M1 is in progress on Linux x86-64. Begin each item with the negative test. Land a runnable operation in the shared engine and expose it through the CLI before adding the desktop action. Record the fixture, version and actual outcome against the matrix ID.

| Area | Available in the experiment | Release check |
| --- | --- | --- |
| Installer review · VM01, VM02, VM11 | [Catalog](docs/CATALOG.md), ISO and boot catalog hints, editable defaults and distinct blank, manual and guided choices. | Reject a renamed unsupported image before allocating a disk. Preserve explicit overrides while switching installers. |
| [Guided setup](docs/GUIDED-SETUP.md) · VM02 | A recipe per verified image, among them Ubuntu Server 24.04.5 amd64 with a private NoCloud seed, Debian 13.8 amd64 netinst with a preseeded initrd, and Fedora Server 45, Rocky Linux 10.3 minimal and AlmaLinux 10.3 minimal with a kickstart in the initrd. Guest account review, offline launch, cancellable preparation and completion marker. | Reconnect during setup. Verify the account at first login after booting from disk, inspect temporary file cleanup and repeat with interrupted preparation and installation. |
| [Disk ownership](docs/STORAGE.md) · DISK01, DISK03, DISK07 | Version 2 inventory, standalone sparse QCOW2, free-space checks, exclusive leases and recovery of a published disk. | Interrupt each commit boundary. Verify the original data and a recoverable inventory. Add durable job recovery and exercise low-space failures. |
| Guest lifecycle · RUN02, RUN06, RUN07, DEV03, DEV04 | Managed QEMU, BIOS or private UEFI variables, one-time optical boot, ejection and reconnect. | Terminate just the manager, reopen the guest and verify one surviving VM. Compare direct QEMU with libvirt on the same fixture. |
| [Guest controls](docs/CONSOLE.md) · LIB04, VIEW01, VIEW04, VIEW06 | Preview, capture and release, key sequences, fit or actual size, pan, full screen, pause, power and PNG capture. | Exercise input, focus loss, device changes and pointer alignment across installer resolution changes and reconnects. |
| Network · NET01, NET02, NET08 | Optional NAT, live cable controls and saved TCP or UDP rules on IPv4 loopback. | Reach a real guest service. Test an occupied port, an offline boot and absence of externally reachable listeners. |
| Recovery and copies · LIB05, SNAP04, SNAP05 | Powered-off BIOS disk snapshots and independent full clones, including UEFI variable copies. | Restore a guest marker, boot the clone and check disk independence, new identities and cleared forwarding rules. |
| Desktop workflow · LIB02, VM01 | Review the target, start a job, report preparation progress, cancel or reconnect. | Save repeatable desktop evidence of a complete guided install, a manual install and a failure after allocation. |
| [Local automation](docs/MCP.md) · API02, API07 | Read-only RPC and a separate stdio MCP server with independent write and screenshot grants. | Verify that changing grants requires a new client session and a running guest survives that change. Exercise denied calls alongside power and capture. |

On a Linux KVM test host, use [the live boot script](scripts/smoke-live.sh), [disk lifecycle script](scripts/smoke-disk.sh) and [MCP script](scripts/smoke-mcp.py) with disposable fixtures. The disk and MCP tests supply a boot sector and check a restored marker. Completing an OS installation and signing in remain separate release checks.

Later milestones retain all unmapped Workstation Pro behavior. Re-prioritization changes the delivery order, never the parity target.
