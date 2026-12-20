//! Advanced: one machine's definition as JSON. The engine validates and saves it.
use super::*;
use crate::drives::Response;
use craft_ui::text::SelectableText;

pub(super) struct Raw {
    text: String,
    pub error: String,
    /// The start command for the saved definition, or why there is none.
    qemu: Option<Result<String, String>>,
}

/// One option per line, quoted so the text can be pasted into a shell.
fn shell(argv: &[String]) -> String {
    let mut line = String::new();
    for arg in argv {
        if !line.is_empty() {
            line.push_str(if arg.starts_with('-') { " \\\n  " } else { " " });
        }
        if !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:,@+".contains(c)) {
            line.push_str(arg);
        } else {
            line.push_str(&format!("'{}'", arg.replace('\'', "'\\''")));
        }
    }
    line
}

impl Raw {
    pub fn new(manager: &Manager, id: MachineId) -> Result<Self, String> {
        let disk = manager.get(id).map_err(|e| e.to_string())?.disk.is_some();
        // The preview inspects the disk once here, never on the frame loop.
        let qemu = (PERSISTENT_HOST && disk).then(|| manager.qemu_preview(id).map(|argv| shell(&argv)));
        Ok(Self { text: manager.raw_config(id)?, error: String::new(), qemu })
    }

    pub fn show(&mut self, ui: &mut Ui, name: &str) -> Response {
        heading(ui, &format!("Configuration   ·   {name}"));
        caption(
            ui,
            "For advanced changes. This is the machine's entry in the BoxCraft library. Saving applies the same \
             checks as Settings. The ID, the disk entry and shared folders cannot be changed here, and an attached disk fixes capacity, \
             architecture and firmware.",
        );
        ui.add_space(8.);
        let mut result = Response::None;
        ScrollArea::vertical().show(ui, |ui| {
            // A Fill field takes all the room it is given, so give it a fixed share of the page.
            ui.allocate_ui(egui::vec2(ui.available_width(), 290.), |ui| {
                TextField::new("Machine definition (JSON)", Bind::bound(&mut self.text))
                    .mono()
                    .lines(14)
                    .tab_inserts(true)
                    .limit(65_536)
                    .sizing(Sizing::Fill)
                    .show(ui);
            });
            if !self.error.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    Icon::new(IconId::new("x_circle").into()).tone(Tone::Bad).show(ui);
                    Text::new(self.error.clone()).show(ui);
                });
            }
            ui.horizontal_wrapped(|ui| {
                if action(ui, "Save", "check", Variant::PRIMARY) {
                    result = Response::SaveRaw(self.text.clone());
                }
                if Button::new("Cancel").show(ui).clicked() {
                    result = Response::Back;
                }
            });
            if let Some(qemu) = &self.qemu {
                ui.separator();
                section(ui, "QEMU command (preview, read-only)");
                caption(
                    ui,
                    "What BoxCraft would run for a start from disk with the saved definition, in the machine's disk \
                     folder. Unsaved edits above, installer media and passthrough devices are not included, and \
                     SESSION stands for a token chosen at each start. Host checks can still refuse a start.",
                );
                match qemu {
                    Ok(line) => {
                        SelectableText::new("QEMU command preview", line).mono().multiline().show(ui);
                    }
                    Err(reason) => caption(ui, &format!("No preview. {reason}")),
                }
            }
        });
        result
    }
}

#[test]
fn preview_quotes_arguments_that_a_shell_would_split() {
    let argv = ["qemu", "-m", "64M", "-blockdev", "{\"a\":\"it's\"}", "-name", ""].map(String::from);
    assert_eq!(shell(&argv), "qemu \\\n  -m 64M \\\n  -blockdev '{\"a\":\"it'\\''s\"}' \\\n  -name ''");
}
