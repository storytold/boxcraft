# BoxCraft product specification

**One library for the virtual machines on your computer.** BoxCraft is an experimental Rust desktop alternative to Oracle VirtualBox. Use the virtualization your computer already has. Keep the controls, diagnostics and files understandable when you switch hosts.

A possible launch line once the boot path ships across hosts is **“Your machine already knows how to virtualize. Give it a better window.”** For now describe exactly which host and guest combinations work. BoxCraft is independent of Oracle and Broadcom.

## The experiment

Can one Craft desktop application make an OS test as easy as choosing an ISO, while keeping the controls needed for a multi-machine development lab? The Linux x86-64 experiment now covers two paths. Try media in a disposable guest, or create a private virtual disk, install a system and reconnect after closing the manager. No account, network connection, imported driver or privileged GUI should be required to use the library. [Other host providers](HOSTS.md) have separate capabilities and validation requirements.

VirtualBox sets the interaction baseline. A left-hand inventory controls a detail view, settings are grouped by hardware, and a selected machine leads to its console, snapshots and logs. VMware Workstation Pro sets the breadth of scope. **All Workstation Pro capabilities are in scope**, including less visible CLI, remote, device, developer, administration and older workflows. Each documented behavior inherits scope even before it has a separate row. Use [the feature matrix](FEATURES.md) for the testable work breakdown and [the roadmap](../ROADMAP.md) for sequencing.

### Who it serves

| Person | Task | Success |
| --- | --- | --- |
| First-time user | Try a Linux distribution from a downloaded ISO | The user knows what will run, which resources it will use and what survives closing it. |
| Developer | Keep Windows and Linux environments side by side | Create once, start from the GUI or CLI, snapshot before changes and restore a known state. |
| Lab owner | Model a client, router and server on two isolated networks | Share a reproducible topology, start in order, observe traffic and roll back together. |
| Administrator | Move an appliance between a laptop and a managed host | See hardware, policy and format incompatibilities before transferring data. Verify the copy and retain the source. |

## Workflows and acceptance

1. **First run.** With no library, show an empty inventory with entry points for creation and the ISO catalog. Report the host OS, architecture and the actual backend state. A user without KVM access can still manage definitions. The explicit host check creates and releases a disposable empty VM where supported. It never boots a guest.
2. **Define a machine.** Choose an ISO and review the suggested OS and resources, or start without media. Default to 1 CPU, 2 GiB RAM and 30 GiB disk for unknown media. Use editable profiles for recognized installers. Show the evidence behind the suggestion and keep manual choices available. Default to Disconnected. Reject invalid names, duplicate names and invalid sizes before writing. Saving a definition allocates no guest disk.
3. **Work across interfaces.** Create in the desktop, list in the CLI, change CPU count by UUID, reload the desktop and see the change. A simultaneous edit must return a conflict. The old selection and the unsaved form stay available after a failed write. Removing a definition requires confirmation in the desktop and never deletes media.
4. **Try a live ISO.** Choose a trusted ISO locally or from the [catalog](CATALOG.md). On Linux x86-64, start a BIOS or UEFI guest with KVM, the selected CPU and memory, a read-only optical drive, no writable virtual disks and no virtual NIC. Show these differences from the definition before launch. A missing accelerator or runtime must give an actionable error. Returning to the manager keeps the guest alive. Confirming power-off discards the session.
5. **Inspect an appliance.** For OVF and descriptor-first OVA, report system names and disk and network counts without dereferencing files, writing anything or trusting credentials. For full import, build a reviewable plan of conversions, required devices and warnings. Refuse partial execution if required hardware or integrity checks fail.
6. **[Install an OS](GUIDED-SETUP.md).** Review the boot profile, capacity, destination and network. Choose a blank disk, manual installation or a guided recipe. Each recipe verifies one full pinned image (Ubuntu Server 24.04.5, Debian 13.8 netinst, Fedora Server 45 DVD, Rocky Linux 10.3 minimal or AlmaLinux 10.3 minimal for amd64, and FreeBSD 15.2 and 15.1 amd64 disc1 so far), collects a guest account and runs offline on a fresh BIOS disk. A distribution with no offline installer (Arch Linux 2026.12.01 so far) may have a recipe marked online: it states that packages are downloaded and not pinned, needs explicit agreement, and gets NAT without port forwards for the install only. A failed image check must leave the machine diskless. Allow cancellation during preparation and preserve any disk already created. Require separate review before a manual installer can overwrite an existing disk.
7. **Reconnect and boot from disk.** Leave an installation running, reopen the same library and return to the guest without a second launch. For a manual install, request optical ejection and check the result. After the installer shuts down, start from disk and verify login and a persistent guest file. Keep completion signals, power state and successful login distinct.
8. **[Protect a guest](STORAGE.md).** With a BIOS machine powered off, save a disk snapshot, modify a guest marker, restore and verify the marker. Warn about lost disk changes before restoring. Make an independent full clone with new identities and no inherited listeners. Verify that modifying the copy leaves the original intact. Future work includes choosing a storage location, fixed allocation and saving live RAM and devices.
9. **Reach a guest service.** Opt into NAT for a disk guest. Save TCP and UDP rules, boot the guest and verify that the host can reach the service over IPv4 loopback. Reject conflicting rules. Check that a disconnected boot keeps the preferences without opening the ports. A live cable toggle must leave the saved configuration unchanged.
10. **Automate a local lab.** Use the CLI for repeatable guest operations. The read-only RPC interface reports host and inventory information. A separate [MCP server](MCP.md) exposes tools and resources for one library. With default permissions, attempts to read a screen or write a disk must fail. Test independent grants for viewing a guest, sending a named key and changing a VM. Require an explicit UUID to enable input.
11. **Migrate.** A user can inspect a foreign machine on a host with no matching accelerator. Surface unsupported architecture, encryption, firmware, controllers, saved state and network mappings before making copies. Keep originals unchanged, assign new identities for copies and retain identities for moves.

## Interaction contract

- **Manager.** Search by name or OS. Keep a single visible selection, a clear empty state and separate host diagnostics. Reload definitions explicitly and refresh background guest status automatically. Offer the relevant primary action for the selected guest, including Start live ISO, Start from disk or Reconnect. Disable conflicting actions during edits.
- **Settings.** Stable sections for general, system, display, storage, audio, networking, ports, guest integration and protection. Start with sensible defaults. Explain which changes need a restart. Validate cross-field constraints before creating host objects.
- **Console.** Keep [input ownership and release instructions](CONSOLE.md) visible outside the guest image. Click to enter and hold Ctrl+Alt to release. Provide guest key sequences, fit and actual-size views, pan, full screen, PNG capture and device controls. Pause disables guest input while keeping Resume accessible. Distinguish an ACPI request from confirmed reset or power loss. On close, a disk guest offers Keep running and a live guest warns about discarded work. Other providers use [native windows](HOSTS.md). Later support tabs, independent display windows and seamless guest applications. Never silently enable clipboard, microphone, USB, host folders or networking.
- **Tools.** Media and network managers, snapshots, recording, activity, jobs, logs, appliance exchange, remote hosts and preferences are reusable views of the same engine. Show progress, cancellation boundaries, affected files and retry or recovery options.
- **Access.** Keyboard navigation and visible focus, screen-reader labels and state, text plus icons for status, scalable type, localization, high contrast and reduced motion are acceptance criteria for release. Use suite appearance and vocabulary. Do not copy vendor UI assets, text or brand marks.

## What counts as parity

A developer can repeat each matrix test with an owned or redistributable fixture on a recorded host, backend, guest, architecture and version. A feature needs a successful round trip, a failure case with recovery, an accessible GUI where relevant and headless coverage for operations that do not inherently require a window. Record platform gaps at the feature level. A limitation of one platform does not remove a requirement. Never report guest support from a configuration field, a device node or a successful empty VM check.

The experiment uses clean-room behavior specifications, published file and protocol documentation, native APIs and separately installed host tools. Reproduce the useful workflow, including extension-dependent and historical capabilities. Vendor binaries, license checks, private services and guest tools are not redistributed. Describe external requirements accurately and choose independent implementations or authorized integrations.

## Open decisions before the persistent release

- Compare a managed libvirt connection and a directly supervised QEMU process on lifecycle recovery, install friction, console integration and permission scope. Measure before standardizing the Linux provider.
- Test Hyper-V managed VMs and Windows Hypervisor Platform separately, including Windows editions and VBS configurations. Decide which handles the standard Windows workflow.
- Prototype Linux on Apple silicon using Virtualization.framework. Measure feature gaps before funding a lower-level Hypervisor.framework device model.
- Qualify standalone QCOW2 with BIOS and private OVMF variables for release after testing crash recovery, conversion and license provenance. Preserve the capability to read existing libraries across upgrades.