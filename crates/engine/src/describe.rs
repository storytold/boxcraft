//! One machine's definition in plain words: every saved setting with a label, a readable value, a short
//! explanation and the place that changes it. The desktop's configuration page and `config --explain` show it.
use boxcraft_model::{Architecture, Firmware, Machine, Network as Mode, agent_by_default, utc_label};

/// Where a setting is changed without editing JSON.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Place {
    General,
    System,
    Display,
    Storage,
    Sound,
    Network,
    Ports,
    Devices,
    Security,
    Forwarding,
    Shares,
    RemoteDisplay,
    Snapshots,
    /// Set once by BoxCraft.
    Fixed,
}

impl Place {
    /// The way there, as the desktop names it.
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "Settings → General",
            Self::System => "Settings → System",
            Self::Display => "Settings → Display",
            Self::Storage => "Settings → Storage",
            Self::Sound => "Settings → Sound",
            Self::Network => "Settings → Network",
            Self::Ports => "Settings → Serial port",
            Self::Devices => "Settings → Devices",
            Self::Security => "Settings → Security",
            Self::Forwarding => "Machine → Port forwarding",
            Self::Shares => "Machine → Shared folders",
            Self::RemoteDisplay => "Machine → Remote display",
            Self::Snapshots => "Machine → Snapshots",
            Self::Fixed => "Cannot be changed",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Setting {
    /// The member of the JSON definition that holds it, such as `config.processor.sockets`.
    pub key: &'static str,
    pub label: &'static str,
    pub value: String,
    pub about: &'static str,
    pub place: Place,
    /// Only a QEMU disk guest on a Linux host reads it. Other hosts keep the saved value and ignore it.
    pub linux_only: bool,
}

impl Setting {
    /// Whether a JSON member path, such as `forwards.host_port`, belongs to this setting.
    pub fn holds(&self, path: &str) -> bool {
        path.strip_prefix(self.key).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    }
}

fn on(value: bool) -> String {
    if value { "On" } else { "Off" }.into()
}

fn allowed(value: bool) -> String {
    if value { "Allowed" } else { "Not allowed" }.into()
}

fn none_or(text: &str) -> String {
    if text.is_empty() { "None".into() } else { text.into() }
}

fn memory(mib: u32) -> String {
    if mib >= 1024 && mib.is_multiple_of(1024) {
        format!("{} GiB ({mib} MiB)", mib / 1024)
    } else {
        format!("{mib} MiB")
    }
}

fn list(items: Vec<String>) -> String {
    if items.is_empty() { "None".into() } else { items.join(", ") }
}

/// Every setting of the definition, grouped by the place that changes it and in the order that place shows it.
pub fn describe(machine: &Machine) -> Vec<Setting> {
    use Place::*;
    let c = &machine.config;
    let row =
        |key, label, value: String, about, place, linux_only| Setting { key, label, value, about, place, linux_only };
    let sockets = match c.cpus.checked_div(c.processor.sockets) {
        Some(cores) if c.processor.sockets > 1 => format!("{}, with {cores} cores each", c.processor.sockets),
        _ => c.processor.sockets.to_string(),
    };
    vec![
        row(
            "config.name",
            "Name",
            c.name.clone(),
            "The name in the machine list. No two machines share one.",
            General,
            false,
        ),
        row(
            "config.guest",
            "Guest OS",
            c.guest.clone(),
            "A label for the operating system inside. It picks the icon and a few defaults, and installs nothing.",
            General,
            false,
        ),
        row(
            "config.group",
            "Group",
            none_or(&c.group),
            "Machines with the same group name are listed under one heading.",
            General,
            false,
        ),
        row("config.notes", "Notes", none_or(&c.notes), "Your own notes about this machine.", General, false),
        row(
            "config.favorite",
            "Favorite",
            if c.favorite { "Yes" } else { "No" }.into(),
            "Favorites are listed first in their group.",
            General,
            false,
        ),
        row(
            "config.clipboard.to_guest",
            "Clipboard to guest",
            allowed(c.clipboard.to_guest),
            "Whether text copied on this computer can be sent to the guest. The guest must run spice-vdagent.",
            General,
            false,
        ),
        row(
            "config.clipboard.to_host",
            "Clipboard from guest",
            allowed(c.clipboard.to_host),
            "Whether text copied in the guest can be copied to this computer.",
            General,
            false,
        ),
        row(
            "config.guest_agent",
            "Guest agent channel",
            match c.guest_agent {
                Some(choice) => on(choice),
                None => format!("Automatic ({})", on(agent_by_default(&c.guest)).to_lowercase()),
            },
            "A channel to the guest agent, which guest details, file transfer and time sync need. Automatic follows the Guest OS label.",
            Devices,
            true,
        ),
        row(
            "config.gpu_partition",
            "GPU partition",
            on(c.gpu_partition),
            "A share of this computer's GPU for a Windows 10 or 11 guest, through Hyper-V GPU partitioning. Windows hosts only.",
            Devices,
            false,
        ),
        row(
            "config.autostart",
            "Start when BoxCraft opens",
            on(c.autostart),
            "Starts this machine in the background when the BoxCraft desktop opens.",
            General,
            true,
        ),
        row(
            "config.keep_running_on_close",
            "Keep running on close",
            on(c.keep_running_on_close),
            "Leaves the guest running when the BoxCraft window closes, without asking.",
            General,
            true,
        ),
        row(
            "config.clock",
            "Hardware clock",
            c.clock.label().into(),
            "What the guest's clock reads when it starts. Linux expects UTC and Windows expects local time.",
            System,
            true,
        ),
        row(
            "config.architecture",
            "Architecture",
            match c.architecture {
                Architecture::Native => "Native (the same as the computer BoxCraft runs on)".into(),
                other => other.label().into(),
            },
            "The kind of processor the guest sees. An attached disk fixes it.",
            System,
            false,
        ),
        row(
            "config.firmware",
            "Firmware",
            match c.firmware {
                Firmware::Auto => "Automatic (chosen when the disk is created)".into(),
                other => other.label().into(),
            },
            "The software that starts the guest: the older BIOS, or UEFI. An attached disk fixes it.",
            System,
            false,
        ),
        row(
            "config.cpus",
            "Virtual CPUs",
            c.cpus.to_string(),
            "How many processor cores the guest gets.",
            System,
            false,
        ),
        row(
            "config.processor.sockets",
            "Sockets",
            sockets,
            "How many processors the virtual CPUs are split across evenly.",
            System,
            true,
        ),
        row(
            "config.processor.model",
            "CPU model",
            c.processor.model.label().into(),
            "Host passthrough shows the guest this computer's processor. Baseline is a fixed older Intel model.",
            System,
            true,
        ),
        row(
            "config.processor.nested",
            "Nested virtualization",
            match c.processor.nested {
                None => "Follows the CPU model",
                Some(true) => "Exposed",
                Some(false) => "Hidden",
            }
            .into(),
            "Whether the guest can run virtual machines of its own.",
            System,
            true,
        ),
        row(
            "config.memory_mib",
            "Memory",
            memory(c.memory_mib),
            "How much of this computer's memory the guest gets while it runs.",
            System,
            false,
        ),
        row(
            "config.disk_controller",
            "Disk controller",
            c.disk_controller.label().into(),
            "Where a 64-bit guest finds its disk and CD. IDE is for systems that only look on IDE ports.",
            Storage,
            true,
        ),
        row(
            "config.balloon",
            "Memory balloon",
            on(c.balloon),
            "Lets the console lower the running guest's memory and give it back.",
            System,
            true,
        ),
        row(
            "config.overcommit",
            "Start without enough free memory",
            allowed(c.overcommit),
            "Whether the machine may start when this computer has less free memory than the guest is given.",
            System,
            true,
        ),
        row(
            "config.tpm",
            "TPM 2.0 device",
            on(c.tpm),
            "A security chip for the guest. Windows 11 asks for one.",
            Security,
            true,
        ),
        row(
            "config.secure_boot",
            "Secure Boot",
            c.secure_boot.label().into(),
            "Whether the firmware refuses boot loaders that are not signed. It needs UEFI.",
            Security,
            true,
        ),
        row(
            "config.serial",
            "Serial port",
            c.serial.label().into(),
            "One serial port, written to a log file or offered to a local program through a socket.",
            Ports,
            true,
        ),
        row(
            "config.sound",
            "Sound",
            on(c.sound),
            "Plays the guest's sound on this computer. The guest never gets a microphone.",
            Sound,
            true,
        ),
        row(
            "config.display",
            "Display adapter",
            c.display.label().into(),
            "The graphics card the guest sees. Automatic gives 64-bit guests VirtIO and 32-bit guests Standard VGA. VirtIO 3D draws with a GPU of this computer.",
            Display,
            true,
        ),
        row(
            "config.render_node",
            "Render node",
            c.render_node.clone().unwrap_or_else(|| "Automatic".into()),
            "The GPU of this computer a VirtIO 3D display draws with. Automatic uses the boot GPU's.",
            Display,
            true,
        ),
        row(
            "config.monitors",
            "Monitors",
            c.monitors.to_string(),
            "How many screens the guest has, 1 or 2.",
            Display,
            true,
        ),
        row(
            "config.disk_gib",
            "Disk capacity",
            match &machine.disk {
                Some(_) => format!("{} GiB", c.disk_gib),
                None => format!("{} GiB planned, no disk created yet", c.disk_gib),
            },
            "The size the guest sees. The file on this computer grows only as the guest writes to it.",
            Storage,
            false,
        ),
        row(
            "data_disks",
            "Data disks",
            list(machine.data_disks.iter().map(|disk| format!("{} GiB", disk.gib)).collect()),
            "Extra empty disks beside the system disk. Add or remove one in Settings.",
            Storage,
            true,
        ),
        row(
            "config.network",
            "Network",
            c.network.label().into(),
            match c.network {
                Mode::Disconnected => "The guest has no network adapter.",
                Mode::Nat => "The guest reaches the internet and the local network through this computer.",
                Mode::HostOnly => {
                    "No internet or local network. This computer reaches the guest through port forwarding."
                }
                Mode::Internal => "A private network shared only with other running Internal guests of this library.",
                Mode::Bridged => "The guest would join the local network directly. BoxCraft cannot start this mode.",
            },
            Network,
            false,
        ),
        row(
            "config.network_card",
            "Network card",
            c.network_card.label().into(),
            "The network card the guest sees. AMD PCnet is for systems from before about 2001.",
            Network,
            true,
        ),
        row(
            "config.network_delay_ms",
            "Hold packets",
            match c.network_delay_ms {
                0 => "Off".into(),
                ms => format!("Every {ms} ms"),
            },
            "Holds the guest's network packets and releases them together, to try software on a slow connection.",
            Network,
            true,
        ),
        row(
            "forwards",
            "Port forwarding",
            list(
                machine
                    .forwards
                    .iter()
                    .map(|f| {
                        let protocol = f.protocol.to_string().to_uppercase();
                        format!("{protocol} port {} on this computer to guest port {}", f.host_port, f.guest_port)
                    })
                    .collect(),
            ),
            "Ports on this computer that lead to a service inside the guest.",
            Forwarding,
            true,
        ),
        row(
            "shares",
            "Shared folders",
            list(
                machine
                    .shares
                    .iter()
                    .map(|s| {
                        format!("{} ({}) as “{}”", s.path, if s.read_only { "read-only" } else { "writable" }, s.tag)
                    })
                    .collect(),
            ),
            "Folders of this computer that the guest can mount.",
            Shares,
            false,
        ),
        row(
            "config.remote_display",
            "Remote display",
            match &c.remote_display {
                None => "Off".into(),
                Some(remote) if remote.exposed() => {
                    format!("On, port {} at {}, which other computers can reach", remote.port, remote.address())
                }
                Some(remote) => format!("On, port {}, for this computer only", remote.port),
            },
            "Lets a VNC program see and control the guest's screen while it runs. The protection is weak.",
            RemoteDisplay,
            true,
        ),
        row(
            "config.auto_snapshots",
            "Automatic snapshots",
            match c.auto_snapshots {
                0 => "Off".into(),
                keep => format!("Keeps the newest {keep}"),
            },
            "A snapshot taken before each start from disk, so a bad change can be undone.",
            Snapshots,
            false,
        ),
        row(
            "id",
            "Machine ID",
            machine.id.to_string(),
            "How BoxCraft and its command line tell this machine from the others.",
            Fixed,
            false,
        ),
        row(
            "created",
            "Created",
            machine.created.map_or_else(|| "Not recorded".into(), utc_label),
            "When this machine was added to the library.",
            Fixed,
            false,
        ),
        row(
            "disk",
            "Disk ID",
            machine.disk.as_ref().map_or_else(|| "No disk created yet".into(), |disk| disk.id.to_string()),
            "Names the folder that holds this machine's disk.",
            Fixed,
            false,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use boxcraft_model::{Definition, MachineId};
    use serde_json::{Value, json};

    fn machine(config: Value) -> Machine {
        let mut value =
            json!({"id": MachineId::new_v4(), "config": Definition { name: "Lab".into(), ..Default::default() }});
        for (key, setting) in config.as_object().unwrap() {
            value["config"][key] = setting.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn every_saved_setting_is_described_and_a_change_to_it_shows() {
        // Every optional member set away from its default, so each one is written out.
        let full = machine(json!({
            "display": "virtio", "render_node": "/dev/dri/renderD129", "monitors": 2, "cpus": 2, "disk_controller": "ide", "clipboard": {"to_guest": true, "to_host": true}, "serial": "log", "tpm": true,
            "firmware": "uefi", "architecture": "x86_64", "secure_boot": "capable", "auto_snapshots": 3,
            "processor": {"sockets": 2, "nested": true, "model": "baseline"}, "sound": true, "balloon": true,
            "overcommit": true, "network_delay_ms": 20, "remote_display": {"port": 5901, "address": "0.0.0.0"},
            "notes": "n", "group": "g", "favorite": true, "autostart": true, "clock": "local",
            "keep_running_on_close": true, "network_card": "pcnet", "guest_agent": false, "network": "nat",
        }));
        let plain = machine(json!({}));
        let (full_rows, plain_rows) = (describe(&full), describe(&plain));
        let mut paths = Vec::new();
        for (key, value) in serde_json::to_value(&full).unwrap()["config"].as_object().unwrap() {
            match value.as_object() {
                Some(members) => paths.extend(members.keys().map(|member| format!("config.{key}.{member}"))),
                None => paths.push(format!("config.{key}")),
            }
        }
        assert!(paths.len() > 30, "the fixture lost its members");
        for path in paths {
            let at = full_rows.iter().position(|row| row.holds(&path)).unwrap_or_else(|| panic!("{path} has no row"));
            // Name, guest, memory and capacity are the same in both machines.
            let same = serde_json::to_value(&plain).unwrap().pointer(&format!("/{}", path.replace('.', "/")))
                == serde_json::to_value(&full).unwrap().pointer(&format!("/{}", path.replace('.', "/")));
            assert_eq!(full_rows[at].value == plain_rows[at].value, same, "{path}");
        }
    }

    #[test]
    fn a_json_path_belongs_to_the_setting_that_holds_it() {
        let rows = describe(&machine(json!({})));
        let label = |path: &str| rows.iter().find(|row| row.holds(path)).map(|row| row.label);
        assert_eq!(label("forwards.host_port"), Some("Port forwarding"));
        assert_eq!(label("config.cpus"), Some("Virtual CPUs"));
        assert_eq!(label("disk.id"), Some("Disk ID"));
        // `config.disk_gib` is not a member of `disk`, and `config` alone names no single setting.
        assert_eq!(label("config.disk_gib"), Some("Disk capacity"));
        assert_eq!(label("config"), None);
    }
}
