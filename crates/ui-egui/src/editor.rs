use super::{action, caption, heading};
use boxcraft_engine::{
    Architecture, Clipboard, Clock, CpuModel, DataDisk, Definition, DiskController, DisplayAdapter, Firmware,
    MachineId, Network, NetworkCard, Processor, SecureBoot, Serial, SetupPlan, Status, agent_by_default,
    live_compatibility,
};
use craft_theme::Variant;
use craft_ui::buttons::Button;
use craft_ui::choice::{Checkbox, Segmented};
use craft_ui::contract::{Bind, Entry, Props as _, Show as _, Sizing};
use craft_ui::display::Text;
use craft_ui::pickers::ComboBox;
use craft_ui::text::TextField;
use egui::Ui;
use std::path::PathBuf;

// These are names for the VM definition, not promises of host compatibility.
const GUEST_OS: &[&str] = &[
    "Windows 11",
    "Windows 10",
    "Ubuntu",
    "Ubuntu Server",
    "Fedora",
    "Fedora Silverblue",
    "Debian",
    "Linux Mint",
    "Alpine Linux",
    "Arch Linux",
    "NixOS",
    "Rocky Linux",
    "openSUSE Leap",
    "openSUSE Tumbleweed",
    "Linux",
    "FreeBSD",
    "FreeDOS",
    "Other",
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SettingsPage {
    #[default]
    General,
    Hardware,
    Display,
    Storage,
    Network,
}

pub struct Editor {
    pub id: Option<MachineId>,
    pub iso: Option<PathBuf>,
    /// The image in drive A: and whether the guest may write to it. Linux disk guests only.
    pub floppy: Option<(PathBuf, bool)>,
    iso_boot_modes: Option<(bool, bool)>,
    pub fixed_disk: bool,
    /// The disk that exists belongs to QEMU: it can grow, and on a Mac shares no clipboard.
    pub qemu_disk: bool,
    /// Folder and host bytes of the attached disk, read when Settings opens.
    pub disk_usage: Option<(PathBuf, u64)>,
    /// Data disks as the library holds them. Adding and removing one is its own operation, not part of Save.
    pub data_disks: Vec<DataDisk>,
    pub data_disk_limit: usize,
    new_data_disk: String,
    confirm_data_disk: Option<MachineId>,
    hint: String,
    expanded: bool,
    settings_page: SettingsPage,
    suggested: Definition,
    name: String,
    guest: String,
    guest_options: Vec<Entry<String>>,
    guest_overridden: bool,
    cpus: String,
    memory: String,
    disk: String,
    network: Network,
    architecture: Architecture,
    firmware: Firmware,
    display: DisplayAdapter,
    monitors: u8,
    clipboard: Clipboard,
    auto_snapshots: u8,
    tpm: bool,
    /// Why this host cannot run a TPM, read once when the settings open.
    tpm_missing: Option<String>,
    secure_boot: SecureBoot,
    /// The saved setting. A machine with a disk needs a new variables file to leave it.
    secure_boot_saved: SecureBoot,
    /// The user agreed to that new variables file.
    pub replace_variables: bool,
    /// Why this host has no firmware for Supported and for Enforcing, read once when the settings open.
    secure_boot_missing: [Option<String>; 2],
    sockets: String,
    processor: Processor,
    serial: Serial,
    sound: bool,
    balloon: bool,
    overcommit: bool,
    network_delay: String,
    /// Carried through unchanged. It is edited on the Remote display page.
    remote_display: Option<boxcraft_engine::RemoteDisplay>,
    notes: String,
    group: String,
    favorite: bool,
    autostart: bool,
    clock: Clock,
    keep_running_on_close: bool,
    network_card: NetworkCard,
    disk_controller: DiskController,
    /// None follows the guest label, as the saved definition does.
    guest_agent: Option<bool>,
}

pub enum Event {
    ChooseIso,
    ChooseFloppy,
    RevealDisk,
    AddDataDisk(u32),
    RemoveDataDisk(MachineId),
    Catalog,
    Save(Option<AfterSave>),
    Cancel,
}

#[derive(Clone, Copy)]
pub(super) enum AfterSave {
    Start,
    ReviewInstall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BootOffer {
    None,
    Live,
    LiveAndInstall,
}

impl Editor {
    pub fn new(id: Option<MachineId>, config: Definition) -> Self {
        Self {
            id,
            iso: None,
            floppy: None,
            iso_boot_modes: None,
            fixed_disk: false,
            qemu_disk: false,
            disk_usage: None,
            data_disks: Vec::new(),
            data_disk_limit: 0,
            new_data_disk: String::new(),
            confirm_data_disk: None,
            hint: String::new(),
            expanded: true,
            settings_page: SettingsPage::default(),
            suggested: config.clone(),
            name: config.name,
            guest: config.guest,
            guest_options: GUEST_OS.iter().map(|&name| Entry::new(name.to_owned(), name)).collect(),
            guest_overridden: id.is_some(),
            cpus: config.cpus.to_string(),
            memory: config.memory_mib.to_string(),
            disk: config.disk_gib.to_string(),
            network: config.network,
            architecture: config.architecture,
            firmware: config.firmware,
            display: config.display,
            monitors: config.monitors,
            auto_snapshots: config.auto_snapshots,
            clipboard: config.clipboard,
            tpm: config.tpm,
            tpm_missing: boxcraft_engine::tpm_available().err(),
            secure_boot: config.secure_boot,
            secure_boot_saved: config.secure_boot,
            replace_variables: false,
            secure_boot_missing: [SecureBoot::Capable, SecureBoot::Enforcing]
                .map(|mode| boxcraft_engine::secure_boot_available(mode).err()),
            sockets: config.processor.sockets.to_string(),
            processor: config.processor,
            serial: config.serial,
            sound: config.sound,
            balloon: config.balloon,
            overcommit: config.overcommit,
            network_delay: config.network_delay_ms.to_string(),
            remote_display: config.remote_display,
            notes: config.notes,
            group: config.group,
            favorite: config.favorite,
            autostart: config.autostart,
            clock: config.clock,
            network_card: config.network_card,
            disk_controller: config.disk_controller,
            guest_agent: config.guest_agent,
            keep_running_on_close: config.keep_running_on_close,
        }
    }

    /// Show the Settings section that owns a setting. Display is offered only where Settings has it.
    pub(super) fn open_on(&mut self, place: boxcraft_engine::Place) {
        use boxcraft_engine::Place;
        self.settings_page = match place {
            Place::Hardware => SettingsPage::Hardware,
            Place::Display if super::PERSISTENT_HOST => SettingsPage::Display,
            Place::Storage => SettingsPage::Storage,
            Place::Network => SettingsPage::Network,
            _ => SettingsPage::General,
        };
    }

    pub fn suggest(&mut self, iso: PathBuf, plan: SetupPlan) {
        let old = &self.suggested;
        let next = plan.config;
        // Switching installers updates untouched defaults, preserving overrides.
        if self.name.is_empty() || self.name == old.name {
            self.name.clone_from(&next.name);
        }
        if !self.guest_overridden {
            self.guest.clone_from(&next.guest);
        }
        if self.cpus == old.cpus.to_string() {
            self.cpus = next.cpus.to_string();
        }
        if self.memory == old.memory_mib.to_string() {
            self.memory = next.memory_mib.to_string();
        }
        if self.disk == old.disk_gib.to_string() {
            self.disk = next.disk_gib.to_string();
        }
        if self.architecture == old.architecture {
            self.architecture = next.architecture;
        }
        if self.firmware == old.firmware {
            self.firmware = next.firmware;
        }
        // Only Windows 11 media suggests these two, and only when this host has both.
        if self.secure_boot == old.secure_boot {
            self.secure_boot = next.secure_boot;
        }
        if self.tpm == old.tpm {
            self.tpm = next.tpm;
        }
        self.expanded = next.name.is_empty()
            || self.architecture != next.architecture
            || self.firmware != next.firmware
            || self.cpus != next.cpus.to_string()
            || self.memory != next.memory_mib.to_string()
            || self.disk != next.disk_gib.to_string();
        self.suggested = next;
        self.iso = Some(iso);
        self.iso_boot_modes = plan.boot.map(|m| (m.bios, m.uefi));
        let modes = match self.iso_boot_modes {
            Some((true, true)) => " · BIOS and UEFI",
            Some((true, false)) => " · BIOS",
            Some((false, true)) => " · UEFI",
            _ => "",
        };
        self.hint = format!(
            "{} · {}{modes}\n{}",
            plan.source,
            plan.architecture.unwrap_or("Architecture unknown"),
            plan.guidance
        );
    }

    pub fn definition(&self) -> Result<Definition, String> {
        let definition = Definition {
            name: self.name.trim().to_owned(),
            guest: self.guest.trim().to_owned(),
            cpus: self.cpus.trim().parse().map_err(|_| "Enter a whole CPU count")?,
            memory_mib: self.memory.trim().parse().map_err(|_| "Enter memory in whole MiB")?,
            disk_gib: self.disk.trim().parse().map_err(|_| "Enter disk size in whole GiB")?,
            network: self.network,
            architecture: self.architecture,
            firmware: self.firmware,
            display: self.display,
            monitors: self.monitors,
            clipboard: self.clipboard,
            auto_snapshots: self.auto_snapshots,
            tpm: self.tpm,
            secure_boot: self.secure_boot,
            processor: Processor {
                sockets: self.sockets.trim().parse().map_err(|_| "Enter a whole socket count")?,
                ..self.processor
            },
            serial: self.serial,
            sound: self.sound,
            balloon: self.balloon,
            overcommit: self.overcommit,
            network_delay_ms: self
                .network_delay
                .trim()
                .parse()
                .map_err(|_| "Enter the packet delay in whole milliseconds")?,
            remote_display: self.remote_display,
            notes: self.notes.trim().to_owned(),
            group: self.group.trim().to_owned(),
            favorite: self.favorite,
            autostart: self.autostart,
            clock: self.clock,
            keep_running_on_close: self.keep_running_on_close,
            network_card: self.network_card,
            disk_controller: self.disk_controller,
            // A choice that matches the label's default is not saved, so it follows a later change of label.
            guest_agent: self.guest_agent.filter(|&on| on != agent_by_default(self.guest.trim())),
        };
        definition.validate().map_err(|err| err.to_string())?;
        Ok(definition)
    }

    fn boot_offer(&self, status: &Status, session_open: bool) -> Result<BootOffer, String> {
        if self.id.is_some() || self.iso.is_none() {
            return Ok(BootOffer::None);
        }
        if session_open {
            return Err("Finish or detach the current session before starting another.".into());
        }
        match status {
            Status::Unavailable { reason } => return Err(reason.clone()),
            Status::Available { .. } | Status::NativeReady => {}
            _ => return Err("Live boot is unavailable on this host.".into()),
        }
        let config = self.definition()?;
        // Apple's framework shows no picture for Windows. QEMU runs Windows on Arm, and emulates x86.
        if cfg!(target_os = "macos")
            && self.suggested.guest.starts_with("Windows")
            && !boxcraft_engine::hypervisor_qemu(&config)
            && !boxcraft_engine::emulates(&config)
        {
            return Err("Apple Virtualization does not run Windows guests. Install QEMU with `brew install qemu` to run Windows on Arm.".into());
        }
        let firmware = live_compatibility(&config)?;
        if let Some((bios, uefi)) = self.iso_boot_modes
            && ((firmware == Firmware::Bios && !bios) || (firmware == Firmware::Uefi && !uefi))
        {
            return Err(format!(
                "This ISO does not advertise {} boot. Check the firmware in Customize hardware.",
                firmware.label()
            ));
        }
        if let Status::Available { max_vcpus, .. } = status
            && usize::from(config.cpus) > *max_vcpus
        {
            return Err(format!("This host allows up to {max_vcpus} virtual CPUs."));
        }
        // An x86 machine on a Mac installs to a QEMU disk under emulation, or runs live only without QEMU.
        Ok(if boxcraft_engine::emulates(&config) && boxcraft_engine::find_qemu().is_err() {
            BootOffer::Live
        } else if (super::PERSISTENT_HOST && matches!(status, Status::Available { .. }))
            || ((super::APPLE_MANAGED_HOST || super::HYPERV_MANAGED_HOST) && matches!(status, Status::NativeReady))
        {
            BootOffer::LiveAndInstall
        } else {
            BootOffer::Live
        })
    }

    pub fn show(&mut self, ui: &mut Ui, status: &Status, session_open: bool) -> Option<Event> {
        let mut event = None;
        let new = self.id.is_none();
        if new {
            self.setup(ui, &mut event);
        } else {
            self.settings(ui, &mut event);
        }
        ui.add_space(18.);
        let boot = self.boot_offer(status, session_open);
        if new {
            caption(
                ui,
                match &boot {
                    Ok(BootOffer::LiveAndInstall) => {
                        "Install to a writable disk, or preview the ISO without saving guest changes."
                    }
                    Ok(BootOffer::Live) => {
                        "This preview boots the ISO without a writable disk or network. Changes are discarded at power off."
                    }
                    Ok(BootOffer::None) => "Choose or download an ISO to start the machine from here.",
                    Err(reason) => reason,
                },
            );
        } else if self.fixed_disk {
            caption(ui, "CPU, memory and network changes apply at the next disk boot.");
        }
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            let start = matches!(boot, Ok(BootOffer::Live | BootOffer::LiveAndInstall));
            let install = matches!(boot, Ok(BootOffer::LiveAndInstall));
            if install && action(ui, "Create and Install…", "drive", Variant::PRIMARY) {
                event = Some(Event::Save(Some(AfterSave::ReviewInstall)));
            }
            if start
                && action(
                    ui,
                    "Create and Preview",
                    "play_filled",
                    if install { Variant::SECONDARY } else { Variant::PRIMARY },
                )
            {
                event = Some(Event::Save(Some(AfterSave::Start)));
            }
            if action(
                ui,
                if start {
                    "Create only"
                } else if new {
                    "Create machine"
                } else {
                    "Save changes"
                },
                "save",
                if start { Variant::SECONDARY } else { Variant::PRIMARY },
            ) {
                event = Some(Event::Save(None));
            }
            if Button::new("Cancel").show(ui).clicked() {
                event = Some(Event::Cancel);
            }
        });
        event
    }

    fn setup(&mut self, ui: &mut Ui, event: &mut Option<Event>) {
        heading(ui, "New virtual machine");
        caption(ui, "Choose an installer for suggested settings, or fill in the details yourself.");
        ui.add_space(12.);
        ui.horizontal(|ui| {
            if action(ui, "Choose ISO", "folder_open", Variant::SECONDARY) {
                *event = Some(Event::ChooseIso);
            }
            if action(ui, "Download ISO", "arrow_line_down", Variant::GHOST) {
                *event = Some(Event::Catalog);
            }
            if let Some(iso) = &self.iso {
                Text::new(iso.file_name().unwrap_or_default().to_string_lossy().into_owned()).show(ui);
            }
        });
        if !self.hint.is_empty() {
            caption(ui, &self.hint);
        }
        ui.add_space(18.);
        super::section(ui, "Machine");
        self.general(ui);
        ui.add_space(14.);
        super::section(ui, "Hardware");
        if self.expanded {
            self.hardware(ui);
            if super::MANAGED_DISK_HOST {
                self.disk_capacity(ui);
            }
            if super::DISK_NETWORK_HOST {
                self.network_choices(ui);
            }
        } else {
            let mut resources = format!(
                "{} {}   ·   {} MiB memory",
                self.cpus,
                if self.cpus == "1" { "virtual CPU" } else { "virtual CPUs" },
                self.memory,
            );
            if super::MANAGED_DISK_HOST {
                resources.push_str(&format!("   ·   {} GiB for installation", self.disk));
            }
            if super::DISK_NETWORK_HOST {
                resources.push_str(&format!("   ·   {}", self.network.label()));
            }
            Text::new(resources).show(ui);
            caption(ui, &format!("{}  ·  Firmware  {}", self.architecture.label(), self.firmware.label()));
            if action(ui, "Customize hardware", "settings", Variant::SECONDARY) {
                self.expanded = true;
            }
        }
    }

    fn settings(&mut self, ui: &mut Ui, event: &mut Option<Event>) {
        heading(ui, "Machine settings");
        caption(ui, &self.suggested.name);
        ui.add_space(12.);
        let mut sections = vec![
            Entry::new(SettingsPage::General, "General"),
            Entry::new(SettingsPage::Hardware, "Hardware"),
            Entry::new(SettingsPage::Storage, "Storage"),
            Entry::new(SettingsPage::Network, "Network"),
        ];
        // Only QEMU reads the adapter. Hyper-V and Apple guests get their backend's own display.
        if super::PERSISTENT_HOST {
            sections.insert(2, Entry::new(SettingsPage::Display, "Display"));
        }
        Segmented::new("Settings section", Bind::bound(&mut self.settings_page), &sections).show(ui);
        ui.separator();
        ui.add_space(8.);
        match self.settings_page {
            SettingsPage::General => {
                self.general(ui);
                field(ui, "Group", &mut self.group, "No group");
                ui.horizontal(|ui| {
                    field_label(ui, "Notes");
                    ui.allocate_ui(egui::vec2(ui.available_width(), 96.), |ui| {
                        TextField::new("Notes", Bind::bound(&mut self.notes))
                            .id_salt("Notes")
                            .placeholder("What this machine is for")
                            .lines(4)
                            .wraps()
                            .limit(2000)
                            .sizing(Sizing::Fill)
                            .show(ui);
                    });
                });
                Checkbox::new(Bind::bound(&mut self.favorite)).label("Favorite, listed first in its group").show(ui);
                caption(
                    ui,
                    "Machines with the same group name are listed under one heading. Type a new name to start a group. Group, notes and favorite only organize the list and never touch the disk.",
                );
                if super::PERSISTENT_HOST {
                    ui.add_space(14.);
                    super::section(ui, "Clipboard");
                    Checkbox::new(Bind::bound(&mut self.clipboard.to_guest))
                        .label("Allow sending host clipboard text to the guest")
                        .show(ui);
                    Checkbox::new(Bind::bound(&mut self.clipboard.to_host))
                        .label("Allow copying guest clipboard text to the host")
                        .show(ui);
                    caption(
                        ui,
                        "Off by default. The guest must run spice-vdagent, otherwise nothing is shared. Text only, up to 64 KiB, from the console's Devices menu after the next disk boot.",
                    );
                    // Only a QEMU disk guest has the channel.
                    ui.add_space(14.);
                    super::section(ui, "Guest agent");
                    let before = self.guest_agent.unwrap_or_else(|| agent_by_default(self.guest.trim()));
                    let mut on = before;
                    Checkbox::new(Bind::bound(&mut on)).label("Add the guest agent channel").show(ui);
                    if on != before {
                        self.guest_agent = Some(on);
                    }
                    caption(
                        ui,
                        "On by default, except for guests labelled DOS, OS/2, ReactOS or a Windows before 10: they have no agent and ask for a driver for the channel's device. Guest details, sending and fetching files, time sync and guest commands need the channel and qemu-guest-agent running in the guest. It applies at the next start from disk and moves the machine's other devices by one slot, which an installed system notices. A machine that shares its clipboard keeps the channel's controller.",
                    );
                    // Only a QEMU disk guest on Linux keeps running without its window, and only QEMU reads the clock.
                    ui.add_space(14.);
                    super::section(ui, "Power and clock");
                    Checkbox::new(Bind::bound(&mut self.autostart)).label("Start when BoxCraft opens").show(ui);
                    caption(
                        ui,
                        "Off by default. When the BoxCraft desktop opens, powered-off machines with this setting start from disk in the background, one after another, and the status line names them. Nothing starts before you log in or while BoxCraft is closed: there is no system service. To start them without the desktop, run boxcraft-cli autostart from your own login script.",
                    );
                    Checkbox::new(Bind::bound(&mut self.keep_running_on_close))
                        .label("Keep running when the BoxCraft window closes")
                        .show(ui);
                    caption(
                        ui,
                        "Off by default: closing the window while this machine's console is open asks whether to keep it running or cut power. With this on, the guest keeps running in the background without the question.",
                    );
                    choices(ui, "Hardware clock", &mut self.clock, Clock::ALL, Clock::label);
                    caption(
                        ui,
                        "What the guest's hardware clock reads at the next start from disk. UTC suits Linux guests. Windows guests expect host local time. When a paused guest is resumed, BoxCraft sets its clock from this computer if the guest runs qemu-guest-agent, and says so when it does not. A host sleep is not detected: run boxcraft-cli sync-time afterwards.",
                    );
                } else if super::APPLE_MANAGED_HOST && self.qemu_disk && !self.clipboard.both() {
                    ui.add_space(14.);
                    super::section(ui, "Clipboard");
                    caption(
                        ui,
                        "Not offered for this machine: its disk belongs to QEMU, which shares the clipboard on Linux only so far.",
                    );
                } else if super::APPLE_MANAGED_HOST {
                    ui.add_space(14.);
                    super::section(ui, "Clipboard");
                    // A one-way choice saved on another host stays as it is until this box changes.
                    let was = self.clipboard.both();
                    let mut both = was;
                    Checkbox::new(Bind::bound(&mut both)).label("Share the clipboard with the guest").show(ui);
                    if both != was {
                        self.clipboard = Clipboard { to_guest: both, to_host: both };
                    }
                    if self.qemu_disk {
                        caption(
                            ui,
                            "This machine's disk belongs to QEMU, which shares the clipboard on Linux only so far: it will not start until this is turned off.",
                        );
                    }
                    caption(
                        ui,
                        "Off by default. While the guest runs in BoxCraft's console after the next disk boot, macOS keeps this Mac's clipboard and the guest's in step by itself, in both directions. Everything you copy on this Mac is offered to the guest, and what the guest copies replaces your clipboard. macOS cannot limit this to one direction or to a size. The guest must run spice-vdagent, otherwise nothing is shared.",
                    );
                }
            }
            SettingsPage::Hardware => {
                self.hardware(ui);
                // Only QEMU has the choice, and a 32-bit guest is on the legacy PC already.
                if super::PERSISTENT_HOST && self.architecture.resolved() != Architecture::X86 {
                    choices(
                        ui,
                        "Disk controller",
                        &mut self.disk_controller,
                        DiskController::ALL,
                        DiskController::label,
                    );
                    caption(
                        ui,
                        "SATA by default. IDE gives a 64-bit guest the legacy PC that 32-bit guests always have, for systems that look for their disk and CD on IDE ports only, such as TempleOS. It applies at the next start and leaves room for 1 data disk. A system installed on one controller may not start on the other.",
                    );
                }
                // Only a QEMU disk boot has the balloon and the host memory check.
                if super::PERSISTENT_HOST {
                    ui.add_space(14.);
                    super::section(ui, "Memory management");
                    Checkbox::new(Bind::bound(&mut self.balloon)).label("Add a memory balloon").show(ui);
                    caption(
                        ui,
                        "Off by default. At the next disk boot the console's Devices menu can lower the running guest's memory to as little as a quarter, 256 MiB at least, and give it back. The guest needs the virtio balloon driver, which Linux includes; a guest without it keeps all its memory.",
                    );
                    Checkbox::new(Bind::bound(&mut self.overcommit))
                        .label("Allow starting without enough free host memory")
                        .show(ui);
                    caption(
                        ui,
                        "Off by default. A start is refused when the memory above exceeds what this computer has available, because the computer would swap or the kernel would stop programs.",
                    );
                }
                // swtpm runs beside QEMU only. Other hosts keep a saved choice and refuse to start it.
                if super::PERSISTENT_HOST {
                    ui.add_space(14.);
                    super::section(ui, "Trusted Platform Module");
                    Checkbox::new(Bind::bound(&mut self.tpm)).label("Add a TPM 2.0 device").show(ui);
                    caption(
                        ui,
                        "Off by default. Applies at the next start from disk. Its keys stay unencrypted in the machine folder and move to Trash with the disk. While it is on, snapshots and exports are refused, and a clone starts with a new, empty TPM.",
                    );
                    if let Some(reason) = self.tpm_missing.as_ref().filter(|_| self.tpm) {
                        caption(ui, reason);
                    }
                }
                // Only a QEMU disk boot on Linux configures it. Other hosts refuse to start a machine that has it on.
                if super::PERSISTENT_HOST {
                    ui.add_space(14.);
                    super::section(ui, "Secure Boot");
                    self.secure_boot(ui);
                }
                // Only a QEMU disk boot has the port.
                if super::PERSISTENT_HOST {
                    ui.add_space(14.);
                    super::section(ui, "Serial");
                    choices(ui, "Serial port", &mut self.serial, Serial::ALL, Serial::label);
                    caption(
                        ui,
                        "Off by default. Log file keeps what the guest writes to its first serial port in the VM's folder, up to 2 MiB, shown from the troubleshooting log page. Socket gives one local program at a time a private Unix socket in the VM's folder; boxcraft-cli serial-socket prints its path. Nothing listens on the network. Serial output can contain anything the guest prints, including passwords. Applies at the next start from disk, never during guided setup.",
                    );
                }
                // Only the QEMU disk boot on Linux has a sound card.
                if super::PERSISTENT_HOST {
                    ui.add_space(14.);
                    super::section(ui, "Sound");
                    Checkbox::new(Bind::bound(&mut self.sound)).label("Play guest sound on this computer").show(ui);
                    caption(
                        ui,
                        "Off by default. Adds an Intel HD Audio card for playback through PulseAudio or PipeWire at the next disk boot. The guest gets no microphone. Adjust or mute it in the host's volume mixer. Guided installs and live ISO sessions have no sound.",
                    );
                }
            }
            SettingsPage::Display => {
                choices(ui, "Adapter", &mut self.display, DisplayAdapter::ALL, DisplayAdapter::label);
                readout(ui, "This machine gets", self.display.resolved(self.architecture).label());
                caption(
                    ui,
                    "Standard VGA is the compatible choice for guests without a VirtIO display driver. Resize guest to window needs VirtIO. Automatic gives 64-bit guests VirtIO and 32-bit guests Standard VGA. The setting applies at the next start.",
                );
                ui.add_space(14.);
                choices(ui, "Monitors", &mut self.monitors, &[1, 2], |count| if count == 2 { "2" } else { "1" });
                caption(
                    ui,
                    "A second monitor needs a 64-bit guest on the VirtIO adapter with a VirtIO display driver, such as a Linux desktop. It applies at the next start from disk. The console shows one monitor at a time: choose View → Monitor 2. The pointer lands correctly while the guest keeps monitor 2 to the right of monitor 1, which is where a Linux desktop puts it. Guided installs, starts from the installer disc and live ISO sessions have one monitor.",
                );
            }
            SettingsPage::Storage => self.storage(ui, event),
            SettingsPage::Network => {
                if super::DISK_NETWORK_HOST {
                    self.network_choices(ui);
                    caption(ui, "This setting takes effect on the next disk boot. Live ISO sessions are offline.");
                    if super::HYPERV_MANAGED_HOST {
                        caption(
                            ui,
                            "NAT attaches the guest to the Hyper-V Default Switch. Port forwarding is not available on Windows: this computer reaches the guest at the guest's own address.",
                        );
                    }
                } else {
                    readout(ui, "Saved network", self.network.label());
                    caption(ui, "Guests on this host run offline. The saved configuration is unchanged.");
                }
            }
        }
    }

    /// Data disks of a Linux disk guest. Each action runs at once on the powered-off machine.
    fn data_disk_rows(&mut self, ui: &mut Ui, event: &mut Option<Event>) {
        ui.add_space(14.);
        super::section(ui, "Data disks");
        for (index, disk) in self.data_disks.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                field_label(ui, "Data disk");
                Text::new(format!("{}   ·   {} GiB", index + 1, disk.gib)).show(ui);
                if self.confirm_data_disk == Some(disk.id) {
                    Text::new("Delete this disk and everything on it?").show(ui);
                    if action(ui, "Delete disk", "trash", Variant::PRIMARY) {
                        *event = Some(Event::RemoveDataDisk(disk.id));
                        self.confirm_data_disk = None;
                    }
                    if Button::new("Keep").show(ui).clicked() {
                        self.confirm_data_disk = None;
                    }
                } else if action(ui, "Remove…", "trash", Variant::GHOST) {
                    self.confirm_data_disk = Some(disk.id);
                }
            });
        }
        if self.data_disks.len() < self.data_disk_limit {
            field(ui, "New disk (GiB)", &mut self.new_data_disk, "GiB");
            let size = self.new_data_disk.trim().parse().ok().filter(|gib| *gib > 0);
            let add = Button::new("Add data disk").variant(Variant::SECONDARY).enabled(size.is_some()).show(ui);
            if let (true, Some(gib)) = (add.clicked(), size) {
                *event = Some(Event::AddDataDisk(gib));
                self.new_data_disk.clear();
            }
        }
        caption(
            ui,
            "An empty disk the guest partitions and formats itself. Adding or removing one happens at once, while the machine is powered off. Removing a disk deletes its file for good. A 64-bit machine takes 3 data disks, and a 32-bit machine or one with an IDE disk controller takes 1. A machine with data disks cannot create or restore snapshots, be cloned or be exported as an appliance.",
        );
    }

    /// One row per device: the system disk, data disks on Linux and a single optical drive.
    fn storage(&mut self, ui: &mut Ui, event: &mut Option<Event>) {
        super::section(ui, "Hard disk");
        self.disk_capacity(ui);
        if let Some((_, used)) = &self.disk_usage {
            readout(ui, "Used", &format!("{} on this computer", super::activity::bytes(*used)));
            if action(ui, "Show folder", "folder_open", Variant::SECONDARY) {
                *event = Some(Event::RevealDisk);
            }
        }
        caption(
            ui,
            if self.fixed_disk && (super::PERSISTENT_HOST || self.qemu_disk) {
                "The disk file grows as the guest writes to it. To enlarge the disk, enter a larger capacity and save while the machine is powered off and has no snapshots. It cannot shrink, and the guest must then extend its own partitions. Architecture and firmware are fixed. Snapshots, Clone and Remove are on the machine overview."
            } else if self.fixed_disk {
                "The disk grows as the guest writes to it. Its capacity, architecture and firmware are fixed. Snapshots, Clone and Remove are on the machine overview."
            } else if super::MANAGED_DISK_HOST {
                "Not created yet. Saving this capacity does not create a disk. Create one from the machine overview."
            } else {
                "This is a planned capacity. This host currently supports live ISOs, not writable virtual disks."
            },
        );
        if self.fixed_disk && super::PERSISTENT_HOST {
            self.data_disk_rows(ui, event);
        }
        ui.add_space(14.);
        super::section(ui, "Optical drive");
        let disc = self.iso.as_ref().and_then(|iso| iso.file_name()).map(|name| name.to_string_lossy().into_owned());
        readout(ui, "Disc", disc.as_deref().unwrap_or("Empty"));
        ui.horizontal_wrapped(|ui| {
            if action(ui, "Choose ISO…", "folder_open", Variant::SECONDARY) {
                *event = Some(Event::ChooseIso);
            }
            if self.iso.is_some() && action(ui, "Remove disc", "x_circle", Variant::GHOST) {
                self.iso = None;
            }
        });
        caption(
            ui,
            if super::PERSISTENT_HOST {
                "Read-only. The disc applies when you save and is remembered on this computer until you remove it. Start from disk inserts it and boots the disk. Boot installer boots the disc once."
            } else {
                "Read-only. The disc applies when you save and stays selected until you close BoxCraft."
            },
        );
        // Only QEMU disk guests on Linux have the drive. Hyper-V and Apple guests are not offered one.
        if self.fixed_disk && super::PERSISTENT_HOST {
            self.floppy_rows(ui, event);
        }
    }

    fn floppy_rows(&mut self, ui: &mut Ui, event: &mut Option<Event>) {
        ui.add_space(14.);
        super::section(ui, "Floppy drive");
        let name = self
            .floppy
            .as_ref()
            .and_then(|(image, _)| image.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        readout(ui, "Disk", name.as_deref().unwrap_or("Empty"));
        ui.horizontal_wrapped(|ui| {
            if action(ui, "Choose floppy image…", "folder_open", Variant::SECONDARY) {
                *event = Some(Event::ChooseFloppy);
            }
            if self.floppy.is_some() && action(ui, "Remove floppy", "x_circle", Variant::GHOST) {
                self.floppy = None;
            }
        });
        if let Some((_, writable)) = &mut self.floppy {
            Checkbox::new(Bind::bound(writable)).label("Let the guest write to this image").show(ui);
        }
        caption(
            ui,
            "Drive A: for installers and boot disks that come on floppies. A raw image of a standard size, from 160 KB to 2.88 MB. Write-protected unless you allow writing. It applies when you save and is remembered on this computer. A floppy in the drive boots before the disk, so remove it when the installer is done. While the guest runs, change or eject the disk from the console's Devices menu.",
        );
    }

    fn general(&mut self, ui: &mut Ui) {
        field(ui, "Name", &mut self.name, "My virtual machine");
        self.guest_picker(ui);
    }

    fn guest_picker(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            field_label(ui, "Guest OS");
            ui.allocate_ui(egui::vec2(ui.available_width(), 30.), |ui| {
                let picked = ComboBox::new("Guest OS", Bind::bound(&mut self.guest), &self.guest_options)
                    .id_salt("Guest OS")
                    .placeholder("Choose an operating system")
                    .sizing(Sizing::Fill)
                    .show(ui);
                self.guest_overridden |= picked.edit.response.changed() || picked.edit.submitted;
            });
        });
    }

    fn secure_boot(&mut self, ui: &mut Ui) {
        if self.firmware != Firmware::Uefi
            || self.architecture == Architecture::X86
            || self.disk_controller == DiskController::Ide
        {
            caption(ui, "Secure Boot needs UEFI firmware on a 64-bit machine with the SATA disk controller.");
            return;
        }
        choices(ui, "Secure Boot", &mut self.secure_boot, SecureBoot::ALL, SecureBoot::label);
        let (about, missing) = match self.secure_boot {
            SecureBoot::Off => ("Off by default. The firmware has no Secure Boot.", None),
            SecureBoot::Capable => (
                "The firmware can do Secure Boot, but no keys are enrolled, so it checks no signatures and the guest reports Secure Boot as off. This protects nothing. Windows 11 Setup accepts it together with a TPM.",
                self.secure_boot_missing[0].as_ref(),
            ),
            SecureBoot::Enforcing => (
                "The machine starts from this computer's variables file with keys enrolled, usually Microsoft's, and its firmware refuses boot loaders those keys did not sign. The guest's firmware setup can still remove the keys.",
                self.secure_boot_missing[1].as_ref(),
            ),
        };
        caption(ui, about);
        if let Some(reason) = missing {
            caption(ui, reason);
        }
        if self.fixed_disk && self.secure_boot != self.secure_boot_saved {
            caption(ui, boxcraft_engine::SECURE_BOOT_CHANGE);
            Checkbox::new(Bind::bound(&mut self.replace_variables))
                .label("Replace this machine's UEFI variables file")
                .show(ui);
        }
    }

    fn hardware(&mut self, ui: &mut Ui) {
        if self.fixed_disk {
            readout(ui, "Architecture", self.architecture.label());
            readout(ui, "Firmware", self.firmware.label());
            caption(ui, "Architecture and firmware are fixed for the attached virtual disk.");
        } else {
            choices(ui, "Architecture", &mut self.architecture, Architecture::ALL, Architecture::label);
            choices(ui, "Firmware", &mut self.firmware, Firmware::ALL, Firmware::label);
        }
        field(ui, "Virtual CPUs", &mut self.cpus, "Count");
        // Only QEMU reads the processor settings. Hyper-V and Apple guests get the count alone.
        if super::PERSISTENT_HOST {
            self.processor(ui);
        }
        field(ui, "Memory (MiB)", &mut self.memory, "MiB");
    }

    fn processor(&mut self, ui: &mut Ui) {
        field(ui, "Sockets", &mut self.sockets, "Count");
        let cores = match (self.cpus.trim().parse::<u16>(), self.sockets.trim().parse::<u16>()) {
            (Ok(cpus), Ok(sockets)) if sockets > 0 && cpus.is_multiple_of(sockets) => (cpus / sockets).to_string(),
            _ => "The sockets must divide the virtual CPUs evenly".into(),
        };
        readout(ui, "Cores per socket", &cores);
        choices(ui, "CPU model", &mut self.processor.model, CpuModel::ALL, CpuModel::label);
        let host = &*super::NESTED;
        ui.horizontal_wrapped(|ui| {
            field_label(ui, "Nested virtualization");
            for (choice, label) in [(None, "Follow CPU model"), (Some(true), "Expose"), (Some(false), "Hide")] {
                let selected = self.processor.nested == choice;
                if Button::new(label)
                    .variant(if selected { Variant::PRIMARY } else { Variant::SECONDARY })
                    .selected(selected)
                    .enabled(choice != Some(true) || host.is_ok())
                    .show(ui)
                    .clicked()
                {
                    self.processor.nested = choice;
                }
            }
        });
        let exposed = self.processor.exposes_virtualization(host.is_ok());
        readout(ui, "This machine gets", if exposed { "Virtualization exposed" } else { "Virtualization hidden" });
        caption(
            ui,
            match host {
                Ok(_) => {
                    "Host passthrough gives the guest this computer's processor, including its virtualization extension unless hidden. Baseline is a fixed older Intel model for guests that must not depend on this processor. The settings apply at the next start."
                }
                Err(reason) => reason,
            },
        );
    }

    fn disk_capacity(&mut self, ui: &mut Ui) {
        if !self.fixed_disk {
            field(ui, "Planned disk (GiB)", &mut self.disk, "GiB");
        } else if super::PERSISTENT_HOST {
            field(ui, "Disk capacity (GiB)", &mut self.disk, "GiB");
        } else {
            readout(ui, "Disk capacity", &format!("{} GiB", self.disk));
        }
    }

    fn network_choices(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            field_label(ui, "Network");
            for mode in Network::ALL {
                if Button::new(mode.label())
                    .variant(if self.network == mode { Variant::PRIMARY } else { Variant::SECONDARY })
                    .selected(self.network == mode)
                    .enabled(network_offered(mode))
                    .show(ui)
                    .clicked()
                {
                    self.network = mode;
                }
            }
        });
        if super::PERSISTENT_HOST {
            caption(ui, network_note(self.network));
            // Only where QEMU builds the adapter. Hidden while Disconnected or Bridged, which have none.
            if matches!(self.network, Network::Nat | Network::HostOnly | Network::Internal) {
                choices(ui, "Network card", &mut self.network_card, NetworkCard::ALL, NetworkCard::label);
                caption(
                    ui,
                    "Intel e1000 by default. AMD PCnet is for DOS and other systems from before about 2001, which have no e1000 driver. It applies at the next start from disk. Guided Ubuntu setup prepares the network for the e1000 only.",
                );
            }
            if self.id.is_some() && matches!(self.network, Network::Nat | Network::HostOnly | Network::Internal) {
                field(ui, "Hold packets (ms)", &mut self.network_delay, "ms");
                caption(
                    ui,
                    "0 is off. Otherwise QEMU holds this adapter's packets in both directions and releases them together every so many milliseconds, up to 1000. A reply from another computer takes between one and two intervals longer, and transfers slow down sharply. This is not a fixed latency, a bandwidth limit or packet loss.",
                );
            }
        }
    }
}

/// Whether a disk guest on this host can start with the mode. Only QEMU on Linux goes beyond NAT.
pub(super) fn network_offered(mode: Network) -> bool {
    match mode {
        Network::Disconnected | Network::Nat => true,
        Network::HostOnly | Network::Internal => super::PERSISTENT_HOST || !super::DISK_NETWORK_HOST,
        Network::Bridged => !super::DISK_NETWORK_HOST,
    }
}

/// What the selected mode gives a QEMU disk guest on Linux. Bridged stays disabled there.
fn network_note(mode: Network) -> &'static str {
    match mode {
        Network::Disconnected => "Disconnected: the guest has no network adapter.",
        Network::Nat => {
            "NAT: the guest reaches the internet, the LAN and this computer. This computer reaches the guest through port forwarding."
        }
        Network::HostOnly => {
            "Host-only: no internet or LAN. This computer reaches the guest through port forwarding, and the guest cannot open connections to this computer."
        }
        Network::Internal => {
            "Internal: a private segment shared with the other running Internal guests of this library, with no route to this computer, the LAN or the internet. There is no DHCP, so set addresses in the guests."
        }
        Network::Bridged => {
            "Bridged cannot start: it needs a host bridge and a privileged helper, and BoxCraft runs without administrator rights."
        }
    }
}

fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &'static str,
    current: &mut T,
    all: &[T],
    title: fn(T) -> &'static str,
) {
    ui.horizontal_wrapped(|ui| {
        field_label(ui, label);
        for &choice in all {
            let selected = choice == *current;
            if Button::new(title(choice))
                .variant(if selected { Variant::PRIMARY } else { Variant::SECONDARY })
                .selected(selected)
                .show(ui)
                .clicked()
            {
                *current = choice;
            }
        }
    });
}

fn field_label(ui: &mut Ui, label: &'static str) {
    ui.vertical(|ui| {
        ui.set_width(118.);
        Text::new(label).show(ui);
    });
}

fn readout(ui: &mut Ui, label: &'static str, value: &str) {
    ui.horizontal(|ui| {
        field_label(ui, label);
        Text::new(value.to_owned()).show(ui);
    });
}

fn field(ui: &mut Ui, label: &'static str, value: &mut String, hint: &'static str) {
    ui.horizontal(|ui| {
        field_label(ui, label);
        ui.allocate_ui(egui::vec2(ui.available_width(), 30.), |ui| {
            TextField::new(label, Bind::bound(value)).id_salt(label).placeholder(hint).sizing(Sizing::Fill).show(ui);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{Definition, Editor, Network, SetupPlan};

    fn plan(guest: &str, cpus: u16) -> SetupPlan {
        SetupPlan {
            config: Definition { name: guest.into(), guest: guest.into(), cpus, ..Definition::default() },
            source: "ISO filename",
            volume: None,
            boot: None,
            architecture: None,
            guidance: "",
        }
    }

    #[test]
    fn only_network_modes_that_can_start_are_offered() {
        use super::{network_note, network_offered};
        assert!(network_offered(Network::Disconnected) && network_offered(Network::Nat));
        let (linux, managed) = (crate::PERSISTENT_HOST, crate::DISK_NETWORK_HOST);
        for mode in [Network::HostOnly, Network::Internal] {
            // Hyper-V and Apple disks refuse these modes, so their hosts keep the buttons disabled.
            assert_eq!(network_offered(mode), linux || !managed);
        }
        assert_eq!(network_offered(Network::Bridged), !managed);
        assert!(network_note(Network::Bridged).contains("cannot start"));
    }

    #[test]
    fn the_packet_delay_is_whole_milliseconds_up_to_the_limit() {
        let mut editor = Editor::new(None, Definition { name: "Lab".into(), ..Definition::default() });
        assert_eq!(editor.definition().unwrap().network_delay_ms, 0);
        editor.network_delay = " 250 ".into();
        assert_eq!(editor.definition().unwrap().network_delay_ms, 250);
        for bad in ["", "fast", "1.5", "1001", "-1"] {
            editor.network_delay = bad.into();
            assert!(editor.definition().is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn choosing_a_second_installer_preserves_user_changes() {
        let mut editor = Editor::new(None, Definition::default());
        editor.suggest("debian.iso".into(), plan("Debian", 2));
        assert!(!editor.expanded);
        editor.name = "Lab".into();
        editor.memory = "6144".into();
        editor.network = Network::HostOnly;
        editor.suggest("fedora.iso".into(), plan("Fedora", 4));
        let config = editor.definition().unwrap();
        assert_eq!(config.name, "Lab");
        assert_eq!(config.guest, "Fedora");
        assert_eq!(config.cpus, 4);
        assert_eq!(config.memory_mib, 6144);
        assert_eq!(config.network, Network::HostOnly);
    }

    #[test]
    fn a_manual_guest_selection_survives_subsequent_installer_detection() {
        let mut editor = Editor::new(None, Definition::default());
        editor.suggest("ubuntu.iso".into(), plan("Ubuntu", 2));
        editor.guest = "Windows 11".into();
        editor.guest_overridden = true;
        // Manual selection should remain held, even after a subsequent detection happens to agree.
        editor.suggest("windows.iso".into(), plan("Windows 11", 4));
        editor.suggest("debian.iso".into(), plan("Debian", 4));
        assert_eq!(editor.definition().unwrap().guest, "Windows 11");
    }

    #[test]
    fn dropdown_does_not_rename_existing_custom_guests() {
        let config = Definition { name: "Lab".into(), guest: "Local VM distro".into(), ..Definition::default() };
        let editor = Editor::new(None, config);
        assert_eq!(editor.definition().unwrap().guest, "Local VM distro");
    }

    #[test]
    fn machine_settings_keeps_edits_across_pages_and_preserves_the_disk_profile() {
        use super::{Architecture, Firmware, MachineId, SettingsPage};

        let original = Definition {
            name: "Workstation".into(),
            guest: "Ubuntu".into(),
            architecture: Architecture::X86_64,
            firmware: Firmware::Uefi,
            disk_gib: 80,
            network: Network::Nat,
            ..Definition::default()
        };
        let id = MachineId::new_v4();
        let mut editor = Editor::new(Some(id), original.clone());
        editor.fixed_disk = true;
        editor.name = "Development".into();
        editor.settings_page = SettingsPage::Hardware;
        editor.cpus = "4".into();
        editor.memory = "8192".into();
        editor.settings_page = SettingsPage::Storage;
        editor.settings_page = SettingsPage::Network;

        assert_eq!(editor.id, Some(id));
        assert_eq!(
            editor.definition().unwrap(),
            Definition { name: "Development".into(), cpus: 4, memory_mib: 8192, ..original }
        );
    }

    #[cfg(any(target_os = "macos", all(any(target_os = "linux", target_os = "windows"), target_arch = "x86_64")))]
    #[test]
    fn preview_needs_bootable_media_and_an_idle_supported_host() {
        use super::{BootOffer, Firmware, Status};

        let mut editor = Editor::new(None, Definition::default());
        assert_eq!(editor.boot_offer(&Status::NativeReady, false), Ok(BootOffer::None));

        let mut media = plan("Fedora", 2);
        let firmware = if cfg!(target_os = "linux") { Firmware::Bios } else { Firmware::Uefi };
        media.config.firmware = firmware;
        editor.suggest("fedora.iso".into(), media);
        let install = super::super::APPLE_MANAGED_HOST || super::super::HYPERV_MANAGED_HOST;
        let expected = if install { BootOffer::LiveAndInstall } else { BootOffer::Live };
        assert_eq!(editor.boot_offer(&Status::NativeReady, false), Ok(expected));
        assert!(editor.id.is_none(), "selecting media never creates or starts a VM");
        assert!(editor.boot_offer(&Status::NativeReady, true).unwrap_err().contains("current session"));
        assert!(editor.boot_offer(&Status::Unsupported, false).unwrap_err().contains("unavailable"));

        // Advertise only the firmware the current configuration does not use.
        editor.iso_boot_modes = Some((firmware != Firmware::Bios, firmware != Firmware::Uefi));
        assert!(editor.boot_offer(&Status::NativeReady, false).unwrap_err().contains(firmware.label()));
    }
}
