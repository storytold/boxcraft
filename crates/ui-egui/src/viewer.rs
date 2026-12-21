//! Console menus and display geometry. Retain the view while switching VMs or reconnecting.
use super::*;
use crate::commands::{self, Command, Options};
use craft_ui::menu::{MenuBar, MenuItem, MenuTitle};
use egui::{Rect, Vec2};

#[derive(Default)]
pub(super) struct View {
    actual: bool,
    follow: bool,
    pan: Vec2,
}

#[derive(Clone, Copy)]
pub(super) enum Choice {
    Keys(&'static [u32]),
    Host(Command),
    Fit,
    Actual,
    Follow,
    /// Start or stop recording the guest's network traffic.
    Traffic(bool),
    Center,
    Eject,
    /// Change the floppy disk (true) or eject it.
    Floppy(bool),
    Network(bool),
    /// Set the guest's memory target to this percentage of its configured memory.
    Memory(u32),
    Paste,
    Copy,
    TypeText,
    Monitor(usize),
    /// Turn sending pointer movement instead of positions on or off.
    HoldPointer,
}

impl View {
    pub fn menus(&self, ui: &mut Ui, options: Options) -> (bool, Option<Choice>) {
        let pick = std::cell::Cell::new(None);
        let mut titles = vec![
            MenuTitle::new("&Console", |ui| {
                if let Some(command) = commands::menu(ui, options) {
                    pick.set(Some(Choice::Host(command)));
                }
            }),
            MenuTitle::new("Keys", |ui| {
                for &(label, chord) in CHORDS {
                    if MenuItem::new(label).enabled(options.active && !options.blocked).show(ui).ran {
                        pick.set(Some(Choice::Keys(chord)));
                    }
                }
                // Key presses, not clipboard sharing: nothing in the guest takes part.
                if options.type_text
                    && MenuItem::new("Type clipboard text").enabled(options.active && !options.blocked).show(ui).ran
                {
                    pick.set(Some(Choice::TypeText));
                }
            }),
            MenuTitle::new("View", |ui| {
                if MenuItem::new("Fit to window").radio_mark(!self.actual && !self.follow).show(ui).ran {
                    pick.set(Some(Choice::Fit));
                }
                if MenuItem::new("Actual size").radio_mark(self.actual).show(ui).ran {
                    pick.set(Some(Choice::Actual));
                }
                // QEMU's display and Apple's framework take a size request. Hyper-V shares this console.
                if cfg!(any(target_os = "linux", target_os = "macos"))
                    && MenuItem::new("Resize guest to window").radio_mark(self.follow).show(ui).ran
                {
                    pick.set(Some(Choice::Follow));
                }
                if MenuItem::new("Center display").enabled(self.actual).show(ui).ran {
                    pick.set(Some(Choice::Center));
                }
                // A guest that reads its pointer as a mouse follows movement, not positions. One on a PS/2
                // mouse alone has no choice, and the mark says so.
                if let Some((held, choice)) = options.hold_pointer
                    && MenuItem::new("Hold pointer in guest")
                        .check(held)
                        .enabled(choice && !options.blocked)
                        .show(ui)
                        .ran
                {
                    pick.set(Some(Choice::HoldPointer));
                }
                if let Some(shown) = options.monitor {
                    for (head, label) in ["Monitor 1", "Monitor 2"].into_iter().enumerate() {
                        if MenuItem::new(label).radio_mark(shown == head).enabled(!options.blocked).show(ui).ran {
                            pick.set(Some(Choice::Monitor(head)));
                        }
                    }
                }
            }),
        ];
        if options.optical || options.floppy || options.network || options.balloon || options.paste || options.copy {
            titles.push(MenuTitle::new("Devices", |ui| {
                if options.optical
                    && MenuItem::new("Eject installer ISO").enabled(options.active && !options.blocked).show(ui).ran
                {
                    pick.set(Some(Choice::Eject));
                }
                if options.floppy {
                    for (label, change) in [("Change floppy disk…", true), ("Eject floppy disk", false)] {
                        if MenuItem::new(label).enabled(options.active && !options.blocked).show(ui).ran {
                            pick.set(Some(Choice::Floppy(change)));
                        }
                    }
                }
                if options.network {
                    for (label, on) in [("Connect network", true), ("Disconnect network", false)] {
                        if MenuItem::new(label).enabled(options.active && !options.blocked).show(ui).ran {
                            pick.set(Some(Choice::Network(on)));
                        }
                    }
                }
                if let Some(recording) = options.traffic
                    && MenuItem::new(if recording { "Stop traffic capture" } else { "Start traffic capture" })
                        .enabled(!options.blocked)
                        .show(ui)
                        .ran
                {
                    pick.set(Some(Choice::Traffic(!recording)));
                }
                if options.balloon {
                    for (label, percent) in [
                        ("Guest memory: all", 100),
                        ("Guest memory: three quarters", 75),
                        ("Guest memory: half", 50),
                        ("Guest memory: a quarter", 25),
                    ] {
                        if MenuItem::new(label).enabled(options.active && !options.blocked).show(ui).ran {
                            pick.set(Some(Choice::Memory(percent)));
                        }
                    }
                }
                if options.paste
                    && MenuItem::new("Send host clipboard text to guest")
                        .enabled(options.active && !options.blocked)
                        .show(ui)
                        .ran
                {
                    pick.set(Some(Choice::Paste));
                }
                if options.copy
                    && MenuItem::new("Copy guest clipboard text to host")
                        .enabled(options.copied && !options.blocked)
                        .show(ui)
                        .ran
                {
                    pick.set(Some(Choice::Copy));
                }
            }));
        }
        // Keep Alt and F10 available to firmware and guest applications during capture.
        let menu = MenuBar::new("Console menu", titles).in_view(true).keyboard(!options.captured).show(ui);
        (menu.open || menu.opened, pick.get())
    }

    pub fn set_size(&mut self, actual: bool) {
        *self = Self { actual, ..Default::default() };
    }

    /// Draw fitted, and ask the guest for the size of the console area.
    pub fn set_follow(&mut self) {
        *self = Self { follow: true, ..Default::default() };
    }

    pub fn follow(&self) -> bool {
        self.follow
    }

    pub fn actual(&self) -> bool {
        self.actual
    }

    pub fn rect(&mut self, area: Rect, size: Vec2, density: f32, delta: Vec2) -> Rect {
        if !self.actual {
            let scale = (area.width() / size.x).min(area.height() / size.y);
            return Rect::from_center_size(area.center(), size * scale);
        }
        let native = size / density;
        let limit = ((native - area.size()) * 0.5).max(Vec2::ZERO);
        self.pan = (self.pan + delta).clamp(-limit, limit);
        let display = Rect::from_center_size(area.center() + self.pan, native);
        // Keep the first texel on a physical screen pixel, including at fractional host scale.
        Rect::from_min_size((display.min * density).round() / density, native)
    }

    pub fn pan_delta(&self, ui: &Ui, available: bool) -> Option<Vec2> {
        if !(self.actual && available) {
            return None;
        }
        ui.input(|i| {
            if i.pointer.button_down(egui::PointerButton::Middle) {
                Some(i.pointer.delta())
            } else if i.smooth_scroll_delta != Vec2::ZERO {
                Some(i.smooth_scroll_delta)
            } else {
                None
            }
        })
    }
}

// RFB uses X11 keysyms. Keep modifiers down until the non-modifier has been released.
const CTRL: u32 = 0xffe3;
const ALT: u32 = 0xffe9;
const CHORDS: &[(&str, &[u32])] = &[
    ("Escape", &[0xff1b]),
    ("Print Screen", &[0xff61]),
    ("Super", &[0xffeb]),
    ("Ctrl+Esc", &[CTRL, 0xff1b]),
    ("Alt+Tab", &[ALT, 0xff09]),
    ("Alt+F4", &[ALT, 0xffc1]),
    ("Ctrl+Alt+F1", &[CTRL, ALT, 0xffbe]),
    ("Ctrl+Alt+F2", &[CTRL, ALT, 0xffbf]),
    ("Ctrl+Alt+F3", &[CTRL, ALT, 0xffc0]),
    ("Ctrl+Alt+F4", &[CTRL, ALT, 0xffc1]),
    ("Ctrl+Alt+F5", &[CTRL, ALT, 0xffc2]),
    ("Ctrl+Alt+F6", &[CTRL, ALT, 0xffc3]),
    ("Ctrl+Alt+F7", &[CTRL, ALT, 0xffc4]),
    ("Ctrl+Alt+F8", &[CTRL, ALT, 0xffc5]),
    ("Ctrl+Alt+F9", &[CTRL, ALT, 0xffc6]),
    ("Ctrl+Alt+F10", &[CTRL, ALT, 0xffc7]),
    ("Ctrl+Alt+F11", &[CTRL, ALT, 0xffc8]),
    ("Ctrl+Alt+F12", &[CTRL, ALT, 0xffc9]),
];

pub(super) fn sequence(keys: &[u32]) -> impl Iterator<Item = (u32, bool)> + '_ {
    keys.iter().map(|&k| (k, true)).chain(keys.iter().rev().map(|&k| (k, false)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_virtual_terminal_chord_releases_in_reverse() {
        for (i, (_, chord)) in CHORDS[6..].iter().enumerate() {
            let f = 0xffbe + i as u32;
            assert_eq!(
                sequence(chord).collect::<Vec<_>>(),
                [(CTRL, true), (ALT, true), (f, true), (f, false), (ALT, false), (CTRL, false)]
            );
        }
    }

    #[test]
    fn panning_is_limited_at_native_pixels_and_resets_on_fit() {
        let area = Rect::from_min_size(egui::pos2(8., 100.), egui::vec2(800., 400.));
        let size = egui::vec2(1920., 1080.);
        let mut view = View::default();
        view.set_size(true);
        let rect = view.rect(area, size, 2., Vec2::splat(1000.));
        assert_eq!(rect.min, area.min);
        assert_eq!(rect.size(), size * 0.5);
        assert_eq!(view.rect(area, size, 2., Vec2::splat(-1000.)).max, area.max);
        view.set_size(false);
        let fitted = view.rect(area, size, 2., Vec2::ZERO);
        assert_eq!(fitted.center(), area.center());
        assert!(fitted.width() <= area.width());
        assert_eq!(fitted.height(), area.height());
    }
}
