//! Review the exact machine and target before giving an installer write access.
use super::*;
use crate::drives::{Request, Response};
use boxcraft_engine::{Architecture, Firmware, Machine, Network, compatibility, guided, guided::windows};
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

/// Where Microsoft publishes the SHA-256 of its Windows 11 x64 images.
const MICROSOFT: &str = "https://www.microsoft.com/en-us/software-download/windows11";

/// Answers only Windows Setup takes, and the confirmation of a file BoxCraft cannot verify.
#[derive(Default)]
pub(super) struct Windows {
    pub edition: String,
    pub key: Zeroizing<String>,
    pub license: bool,
    trusted: bool,
    /// The file's SHA-256, read off the frame loop. None until it arrives.
    digest: Option<Result<String, String>>,
    pending: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
}

pub(super) struct Review {
    iso: Option<PathBuf>,
    recipe: Option<&'static guided::Recipe>,
    /// Stock Windows media with no pinned recipe. Guided setup then asks for these as well.
    windows: Option<Windows>,
    mode: Mode,
    account: Account,
    repeat: Zeroizing<String>,
    /// The user agreed to an online recipe downloading packages. Unused by offline recipes.
    online: bool,
    error: String,
}

/// The desktop reviews x86-64 Windows installs only: BIOS, or UEFI with Secure Boot firmware and a TPM.
fn windows_target(config: &Definition) -> windows::Target {
    if config.firmware == Firmware::Uefi { windows::Target::Uefi } else { windows::Target::Bios }
}

fn guided_eligibility(config: &Definition, recipe: Option<&guided::Recipe>, windows: bool) -> Result<(), String> {
    let (cpus, memory_mib, disk_gib, requirements) = match recipe {
        Some(recipe) => (recipe.cpus, recipe.memory_mib, recipe.disk_gib, recipe.requirements()),
        None if windows => (windows::CPUS, windows::MEMORY_MIB, windows::DISK_GIB, windows::requirements()),
        None => return Err(guided::media_error()),
    };
    // Windows Setup runs its own checks on UEFI, so that machine needs Secure Boot firmware and a TPM.
    let checked = windows && recipe.is_none() && !config.secure_boot.is_off() && config.tpm;
    if config.architecture.resolved() != Architecture::X86_64 || (config.firmware == Firmware::Uefi && !checked) {
        return Err(if windows && recipe.is_none() {
            "Guided Windows setup requires x86-64 with BIOS firmware, or with UEFI, Secure Boot and a TPM 2.0 device."
        } else {
            "Guided setup requires x86-64 with BIOS firmware."
        }
        .into());
    }
    if config.memory_mib < memory_mib || config.cpus < cpus || config.disk_gib < disk_gib {
        return Err(format!("{requirements} Change them in Settings."));
    }
    Ok(())
}

impl Windows {
    /// What the engine renders. Empty fields stay unanswered, and only a ticked review reaches here.
    pub fn answers<'a>(&'a self, account: &'a Account) -> windows::Answers<'a> {
        windows::Answers {
            account: guided::Account { user: &account.user, hostname: &account.host, password: &account.password },
            edition: Some(self.edition.trim()).filter(|edition| !edition.is_empty()),
            product_key: Some(self.key.trim()).filter(|key| !key.is_empty()),
            accept_license: self.license,
            unverified_media: self.trusted,
        }
    }
}

impl Review {
    pub fn new(machine: &Machine, iso: Option<PathBuf>) -> Self {
        // Size alone names the candidate recipe. The engine verifies the digest before any disk exists.
        let recipe = iso.as_deref().and_then(guided::recipe_for);
        // A label and boot record that fit the Windows answer file. The file itself is never verified.
        let windows =
            iso.as_ref().filter(|iso| super::PERSISTENT_HOST && recipe.is_none() && windows::fits(iso)).map(|iso| {
                let (sender, pending) = std::sync::mpsc::channel();
                let iso = iso.clone();
                std::thread::spawn(move || sender.send(windows::sha256(&iso).map_err(|e| e.to_string())));
                Windows { pending: Some(pending), ..Default::default() }
            });
        Self::with_media(machine, iso, recipe, windows)
    }

    #[cfg(test)]
    fn with_recipe(machine: &Machine, iso: Option<PathBuf>, recipe: Option<&'static guided::Recipe>) -> Self {
        Self::with_media(machine, iso, recipe, None)
    }

    fn with_media(
        machine: &Machine,
        iso: Option<PathBuf>,
        recipe: Option<&'static guided::Recipe>,
        windows: Option<Windows>,
    ) -> Self {
        let suggest = machine.disk.is_none() && guided_eligibility(&machine.config, recipe, windows.is_some()).is_ok();
        let mode = match (&iso, suggest) {
            (None, _) => Mode::Blank,
            (Some(_), true) => Mode::Guided,
            _ => Mode::Manual,
        };
        Self {
            iso,
            recipe,
            windows,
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
            // Leaving guided setup withdraws the licence acceptance and the trust in the file.
            if let Some(windows) = &mut self.windows {
                windows.key.zeroize();
                windows.license = false;
                windows.trusted = false;
            }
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
            guided_eligibility(&machine.config, self.recipe, self.windows.is_some())?;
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
            if let Some(answers) = self.windows.as_mut().filter(|_| self.recipe.is_none()) {
                if !answers.trusted {
                    return Err("Compare the SHA-256 above with Microsoft's value and confirm that you trust this file, or choose Manual install.".into());
                }
                // Rendering the answer file is the check of every Windows rule. The text is discarded.
                Zeroizing::new(windows::autounattend(
                    &answers.answers(account),
                    windows_target(&machine.config),
                    false,
                )?);
                self.repeat.zeroize();
                return Ok(Request::InstallWindows {
                    iso,
                    account: std::mem::take(&mut self.account),
                    answers: std::mem::take(answers),
                });
            }
            self.repeat.zeroize();
            return Ok(Request::Install { iso, account: std::mem::take(&mut self.account), online: self.online });
        }
        if !super::editor::network_offered(machine.config.network) {
            return Err("For a disk boot, select another network mode in Settings.".into());
        }
        Ok(Request::Start { installer: Some(iso), devices: Passthrough::default() })
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        machine: &Machine,
        library: &Path,
        engine: Option<boxcraft_engine::DiskEngine>,
    ) -> Response {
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
            let eligibility = guided_eligibility(cfg, self.recipe, self.windows.is_some());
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
            field(ui, "Password", &mut self.account.password, "Up to 128 printable ASCII characters", true);
            field(ui, "Confirm", &mut self.repeat, "Repeat password", true);
            if let (Some(notice), Some(server)) = (recipe.online_notice(), recipe.online) {
                section(ui, "Network install");
                Text::new(notice).show(ui);
                Checkbox::new(Bind::bound(&mut self.online))
                    .label(format!("Download packages from {server} during setup"))
                    .show(ui);
            }
        } else if let Some(answers) = self.windows.as_mut().filter(|_| self.mode == Mode::Guided) {
            caption(
                ui,
                "Windows from a file BoxCraft cannot verify. English (United States), one local administrator, the whole new disk.",
            );
            section(ui, "Guest account");
            field(ui, "Username", &mut self.account.user, "Lowercase username", false);
            field(ui, "Computer name", &mut self.account.host, "At most 15 characters", false);
            field(ui, "Password", &mut self.account.password, "Up to 127 printable ASCII characters", true);
            field(ui, "Confirm", &mut self.repeat, "Repeat password", true);
            section(ui, "Windows");
            field(ui, "Edition", &mut answers.edition, "Such as Windows 11 Pro. Empty lets Setup ask", false);
            field(ui, "Product key", &mut answers.key, "Optional. Empty installs without activation", false);
            Checkbox::new(Bind::bound(&mut answers.license))
                .label("I accept the Microsoft Software License Terms")
                .show(ui);
            caption(ui, "Left unticked, Setup shows the terms in the console and waits for you.");
            // The review names the driver disc when a machine with a VirtIO adapter is installed here.
            Text::new(windows::notice(windows_target(cfg), false)).show(ui);
            section(ui, "Installer file");
            if answers.digest.is_none() {
                match answers.pending.as_ref().map(std::sync::mpsc::Receiver::try_recv) {
                    Some(Ok(digest)) => answers.digest = Some(digest),
                    Some(Err(std::sync::mpsc::TryRecvError::Empty)) => {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                    }
                    _ => answers.digest = Some(Err("The file could not be read.".into())),
                }
            }
            Text::new(windows::UNVERIFIED).show(ui);
            match &answers.digest {
                None => caption(ui, "SHA-256   ·   Reading the file…"),
                Some(Ok(digest)) => {
                    Text::new(format!("SHA-256   ·   {digest}")).show(ui);
                }
                Some(Err(why)) => caption(ui, &format!("SHA-256   ·   {why}")),
            }
            if Button::new("Open Microsoft's download page").show(ui).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(MICROSOFT));
            }
            // Nothing to compare until the digest is on screen.
            if matches!(answers.digest, Some(Ok(_))) {
                Checkbox::new(Bind::bound(&mut answers.trusted))
                    .label("I compared this SHA-256 with the value Microsoft publishes and I trust this file")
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
        Divider::horizontal().show(ui);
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
            super::disk_format(engine),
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
            (Mode::Guided, None) if self.windows.is_some() => "Install Windows".into(),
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
    entry(ui, label, value, hint, secret, false);
}

/// A field of a short form that Enter submits: true when Enter was pressed in it. With `focus` it takes the
/// keyboard, which a page asks for once as it opens.
pub(super) fn entry(
    ui: &mut Ui,
    label: &'static str,
    value: &mut String,
    hint: &'static str,
    secret: bool,
    focus: bool,
) -> bool {
    use craft_ui::runtime::focus::FocusRequest;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(106.);
            Text::new(label).show(ui);
        });
        ui.allocate_ui(egui::vec2(ui.available_width(), 30.), |ui| {
            let field = TextField::new(label, Bind::bound(value)).id_salt(label).placeholder(hint).sizing(Sizing::Fill);
            let field = if secret { field.masked() } else { field };
            let field = if focus { field.submits().request_focus(FocusRequest::Take) } else { field.submits() };
            field.show(ui).submitted
        })
        .inner
    })
    .inner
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
    fn windows_media_is_not_requested_until_the_file_is_trusted_and_asks_for_nothing_unanswered() {
        let mut machine = ubuntu();
        machine.config.disk_gib = windows::DISK_GIB - 1;
        let digest = || Windows { digest: Some(Ok("00".into())), ..Default::default() };
        // Smaller than Microsoft's minimum: guided setup is not suggested.
        assert_eq!(Review::with_media(&machine, Some("win.iso".into()), None, Some(digest())).mode, Mode::Manual);
        machine.config.disk_gib = windows::DISK_GIB;
        let mut review = Review::with_media(&machine, Some("win.iso".into()), None, Some(digest()));
        assert_eq!(review.mode, Mode::Guided);
        let fill = |review: &mut Review| {
            review.account.user = "student".into();
            review.account.password.push_str("only-a-fixture");
            review.repeat.push_str("only-a-fixture");
        };
        fill(&mut review);
        assert!(review.submit(&machine).err().unwrap().contains("SHA-256"));
        let answers = review.windows.as_mut().unwrap();
        (answers.trusted, answers.license) = (true, true);
        // Leaving guided setup withdraws both confirmations along with the passwords.
        review.choose(Mode::Manual);
        review.choose(Mode::Guided);
        fill(&mut review);
        assert!(review.submit(&machine).is_err());
        review.windows.as_mut().unwrap().trusted = true;
        // The Windows rules are checked before a disk exists: a host name of 17 characters is refused.
        review.account.host = "sixteen-letters-x".into();
        assert!(review.submit(&machine).err().unwrap().contains("15 characters"));
        review.account.host = "lab".into();
        let Ok(Request::InstallWindows { account, answers, .. }) = review.submit(&machine) else {
            panic!("expected a guided Windows install");
        };
        let rendered = answers.answers(&account);
        // No edition, key or licence acceptance is ever supplied for the user.
        assert!(rendered.unverified_media && !rendered.accept_license);
        assert!(rendered.edition.is_none() && rendered.product_key.is_none());
        assert!(review.account.password.is_empty() && review.repeat.is_empty());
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
        assert!(guided_eligibility(&machine.config, guided::RECIPES.first().copied(), false).is_err());
        // Windows media alone may use UEFI, and only with both Secure Boot firmware and the TPM.
        let mut config = machine.config.clone();
        (config.firmware, config.cpus) = (Firmware::Uefi, windows::CPUS);
        (config.memory_mib, config.disk_gib) = (windows::MEMORY_MIB, windows::DISK_GIB);
        config.secure_boot = boxcraft_engine::SecureBoot::Capable;
        assert!(guided_eligibility(&config, None, true).unwrap_err().contains("Secure Boot and a TPM"));
        config.tpm = true;
        assert_eq!(guided_eligibility(&config, None, true), Ok(()));
        assert!(guided_eligibility(&config, guided::RECIPES.first().copied(), false).is_err());
        config.secure_boot = boxcraft_engine::SecureBoot::Off;
        assert!(guided_eligibility(&config, None, true).is_err());
    }
}
