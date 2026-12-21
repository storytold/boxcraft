# Architecture

## Current workspace

Follow the workspace, command and dependency boundaries used by [CADCraft](https://github.com/storytold/cadcraft), [DeckCraft](https://github.com/storytold/deckcraft) and [StencilCraft](https://github.com/storytold/stencilcraft). BoxCraft owns its domain. A native Rust manager can use a system-installed virtual machine monitor for firmware, virtual devices and a console. That keeps an early release small enough to test against real guests.

| Package | Boundary | Inputs and outputs |
| --- | --- | --- |
| boxcraft-model | L0, no filesystem or host calls | Definitions, machine and disk identities, forwarding rules and library invariants |
| boxcraft-host | L1, native adapter | Accelerator probes, device inventory, live launch, managed QEMU, QMP and RFB |
| boxcraft-io | L1, persistence and formats | Atomic inventory, disk leases, qemu-img, downloads, ISO and appliance readers, private installer staging |
| boxcraft-engine | L2, common operations | Manager, setup plans, disk operations, network preferences, installation, guest lifecycle and capture |
| boxcraft-mcp | L3, automation | MCP tool schemas, resources, grants and bounded stdio via craft-mcp-server |
| boxcraft-cli | L3, headless client | Commands, JSON, read-only JSON-RPC and the MCP server entry point |
| boxcraft-ui-egui | L4, desktop interaction | Manager, settings, catalog, install review, worker jobs, snapshots, forwarding and guest controls |
| boxcraft | L5, app entry | Native window, library and optional setup media |
| xtask | Build tooling | Layer rules and scope ledger checks |

All packages forbid unsafe code. Native calls cross dependency APIs. The UI never builds a hypervisor command. Keep the headless dependency tree free of UI toolkits. `cargo xtask layers` uses craft-xtask to enforce those boundaries and permits the CLI to invoke the MCP adapter at the same layer.

## Native execution

| Host | Today | Intended provider boundary |
| --- | --- | --- |
| Linux x86-64 | [KVM](https://docs.kernel.org/virt/kvm/api.html) API check, empty VM probe, live and persistent QEMU guests | KVM provides CPU virtualization. [QEMU](https://www.qemu.org/docs/master/system/invocation.html) supplies the machine model, devices and display transport. Compare libvirt with the direct QEMU implementation for resource management, access control and reconnect. |
| Linux arm64 | KVM probe and empty VM check implemented, untested here | Probe GIC, IPA limits, guest firmware and supported device profiles before enabling a native Arm boot path. |
| Windows | Live ISOs in QEMU with the Windows Hypervisor Platform when both are present, drawn in the desktop's own console or run headless by the CLI. Hyper-V probe, live ISO fallback and managed VHDX disks in a temporary VM, drawn in the same console | [Hyper-V management](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/powershell) for managed VMs and switches. [Windows Hypervisor Platform](https://learn.microsoft.com/en-us/virtualization/api/hypervisor-platform/hypervisor-platform) for a separate process-owned machine model where useful. Report the actual mode. |
| macOS | Swift provider with verified native Arm64 boot, persistent RAW disk and per-machine EFI variables | Prefer [Virtualization.framework](https://developer.apple.com/documentation/virtualization) for supported configurations. Evaluate [Hypervisor.framework](https://developer.apple.com/documentation/hypervisor) when a lower-level VMM is justified. Verify entitlements, architecture and restore-image eligibility. |
| FreeBSD | Planned status only | Evaluate bhyve and the platform device APIs. Keep unsupported-host diagnostics explicit. |

Linux host discovery checks KVM API 12. The separate check command creates an empty VM and releases its descriptor. Both Linux launch paths use Q35 for x86-64 or a legacy PC with long mode masked for x86. The 32-bit profile requires BIOS. UEFI uses one firmware lookup in the model crate for live sessions and managed disks, and a managed disk gets a private writable variables file. See [host setup and limitations](HOSTS.md).

### Session ownership and display

| Mode | Owner and lifetime | Input, display and control |
| --- | --- | --- |
| Live ISO | The client starts QEMU with read-only optical media, no disk and no virtual NIC. Returning to the manager retains the session. Closing the embedded session ends it. A CLI live guest is a child of the CLI and stops with it. | QEMU runs with `-display none` and never opens a window. The live CLI attaches no console and gives its guest the managed display and QMP sockets in a private `UUID.live` folder, so the desktop can reconnect and `capture`, `send-key` and `power` work. The desktop starts its own child paused, negotiates QMP over stdio and RFB over a private Unix socket, then resumes it. On Windows QMP is a second socket, because QEMU for Windows misreads QMP from a pipe. The folder's access list allows only the user, and a job object ends QEMU with the desktop or CLI that owns it. |
| Managed disk | QEMU runs in the background with its own image lock. Detaching a viewer or exiting the CLI leaves the guest running. Manual installation requests one optical boot before returning to disk priority. | Private Unix sockets serve a single attached viewer, a QMP event monitor, a separate QMP command channel and a virtio-serial guest agent channel used to send and fetch a file, read guest information and, from the CLI only, run a guest command. Status and power requests can run while the desktop owns the display. A machine started with two monitors has a second private display socket, `display2`, which the same console reads to show one monitor at a time. |

The Linux machine directory holds `runtime.json` and `qemu.pid`. Reconnect checks the machine UUID, an invocation-specific token in the process arguments and QMP's reported name. The viewer reads the current state before accepting input. Dropping the viewer releases its lease. Read-only CLI and MCP captures use a separate shared RFB connection, so the interactive console keeps its lease. A paused VM keeps its disk open and its RAM resident.

The [embedded viewer](CONSOLE.md) receives raw RFB 3.8 rectangles and DesktopSize updates. It bounds the canvas to 8,192 pixels per dimension and 16,777,216 pixels in total. The display worker replaces the last frame, and the UI maps pointer events through the same fitted or panned rectangle used to draw it. QEMU's pointer type extension says whether the guest takes positions or movement only. Movement goes through QMP `input-send-event`, with the pointer held by the Craft pointer hold. Menu actions, focus changes and Ctrl+Alt release held input. PNG captures use the guest frame directly. Neither QMP nor BoxCraft's own RFB connection opens a TCP listener.

The one TCP listener a guest's display can have is the opt-in remote display (REM01), for disk guests on Linux only. Every disk boot creates a second VNC display with `-vnc none,id=remote,password=on`: it listens nowhere and refuses every sign-in until a password is set. Guided installs and live sessions do not have it. Turning the remote display on sends the password with QMP `set_password` and then the address with `display-update`, both over the private command socket. The saved setting holds a port from 1024 up and, when it is not 127.0.0.1, an IP address, and the password is never stored. QEMU's `display-update` names no display and acts on the one created first, so the remote display comes first on the command line. Before each change BoxCraft checks with `query-vnc-servers` that this display is the password-protected one, and afterwards that it listens only where asked and that the console display still has only its Unix socket. Otherwise it closes the listener and reports the failure. QEMU has no command that drops a VNC client, so closing the listener, or opening it again with a new password, first replaces the password with a random one and signs in once as an exclusive client, which makes QEMU drop the others. The overview and the console status line show the address QEMU reports, not the saved setting.

The engine samples [QMP block statistics](https://www.qemu.org/docs/master/interop/qemu-qmp-ref.html#command-query-blockstats) for the system node only. The guest activity response includes cumulative byte counts, memory allocation, vCPU count, state, NAT adapter presence and whether removable media is inserted. Counters restart at process launch. They exclude optical media and firmware. A session started with `config.balloon` has a virtio balloon: the sample then adds what the balloon leaves the guest and the available memory its driver reports, and the engine's memory target request sends QMP `balloon` on the command channel within a quarter of the configured size, 256 MiB at least, and all of it. Before any managed start the host refuses a guest larger than `MemAvailable` unless `config.overcommit` is set. Neither raw block paths nor host thread IDs enter the activity response.

## Inventory v2

The default file is `library.boxcraft.json` in the user's local data directory from `ProjectDirs("ai", "storyteller", "BoxCraft")`. Both clients accept `--library PATH`. Use a private, trusted local directory. A missing file opens an empty inventory. An invalid document, unknown version or unknown field fails closed.

```json
{
  "version": 2,
  "library": {
    "machines": [{
      "id": "75aba790-1d19-42f9-ae20-da92bc59fd15",
      "config": {
        "name": "QA desktop",
        "guest": "Fedora",
        "cpus": 2,
        "memory_mib": 4096,
        "disk_gib": 40,
        "network": "nat",
        "architecture": "x86_64",
        "firmware": "bios"
      },
      "disk": {
        "id": "e891432b-7319-4e9e-855c-3e1807b18d74",
        "gib": 40,
        "architecture": "x86_64",
        "firmware": "bios"
      },
      "forwards": [{"protocol": "tcp", "host_port": 2222, "guest_port": 22}]
    }]
  }
}
```

This example describes an already allocated guest. A new definition omits `disk`, empty `forwards` and empty `shares`. `config.clipboard` appears only when `to_guest` or `to_host` is allowed. `config.display` is `vga` or `virtio` and is omitted while Automatic, so a library that never changed it still opens in builds that predate the setting. `config.tpm` is `true` or absent for the same reason, and so are `config.sound`, `config.balloon` and `config.overcommit`. `config.network_delay_ms` is omitted while 0. `config.monitors` is `2` or absent. `config.serial` is `log` or `socket` and is omitted while off. `config.processor` holds `sockets`, `nested` and `model` (`baseline`) for QEMU guests, each omitted while unset and the whole object omitted while untouched, which keeps the earlier `-cpu host -smp N` arguments. `config.notes`, `config.group` and `config.favorite` organize the list and are omitted while empty or false, as is the machine's `created` time in seconds since the Unix epoch, so a library that never used them stays byte-identical. Changing only those three needs no disk lease. A share holds a mount tag, a resolved host folder and `read_only`, which defaults to true when absent. Version 1 libraries without disks upgrade on the next successful save. `data_disks` lists the ID and capacity of each extra Linux disk and is omitted while empty, so a library without one stays byte-identical. Media paths, passwords and running state stay outside the inventory. On Linux x86-64 the disc a user keeps in a machine's optical drive is host-local state in a sibling `library.boxcraft.json.media.json`, written under the inventory lock. It maps machine IDs to absolute ISO paths, is never required to open the library and does not travel with it. The engine checks that the file is still a regular `.iso` before each start. The time of each machine's last start is host-local too: it changes on every boot and describes this computer, so it lives in `library.boxcraft.json.starts.json` as a map from machine ID to Unix seconds. That file is written without the inventory lock, dropped entries are harmless, and an unreadable one reads as empty. Allocation resolves firmware and architecture and fixes both values on the machine and disk. The two capacities must match and change only together when a disk grows. Machine IDs and disk IDs must each be unique and non-nil. Names are unique after lowercasing. Limit labels to 80 characters and the document to 2 MiB and 1,024 machines.

`config.autostart` and `config.keep_running_on_close` are `true` or absent, and `config.clock` is `local` or absent while UTC, which adds no QEMU argument. Changing only the first two needs no disk lease.

Apply a change to a copy, validate, lock a stable sibling `.lock` file, reread and compare with the original inventory, then replace via craft-atomic. Keep the lock file in place. Reload after conflicts or I/O failures, including an uncertain final flush. This scheme coordinates BoxCraft writers on a local filesystem. It cannot serialize arbitrary external editors.

Advanced users can edit one machine's entry without opening the file. `boxcraft-cli config UUID` and the desktop's **Edit configuration** show the entry as JSON, and `config UUID --set FILE` or **Save** replaces `config` and `forwards` through the same validation and stale-writer check. The `id`, `disk`, `created` and `shares` entries must stay as shown, and the machine must be stopped. On Linux x86-64, `config UUID --qemu` and the same desktop page preview the QEMU arguments for a start from disk. The preview launches nothing, and it leaves out installer media, passthrough devices and the per-start session token.

### Storage transactions

1. Under the inventory lock, check free space and create a private staging directory beside the destination. Create a sparse standalone QCOW2 v3, any UEFI variables and `spec.json`. Flush and publish the directory with a no-replace rename before committing the inventory.
   On Windows, Hyper-V creates a dynamic VHDX inside a newly created machine directory, followed by `hyperv-disk.json`. A failed step removes only what that call created.
   Each engine's identity file marks its disks, so a lease goes to the code of the [engine that owns the disk](STORAGE.md#which-engine-a-disk-belongs-to). The QCOW2 code is one module for Linux, macOS and Windows, with the calls that differ (ownership checks, no-replace rename, free space, sparse copies) in `storage/os.rs`.
2. An interrupted allocation may leave a complete directory beside a diskless definition. Explicit recovery validates the matching machine, disk profile, firmware and image. Removing a definition keeps the files. See [storage and recovery](STORAGE.md).
3. Before boot, edits or offline operations, exclusively lock `spec.json`, inspect the image without bypassing QEMU locks and recheck the inventory. QEMU holds its own image lock after startup. Reject backing files, external data, conflicting owners and unexpected snapshots.
4. Powered-off BIOS snapshots use internal disk checkpoints. A running BIOS guest saves and loads the same checkpoints with memory and device state through QMP snapshot jobs on its command channel, and a failed load powers the guest off. A machine that opted in gets one more checkpoint before each start from disk, while the disk is still offline; the same edit prunes the oldest automatically named ones, and a failure is logged and never stops the start. No process takes snapshots on a timer. Full clones convert the current sectors into a new standalone image and compare the result before registration. They get separate firmware variables where applicable, new identities, empty forwarding rules and no shared folders. TPM state is never copied: a clone that keeps the TPM setting starts with an empty TPM. Guest accounts and keys still exist in the copied sectors.
   On Windows a snapshot is a whole copy of the VHDX beside it and a clone is a whole copy in a new directory. Each is staged, flushed and compared with its source under the `hyperv-disk.json` lock before a rename publishes it.
5. A data disk is an empty standalone QCOW2 named `data-<disk-uuid>.qcow2` beside the system disk. Under the machine's `spec.json` lease and the inventory lock it is created as a private staging file, inspected and published with a no-replace rename before the inventory commit. A failed commit removes the new image. Every lease inspects each registered data disk like the system disk and fails closed when one is missing, resized, backed or has snapshots. QEMU attaches them after the system disk with its own image locks. Removal commits the inventory first and then deletes the file. Snapshots, clones and appliance export cover one disk, so they refuse a machine with data disks. Trash moves the whole directory.
6. Growing a powered-off disk without snapshots resizes and checks a private copy. It then replaces `spec.json` with the new capacity, replaces the image and commits the inventory, in that order. Between those steps the inventory disagrees with `spec.json`, so every other lease fails closed until the same request is repeated. A disk never shrinks.
7. A system disk may be LUKS-encrypted QCOW2. The image header is the only record: the inventory and `spec.json` do not change, so an untouched library stays byte-identical. Every lease reads the header, and only a start and the encryption edit accept a passphrase. qemu-img and QEMU read it from standard input through a secret object. Encrypting or decrypting converts into a private file beside the image, compares guest-visible sectors, checks it and renames it over the image under the `spec.json` lease. A passphrase change edits keyslots on a private copy published the same way. Snapshots, clones, resize, exports and data disks are refused for an encrypted disk. See [encrypt a disk](STORAGE.md#encrypt-a-disk).

### TPM state

With `config.tpm` set, a Linux disk boot starts [swtpm](https://github.com/stefanberger/swtpm) in the machine folder before QEMU and attaches a `tpm-tis` device through QEMU's TPM emulator backend. swtpm must be on PATH, and start fails with that reason when it is not. Its state lives in the private `tpm` folder beside the disk, created on first use and locked by swtpm. The only channel is the Unix socket `tpm.sock` in the same folder. QEMU passes the data channel over it, and swtpm exits when QEMU closes it, including after a failed QEMU start. Guided setup and live ISO runs get no TPM.

The disk, firmware variables and TPM state form one consistency group, and only some operations carry all of it. Moving a machine to Trash moves the folder, so the state goes along. A clone copies disk sectors only and starts with an empty TPM. Snapshots, disk export and appliance export cannot include the state, so the engine refuses them while the TPM is on, and an automatic snapshot before a start is skipped with a line in the troubleshooting log. Turning it off leaves the `tpm` folder untouched and unused, and turning it on again reuses it. Nothing resets or deletes the state. Other hosts keep the saved setting and refuse to start the machine.

### Network boundaries

Disconnected is the default. Disk boots can opt into one e1000 adapter with a machine-derived MAC and QEMU user-mode NAT. Each of up to 32 TCP or UDP mappings binds to `127.0.0.1` on host port 1024 or higher. Reject duplicate protocol and host port pairs. A runtime cable request changes link state for that session. Saving Disconnected retains inactive rules. Host-only is the same adapter and stack with `restrict=on`, which keeps DHCP and the loopback mappings and drops everything the guest sends beyond the virtual subnet. Internal replaces the stack with a QEMU socket netdev on a multicast group joined on `127.0.0.1` only. The group and port derive from the path of the library's machine folder, so the Internal guests of one library share one segment and separate libraries stay apart. There is no switch process, DHCP server or host address on that segment, and saved mappings stay inactive. Both are Linux only. A saved `network_delay_ms` of 1 to 1000 adds one QEMU `filter-buffer` object named `delay0` to the adapter of a disk boot in any of the three modes: it holds packets in both directions and releases them together each interval. The CLI replaces it on a running guest with QMP `object-del` and `object-add` for that session only. It is created with `position=head`. QEMU passes packets from the guest through a netdev's filters from the tail to the head and packets to the guest from the head to the tail, so any filter added without a position, such as a capture, sits on the guest's side and sees packets when the guest sends and receives them, whichever was added first. A filter placed at the head instead sees them without the delay. QEMU offers no rate limit or loss filter, so there is none. Bridged remains intent and blocks ordinary disk launch, because it needs a host bridge and a privileged helper. Live ISO runs and guided installation omit the virtual NIC regardless of saved preferences. A recipe marked online is the exception: after explicit consent its install gets the same NAT adapter with no port forwards, also regardless of saved preferences. On Windows, NAT attaches one adapter with the same derived MAC to Hyper-V's existing Default Switch and never alters host networking. Forwarding rules stay saved and inactive there, and the cable request reaches only a guest in the desktop console.

A traffic capture adds a QEMU `filter-dump` object to a running Linux disk guest's netdev over QMP and removes it again. QEMU writes classic pcap to a FIFO in the machine folder's `captures` folder and a detached `head` copies at most 256 MiB into a file beside it, because filter-dump has no size limit of its own. The FIFO exists while the helper copies, which is how clients tell that a capture is recording. The engine names the file; no caller supplies a path, and MCP and the remote provider have no capture operation.

### Shared folders

A Linux disk boot passes each saved share to QEMU as a virtio-9p export with `security_model=none` and `readonly=on` unless the share is writable. No helper daemon or elevated privilege is involved, so virtiofs is out of scope for now. The engine resolves links when saving. Launch refuses a folder that no longer resolves to itself. Guided installation and live ISO runs receive no exports. The guest mounts a share itself, and BoxCraft only prints the command. On Apple silicon a disk boot hands the same list to the Swift helper as `BOXCRAFT_SHARE_n` variables after the same check, and the helper adds one Virtualization framework virtiofs device per folder, each a single shared directory with the framework's read-only flag unless the share is writable.

## Protocols and formats

- `boxcraft-cli rpc` accepts newline-delimited JSON-RPC 2.0 from its parent. `machine.list` reloads the library and `host.info` probes host availability. Omit params or send an empty array or object. No writes, dynamic path arguments, shell execution or network listener. Limit each line to 65,536 bytes and batches to four items. Oversized lines receive an error and close the session.
- [`boxcraft-cli mcp`](MCP.md) exposes the selected library and bundled installer catalog over stdio. The server accepts one request per line up to 64 KiB. Capture, named keys and writes require independent launch flags. Input requires a single-machine scope and a running guest. The launcher can limit grants and inventory results to one UUID with `--machine`. No tool accepts arbitrary host paths, credentials, media attachments or passthrough requests.
- [`boxcraft-cli rest`](REST.md) is the one component that opens a TCP listener of its own, and only when the user runs it. It binds 127.0.0.1, requires a bearer token read from a private file, refuses a foreign `Host` and any `Origin`, reads at most 8 KiB of headers and 4 KiB of body within 10 seconds and serves at most eight connections. Its routes call the MCP crate's tools with the same scope and write grant, so there is one grant model. The HTTP code lives in the CLI, outside the desktop binary. No TLS, no other bind address and no route that takes a host path.
- `plan` reads bounded ISO volume and El Torito boot data and falls back to the filename for OS suggestions. An image hint never authorizes provisioning.
- `inspect` reads up to 4 MiB plus one TAR header. For OVA the first member must be a regular OVF descriptor inside that prefix. Canonicalize OVF namespaces, reject DTDs, limit XML depth, nodes and attributes. Never extract, follow references or assert archive integrity. Full import requires separate manifest verification, path containment, disk-chain validation, quota checks and an explicit conversion plan.
- `import-vmware` reads at most 1 MiB of a `.vmx` file as `key = "value"` lines, refuses duplicate keys and names the disk only by a plain file name in the same folder. The disk's own descriptor is read to explain a refusal; the sparse VMDK decoder still validates every disk it copies.

## Guided installation

[Recipes](GUIDED-SETUP.md#add-a-recipe) live one per file in `crates/io/src/guided/`. Each pins one catalog ISO by ID and SHA-256 and states its minimum hardware, installer kernel, initrd, command line and a staging function. The file size picks a candidate recipe for the review; only the digest authorizes it. The shared code validates the account and host on a diskless x86-64 BIOS definition, copies the source into a private directory under `/var/tmp`, checks size and SHA-256 and extracts the installer kernel and initrd with xorriso. OpenSSL reads the password over stdin. The recipe writes the password hash under `/dev/shm`, as a NoCloud seed disc for Ubuntu Server 24.04.5, as a preseed file appended to the initrd for Debian 13.8, or as a kickstart file appended to the initrd for Fedora Server 45, Rocky Linux 10.3 and AlmaLinux 10.3. The Arch Linux 2026.12.01 live ISO gets a setup script on a NoCloud seed disc. FreeBSD has no kernel to boot directly: its recipe adds a secret-free `/etc/installerconfig` to the staged disc copy, boots that disc and keeps the hash on a seed disc. The engine allocates the disk only after preparation.

The installer runs offline with read-only source and seed drives. A recipe whose distribution has no offline installer sets `online` to the one server it downloads from; the engine refuses it without the caller's consent flag, and the host then adds NAT without forwards for that run. Only the installer image is pinned in that case, never the installed packages. Every recipe ends by writing one marker line to the serial port and powering off. The client removes the staging directories on normal return from launch or preparation failure. A serial marker and observed process exit inform the setup status. First login and cleanup after abrupt client termination require separate checks. Failed installations keep their disk, and retries cannot silently repartition it.

## Longer-term design

Separate a portable **definition**, a host-specific **plan** and a leased **session**. A provider should report capability, limit, provenance and reason for each requested feature. Preflight the plan against host architecture, firmware, memory, free space, network grants, file ownership, secrets and device support. Show differences and require review after relevant changes. Use native management APIs or a supervised process with structured control. Never concatenate user-supplied shell text.

Keep the UI unprivileged. A future local service owns running sessions and performs narrow operations through authenticated IPC. Separate privileged network and device helpers by capability. Bind actions to machine ID, revision, caller and allowed operation. Check authorization again at execution time. Guest-originated requests, imported descriptors and remote responses remain untrusted. Avoid broad file access and arbitrary process launch from automation.

The following lifecycle targets include future saved-state, migration and recovery work.

| Start state | Request | Success | Recovery |
| --- | --- | --- | --- |
| Defined or stopped | Start verified plan | Starting, then running on provider event | Release provisional resources, record reason and keep disks |
| Running | Pause or save | Paused or saved after all devices acknowledge | Roll back or clearly mark recovery required |
| Paused or saved | Continue or restore | Running after capability and state checks | Preserve last valid saved state |
| Running | Graceful shutdown | Stopping, then stopped on observed exit | Timeout with explicit force-off choice |
| Stopped or quiesced | Snapshot, clone or convert | Commit new disk graph after durable writes | Journal recovery, never delete a referenced parent |
| Any active session | Connection lost | Unknown until provider reconciliation | Match provider instance and lease before allowing another start |

Keep crash-recoverable job journals separate from portable metadata. Create-new storage and independent backups precede destructive migrations. Treat guest disks, firmware variables, TPM state and secrets as a consistency group. Test recovery at every commit boundary with synthetic fixtures.