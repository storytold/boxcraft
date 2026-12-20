//! Review the exact machine and target before giving an installer write access.
use super::*;
use crate::drives::{Request, Response};
use boxcraft_engine::{Architecture, Firmware, Machine, Network, compatibility, guided};
use craft_ui::choice::Checkbox;
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};

#[derive(Default)]
pub(super) struct Account {
    pub user: String,
    pub host: String,
    pub password: Zeroizing<String>,
}

#[derive(Eq, PartialEq, Clone, Copy, Debug)]
enum Mode {
    Guided,
    Manual,
    Blank,
}

pub(super) struct Review {
    iso: Option<PathBuf>,
    recipe: Option<&'static guided::Recipe>,
    mode: Mode,
    account: Account,
    repeat: Zeroizing<String>,
    /// The user agreed to an online recipe downloading packages. Unused by offline recipes.
    online: bool,
    error: String,
}

fn guided_eligibility(config: &Definition, recipe: Option<&guided::Recipe>) -> Result<(), String> {
    let recipe = recipe.ok_or_else(guided::media_error)?;
    if config.architecture.resolved() != Architecture::X86_64 || config.firmware == Firmware::Uefi {
        return Err("Guided setup requires x86-64 with BIOS firmware.".into());
    }
    if config.memory_mib < recipe.memory_mib || config.cpus < recipe.cpus || config.disk_gib < recipe.disk_gib {
        return Err(format!("{} Change them in Settings.", recipe.requirements()));
    }
    Ok(())
}

impl Review {
    pub fn new(machine: &Machine, iso: Option<PathBuf>) -> Self {
        // Size alone names the candidate recipe. The engine verifies the digest before any disk exists.
        let recipe = iso.as_deref().and_then(guided::recipe_for);
        Self::with_recipe(machine, iso, recipe)
    }

    fn with_recipe(machine: &Machine, iso: Option<PathBuf>, recipe: Option<&'static guided::Recipe>) -> Self {
        let suggest = machine.disk.is_none() && guided_eligibility(&machine.config, recipe).is_ok();
        let mode = match (&iso, suggest) {
            (None, _) => Mode::Blank,
            (Some(_), true) => Mode::Guided,
            _ => Mode::Manual,
        };
        Self {
            iso,
            recipe,
            mode,
            account: Account { host: "boxcraft".into(), ..Default::default() },
            repeat: Default::default(),
            online: false,
            error: String::new(),
        }
    }

    fn choose(&mut self, mode: Mode) {
        if self.mode != mode {
            self.account.password.zeroize();
            self.repeat.zeroize();
            self.online = false;
            self.error.clear();
            self.mode = mode;
        }
    }

    fn submit(&mut self, machine: &Machine) -> Result<Request, String> {
        if self.mode == Mode::Blank {
            if machine.disk.is_some() {
                return Err("This machine already has a disk.".into());
            }
            return Ok(Request::Allocate);
        }
        let iso = self.iso.clone().ok_or("Choose a trusted installer image.")?;
        if self.mode == Mode::Guided {
            if machine.disk.is_some() {
                return Err("Guided setup can only use a new virtual disk.".into());
            }
            guided_eligibility(&machine.config, self.recipe)?;
            let account = &self.account;
            if account.user.is_empty() {
                return Err("Enter a username.".into());
            }
            guided::validate(&account.user, &account.host, &account.password)?;
            if account.password != self.repeat {
                return Err("Passwords do not match. Enter the same password twice.".into());
            }
            if self.recipe.is_some_and(|recipe| recipe.online.is_some()) && !self.online {
                return Err("Agree to the network download above, or choose Manual install.".into());
            }
            self.repeat.zeroize();
            return Ok(Request::Install { iso, account: std::mem::take(&mut self.account), online: self.online });
        }
        if !super::editor::network_offered(machine.config.network) {
            return Err("For a disk boot, select another network mode in Settings.".into());
        }
        Ok(Request::Start { installer: Some(iso), devices: Passthrough::default() })
    }

    pub fn show(&mut self, ui: &mut Ui, machine: &Machine, library: &Path) -> Response {
        let cfg = &machine.config;
        let existing = machine.disk.is_some();
        let operation = if existing {
            "Boot installer"
        } else if self.iso.is_none() {
            "Create disk"
        } else {
            "Install OS"
        };
        heading(ui, &format!("{operation}   ·   {}", cfg.name));
        if let Some(path) = self.iso.as_ref() {
            caption(ui, &format!("Installer   ·   {}", path.file_name().unwrap_or_default().to_string_lossy()));
        }
        ui.add_space(5.);
        if !existing && self.iso.is_some() {
            let eligibility = guided_eligibility(cfg, self.recipe);
            ui.horizontal_wrapped(|ui| {
                for (mode, name) in
                    [(Mode::Guided, "Guided setup"), (Mode::Manual, "Manual install"), (Mode::Blank, "Blank disk")]
                {
                    let selected = mode == self.mode;
                    if Button::new(name)
                        .variant(if selected { Variant::PRIMARY } else { Variant::SECONDARY })
                        .selected(selected)
                        .enabled(mode != Mode::Guided || (super::PERSISTENT_HOST && eligibility.is_ok()))
                        .show(ui)
                        .clicked()
                    {
                        self.choose(mode);
                    }
                }
            });
            if !super::PERSISTENT_HOST {
                caption(ui, "Guided setup is available on Linux x86-64 hosts.");
            } else if let Err(why) = &eligibility {
                caption(ui, why);
            }
        }
        let recipe = self.recipe.filter(|_| self.mode == Mode::Guided);
        if let Some(recipe) = recipe {
            caption(ui, &format!("Recipe   ·   {}. The full image is verified before creating a disk.", recipe.name()));
            section(ui, "Guest account");
            field(ui, "Username", &mut self.account.user, "Lowercase username", false);
            field(ui, "Hostname", &mut self.account.host, "Computer name", false);
            field(ui, "Password", &mut self.account.password, "8–128 printable ASCII characters", true);
            field(ui, "Confirm", &mut self.repeat, "Repeat password", true);
            if let (Some(notice), Some(server)) = (recipe.online_notice(), recipe.online) {
                section(ui, "Network install");
                Text::new(notice).show(ui);
                Checkbox::new(Bind::bound(&mut self.online))
                    .label(format!("Download packages from {server} during setup"))
                    .show(ui);
            }
        } else if existing {
            Text::new("The installer can overwrite this machine’s existing disk. Back up important files first.")
                .show(ui);
        } else if self.mode == Mode::Manual {
            caption(ui, "Follow the installer in the console. It can write to the virtual disk.");
        } else {
            caption(ui, "Create an empty disk now and attach an installer later. The machine will stay powered off.");
        }
        if super::APPLE_MANAGED_HOST
            && self.iso.is_some()
            && self.mode != Mode::Blank
            && cfg.network == Network::Disconnected
        {
            caption(ui, "Network is disconnected. For a network installer, select NAT in machine settings.");
        }
        ui.separator();
        section(ui, if existing { "Existing disk" } else { "New virtual disk" });
        let firmware = compatibility(cfg).unwrap_or(cfg.firmware);
        let network = match recipe {
            Some(recipe) if recipe.online.is_some() => "NAT during install",
            _ if self.mode == Mode::Guided => "Offline install",
            _ => cfg.network.label(),
        };
        Text::new(format!(
            "{} GiB {}   ·   {}   ·   {}   ·   {}",
            cfg.disk_gib,
            super::DISK_FORMAT,
            cfg.architecture.resolved().label(),
            firmware.label(),
            network
        ))
        .show(ui);
        caption(
            ui,
            &format!(
                "{} {}   ·   {} MiB memory   ·   No physical devices attached",
                cfg.cpus,
                super::virtual_cpus(cfg.cpus),
                cfg.memory_mib
            ),
        );
        if !existing {
            let mut directory = library.as_os_str().to_os_string();
            directory.push(".machines");
            caption(
                ui,
                &format!(
                    "The disk grows as you use it. Firmware, architecture and capacity are fixed at creation.\nStorage   ·   {}",
                    Path::new(&directory).display()
                ),
            );
        }
        if self.mode == Mode::Guided {
            caption(
                ui,
                match cfg.network {
                    Network::Disconnected if recipe.is_some_and(|recipe| recipe.online.is_some()) => {
                        "The installer powers off when finished. The next boot will be offline."
                    }
                    Network::Disconnected => {
                        "The installer powers off when finished. The next boot will also be offline."
                    }
                    Network::Nat => "The installer powers off when finished. The next boot will use NAT networking.",
                    mode if !super::editor::network_offered(mode) => {
                        "Before the next boot, choose another network mode in Settings."
                    }
                    _ => "The installer powers off when finished. The next boot will use the saved network mode.",
                },
            );
        }
        if !self.error.is_empty() {
            Text::new(self.error.clone()).show(ui);
        }
        let mut result = Response::None;
        let verb = match (self.mode, recipe) {
            (Mode::Blank, _) => "Create disk".into(),
            (Mode::Guided, Some(recipe)) => format!("Install {}", recipe.os),
            (Mode::Guided, None) => "Install".into(),
            (Mode::Manual, _) if existing => "Boot ISO with disk".into(),
            (Mode::Manual, _) => "Create disk and boot ISO".into(),
        };
        ui.horizontal_wrapped(|ui| {
            let variant = if existing { Variant::DANGER } else { Variant::PRIMARY };
            if Button::new(verb).icon(IconId::new("drive")).variant(variant).show(ui).clicked() {
                match self.submit(machine) {
                    Err(message) => self.error = message,
                    Ok(request) => result = Response::Run(request),
                }
            }
            if Button::new("Cancel").show(ui).clicked() {
                result = Response::Back;
            }
        });
        result
    }
}

pub(super) fn field(ui: &mut Ui, label: &'static str, value: &mut String, hint: &'static str, secret: bool) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(106.);
            Text::new(label).show(ui);
        });
        ui.allocate_ui(egui::vec2(ui.available_width(), 30.), |ui| {
            let field = TextField::new(label, Bind::bound(value)).id_salt(label).placeholder(hint).sizing(Sizing::Fill);
            if secret { field.masked() } else { field }.show(ui);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ubuntu() -> Machine {
        Machine {
            id: MachineId::new_v4(),
            config: Definition {
                name: "Lab".into(),
                guest: "Ubuntu Server".into(),
                architecture: Architecture::X86_64,
                cpus: 2,
                memory_mib: 4096, // enough for every recipe
                ..Default::default()
            },
            disk: None,
            forwards: vec![],
            shares: vec![],
            data_disks: vec![],
            created: None,
        }
    }

    #[test]
    fn changing_setup_method_discards_guest_passwords() {
        let machine = ubuntu();
        let mut review = Review::with_recipe(&machine, Some("linux.iso".into()), guided::RECIPES.first().copied());
        assert_eq!(review.mode, Mode::Guided);
        review.account.user = "learner".into();
        review.account.password.push_str("only-a-fixture");
        review.repeat.push_str("not-the-same");
        assert!(review.submit(&machine).is_err());
        review.choose(Mode::Manual);
        assert!(review.account.password.is_empty() && review.repeat.is_empty());
        assert!(matches!(review.submit(&machine), Ok(Request::Start { installer: Some(_), .. })));
        review.choose(Mode::Guided);
        assert!(review.submit(&machine).is_err());
    }

    #[test]
    fn disk_ownership_blocks_guided_and_blank_requests_even_after_review() {
        let mut machine = ubuntu();
        let mut review = Review::with_recipe(&machine, Some("ubuntu.iso".into()), guided::RECIPES.first().copied());
        machine.disk = Some(boxcraft_engine::Disk {
            id: MachineId::new_v4(),
            gib: machine.config.disk_gib,
            firmware: Firmware::Bios,
            architecture: Architecture::X86_64,
        });
        assert!(review.submit(&machine).is_err());
        review.choose(Mode::Blank);
        assert!(review.submit(&machine).is_err());
        let mut manual = Review::with_recipe(&machine, Some("ubuntu.iso".into()), guided::RECIPES.first().copied());
        assert_eq!(manual.mode, Mode::Manual);
        assert!(matches!(manual.submit(&machine), Ok(Request::Start { installer: Some(_), .. })));
    }

    #[test]
    fn guided_request_moves_the_password_out_of_the_desktop() {
        let machine = ubuntu();
        let mut review = Review::with_recipe(&machine, Some("ubuntu.iso".into()), guided::RECIPES.first().copied());
        review.account.user = "student".into();
        review.account.password.push_str("only-a-fixture");
        review.repeat.push_str("only-a-fixture");
        let Ok(Request::Install { account, online, .. }) = review.submit(&machine) else {
            panic!("expected a guided install");
        };
        assert!(!online, "an offline recipe never asks for the network");
        assert_eq!(account.user, "student");
        assert!(!account.password.is_empty());
        assert!(review.account.password.is_empty() && review.repeat.is_empty());
    }

    #[test]
    fn an_online_recipe_is_not_requested_until_the_download_is_accepted() {
        let machine = ubuntu();
        for recipe in guided::RECIPES.iter().filter(|recipe| recipe.online.is_some()) {
            let mut review = Review::with_recipe(&machine, Some("any.iso".into()), Some(recipe));
            let fill = |review: &mut Review| {
                review.account.user = "student".into();
                review.account.password.push_str("only-a-fixture");
                review.repeat.push_str("only-a-fixture");
            };
            fill(&mut review);
            assert!(review.submit(&machine).err().unwrap().contains("network download"));
            review.online = true;
            // Leaving guided setup withdraws the agreement along with the passwords.
            review.choose(Mode::Manual);
            review.choose(Mode::Guided);
            fill(&mut review);
            assert!(review.submit(&machine).is_err());
            review.online = true;
            assert!(matches!(review.submit(&machine), Ok(Request::Install { online: true, .. })));
        }
    }

    #[test]
    fn no_media_and_incompatible_guests_have_safe_defaults() {
        let mut machine = ubuntu();
        let mut review = Review::new(&machine, None);
        assert!(matches!(review.submit(&machine), Ok(Request::Allocate)));
        // Guided setup stays off without a recipe for the media, whatever the guest is called.
        assert_eq!(Review::new(&machine, Some("ubuntu.iso".into())).mode, Mode::Manual);
        for recipe in guided::RECIPES {
            machine.config.memory_mib = recipe.memory_mib;
            assert_eq!(Review::with_recipe(&machine, Some("any.iso".into()), Some(recipe)).mode, Mode::Guided);
        }
        machine.config.firmware = Firmware::Uefi;
        let review = Review::with_recipe(&machine, Some("linux.iso".into()), guided::RECIPES.first().copied());
        assert_eq!(review.mode, Mode::Manual);
        machine.config.firmware = Firmware::Bios;
        machine.config.memory_mib = 256;
        assert!(guided_eligibility(&machine.config, guided::RECIPES.first().copied()).is_err());
    }
}
