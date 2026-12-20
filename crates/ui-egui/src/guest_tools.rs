//! Install hints only. The text comes from the engine so the CLI says the same thing.
use super::*;
use boxcraft_engine::{GUEST_PACKAGES, GUEST_TOOLS_SCOPE, guest_tools};

pub(super) fn show(ui: &mut Ui, guest: &str) {
    ui.separator();
    ui.horizontal(|ui| {
        Icon::new(IconId::new("cube").into()).show(ui);
        Text::new("Guest tools").role(TypeRole::Title).show(ui);
    });
    for (name, purpose) in GUEST_PACKAGES {
        caption(ui, &format!("{name} {purpose}."));
    }
    match guest_tools(guest) {
        Some(tools) => {
            Text::new(format!("Install inside the {} guest:", tools.family)).show(ui);
            ui.label(egui::RichText::new(tools.commands).monospace());
            if !tools.note.is_empty() {
                caption(ui, tools.note);
            }
            if action(ui, "Copy commands", "copy", Variant::SECONDARY) {
                ui.ctx().copy_text(tools.commands.to_owned());
            }
        }
        None => caption(
            ui,
            &format!(
                "No install commands for the guest OS \"{guest}\". Look for both packages in the guest's package manager."
            ),
        ),
    }
    caption(ui, GUEST_TOOLS_SCOPE);
}
