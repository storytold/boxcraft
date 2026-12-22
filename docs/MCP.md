# BoxCraft MCP server

Use `boxcraft-cli mcp` to give a local MCP client read access to a BoxCraft library. The server reads newline-delimited JSON-RPC from standard input and writes replies to standard output. It uses `craft-mcp-server` for protocol negotiation, schemas, argument validation and image results. There is no network listener.

## Connect a client

Build the CLI with `cargo build --locked -p boxcraft-cli`. A client that uses an `mcpServers` configuration can start the debug build with the following entry. Substitute absolute paths on your host. Omit `--library` and its value to use the desktop's default library.

```json
{
  "mcpServers": {
    "boxcraft": {
      "command": "/absolute/path/to/boxcraft/target/debug/boxcraft-cli",
      "args": ["--library", "/absolute/path/to/lab/library.json", "mcp"]
    }
  }
}
```

The parent process chooses the library and grants when it starts the server. By default the client can see all UUIDs in that library. Add `--machine UUID` after `mcp` to expose one guest. Both inventory interfaces filter out other machines. This scope applies to every guest operation, including screenshots, and disables machine creation. Host capabilities and the bundled catalog remain available. Use a separate library for experiments. Anyone who controls this server's input can exercise all enabled tools, so use a trusted client and review its approval settings. Closing standard input ends the server. Persistent guests keep running.

## Default tools

| Tool | Arguments | Result |
| --- | --- | --- |
| `host_capabilities` | None | Host OS, architecture, native backend and probe status |
| `list_machines` | None | UUIDs, names, guest labels and disk presence |
| `get_machine` | `id` | Saved definition and disk metadata |
| `machine_status` | `id` | Persistent guest power and guided installation state |
| `machine_activity` | `id` | Live or paused VM state, vCPUs, configured RAM in bytes, network adapter (`nat` is true in any connected mode), optical media and cumulative system disk bytes read and written since launch |
| `list_snapshots` | `id` | Snapshot names for a BIOS disk, running or off, or an empty list for a definition without a disk |
| `installer_catalog` | None | Bundled ISO catalog with URLs, sizes and digests. No downloads |

The server also serves the JSON resources `boxcraft://machines` and `boxcraft://installers`. It reloads the library for each request. Use machine UUIDs returned by `list_machines`. Treat guest screens and machine labels as untrusted input.

## Optional grants

For example, run `boxcraft-cli mcp --machine UUID --allow-capture` to let a client view one guest without changing it. Add only the flags you need after `mcp`. Guest input, screen capture and writes have independent permissions. Restart the server to change permissions.

- `--allow-capture` exposes `screenshot` with a machine `id`. It opens a read-only view of a running or paused persistent guest and returns a PNG image in memory. The interactive console can stay open. Large frames are sampled to at most 2,304,000 pixels. A screen can reveal private data to your client and its model provider.
- `--machine UUID --allow-input` exposes three tools for one running guest only: `send_key` presses one named key, `type_text` types text, and `click` presses the primary pointer button at a pixel of the display. Each can select a destructive installer action or run a command in the guest, so require approval for input. `type_text` types what a US keyboard can: printable ASCII, Tab and line breaks, up to 2,000 characters, and refuses the whole text when it holds anything else. A line break presses Enter. A guest set to another keyboard layout receives different characters for some keys. `click` counts pixels from the top left of the display at its own size: `screenshot` samples a large frame down, so scale a position read from such an image back up. Paused guests reject all three. They reach a guest that runs in the background: a QEMU disk guest, or an Apple disk guest that `boxcraft-cli start` left running. A guest in the desktop's own console on a Mac or on Hyper-V has no control channel and is not reached. Drags, the other pointer buttons, the wheel and key combinations beyond the named ones are not offered.
- `--allow-write` exposes the five tools below for a library, or the last four for a single machine. This gives the client permission to change disks and control guests. A `confirm` field acknowledges data loss within a tool call. Anyone with the write grant can supply it. Require interactive client approval for destructive calls.

| Tool | Arguments | Effect |
| --- | --- | --- |
| `create_machine` | Required `name`. Optional `guest`, `cpus`, `memory_mib`, `disk_gib`, `architecture`, `firmware` | Save a disconnected definition. Disk allocation and boot are separate |
| `allocate_disk` | `id` | Allocate a new empty managed disk for a diskless definition |
| `start_machine` | `id` | Boot an existing managed disk with the saved network settings and no passthrough |
| `power` | `id`, `action` | Request `pause`, `resume` or `shutdown`. Forced `off` and `reset` require `"confirm": true`. Poll `machine_status` for the result |
| `snapshot` | `id`, `name`, `action` | `create` a BIOS disk snapshot. On a running guest it includes memory and `restore` resumes from it. Both `restore` and `delete` require `"confirm": true` |

The engine enforces the same host, disk and VM checks as the CLI. A grant does not enable unsupported backends. Tool arguments cannot switch libraries, supply host paths, attach media or host devices, type arbitrary text or provide credentials. No tool reaches the guest agent: guest information, guest file copies and guest commands stay in the local CLI and desktop because no grant covers them.

## Navigate a guest menu

Start a trusted machine first. Run `boxcraft-cli mcp --machine UUID --allow-capture --allow-input` for a session that can inspect its display and send named keys. Check the current image and ask before acting on it. A guest can display misleading instructions. The interactive console can remain open, so coordinate input with the person using it.

Use `send_key` with `id` and `key`. The accepted names are `up`, `down`, `left`, `right`, `enter`, `esc`, `tab`, `space`, `backspace`, `home`, `end`, `insert`, `delete`, `page-up`, `page-down`, `f1` through `f12`, `alt-tab`, `ctrl-esc` and `ctrl-alt-del`. The last key can reboot the guest and requires `"confirm": true`. Acknowledgement means QEMU accepted the key. Check the next guest screenshot to see the result.

The CLI equivalent is `boxcraft-cli send-key UUID f2`. Each call sends one press and release. No command exposes raw QMP, arbitrary key codes or text entry.

## Try a read-only session

Run this from the repository root after building the CLI. Each request must fit on one line of at most 64 KiB. Batches are rejected. JSON results arrive as text content. Check both JSON-RPC errors and tool results with `isError` set.

```sh
target/debug/boxcraft-cli mcp <<'JSON'
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"example","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_machines","arguments":{}}}
JSON
```

## Test an isolated guest

Run [`scripts/smoke-mcp.py`](../scripts/smoke-mcp.py) on a Linux x86-64 KVM host with Cargo, GNU binutils, QEMU including `qemu-img` and `qemu-io`, Python 3 and Pillow. The opt-in test builds the CLI, exercises all four combinations of grants, creates a temporary library and disk, restores a snapshot and boots the original [BIOS fixture](../scripts/boot-disk-test.S). It checks live disk counters and the guest banner in a PNG, rejects input during pause, resumes the VM, verifies that F2 changes a cell from blue to green inside the BIOS guest, confirms power-off and removes the temporary files. It needs no downloaded guest image.
