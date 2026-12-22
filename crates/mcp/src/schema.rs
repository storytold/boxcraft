//! Closed schemas. Paths, media, passthrough devices and credentials stay outside MCP.
use craft_mcp_server::{Effect, object, string, tool};
use serde_json::{Value, json};

pub(super) fn definitions(allow_write: bool, allow_capture: bool, allow_input: bool) -> Vec<Value> {
    let empty = || object(json!({}), &[]);
    let id = || string("Machine UUID from list_machines");
    let machine = || object(json!({"id":id()}), &["id"]);
    let mut tools = vec![
        tool(
            "host_capabilities",
            "Host capabilities",
            "Probe the native virtualization backend without starting a VM.",
            empty(),
            Effect::ReadOnly,
        ),
        tool(
            "list_machines",
            "List machines",
            "List machine IDs, names, guest labels and disk presence in this library.",
            empty(),
            Effect::ReadOnly,
        ),
        tool(
            "get_machine",
            "Machine details",
            "Read a saved VM definition and managed disk metadata.",
            machine(),
            Effect::ReadOnly,
        ),
        tool(
            "machine_status",
            "Machine status",
            "Read the persistent VM power and guided setup state.",
            machine(),
            Effect::ReadOnly,
        ),
        tool(
            "machine_activity",
            "Machine activity",
            "Sample the running or paused VM. Guest CPU count, configured memory, installer presence, NAT adapter and system disk bytes since launch.",
            machine(),
            Effect::ReadOnly,
        ),
        tool(
            "list_snapshots",
            "List snapshots",
            "List the disk snapshots of a BIOS guest, running or off.",
            machine(),
            Effect::ReadOnly,
        ),
        tool(
            "installer_catalog",
            "Installer catalog",
            "Read the bundled ISO catalog without downloading anything.",
            empty(),
            Effect::ReadOnly,
        ),
    ];
    if allow_capture {
        tools.push(tool(
            "screenshot",
            "Guest screenshot",
            "Capture a PNG from a running or paused managed VM. May reveal private guest data.",
            machine(),
            Effect::ReadOnly,
        ));
    }
    if allow_input {
        let keys: Vec<_> = boxcraft_engine::GuestKey::names().collect();
        tools.push(tool(
            "send_key",
            "Press a guest key",
            "Send one named key or shortcut to the selected running guest. This may change guest data. Check the screen and get user approval before sending.",
            object(json!({
                "id":id(),
                "key":{"type":"string","enum": keys},
                "confirm":{"type":"boolean","description":"Required for ctrl-alt-del, which can restart the guest"}
            }),&["id","key"]),
            Effect::Files,
        ));
        tools.push(tool(
            "type_text",
            "Type text into the guest",
            "Type text into the selected running guest as key presses on a US keyboard: printable ASCII, Tab and line breaks, up to 2,000 characters. A line break presses Enter, so a shell runs each line as it arrives. Nothing is typed when the text holds any other character. A guest set to another keyboard layout receives different characters for some keys. This may change guest data. Check the screen and get user approval before typing.",
            object(json!({"id":id(),"text":string("Text to type")}), &["id", "text"]),
            Effect::Files,
        ));
        tools.push(tool(
            "click",
            "Click in the guest",
            "Click the primary pointer button at a pixel of the selected running guest's display, counted from the top left of a full-size screenshot. Take a screenshot first: a large frame is sampled down for the image, so scale the position back to the display's own size. This may change guest data. Check the screen and get user approval before clicking.",
            object(
                json!({"id":id(),"x":{"type":"integer","minimum":0},"y":{"type":"integer","minimum":0}}),
                &["id", "x", "y"],
            ),
            Effect::Files,
        ));
    }
    if allow_write {
        let create = object(
            json!({
                "name":string("Unique VM name"),
                "guest":string("Guest OS label"),
                "cpus":{"type":"integer","minimum":1},
                "memory_mib":{"type":"integer","minimum":4},
                "disk_gib":{"type":"integer","minimum":1},
                "firmware":{"type":"string","enum":["auto","bios","uefi"]},
                "architecture":{"type":"string","enum":["native","x86","x86_64","aarch64"]},
            }),
            &["name"],
        );
        let confirm =
            json!({"type":"boolean", "description":"Set true only after user approval of possible data loss"});
        let power = object(
            json!({
                "id":id(),
                "action":{"type":"string","enum":["pause","resume","shutdown","reset","off"]},
                "confirm":confirm,
            }),
            &["id", "action"],
        );
        let snapshot = object(
            json!({
                "id":id(),
                "action":{"type":"string","enum":["create","restore","delete"]},
                "name":string("Snapshot name"),
                "confirm":confirm,
            }),
            &["id", "action", "name"],
        );
        tools.extend([
            tool(
                "create_machine",
                "Create machine",
                "Save a disconnected definition. No disk is allocated and no guest starts.",
                create,
                Effect::Files,
            ),
            tool(
                "allocate_disk",
                "Allocate disk",
                "Allocate a new empty private disk for a VM without an attached disk.",
                machine(),
                Effect::Files,
            ),
            tool(
                "start_machine",
                "Start machine",
                "Boot the existing managed disk with its configured networking and no host devices.",
                machine(),
                Effect::Files,
            ),
            tool(
                "power",
                "Change power state",
                "Request a power action. Reset and forced off require confirm. Check machine_status afterward.",
                power,
                Effect::Files,
            ),
            tool(
                "snapshot",
                "Manage snapshot",
                "Manage a BIOS disk snapshot. On a running guest, create and restore include memory. Restore and delete require confirm.",
                snapshot,
                Effect::Files,
            ),
        ]);
    }
    tools
}
