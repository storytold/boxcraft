# Guided OS setup

**The first persistent guest should reach a usable desktop or login prompt without making the user learn virtual hardware.** Treat this as a release requirement for the first supported installer, with the same priority as booting a VM. VMware Workstation Pro's assisted setup and VirtualBox's unattended install are the workflow references. BoxCraft calls it Guided setup.

## Available in the experiment

Choose **New → Choose ISO**, use [Download ISO](CATALOG.md) or run `boxcraft-cli plan FILE.iso`. A local probe reads up to 16 volume descriptor sectors starting at sector 16, using the [ECMA-119 volume identifier layout](https://wiki.osdev.org/ISO_9660). A recognizable label has priority over the filename. The planner returns the evidence source, tentative architecture, proposed name, guest OS, CPU, memory and disk settings. Known profiles include Ubuntu, Fedora, Debian, Windows 10 and 11, Windows Server, FreeBSD, FreeDOS, MS-DOS and several other Linux distributions. Values are starting points. They do not assert vendor minimums, media authenticity or bootability.

Recognized media gets a compact hardware summary with **Customize hardware**. Changing the installer updates fields that still match the previous defaults. A user can start from a blank form or defer choosing media. Unknown images stay on the manual path. See the [Debian comparison](REFERENCE-AUDIT.md#interoperability-findings).

**Create machine** (or **Create only** when a start is available) saves settings and keeps the selected path in memory for this window only. With compatible media and an available host, **Create and Preview** on live-only hosts (or **Create and Start** on managed hosts) saves and boots a live ISO in one step. The live-only creation screen does not offer a virtual disk or network because neither is attached. Downloading or choosing media never starts it on its own. **Create and Install…** on supported managed hosts opens the existing disk review; it does not allocate a disk or start the installer until confirmed. **Start live ISO** opens the [guest console](CONSOLE.md) for trusted media. Check the [host, firmware and architecture combinations](HOSTS.md) before booting. A live session has no disk or network. On Linux x86-64, **Install OS** opens a second review step. Choose **Guided setup**, **Manual install** or **Blank disk**. Once a disk exists, **Start from disk** leaves the installer out. See [storage and recovery](STORAGE.md).

For an existing powered-off machine, **Settings** separates General, Hardware, Storage and Network. Name, guest label, CPU and memory can be changed without replacing the VM. An attached disk locks its architecture and firmware. On Linux x86-64 its capacity can [grow](STORAGE.md#grow-a-disk) from Storage, never shrink. Persistent disk and network controls apply only to supported hosts; the live ISO path stays offline.

![BoxCraft proposing editable hardware for a verified Debian installer based on its ISO volume label](guided-setup.png)

### Install Ubuntu Server unattended

1. Choose **Download ISO → Ubuntu Server 24.04.5 LTS** for amd64 or use a local copy of the same image. BoxCraft verifies the complete staged ISO against the pinned digest before allocating a disk. A name or volume label can suggest the workflow but cannot authorize it.
2. Use a Linux x86-64 KVM host, QEMU with VNC, SeaBIOS, qemu-img, xorriso, OpenSSL and writable private staging space under `/var/tmp` and `/dev/shm`. Allow about 5 GiB for installer staging in addition to guest storage. Choose x86-64, BIOS, at least two CPUs, 2048 MiB RAM and a new disk of at least 12 GiB.
3. Choose **Install OS → Guided setup**. Enter a new non-root account, hostname and a guest-specific password. Review the disk and network summary. **Install Ubuntu Server** prepares the installer and boots the guest without a virtual NIC or host devices.
4. Follow the console or detach and reconnect. The [Ubuntu autoinstall recipe](https://canonical-subiquity.readthedocs-hosted.com/en/latest/reference/autoinstall-reference.html) uses a separate NoCloud seed with a salted password hash. Host staging files are removed after launch. The guest may retain copies of installer data. The installer reports completion and powers off. A missing completion marker leaves the disk available for inspection.
5. Choose **Start from disk**, sign in, save a file and shut down cleanly. A second disk boot should keep the file. The installer cannot run unattended against an existing disk. Choose manual setup for other releases or firmware.

![The Ubuntu Server guided installer asking for an account and showing the target disk, offline network and storage directory before installation](ubuntu-setup.png)

For a headless install, start with a new definition in a Bash shell. Keep the password out of the command line. Open the same library in the desktop to reconnect during installation or at login.

```bash
cli=target/debug/boxcraft-cli
iso=/path/to/ubuntu-24.04.5-live-server-amd64.iso
"$cli" create "Ubuntu lab" --iso "$iso" --cpus 2 --memory-mib 4096 --firmware bios
# Use the machine ID returned above.
id=REPLACE_WITH_MACHINE_UUID
read -r -s -p "New guest password " guest_password
printf '%s\n' "$guest_password" | "$cli" install "$id" "$iso" --user labuser --hostname lab --password-stdin
unset guest_password
"$cli" status "$id"
"$cli" activity "$id"
# After setup reports completion and the VM powers off
"$cli" start "$id"
```

### Boot and networking checks

On Linux KVM, we verified a disk-only boot, non-root login, a saved marker after a cold restart and no installer or seed in the disk boot. The CLI reports a successful install only after the guest writes its completion marker and QEMU exits. Sign in to verify the account.

A [late command](https://canonical-subiquity.readthedocs-hosted.com/en/latest/reference/autoinstall-reference.html#late-commands) writes a [Netplan configuration](https://netplan.readthedocs.io/en/stable/netplan-yaml/) for the virtual e1000 adapter inside the new guest. DHCP is optional at boot. A [systemd unit condition](https://manpages.ubuntu.com/manpages/noble/man5/systemd.unit.5.html) skips the network wait when the guest has only loopback. Switching a powered-off VM from Disconnected to NAT then enables DHCP on the next boot. No host network settings change. Older guests retain their original configuration.

### Repeat the full test

Run [the opt-in Ubuntu test](../scripts/smoke-ubuntu.py) with the approved ISO on a Linux x86-64 KVM host. It needs the tools above, Python 3 with Pillow, a writable `/var/tmp` and enough space for staging and the guest. Allow several minutes for the full install and two cold boots.

```sh
scripts/smoke-ubuntu.py /path/to/ubuntu-24.04.5-live-server-amd64.iso
```

The test creates a private library, a disposable disk and a random guest-only password. It verifies shutdown, the serial completion marker, seed removal and the absence of installation media at disk boot. It uses the guest console to sign in twice. The first login checks UID 1000 and writes a random file. The second checks that UID and file again. The test removes the guest after shutdown. It retains the test directory if it cannot confirm exit.

### Resource recommendations

Blank definitions and unknown media start with **1 vCPU, 2 GiB RAM and 30 GiB disk**, matching the [GNOME Boxes 50.2 fallback](https://github.com/GNOME/gnome-boxes/blob/47570fdb97e59a9ee65bcfbdeacb3df4c3cb4a38/src/os-database.vala#L22-L41). The [Boxes assistant](https://github.com/GNOME/gnome-boxes/blob/47570fdb97e59a9ee65bcfbdeacb3df4c3cb4a38/src/assistant/assistant.vala#L98-L118) prefers recommendations from OS metadata. BoxCraft uses its own editable profiles for known media. Ubuntu Server defaults to two CPUs, 4 GiB of RAM and a 30 GiB disk. Smaller disks are allowed, including the 8 GiB Alpine profile. The starting size is a proposed logical capacity. Existing definitions keep their values.

## Target workflow across guest families

| Step | What the user sees | Behavior to implement |
| --- | --- | --- |
| 1. Source | Choose a local ISO, physical drive, verified download, network install or install later. Drop an image on the manager to start. | Read locally without mounting. Report media type, OS family and release, architecture, edition choices, installer languages, boot modes and evidence. Offer correction on every detection. |
| 2. Method | Guided, manual or deferred, with a reason if guided setup is unavailable. | Match a versioned recipe against content, target architecture, backend, firmware and guest requirements. A filename alone must never authorize automation. |
| 3. Identity | Name, hostname, account, keyboard, region, language and time zone, prefilled where reasonable. | Ask once for supported values. Offer SSH public keys for server images. Prompt for password confirmation, Windows edition and an optional applicable product key only when required. Never infer license consent. |
| 4. Destination | Recommended CPU, memory, firmware, TPM, disk and network with one Advanced expander. | Show host headroom, eventual versus initial allocation, target path and which settings will change. Warn if another VM already owns the destination. A new private disk is the default. |
| 5. Review | A single summary of installation, privacy settings, networking and guest integration. Offer create-only or install now. | Revalidate source identity and permissions, free space, keys, drivers and required devices. No irreversible changes before confirmation. Existing disks require a separate explicit workflow. |
| 6. Install | Progress for preparation, guest setup, restarts, tools and completion. View console at any time. | Provision a fresh disk, attach temporary media, boot once, monitor real events and record restart-safe phase transitions. Surface unexpected prompts. No blind keystroke injection or invented progress. |
| 7. Finish | Guest at login, network status, tools status, optional clean snapshot. | Switch to disk boot, eject installation media, remove temporary inputs, verify login readiness and report degraded integration independently of OS success. |

**Happy path.** Select a supported Ubuntu Server image, accept recommended hardware, set a username and SSH public key, review and start. Return to find the guest at login. The installer asks no further questions. A reboot starts from the new disk. The user can close the manager during installation and reconnect to the same job.

### Recipe priorities

| Release gate | Family | Input and proof |
| --- | --- | --- |
| M1 first installed guest | Ubuntu Server LTS, first tested amd64 release | Use [Subiquity autoinstall and NoCloud](https://canonical-subiquity.readthedocs-hosted.com/en/latest/howto/autoinstall-quickstart.html) with a separate seed and a supported boot path. Verify a non-root account, disk boot, ejection and offline behavior. Do not assume desktop media accepts the same settings. |
| M2 desktop labs | Windows 11 and supported Windows Server editions | Use [Windows Setup answer files](https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/update-windows-settings-and-scripts-create-your-own-answer-file-sxs?view=windows-11) generated via craft-xml. Select the reviewed image index, provision UEFI and vTPM and test setup, reboot and tools. Hand off interactive OOBE steps when required. |
| M2 Linux breadth | Fedora, RHEL-compatible systems, Ubuntu Desktop, Debian and openSUSE | Version-test [Kickstart](https://docs.redhat.com/en/documentation/red_hat_enterprise_linux/10/html/automatically_installing_rhel/adding-the-kickstart-file-to-a-uefi-http-or-pxe-installation-source), Subiquity, preseed and AutoYaST recipes separately. Keep manual installs available on unsupported releases. |
| M3 expansion | Other editions, ARM and custom images | Add a capability-tested recipe per family. Handle guest drivers and unattended tools independently. Version preset changes and keep a manual fallback. |

### Implementation contract

- Split the current suggestion into **media evidence**, **requested settings** and a **resolved installation plan**. The plan references a versioned recipe, the selected media fingerprint, hardware, temporary devices and secret handles. A recipe renderer accepts only validated fields and writes into a private per-run directory. Media content cannot supply commands, host paths or URLs to fetch.
- Use dedicated platform credential stores or short-lived secret handles. Avoid plaintext where the guest supports alternatives. Some installers require recoverable secrets on temporary media. Warn the user, restrict permissions and remove media and guest-side cached answers on completion, cancellation or recovery. Never persist secrets in JSON, process arguments, diagnostic bundles, snapshots, history or telemetry. Avoid unattended autologin by default.
- Report phases as prepared, provisioning, installing, awaiting input, rebooting, integrating, ready, cancelled or failed. Save durable IDs of resources the job owns. Reconnect by ID after restart. A retry must resume or explicitly roll back, never create a second disk accidentally.
- Give every desktop step a headless equivalent. Plan outputs are redacted. Starting installation requires explicit confirmation of a matching plan and dedicated secret input. Do not expose privileged actions through the read-only RPC server.

### Tests that gate promotion

1. A renamed ISO with a reliable product signature selects the correct recipe. A misleading filename, conflicting architecture, corrupt volume descriptor, UDF-only image or unknown edition never triggers automatic provisioning.
2. Changing the OS recalculates defaults while retaining explicit user edits. Switching to manual or deferred discards all pending secret handles. Editing a preset cannot change the user's original ISO.
3. Under low free space, duplicate destination, missing firmware, incompatible architecture or an unavailable backend, the plan explains the blocker before any allocation. No implicit emulation or fallback to an older security profile.
4. Interrupt each phase, reopen the manager, reconnect and resume or safely discard job-owned resources. Replacing the ISO after review requires review again. A failed tools install does not reinstall the OS.
5. Run end-to-end with owned test media, synthetic secrets and isolated networks. Confirm first disk boot, account, locale, tools, seed cleanup and absence of secrets from process arguments, logs, inventory and exported artifacts. Track user prompts, time to login and recovery failures per recipe.
