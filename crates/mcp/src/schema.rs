//! Closed schemas. Host paths are confined to the automation roots. Passthrough devices and credentials stay outside MCP.
use craft_mcp_server::{Effect, object, string, tool};
use serde_json::{Value, json};

pub(super) fn definitions(allow_write: bool, allow_capture: bool, allow_input: bool) -> Vec<Value> {
    let empty = || object(json!({}), &[]);
    let id = || string("Machine UUID from list_machines");
    let machine = || object(json!({"id":id()}), &["id"]);
    let read_path = |what: &str| string(&format!("{what}: a host path inside an automation read root"));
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
            "List the disk snapshots of a BIOS guest, running or off, as a tree with the snapshot the current state is based on.",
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
        tool(
            "plan_installer",
            "Plan from an installer",
            "Read a local ISO inside a read root and suggest a guest label, hardware, firmware and architecture for it, with guidance. Nothing is created, mounted or started. The suggestions are hints from the media's label and name.",
            object(json!({"iso":read_path("Installer ISO")}), &["iso"]),
            Effect::ReadOnly,
        ),
    ];
    if allow_capture {
        tools.push(tool(
            "screenshot",
            "Guest screenshot",
            "Capture a PNG from a running or paused managed VM. The text beside the image is JSON with the display's own size, the image's size and the scale between them: a large display is sampled down, so multiply an image position by the scale before passing it to a pointer tool. May reveal private guest data.",
            machine(),
            Effect::ReadOnly,
        ));
    }
    if allow_input {
        let names = boxcraft_engine::GuestKey::names().collect::<Vec<_>>().join(", ");
        let key = format!(
            "One key, or modifiers joined to one key with +, such as shift+f10, ctrl+c, alt+f4, ctrl+alt+f3 or super. Modifiers: {}. Keys: a lowercase letter, a digit, one of - = [ ] \\ ; ' , . / ` or one of {names}. A capital or shifted symbol is shift plus its key. The earlier names alt-tab, ctrl-esc and ctrl-alt-del still work.",
            boxcraft_engine::GuestKey::modifiers().collect::<Vec<_>>().join(", ")
        );
        let pixel = |what: &str| json!({"type":"integer","minimum":0,"description":what});
        tools.push(tool(
            "send_key",
            "Press a guest key",
            "Press one key in the selected running guest, alone or with ctrl, alt, shift or super held. Only named keys and US-keyboard character keys are accepted, never key codes. This may change guest data. Check the screen and get user approval before sending.",
            object(json!({
                "id":id(),
                "key":string(&key),
                "confirm":{"type":"boolean","description":"Required for ctrl+alt+delete in any spelling, which can restart the guest"}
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
            "Click a pointer button at a pixel of the selected running guest's display, counted from the top left of the display at its own size. Take a screenshot first: its text gives the display size and the scale to multiply an image position by. The left button is pressed once unless button and count say otherwise: right opens a context menu, count 2 is a double click. This may change guest data. Check the screen and get user approval before clicking.",
            object(
                json!({
                    "id":id(),
                    "x":pixel("Display pixels from the left edge"),
                    "y":pixel("Display pixels from the top edge"),
                    "button":{"type":"string","enum":boxcraft_engine::PointerButton::NAMES,"description":"Defaults to left"},
                    "count":{"type":"integer","minimum":1,"maximum":3,"description":"Presses in quick succession. Defaults to 1"}
                }),
                &["id", "x", "y"],
            ),
            Effect::Files,
        ));
        tools.push(tool(
            "drag",
            "Drag in the guest",
            "Press the left pointer button at one pixel of the selected running guest's display, move to another and release there, as for moving a window, selecting text or dragging a slider. Positions count in display pixels as for click. This may change guest data. Check the screen and get user approval before dragging.",
            object(
                json!({
                    "id":id(),
                    "from_x":pixel("Where the button goes down, from the left edge"),
                    "from_y":pixel("Where the button goes down, from the top edge"),
                    "to_x":pixel("Where the button is released, from the left edge"),
                    "to_y":pixel("Where the button is released, from the top edge")
                }),
                &["id", "from_x", "from_y", "to_x", "to_y"],
            ),
            Effect::Files,
        ));
        tools.push(tool(
            "scroll",
            "Scroll in the guest",
            "Turn the pointer wheel over a pixel of the selected running guest's display. Positions count in display pixels as for click. A positive dy turns the wheel down, toward later content, and a negative dy turns it up, by up to 30 notches. A scroll can change a value under the pointer. Check the screen and get user approval before scrolling.",
            object(
                json!({
                    "id":id(),
                    "x":pixel("Display pixels from the left edge"),
                    "y":pixel("Display pixels from the top edge"),
                    "dy":{"type":"integer","minimum":-30,"maximum":30,"description":"Wheel notches: positive down, negative up, never 0"}
                }),
                &["id", "x", "y", "dy"],
            ),
            Effect::Files,
        ));
    }
    if allow_write {
        let create = object(
            json!({
                "name":string("Unique VM name"),
                "guest":string("Guest OS label"),
                "cpus":{"type":"integer","minimum":1,"description":"Virtual CPUs, at most the number of CPUs the host has"},
                "memory_mib":{"type":"integer","minimum":4,"description":"Memory in MiB, at most what the host has"},
                "disk_gib":{"type":"integer","minimum":1},
                "firmware":{"type":"string","enum":["auto","bios","uefi"]},
                "architecture":{"type":"string","enum":["native","x86","x86_64","aarch64"]},
                "iso":read_path("Installer ISO whose suggested hardware and guest label the definition starts from, as plan_installer reports them. Other arguments override the suggestions. The path is not saved"),
            }),
            &["name"],
        );
        let start = object(
            json!({
                "id":id(),
                "installer":read_path("Installer ISO to boot once with the writable disk attached"),
            }),
            &["id"],
        );
        let live = object(json!({"id":id(), "iso":read_path("ISO to boot")}), &["id", "iso"]);
        let download = object(
            json!({
                "id":string("Catalog ID from installer_catalog"),
                "directory":string("Folder inside an automation write root. Defaults to the first write root"),
            }),
            &["id"],
        );
        let confirm =
            json!({"type":"boolean", "description":"Set true only after user approval of possible data loss"});
        let power = object(
            json!({
                "id":id(),
                "action":{"type":"string","enum":["pause","resume","shutdown","suspend","reset","off"]},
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
                "Save a definition with NAT networking. With iso, start from the hardware and guest label suggested for that installer. No disk is allocated and no guest starts.",
                create,
                Effect::Files,
            ),
            tool(
                "allocate_disk",
                "Allocate disk",
                "Allocate a new empty private disk for a VM without an attached disk. engine: auto (default: QEMU where it can run the machine, else the host's own engine), qemu or native. A named engine that cannot run the machine is refused with the reason. The engine is fixed once the disk exists.",
                object(json!({"id":id(),"engine":{"type":"string","enum":["auto","qemu","native"]}}), &["id"]),
                Effect::Files,
            ),
            tool(
                "start_machine",
                "Start machine",
                "Boot the existing managed disk with its configured networking and no host devices. With installer, boot that ISO once with the disk attached, to install an operating system by hand through screenshot and the input tools. The guest keeps running in the background.",
                start,
                Effect::Files,
            ),
            tool(
                "start_live",
                "Start a live session",
                "Boot an ISO in a machine definition with no disk and no network attached, to try a live system. Nothing the guest does is kept. The guest ends when this MCP session ends, or with power off and confirm. The result says whether the screenshot, input and power tools reach it on this host.",
                live,
                Effect::Files,
            ),
            tool(
                "download_installer",
                "Download a catalog installer",
                "Download a catalog image into a write root and verify its size and SHA-256, or verify the file already there without contacting the network. Answers within about 20 seconds: state ready with the ISO's path, or state running with the bytes so far. Call it again with the same arguments to follow a running download. Images are several hundred megabytes to several gigabytes. The download stops if this session ends.",
                download,
                Effect::Files,
            ),
            tool(
                "power",
                "Change power state",
                "Request a power action. Reset and forced off require confirm. Suspend saves a running QEMU disk guest's memory to its folder and stops it: start_machine resumes it, and off with confirm discards the saved state. Check machine_status afterward.",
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
