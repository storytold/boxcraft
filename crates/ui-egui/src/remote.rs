//! Separately administered SSH provider; never mix its machines with the local library.
use super::{action, caption, heading, problem, section};
use boxcraft_engine::{Machine, MachineId};
use boxcraft_provider::{
    BackendStatus, Destination, HostReport, MachineStatus, RemoteControl, machine_status, overview,
};
use craft_theme::{TypeRole, Variant};
use craft_ui::buttons::Button;
use craft_ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft_ui::display::Text;
use craft_ui::runtime::focus::FocusRequest;
use craft_ui::text::TextField;
use egui::{Context, ScrollArea, Ui};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

const STATUS_MAX_AGE: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(super) struct Page {
    visible: bool,
    focus_alias: bool,
    generation: u64,
    alias: String,
    connected: Option<Connected>,
    pending: Option<Pending>,
    error: Option<String>,
    notice: Option<String>,
}

struct Pending {
    generation: u64,
    reply: Receiver<Result<Reply, String>>,
}

struct Connected {
    destination: Destination,
    report: HostReport,
    machines: Vec<Machine>,
    checked: Option<Checked>,
}

struct Checked {
    status: MachineStatus,
    at: Instant,
}

enum Intent {
    Check(MachineId),
    Control(MachineId, RemoteControl),
}

enum Reply {
    Connected(Connected),
    Checked(Checked),
    Controlled(String),
}

fn control_label(control: RemoteControl) -> &'static str {
    match control {
        RemoteControl::Start => "Start from disk",
        RemoteControl::Pause => "Pause",
        RemoteControl::Resume => "Resume",
        RemoteControl::Shutdown => "Shut down",
    }
}

impl Page {
    pub(super) fn open(&mut self) {
        self.visible = true;
        self.focus_alias = true;
    }

    pub(super) fn is_open(&self) -> bool {
        self.visible
    }

    fn close(&mut self) {
        self.visible = false;
        self.alias.clear();
        self.connected = None;
        self.error = None;
        self.notice = None;
        self.generation = self.generation.wrapping_add(1);
        // The bounded request can finish in the background but cannot update a reopened page.
    }

    fn start(&mut self, ctx: &Context, work: impl FnOnce() -> Result<Reply, String> + Send + 'static) {
        if self.pending.is_some() {
            return;
        }
        self.error = None;
        self.notice = None;
        let ctx = ctx.clone();
        let (send, reply) = mpsc::channel();
        match std::thread::Builder::new().name("boxcraft-remote".into()).spawn(move || {
            let _ = send.send(work());
            ctx.request_repaint();
        }) {
            Ok(_) => self.pending = Some(Pending { generation: self.generation, reply }),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub(super) fn poll(&mut self) {
        let Some(pending) = &self.pending else { return };
        let result = match pending.reply.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The remote request stopped unexpectedly.".into()),
        };
        let current = self.visible && pending.generation == self.generation;
        self.pending = None;
        if !current {
            return;
        }
        match result {
            Ok(Reply::Connected(host)) => self.connected = Some(host),
            Ok(Reply::Checked(checked)) => {
                if let Some(host) = &mut self.connected {
                    host.checked = Some(checked);
                }
            }
            Ok(Reply::Controlled(message)) => self.notice = Some(message),
            Err(error) => self.error = Some(format!("Remote request failed: {error}")),
        }
    }

    fn connect(&mut self, ctx: &Context) {
        self.connected = None;
        let destination: Destination = match self.alias.trim().parse() {
            Ok(destination) => destination,
            Err(error) => {
                self.error = Some(error.into());
                return;
            }
        };
        self.start(ctx, move || {
            let (report, machines) = overview(&destination).map_err(|error| error.to_string())?;
            Ok(Reply::Connected(Connected { destination, report, machines, checked: None }))
        });
    }

    fn dispatch(&mut self, ctx: &Context, intent: Intent) {
        if self.pending.is_some() {
            return;
        }
        let Some(host) = &mut self.connected else { return };
        let destination = host.destination.clone();
        match intent {
            Intent::Check(id) => {
                host.checked = None;
                self.start(ctx, move || {
                    machine_status(&destination, id)
                        .map(|status| Reply::Checked(Checked { status, at: Instant::now() }))
                        .map_err(|error| error.to_string())
                });
            }
            Intent::Control(id, control) => {
                let Some((destination, target)) = host.control_target(id, control, Instant::now()) else {
                    self.error = Some("Check current machine status before sending a command.".into());
                    return;
                };
                let label = control_label(control);
                // Invalidate even if we lose the reply. Neither repaint nor leaving/reopening
                // the page can replay a mutation, and an old status cannot enable another one.
                host.checked = None;
                self.start(ctx, move || {
                    control
                        .send(&destination, id)
                        .map(|()| {
                            Reply::Controlled(format!("{label} requested for {target}. Check status to confirm."))
                        })
                        .map_err(|error| {
                            format!(
                                "{label} was not confirmed for {target}: {error}. Check status before trying again."
                            )
                        })
                });
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::NONE.inner_margin(18).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(760.));
                if action(ui, "Back to this computer", "arrow_left_fixed", Variant::GHOST) {
                    self.close();
                    return;
                }
                ui.add_space(12.);
                heading(ui, "Remote host");
                caption(ui, "View another BoxCraft library over SSH. Local machines are unchanged.");
                ui.add_space(10.);
                let busy = self.pending.is_some();
                let draining = self.pending.as_ref().is_some_and(|pending| pending.generation != self.generation);
                let before = self.alias.clone();
                // The field asks the framework for the keyboard once. A fill-sized field takes all the room it is given.
                let focus = self.focus_alias && (!busy || draining);
                self.focus_alias &= !focus;
                let field = ui
                    .allocate_ui(egui::vec2(ui.available_width(), 30.), |ui| {
                        let field = TextField::new("SSH host or alias", Bind::bound(&mut self.alias))
                            .placeholder("user@host or SSH alias")
                            .sizing(Sizing::Fill)
                            .enabled(!busy || draining)
                            .submits();
                        if focus { field.request_focus(FocusRequest::Take) } else { field }.show(ui)
                    })
                    .inner;
                if before != self.alias {
                    self.connected = None;
                    self.error = None;
                    self.notice = None;
                }
                caption(ui, "Configure SSH and verify the host key before connecting.");
                ui.add_space(6.);
                let enter = field.submitted;
                let ready = !busy && !self.alias.trim().is_empty();
                if Button::new(if self.connected.is_some() { "Refresh" } else { "Connect" })
                    .variant(Variant::PRIMARY)
                    .enabled(ready)
                    .show(ui)
                    .clicked()
                    || (enter && ready)
                {
                    self.connect(ui.ctx());
                }
                ui.add_space(6.);
                if draining {
                    caption(ui, "The previous connection is closing. You can enter a different host now.");
                } else if busy {
                    caption(ui, "Waiting for the SSH provider… Returning to this computer does not cancel a request.");
                }
                if let Some(error) = &self.error {
                    problem(ui, error);
                    caption(ui, "For connection errors, the CLI can show SSH diagnostics.");
                }
                if let Some(notice) = &self.notice {
                    Text::new(notice.clone()).show(ui);
                }
                if let Some(host) = &self.connected {
                    ui.add_space(15.);
                    if let Some(intent) = host.show(ui, busy) {
                        self.dispatch(ui.ctx(), intent);
                    }
                }
            });
        });
    }
}

impl Connected {
    fn controls(&self, id: MachineId, now: Instant) -> &[RemoteControl] {
        use RemoteControl::{Pause, Resume, Shutdown, Start};
        let info = &self.report.host;
        let grants = &self.report.operations;
        if info.os != "linux" || info.arch != "x86_64" || !grants.managed_state {
            return &[];
        }
        let Some(checked) = &self.checked else { return &[] };
        if checked.status.id != id || now.saturating_duration_since(checked.at) >= STATUS_MAX_AGE {
            return &[];
        }
        match checked.status.state.as_deref() {
            // Starting a suspended guest resumes it.
            Some("off" | "suspended") if checked.status.disk.is_some() && grants.start_from_disk => &[Start],
            Some("running") if grants.power => &[Pause, Shutdown],
            Some("paused") if grants.power => &[Resume],
            _ => &[],
        }
    }

    fn control_target(&self, id: MachineId, control: RemoteControl, now: Instant) -> Option<(Destination, String)> {
        if !self.controls(id, now).contains(&control) {
            return None;
        }
        let machine = self.machines.iter().find(|machine| machine.id == id)?;
        Some((self.destination.clone(), format!("{} on {}", machine.config.name, self.destination.as_str())))
    }

    fn show(&self, ui: &mut Ui, busy: bool) -> Option<Intent> {
        section(ui, "Remote provider");
        let info = &self.report.host;
        Text::new(format!("{}   ·   {}   ·   {}", info.os, info.arch, info.backend)).role(TypeRole::Title).show(ui);
        caption(
            ui,
            match &info.status {
                BackendStatus::Available | BackendStatus::NativeReady => "Virtualization available",
                BackendStatus::Unavailable { reason } => reason,
                BackendStatus::Planned => "Virtualization support is planned.",
                BackendStatus::Unsupported => "Virtualization is not supported.",
            },
        );
        caption(
            ui,
            if info.os == "linux"
                && info.arch == "x86_64"
                && self.report.operations.managed_state
                && (self.report.operations.start_from_disk || self.report.operations.power)
            {
                "Check a machine’s status to see which remote controls are available."
            } else {
                "This provider is read-only in the desktop."
            },
        );
        if !self.report.operations.managed_state {
            caption(ui, "This provider reports definitions but not live VM state.");
        }
        ui.add_space(12.);
        section(ui, "Remote machines");
        if self.machines.is_empty() {
            caption(ui, "No remote machines.");
        }
        let mut intent = None;
        let now = Instant::now();
        for machine in &self.machines {
            ui.push_id(machine.id, |ui| {
                egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                    Text::new(machine.config.name.clone()).role(TypeRole::Title).show(ui);
                    caption(ui, &machine.config.guest);
                    if self.report.operations.managed_state
                        && Button::new("Check status").variant(Variant::SECONDARY).enabled(!busy).show(ui).clicked()
                    {
                        intent = Some(Intent::Check(machine.id));
                    }
                    if let Some(checked) = &self.checked
                        && checked.status.id == machine.id
                    {
                        let age = now.saturating_duration_since(checked.at);
                        let state = checked.status.state.as_deref().unwrap_or("Not reported");
                        if age < STATUS_MAX_AGE {
                            ui.ctx().request_repaint_after(STATUS_MAX_AGE - age);
                            caption(ui, &format!("Last checked: {state}"));
                        } else {
                            caption(ui, &format!("Previously {state}. Check status again."));
                        }
                    }
                    let controls = self.controls(machine.id, now);
                    if !controls.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for &control in controls {
                                if Button::new(control_label(control))
                                    .variant(Variant::SECONDARY)
                                    .enabled(!busy)
                                    .show(ui)
                                    .clicked()
                                {
                                    intent = Some(Intent::Control(machine.id, control));
                                }
                            }
                        });
                    }
                });
            });
        }
        intent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_during_a_request_is_immediate_and_discards_its_reply_after_reopen() {
        let mut page = Page::default();
        page.open();
        let (send, reply) = mpsc::channel();
        page.pending = Some(Pending { generation: page.generation, reply });
        page.alias = "first-host".into();
        page.poll();
        assert!(page.pending.is_some());
        page.close();
        assert!(!page.is_open());
        assert!(page.alias.is_empty());
        page.open();
        page.alias = "second-host".into();
        send.send(Err("first host failed".into())).unwrap();
        page.poll();
        assert_eq!(page.alias, "second-host");
        assert!(page.error.is_none());
        assert!(page.connected.is_none());
        assert!(page.pending.is_none());
    }

    #[test]
    fn initial_ui_focuses_alias_and_invalid_alias_does_not_start_ssh() {
        let ctx = Context::default();
        let mut page = Page::default();
        page.open();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 700.))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| page.show(ui));
        assert!(!output.shapes.is_empty());
        output.textures_delta.clear();
        assert!(ctx.memory(|memory| memory.focused().is_some()));
        assert!(!page.focus_alias);
        assert!(page.pending.is_none());
        page.alias = "-option".into();
        page.connect(&ctx);
        assert!(page.error.is_some());
        assert!(page.pending.is_none());
    }

    #[test]
    fn status_updates_only_the_connected_remote_machine() {
        let mut page = Page::default();
        page.open();
        let id = MachineId::new_v4();
        let second = MachineId::new_v4();
        page.connected = Some(connection(id, second));
        let (send, reply) = mpsc::channel();
        page.pending = Some(Pending { generation: page.generation, reply });
        send.send(Ok(Reply::Checked(Checked {
            status: MachineStatus { id, state: Some("running".into()), disk: None },
            at: Instant::now(),
        })))
        .unwrap();
        page.poll();
        let connection = page.connected.unwrap();
        let checked = connection.checked.unwrap();
        assert_eq!(checked.status.id, id);
        assert_eq!(checked.status.state.as_deref(), Some("running"));
        assert_eq!(connection.machines[1].id, second);
    }
    fn connection(id: MachineId, second: MachineId) -> Connected {
        let def = |id| Machine {
            id,
            config: Default::default(),
            disk: None,
            forwards: Vec::new(),
            shares: Vec::new(),
            data_disks: Vec::new(),
            created: None,
        };
        Connected {
            destination: "example-host".parse().unwrap(),
            report: HostReport {
                host: boxcraft_provider::ServerHost {
                    os: "linux".into(),
                    arch: "x86_64".into(),
                    backend: "KVM".into(),
                    status: BackendStatus::Available,
                },
                operations: boxcraft_provider::Capabilities {
                    managed_state: true,
                    start_from_disk: false,
                    power: false,
                },
            },
            machines: vec![def(id), def(second)],
            checked: None,
        }
    }

    #[test]
    fn controls_require_an_explicit_linux_grant_matching_recent_status_and_disk() {
        use RemoteControl::{Pause, Resume, Shutdown, Start};
        let id = MachineId::new_v4();
        let other = MachineId::new_v4();
        let mut host = connection(id, other);
        let now = Instant::now();
        host.checked =
            Some(Checked { status: MachineStatus { id, state: Some("running".into()), disk: None }, at: now });
        assert!(host.controls(id, now).is_empty(), "read-only provider");
        host.report.operations.power = true;
        assert_eq!(host.controls(id, now), [Pause, Shutdown]);
        assert!(host.controls(other, now).is_empty(), "wrong machine");
        assert!(host.controls(id, now + STATUS_MAX_AGE).is_empty(), "stale status");
        let (target, _) = host.control_target(id, Shutdown, now).unwrap();
        host.destination = "other-host".parse().unwrap();
        assert_eq!(target.as_str(), "example-host");
        host.report.host.os = "windows".into();
        assert!(host.controls(id, now).is_empty(), "non-Linux host");
        host.report.host.os = "linux".into();
        host.report.host.arch = "aarch64".into();
        assert!(host.controls(id, now).is_empty(), "unsupported architecture");
        host.report.host.arch = "x86_64".into();
        host.checked.as_mut().unwrap().status.state = Some("paused".into());
        assert_eq!(host.controls(id, now), [Resume]);
        let status = &mut host.checked.as_mut().unwrap().status;
        status.state = Some("off".into());
        host.report.operations.start_from_disk = true;
        assert!(host.controls(id, now).is_empty(), "no disk");
        host.checked.as_mut().unwrap().status.disk = Some(boxcraft_engine::Disk {
            id: MachineId::new_v4(),
            gib: 8,
            architecture: boxcraft_engine::Architecture::X86_64,
            firmware: boxcraft_engine::Firmware::Bios,
        });
        assert_eq!(host.controls(id, now), [Start]);
        host.checked.as_mut().unwrap().status.state = None;
        assert!(host.controls(id, now).is_empty(), "unknown state");
    }
}
