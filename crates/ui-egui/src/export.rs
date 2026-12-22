//! Export a powered-off machine as an appliance or a standalone disk. The file name's extension
//! chooses the format, the engine does the work in a background job, and its refusals are shown as given.
use super::*;
use crate::drives::{Request, Response};
use boxcraft_engine::{ApplianceExport, DiskEngine};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Ova,
    LooseOvf,
    /// A standalone disk. The engine picks VDI, VHD or VMDK from the same extension.
    Disk,
}

#[derive(Debug, PartialEq)]
pub(super) struct Target {
    path: PathBuf,
    kind: Kind,
}

impl Target {
    /// Read the format from the chosen name. An export never replaces a file, so an existing one is
    /// turned down here, before the engine is asked.
    fn choose(path: PathBuf) -> Result<Self, String> {
        let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        let kind = match extension.as_deref() {
            Some("ova") => Kind::Ova,
            Some("ovf") => Kind::LooseOvf,
            Some("vdi" | "vhd" | "vmdk") => Kind::Disk,
            _ => return Err("End the file name in .ova, .ovf, .vdi, .vhd or .vmdk to choose the format.".into()),
        };
        // The engine writes a loose appliance as a new folder holding the descriptor and its disk.
        let path = if kind == Kind::LooseOvf { path.with_extension("") } else { path };
        if std::fs::symlink_metadata(&path).is_ok() {
            return Err(format!(
                "{} already exists. An export never replaces anything. Choose a new name.",
                path.display()
            ));
        }
        Ok(Self { path, kind })
    }

    fn describe(&self) -> &'static str {
        match self.kind {
            Kind::Ova => "One appliance file holding the disk and the basic hardware.",
            Kind::LooseOvf => "A new folder with this name, holding appliance.ovf and its disk, disk.vmdk.",
            Kind::Disk => "A standalone disk file with no machine settings.",
        }
    }

    /// Run the export and say what was written, or return the engine's refusal.
    pub(super) fn run(self, manager: &Manager, id: MachineId) -> Result<String, String> {
        self.write(manager, id).map_err(|reason| format!("The export did not finish. {reason}"))
    }

    fn write(self, manager: &Manager, id: MachineId) -> Result<String, String> {
        let mode = match self.kind {
            Kind::Ova => ApplianceExport::Ova,
            Kind::LooseOvf => ApplianceExport::LooseOvf,
            Kind::Disk => {
                let export = manager.export_disk(id, &self.path)?;
                return Ok(format!(
                    "Disk exported as {} to {}. Snapshots are not in it.",
                    export.format.to_uppercase(),
                    export.image.display()
                ));
            }
        };
        let written = manager.export_appliance(id, &self.path, mode)?;
        Ok(format!("Appliance exported to {}. Snapshots and network settings are not in it.", written.display()))
    }
}

/// A file name the save dialog can suggest for this machine.
fn suggested(name: &str) -> String {
    let stem: String = name.chars().map(|c| if c.is_alphanumeric() || " ._-".contains(c) { c } else { '-' }).collect();
    let stem = stem.trim_matches([' ', '.']);
    format!("{}.ova", if stem.is_empty() { "Machine" } else { stem })
}

pub(super) fn dialog(name: &str) -> FileDialog {
    FileDialog::save()
        .title(format!("Export {name}"))
        .file_name(suggested(name))
        .filter("Appliance in one file (.ova)", &["ova"])
        .filter("Appliance descriptor and disk (.ovf)", &["ovf"])
        .filter("VDI disk (.vdi)", &["vdi"])
        .filter("VHD disk (.vhd)", &["vhd"])
        .filter("VMDK disk (.vmdk)", &["vmdk"])
}

#[derive(Default)]
pub(super) struct Form {
    target: Option<Target>,
    error: String,
}

impl Form {
    /// The save dialog answered.
    pub(super) fn chosen(&mut self, path: PathBuf) {
        match Target::choose(path) {
            Ok(target) => {
                self.target = Some(target);
                self.error.clear();
            }
            Err(error) => {
                self.target = None;
                self.error = error;
            }
        }
    }

    /// `engine` is the one this machine's disk belongs to. Only QEMU's disks can be exported, so
    /// another engine's disk is told so here instead of after a destination is chosen.
    pub(super) fn show(&mut self, ui: &mut Ui, machine: &Machine, engine: Option<DiskEngine>) -> Response {
        heading(ui, &format!("Export   ·   {}", machine.config.name));
        caption(
            ui,
            "Write a copy of this powered-off machine for another program or computer. The machine and its disk stay as they are.",
        );
        ui.add_space(12.);
        section(ui, "Formats");
        for (extension, about) in [
            (".ova", "An appliance in one file: the disk and the basic hardware. Needs BIOS firmware."),
            (".ovf", "The same appliance as a new folder holding the descriptor and its disk file."),
            (".vdi  .vhd  .vmdk", "The disk alone, for a machine you set up yourself in the other program."),
        ] {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(118.);
                    Text::new(extension).show(ui);
                });
                caption(ui, about);
            });
        }
        caption(
            ui,
            "Not exported: snapshots, network and port forwarding settings, shared folders and TPM state. A machine with data disks, a TPM or an encrypted disk is refused with the reason.",
        );
        ui.add_space(12.);
        section(ui, "Destination");
        let mut result = Response::None;
        let foreign = engine.filter(|engine| *engine != DiskEngine::Qemu);
        if let Some(engine) = foreign {
            Text::new(format!(
                "This machine's disk belongs to {}, which BoxCraft does not convert. Only a QEMU disk can be exported.",
                engine.label()
            ))
            .show(ui);
            return if Button::new("Back").show(ui).clicked() { Response::Back } else { result };
        }
        match &self.target {
            Some(target) => {
                Text::new(target.path.display().to_string()).show(ui);
                caption(ui, target.describe());
            }
            None => caption(ui, "No file chosen yet. The file name's ending chooses the format."),
        }
        if !self.error.is_empty() {
            Text::new(self.error.clone()).show(ui);
        }
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            let choose = if self.target.is_some() { Variant::SECONDARY } else { Variant::PRIMARY };
            if action(ui, "Choose file…", "save", choose) {
                result = Response::ChooseExport;
            }
            if Button::new("Export")
                .icon(IconId::new("drive"))
                .variant(Variant::PRIMARY)
                .enabled(self.target.is_some())
                .show(ui)
                .clicked()
                && let Some(target) = self.target.take()
            {
                result = Response::Run(Request::Export(target));
            }
            if Button::new("Cancel").show(ui).clicked() {
                result = Response::Back;
            }
        });
        result
    }
}

/// For the offscreen walk and tests: where the chosen file would be written.
#[cfg(test)]
impl Form {
    pub(super) fn destination(&self) -> Option<&std::path::Path> {
        self.target.as_ref().map(|target| target.path.as_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_name_chooses_the_format_and_an_existing_file_is_never_a_destination() {
        let dir = tempfile::tempdir().unwrap();
        for (name, kind) in [
            ("Lab.ova", Kind::Ova),
            ("Lab.OVF", Kind::LooseOvf),
            ("Lab.vdi", Kind::Disk),
            ("Lab.vhd", Kind::Disk),
            ("Lab.Vmdk", Kind::Disk),
        ] {
            let target = Target::choose(dir.path().join(name)).unwrap();
            assert_eq!(target.kind, kind, "{name}");
            // A loose appliance is a folder named without the ending. Every other format keeps the name.
            let written = if kind == Kind::LooseOvf { "Lab" } else { name };
            assert_eq!(target.path, dir.path().join(written));
        }
        std::fs::create_dir(dir.path().join("Folder")).unwrap();
        assert!(Target::choose(dir.path().join("Folder.ovf")).unwrap_err().contains("already exists"));
        for name in ["Lab", "Lab.qcow2", "Lab.ova.txt"] {
            assert!(Target::choose(dir.path().join(name)).unwrap_err().contains(".ova"), "{name}");
        }
        let taken = dir.path().join("Taken.ova");
        std::fs::write(&taken, b"kept").unwrap();
        let mut form = Form::default();
        form.chosen(dir.path().join("New.vdi"));
        assert!(form.destination().is_some() && form.error.is_empty());
        // A refused choice also drops the earlier one, so Export cannot write somewhere no longer shown.
        form.chosen(taken.clone());
        assert!(form.destination().is_none() && form.error.contains("already exists"), "{}", form.error);
        assert_eq!(std::fs::read(&taken).unwrap(), b"kept");
    }

    #[test]
    fn the_suggested_file_name_has_no_path_separators() {
        for name in ["Lab", "a/b\\c:d", "..", ""] {
            let file = suggested(name);
            assert!(file.ends_with(".ova") && file.len() > 4, "{file}");
            assert_eq!(std::path::Path::new(&file).file_name().and_then(|f| f.to_str()), Some(file.as_str()), "{name}");
        }
    }
}
