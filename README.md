# BoxCraft

## Oracle can change its plans. Your lab should keep running.

**BoxCraft is a Rust alternative to VirtualBox for people who want to keep their VMs on their own machines.**

You spent years building a lab. A Windows guest for one stubborn app. A Linux box you can break before lunch. A whole network on a laptop. You shouldn’t need a roadmap from Oracle to know whether you can keep using it.

In December 2026, [reports raised questions about Oracle’s commitment to VirtualBox](https://www.phoronix.com/news/Oracle-VirtualBox-Apparent-End). [Former VirtualBox developers are exploring a future under a new name](https://github.com/VirtualBox/virtualbox/issues/1053#issuecomment-7803905138). Oracle hasn’t announced an end-of-life date in those reports. We’re building an independent way forward.

Our goal is a familiar machine manager, a short path from ISO to desktop and the freedom to move a lab between hosts. BoxCraft pairs native virtualization with a Craft interface and a scriptable Rust engine. No BoxCraft account. No cloud service between you and the Start button.

**Build a new lab today.** Install Ubuntu Server unattended, boot another OS from an ISO, or take a snapshot before an experiment. BoxCraft can inspect a VirtualBox appliance export. Keep existing machines where they are for now. Migration of installed systems is still ahead.

![Debian 13 installer boot menu running in BoxCraft with guest input captured and the Ctrl+Alt release hint visible](docs/guest-debian.png)

## From an ISO to a working machine

Choose **Download ISO** to browse [verified installers and vendor links](docs/CATALOG.md), including the operating systems recommended by GNOME Boxes. BoxCraft checks the download against a pinned SHA-256 digest. Already have an installer? Choose **New → Choose ISO**. Review the suggested OS, architecture and resources, or open **Customize hardware**. Then choose how you want to start.

- **Install OS → Guided setup** creates a new disk and installs the verified Ubuntu Server 24.04.5, 26.04.1 or 26.10 amd64, Ubuntu Desktop 24.04.5.1, 26.04.1 or 26.10 amd64, Debian 13.8 amd64 netinst, openSUSE Leap 16.1 or 16.0 offline installer, Fedora Server 45 DVD, Rocky Linux 10.3 minimal, AlmaLinux 10.3 minimal or FreeBSD 15.2 or 15.1 amd64 disc1 image offline. Arch Linux 2026.12.01 has no offline installer, so its recipe asks first and then downloads packages during setup. Enter a username, hostname and password. When setup powers off, choose **Start from disk** and sign in.
- **Install OS → Manual install** boots the installer with a writable disk. The guest installer controls partitioning. Choose this for other media, including older systems.
- **Create machine → Start live ISO** tries the ISO with no disk or network. Powering off discards the session.

![An installed Ubuntu Server guest showing the persistent file after a restart, with the Console menu and host shortcuts visible](docs/guest-ubuntu.png)

See [guided setup](docs/GUIDED-SETUP.md) for requirements and [storage and networking](docs/STORAGE.md) for manual installs, snapshots, full clones and local port forwarding.

![BoxCraft manager showing the selected machine, hardware summary and a live preview of the Debian installer](docs/manager.png)

**Click inside the guest to type. Press Ctrl+Alt to get back out.** The toolbar stays within reach. Pause and resume, send Ctrl+Alt+Del, save a full-resolution PNG or request a shutdown. Reset and power-off ask for confirmation. Open **Keys** to send shortcuts the host would intercept. Choose **View** to fit the window, pan at actual size or, on Linux, ask the guest to resize its display to the window. With input released, F11 toggles full screen.

**Manager** leaves your guest running and shows a live preview. Choose **Show console** to return. With a disk guest you can also choose **Keep running** when closing the app, then **Reconnect** after reopening it, or pause, shut down or power off the background guest from the manager. See the [console guide](docs/CONSOLE.md).

![FreeDOS 1.4 LiveCD running in BoxCraft on the legacy x86 BIOS profile](docs/guest-freedos.png)

### What the Screenshot button saves

Only the guest display goes into the PNG. Click either image for the original resolution.

| Debian 13.8 installer · 1280 × 800 | FreeDOS 1.4 shell · 720 × 400 |
| --- | --- |
| [![Language selection in the graphical Debian installer](docs/debian-installer.png)](docs/debian-installer.png) | [![FreeDOS shell after running ver and dir](docs/freedos-shell.png)](docs/freedos-shell.png) |

## What runs today

- **Linux x86-64** runs KVM guests through QEMU. We installed Ubuntu Server unattended and 32-bit Alpine manually, then signed in again after a cold boot. We also booted Debian 13.8 with BIOS and UEFI and reached the FreeDOS 1.4 shell.
$1- **Shared library** in the Craft desktop and CLI. Create, search, group and edit machines, inspect OVF and descriptor-first OVA metadata or automate a lab over [MCP](docs/MCP.md). Inventory is also available over read-only JSON-RPC.
- **Host support** includes persistent Linux x86-64 and Apple silicon guests. Windows Hyper-V live boot and disk guests remain experimental. Linux USB and spare VFIO GPU assignment need physical hardware tests. See [host setup](docs/HOSTS.md).

The [product spec](docs/SPEC.md), [feature matrix](docs/FEATURES.md), [hands-on reference audit](docs/REFERENCE-AUDIT.md) and [roadmap](ROADMAP.md) track the full scope and what remains.

## Try it

Use Rust 1.95 or newer with Cargo, Git and a native linker. The first build fetches the pinned Craft libraries and desktop forks. A graphical session is needed for the desktop. The CLI and normal tests run without a display or hypervisor.

```sh
cargo run --locked
# Or open guided setup with an installer you already have
cargo run --locked -- --iso /path/to/installer.iso
# Or preview a local OVF or OVA via Inspect appliance
cargo run --locked -- --inspect /path/to/appliance.ova
```

For Linux x86-64 boot, make sure your account can access `/dev/kvm` and install `qemu-system-x86_64` with VNC support and SeaBIOS. Install `qemu-img` for disk operations and OVMF for UEFI. Guided setup also needs xorriso, OpenSSL and temporary space for a verified copy of the installer. QEMU never opens a window of its own. The desktop renders every guest in its console over a private socket. A CLI live ISO session runs with no window and can be opened in the desktop console while it runs. Managed VMs run in the background and expose a reconnectable console. The manager itself needs no hypervisor. ISO selection lasts for the current window. Choose media again after reopening a definition. Use trusted media and read [the security notes](SECURITY.md).

## Command line

```sh
cargo build --locked -p boxcraft-cli
cli=target/debug/boxcraft-cli
"$cli" host
"$cli" check
"$cli" catalog
"$cli" download alpine-32 ./Media
"$cli" devices
"$cli" gpu-readiness
"$cli" plan /path/to/installer.iso
"$cli" create "Linux lab" --iso /path/to/installer.iso --cpus 4
"$cli" list
"$cli" edit UUID --memory-mib 8192
"$cli" guest-tools UUID
# Advanced: print the stored definition, then save an edited copy
"$cli" config UUID > machine.json
"$cli" config UUID --set machine.json
"$cli" live UUID /path/to/installer.iso
"$cli" inspect /path/to/appliance.ova
printf '%s\n' '{"jsonrpc":"2.0","method":"machine.list","id":1}' | "$cli" rpc
```

Replace `UUID` with the ID returned by `create`. Use `--library PATH` in either client to work with a separate inventory. Commands emit JSON on stdout. On Linux the live command starts the guest with no window and waits for it to stop. While it waits, open the same library in the desktop and choose **Reconnect**, or use `capture`, `send-key` and `power` with the same UUID. Ctrl+C stops the guest. On Windows and macOS it still opens the provider's console. See [architecture and protocol details](docs/ARCHITECTURE.md).

For a manual install on Linux, use a new machine and replace the UUID below. The installer can write to the new virtual disk. Open the same library in the desktop to interact with the VM.

```sh
"$cli" disk UUID
"$cli" start UUID --installer /path/to/installer.iso
"$cli" status UUID
"$cli" activity UUID
"$cli" log UUID
# Preview a redacted support bundle, then write it. Nothing is sent anywhere.
"$cli" support-bundle --machine UUID --dry-run
"$cli" support-bundle --machine UUID bundle.zip
"$cli" capture UUID installer.png
# Once installation has finished and the guest has powered off
"$cli" snapshot UUID create Clean
"$cli" start UUID
```

## Use another computer as a provider

Build the standalone server with `cargo build --locked -p boxcraft-server`. The
[SSH provider guide](docs/REMOTE.md) explains connecting the CLI to another
computer, supported controls, Windows setup and host-key verification.

## Connect an MCP client

Build the CLI above, then configure a local stdio server with the absolute path to `boxcraft-cli` and the argument `mcp`. For a dedicated lab use `--library /absolute/path/to/lab.json mcp`. See the [client configuration and tool list](docs/MCP.md).

The seven default tools let a client inspect host capabilities, machines, power and setup status, activity, snapshots and the ISO catalog. Two JSON resources expose the library and catalog. Add `--allow-capture` to share guest screens or `--allow-write` to allow machine creation, disk allocation, boot, power and snapshot operations. Each grant covers the selected library unless you limit the server to one VM with `--machine UUID`. To navigate a guest menu, combine `--machine UUID` with `--allow-input` for named keys. Only grant these permissions to a client you trust.

## Develop and verify

```sh
cargo fmt --all --check
cargo xtask layers
cargo xtask parity
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
```

For a separate Linux x86-64 hardware smoke test, run `scripts/smoke-live.sh`. It builds an original bootable test CD in a temporary directory with GNU binutils and xorriso, then boots it through BoxCraft using KVM and QEMU with no display server. It requires no downloaded guest image. The test guest writes a banner and powers itself off.

Run `scripts/smoke-disk.sh` for writable disk boot and recovery checks and `scripts/smoke-mcp.py` for a complete MCP session with that test guest. For an actual unattended install, `scripts/smoke-ubuntu.py /path/to/ubuntu-24.04.5-live-server-amd64.iso` checks a new account and a saved file across two boots. See [the test requirements](docs/GUIDED-SETUP.md#repeat-the-full-test). The [screenshot guide](docs/SCREENSHOTS.md) explains how to refresh the images when the interface changes.

The [shared-library map](docs/CRAFT-LIBS.md) distinguishes integrated Craft dependencies from proposed protocol, format and codec integrations. See [attribution](ATTRIBUTION.md) for the project references. Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE).