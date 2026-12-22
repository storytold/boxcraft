//! Console menus, toolbar and host key combinations use the same availability rules.
use super::*;
use craft_ui::{buttons::IconButton, menu::MenuItem};
use egui::{Event, Key};

#[derive(Clone, Copy, Default)]
pub(super) struct Options {
    pub active: bool,
    pub paused: bool,
    pub captured: bool,
    pub frame: bool,
    pub fullscreen: bool,
    pub blocked: bool,
    /// The guest runs from a disk in a session that outlives this window, so it can be suspended to disk.
    pub suspend: bool,
    pub optical: bool,
    /// The guest has a floppy drive whose disk can be changed.
    pub floppy: bool,
    pub network: bool,
    /// This session has a memory balloon.
    pub balloon: bool,
    /// Whether a traffic capture is recording, for sessions that can record one.
    pub traffic: Option<bool>,
    /// This session may send host clipboard text to the guest.
    pub paste: bool,
    /// This session may copy guest clipboard text, and whether the guest has offered any.
    pub copy: bool,
    pub copied: bool,
    /// This console can type host clipboard text into the guest as key presses.
    pub type_text: bool,
    /// Whether the console holds the pointer and sends movement, and whether that is a choice. Only a
    /// QEMU console says which the guest takes.
    pub hold_pointer: Option<(bool, bool)>,
    /// The guest monitor being shown, counted from 0, when the session has more than one.
    pub monitor: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Manager,
    Capture,
    Pause,
    SecureAttention,
    Screenshot,
    FullScreen,
    /// Switch to the other guest monitor. Offered in the toolbar of a session with two.
    Monitor,
    Shutdown,
    /// Save the guest's memory to its folder and stop it. Offered in the Console menu of a disk guest.
    Suspend,
    Reset,
    PowerOff,
}

use Command::*;
const TOOLBAR: &[Command] = &[Pause, SecureAttention, Screenshot, FullScreen, Monitor, Shutdown, Reset, PowerOff];
const MENU: &[Command] =
    &[Manager, Capture, Pause, SecureAttention, Screenshot, FullScreen, Shutdown, Suspend, Reset, PowerOff];

impl Command {
    fn label(self, options: Options) -> &'static str {
        match self {
            Manager => "Manager",
            Capture => "Send input to guest",
            Pause if options.paused => "Resume",
            Pause => "Pause",
            SecureAttention => "Ctrl+Alt+Del",
            Screenshot => "Screenshot",
            FullScreen if options.fullscreen => "Window",
            FullScreen => "Full screen",
            Monitor if options.monitor == Some(1) => "Show monitor 1",
            Monitor => "Show monitor 2",
            Shutdown => "Shut down",
            Suspend => "Suspend",
            Reset => "Reset",
            PowerOff => "Power off",
        }
    }

    fn icon(self, options: Options) -> &'static str {
        match self {
            Manager => "arrow_left_fixed",
            Capture | SecureAttention => "keyboard",
            Pause if options.paused => "play",
            Pause => "pause",
            Screenshot => "camera",
            FullScreen | Monitor => "monitor",
            Shutdown => "circle",
            Suspend => "drive",
            Reset => "refresh",
            PowerOff => "square",
        }
    }

    fn enabled(self, options: Options) -> bool {
        !options.blocked
            && match self {
                Manager | FullScreen | PowerOff => true,
                Monitor => options.monitor.is_some(),
                Pause => options.active || options.paused,
                // A paused guest is saved as it stands.
                Suspend => options.suspend && (options.active || options.paused),
                Screenshot => options.frame,
                Capture => options.active && options.frame,
                SecureAttention | Shutdown | Reset => options.active,
            }
    }

    fn shortcut(self) -> Option<(Key, &'static str)> {
        match self {
            Manager => Some((Key::M, "Ctrl+M")),
            Capture => Some((Key::G, "Ctrl+G")),
            Pause => Some((Key::P, "Ctrl+P")),
            SecureAttention => Some((Key::Delete, "Ctrl+Del")),
            Screenshot => Some((Key::S, "Ctrl+Shift+S")),
            FullScreen => Some((Key::F11, "F11")),
            Reset => Some((Key::R, "Ctrl+R")),
            Monitor | Shutdown | Suspend | PowerOff => None,
        }
    }

    fn matches(self, event: &Event) -> bool {
        let Some((expected, _)) = self.shortcut() else { return false };
        let Event::Key { key, pressed: true, repeat: false, modifiers, .. } = event else { return false };
        *key == expected
            && !modifiers.alt
            && !modifiers.mac_cmd
            && modifiers.ctrl == (self != FullScreen)
            && modifiers.shift == (self == Screenshot)
    }

    fn button(self, ui: &mut Ui, options: Options, compact: bool) -> bool {
        let label = self.label(options);
        let icon = IconId::new(self.icon(options));
        let variant = if self == PowerOff { Variant::SECONDARY } else { Variant::GHOST };
        let hint = match self.shortcut() {
            Some((_, shortcut)) => format!("{label}   {}", host_keys(shortcut)),
            None => label.to_owned(),
        };
        if compact {
            IconButton::new(icon)
                .label(label)
                .tooltip(hint)
                .variant(variant)
                .enabled(self.enabled(options))
                .show(ui)
                .clicked()
        } else {
            Button::new(label)
                .icon(icon)
                .tooltip(hint)
                .variant(variant)
                .enabled(self.enabled(options))
                .show(ui)
                .clicked()
        }
    }

    pub fn manager(ui: &mut Ui, options: Options) -> bool {
        Manager.button(ui, options, ui.available_width() < 565.)
    }
}

fn shortcut(event: &Event, options: Options) -> Option<Command> {
    if options.captured {
        return None;
    }
    MENU.iter().copied().find(|cmd| cmd.enabled(options) && cmd.matches(event))
}

pub(super) fn take_shortcut(ctx: &Context, options: Options) -> Option<Command> {
    ctx.input_mut(|i| {
        if !i.focused {
            return None;
        }
        let (index, command) =
            i.events.iter().enumerate().find_map(|(n, event)| shortcut(event, options).map(|cmd| (n, cmd)))?;
        i.events.remove(index);
        Some(command)
    })
}

pub(super) fn return_to_console(ctx: &Context) -> bool {
    if craft_ui::menu::bar::is_open(ctx) {
        return false;
    }
    ctx.input_mut(|i| {
        if i.focused
            && let Some(index) = i.events.iter().position(|event| Manager.matches(event))
        {
            i.events.remove(index);
            return true;
        }
        false
    })
}

pub(super) fn menu(ui: &mut Ui, options: Options) -> Option<Command> {
    let mut choice = None;
    for &cmd in MENU {
        let mut item = MenuItem::new(cmd.label(options)).enabled(cmd.enabled(options));
        if let Some((_, chord)) = cmd.shortcut() {
            item = item.shortcut(host_keys(chord));
        }
        if item.show(ui).ran {
            choice = Some(cmd);
        }
    }
    choice
}

pub(super) fn toolbar(ui: &mut Ui, options: Options) -> Option<Command> {
    let width = ui.available_width();
    let mut choice = None;
    ui.horizontal_wrapped(|ui| {
        for &cmd in TOOLBAR {
            if cmd == Monitor && options.monitor.is_none() {
                continue;
            }
            if cmd == Shutdown {
                Divider::vertical().show(ui);
            }
            let compact = width
                < match cmd {
                    SecureAttention => 450.,
                    PowerOff | Pause => 595.,
                    // One more button than a single-monitor toolbar: keep the row from wrapping at the default width.
                    Monitor => 1200.,
                    Reset | FullScreen | Screenshot => 960.,
                    _ => 750.,
                };
            if cmd.button(ui, options, compact) {
                choice = Some(cmd);
            }
        }
    });
    choice
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, modifiers, physical_key: None, pressed: true, repeat: false }
    }

    #[test]
    fn combinations_are_unique_and_never_steal_captured_input() {
        let ready = Options { active: true, frame: true, ..Default::default() };
        for &cmd in MENU {
            let Some((keycode, _)) = cmd.shortcut() else { continue };
            let modifiers = match cmd {
                FullScreen => Modifiers::NONE,
                Screenshot => Modifiers::CTRL | Modifiers::SHIFT,
                _ => Modifiers::CTRL,
            };
            let event = key(keycode, modifiers);
            assert_eq!(shortcut(&event, ready), Some(cmd));
            for blocked in [Options { captured: true, ..ready }, Options { blocked: true, ..ready }] {
                assert_eq!(shortcut(&event, blocked), None);
            }
            assert_eq!(shortcut(&key(keycode, modifiers | Modifiers::ALT), ready), None);
        }
    }

    #[test]
    fn paused_guest_accepts_only_non_input_commands_and_resume() {
        let paused = Options { paused: true, frame: true, ..Default::default() };
        for &cmd in MENU {
            assert_eq!(cmd.enabled(paused), matches!(cmd, Manager | Pause | Screenshot | FullScreen | PowerOff));
        }
        // Only a disk guest can be suspended to disk, and a paused one is saved as it stands.
        assert!(Suspend.enabled(Options { suspend: true, ..paused }));
        assert!(!Suspend.enabled(Options { active: true, ..Default::default() }));
        let mut event = key(Key::P, Modifiers::CTRL);
        if let Event::Key { repeat, .. } = &mut event {
            *repeat = true;
        }
        assert!(shortcut(&event, paused).is_none());
    }
}

/// A console shortcut or hint in the words on this computer's keyboard. The console's own keys are
/// the Control and Option keys on a Mac, which a PC keyboard calls Ctrl and Alt. Names of keys sent
/// to the guest, such as Ctrl+Alt+Del, are the guest's and never pass through here.
pub(super) fn host_keys(pc: &str) -> String {
    host_keys_on(pc, cfg!(target_os = "macos"))
}

fn host_keys_on(pc: &str, mac: bool) -> String {
    if !mac {
        return pc.to_owned();
    }
    // The key egui calls Delete is the forward delete of a Mac keyboard: Fn+Delete on a laptop.
    pc.replace("Ctrl+Del", "Control+Fn+Delete").replace("Ctrl", "Control").replace("Alt", "Option")
}

#[test]
fn console_hints_name_the_keys_of_the_host_keyboard() {
    assert_eq!(host_keys_on("Click or Ctrl+G to send input", true), "Click or Control+G to send input");
    assert_eq!(
        host_keys_on("Guest has input  ·  Ctrl+Alt to release", true),
        "Guest has input  ·  Control+Option to release"
    );
    assert_eq!(host_keys_on("Ctrl+Del", true), "Control+Fn+Delete");
    assert_eq!(host_keys_on("Ctrl+Shift+S", true), "Control+Shift+S");
    for hint in ["Ctrl+Alt to release", "Ctrl+Del", "F11"] {
        assert_eq!(host_keys_on(hint, false), hint);
    }
    // Every console shortcut is shown through this, so none names a key a Mac keyboard lacks.
    for command in [Manager, Capture, Pause, SecureAttention, Screenshot, FullScreen, Reset] {
        let (_, text) = command.shortcut().unwrap();
        let shown = host_keys_on(text, true);
        assert!(!shown.contains("Ctrl") && !shown.contains("Alt"), "{shown}");
    }
}
