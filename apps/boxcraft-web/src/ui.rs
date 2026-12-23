//! `craft-ui` interface for the remote-server-only BoxCraft browser client.
use crate::state::{AppState, ConnectedHost, Outgoing, describe_backend};
use boxcraft_model::MachineId;
use craft_behavior::IconId;
use craft_theme::variant::Tone;
use craft_theme::{TypeRole, Variant};
use craft_ui::buttons::Button;
use craft_ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft_ui::display::{Badge, Divider, Icon, Text};
use craft_ui::notices::Notice;
use craft_ui::text::{SelectableText, TextField};
use egui::{ScrollArea, Ui};

pub fn show(ui: &mut Ui, state: &mut AppState, now_secs: f64) -> Option<Outgoing> {
    let mut outgoing = None;
    ScrollArea::vertical().show(ui, |ui| {
        egui::Frame::NONE.inner_margin(20).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(820.0));
            header(ui, state, &mut outgoing);
            ui.add_space(10.0);
            Divider::horizontal().show(ui);
            ui.add_space(12.0);
            if let Some(error) = &state.error {
                Notice::new(Tone::Bad, error.clone()).show(ui);
                ui.add_space(10.0);
            }
            if let Some(notice) = &state.notice {
                Notice::new(Tone::Info, notice.clone()).show(ui);
                ui.add_space(10.0);
            }
            if state.connected.is_some() {
                connected_view(ui, state, now_secs, &mut outgoing);
            } else {
                connect_view(ui, state, &mut outgoing);
            }
        });
    });
    outgoing
}

fn header(ui: &mut Ui, state: &mut AppState, outgoing: &mut Option<Outgoing>) {
    ui.horizontal_wrapped(|ui| {
        Text::new("BoxCraft Web").role(TypeRole::Display).show(ui);
        Badge::new("Remote only").show(ui);
        if state.busy {
            Badge::new("Working…").show(ui);
        }
        if let Some(host) = &state.connected {
            let server_label = host.server.base_url();
            Text::new(server_label).role(TypeRole::Caption).show(ui);
            if Button::new("Refresh").variant(Variant::GHOST).enabled(!state.busy).show(ui).clicked() {
                *outgoing = state.request_connect();
            }
            if Button::new("Disconnect").variant(Variant::GHOST).show(ui).clicked() {
                state.disconnect();
            }
        }
    });
}

fn connect_view(ui: &mut Ui, state: &mut AppState, outgoing: &mut Option<Outgoing>) {
    Text::new("Connect to a remote BoxCraft server").role(TypeRole::Title).show(ui);
    ui.add_space(4.0);
    Text::new(
        "Web browsers cannot run local hypervisors. BoxCraft Web connects to a remote `boxcraft-server web` instance over authenticated HTTP(S) to inspect and control its virtual machines.",
    )
    .role(TypeRole::Caption)
    .show(ui);
    ui.add_space(14.0);

    let busy = state.busy;
    let url_submit = ui
        .allocate_ui(egui::vec2(ui.available_width(), 30.0), |ui| {
            TextField::new("Server URL", Bind::bound(&mut state.server_input))
                .id_salt("server_url")
                .placeholder("http://127.0.0.1:8698 or https://vm-host.example.com")
                .sizing(Sizing::Fill)
                .enabled(!busy)
                .submits()
                .show(ui)
                .submitted
        })
        .inner;
    ui.add_space(8.0);
    let token_submit = ui
        .allocate_ui(egui::vec2(ui.available_width(), 30.0), |ui| {
            TextField::new("Bearer token", Bind::bound(&mut *state.token_input))
                .id_salt("bearer_token")
                .placeholder("Paste the token from --token-file (kept in memory only)")
                .masked()
                .sizing(Sizing::Fill)
                .enabled(!busy)
                .submits()
                .show(ui)
                .submitted
        })
        .inner;
    ui.add_space(12.0);
    let clicked = Button::new("Connect").variant(Variant::PRIMARY).enabled(!busy).show(ui).clicked();
    if clicked || url_submit || token_submit {
        *outgoing = state.request_connect();
    }

    ui.add_space(18.0);
    Divider::horizontal().show(ui);
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        Icon::new(IconId::new("terminal").into()).show(ui);
        Text::new("Start a server on your virtualization host").role(TypeRole::Title).show(ui);
    });
    ui.add_space(4.0);
    Text::new(
        "Serve both the RPC API and this browser app on the same origin (no CORS needed), or pass --allow-origin for a separately hosted page:",
    )
    .role(TypeRole::Caption)
    .show(ui);
    ui.add_space(6.0);
    SelectableText::new(
        "Server command",
        "boxcraft-server web --token-file ~/.config/boxcraft-web.token --static-dir ./boxcraft-web --allow-power",
    )
    .mono()
    .show(ui);
}

fn connected_view(ui: &mut Ui, state: &mut AppState, now_secs: f64, outgoing: &mut Option<Outgoing>) {
    let busy = state.busy;
    let Some(host) = state.connected.as_mut() else {
        return;
    };
    host_summary(ui, host);
    ui.add_space(14.0);
    Divider::horizontal().show(ui);
    ui.add_space(12.0);

    Text::new(format!("Remote machines ({})", host.machines.len())).role(TypeRole::Title).show(ui);
    ui.add_space(6.0);
    if host.machines.is_empty() {
        Text::new("This server's library currently has no virtual machines.").role(TypeRole::Caption).show(ui);
        return;
    }

    let mut check_id: Option<MachineId> = None;
    let mut control_req: Option<(MachineId, boxcraft_remote::RemoteControl)> = None;

    for machine in &host.machines {
        let id = machine.id;
        let is_selected = host.selected == Some(id);
        ui.push_id(id, |ui| {
            egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    Text::new(machine.config.name.clone()).role(TypeRole::Title).show(ui);
                    if !machine.config.guest.is_empty() {
                        Badge::new(machine.config.guest.clone()).show(ui);
                    }
                    if machine.disk.is_some() {
                        Badge::new("Disk attached").show(ui);
                    }
                });
                Text::new(format!(
                    "{} vCPU · {} MiB RAM · {}",
                    machine.config.cpus, machine.config.memory_mib, machine.id
                ))
                .role(TypeRole::Caption)
                .show(ui);

                if let Some(status) = host.fresh_status(id, now_secs) {
                    let state_label = status.state.as_deref().unwrap_or("unknown");
                    Text::new(format!("Reported state: {state_label}")).show(ui);
                } else if is_selected && host.checked.as_ref().is_some_and(|c| c.status.id == id) {
                    Text::new("Status expired (older than 15 s). Check status again before sending controls.")
                        .role(TypeRole::Caption)
                        .show(ui);
                }

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if Button::new("Check status").variant(Variant::SECONDARY).enabled(!busy).show(ui).clicked() {
                        check_id = Some(id);
                    }
                    for &control in host.controls_for(id, now_secs) {
                        if Button::new(control.label()).variant(Variant::PRIMARY).enabled(!busy).show(ui).clicked() {
                            control_req = Some((id, control));
                        }
                    }
                });
            });
            Divider::horizontal().show(ui);
        });
    }

    if let Some(id) = check_id {
        if let Some(host) = state.connected.as_mut() {
            host.selected = Some(id);
        }
        *outgoing = state.request_status(id);
    } else if let Some((id, control)) = control_req {
        *outgoing = state.request_control(id, control, now_secs);
    }
}

fn host_summary(ui: &mut Ui, host: &ConnectedHost) {
    let info = &host.report.host;
    let ops = &host.report.operations;
    Text::new("Remote host").role(TypeRole::Title).show(ui);
    ui.add_space(4.0);
    Text::new(format!("{} ({}) · Backend: {} · {}", info.os, info.arch, info.backend, describe_backend(&info.status)))
        .show(ui);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        Badge::new(if ops.managed_state { "Managed state" } else { "Definitions only" }).show(ui);
        Badge::new(if ops.power { "Power enabled" } else { "Read-only" }).show(ui);
        Badge::new("No browser console yet").show(ui);
    });
}
