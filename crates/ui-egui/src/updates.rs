//! Help → Check for Updates…, driven by craft-update's `Updater` and its dialogs. BoxCraft contacts
//! GitHub only when the user asks: there is no check at start.
use craft_ui::dialog::{DialogHost, DialogId};
use craft_update::stack_dialogs::{CheckChoice, UpdateCheckDialog};
use craft_update::updater::{Action, Status, Updater};
use egui::Ui;

/// BoxCraft as its releases and installers know it.
pub const UPDATE_APP: craft_update::App =
    craft_update::App::new("boxcraft", "BoxCraft", "Virtual machines on your own hypervisor", "storytold/boxcraft");

/// The version this build reports to the check.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The update helper starts this binary again after an update. `Some` means this start was that
/// helper run and the app must exit with the result instead of opening a window.
pub fn finish_update(args: &[std::ffi::OsString]) -> Option<Result<(), String>> {
    craft_update::self_update::finish(&UPDATE_APP, args)
}

pub(super) struct Updates {
    updater: Updater,
    dialogs: DialogHost,
    /// The check-result dialog, while it is open.
    result: Option<DialogId>,
    /// Whether the result dialog should show.
    open: bool,
    /// The last update's outcome opened the dialog once already.
    announced: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            updater: Updater::new(&UPDATE_APP, VERSION),
            dialogs: DialogHost::new(),
            result: None,
            open: false,
            announced: false,
        }
    }
}

impl Updates {
    /// Start a check and show what it finds.
    pub(super) fn check_now(&mut self) {
        self.updater.check_now();
        self.open = true;
    }

    /// Run the updater and its dialogs for this pass, after the app's own UI. An update installs,
    /// and a ready one closes the app, only while `idle`: no guest runs in this window and no job works.
    pub(super) fn show(&mut self, ui: &mut Ui, idle: bool) {
        let ctx = ui.ctx().clone();
        // What the last update came to is read from disk once. Nothing is fetched.
        self.updater.read_last_update();
        if !self.announced && matches!(self.updater.status(), Status::Updated(_) | Status::InstallFailed(_)) {
            self.announced = true;
            self.open = true;
        }
        self.updater.tick(&ctx);
        match self.updater.run(&mut self.dialogs, idle) {
            Action::OpenUrl(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            // The window's own close path asks about a running guest. The helper starts once the app has exited.
            Action::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
        if let Some(choice) = self.dialogs.take::<UpdateCheckDialog>().and_then(|result| result.ok()) {
            self.result = None;
            match choice {
                CheckChoice::CheckNow | CheckChoice::CheckAgain => self.updater.check_now(),
                CheckChoice::RestartToUpdate => self.updater.restart_to_update(),
                CheckChoice::Close => {
                    self.updater.dismiss_status();
                    self.open = false;
                }
                _ => {}
            }
        }
        // A release that was found shows in the updater's own prompt instead.
        let wanted = self.open && *self.updater.status() != Status::Idle && !self.updater.prompt_open();
        if wanted {
            if let Ok(id) = self.dialogs.open_unless_open(UpdateCheckDialog::new(VERSION)) {
                self.result = Some(id);
            }
            if let Some(dialog) = self.result.and_then(|id| self.dialogs.get_mut_by_id::<UpdateCheckDialog>(id)) {
                dialog.set_app(&UPDATE_APP);
                dialog.set_status(self.updater.status().clone());
            }
        } else if let Some(id) = self.result.take() {
            self.dialogs.cancel_by_id(&ctx, id);
        }
        self.dialogs.run(ui);
    }
}

#[test]
fn nothing_is_checked_or_shown_until_the_user_asks() {
    let mut updates = Updates::default();
    assert!(!updates.open);
    assert_eq!(*updates.updater.status(), Status::Idle);
    updates.check_now();
    assert!(updates.open);
    assert_ne!(*updates.updater.status(), Status::Idle);
}
