//! Opt-in offscreen walk of the real desktop: BOXCRAFT_SHOTS names an output folder and
//! BOXCRAFT_SHOTS_SCRIPT a file of steps. Needs no screen; wgpu picks a software adapter.
use crate::Desktop;
use boxcraft_engine::{Host, Manager, Status};
use craft_ui::runtime::frame::FrameInput;
use craft_ui::shell::{SuiteFollow, app::ShellApp};
use egui::{Context, Ui};
use egui_kittest::TestRenderer as _;
use egui_kittest::wgpu::WgpuTestRenderer;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// The desktop needs the fixture's context, which exists only once the fixture does.
/// The library, and the preferences folder when the desktop is to read and save preferences at all.
pub(crate) struct Late(pub(crate) Option<Desktop>, pub(crate) PathBuf, pub(crate) Option<PathBuf>);
impl ShellApp for Late {
    fn frame_input(&mut self) -> FrameInput {
        self.0.as_mut().map_or_else(|| FrameInput::new(Default::default()), ShellApp::frame_input)
    }
    fn suite_follow(&mut self) -> Option<&mut SuiteFollow> {
        self.0.as_mut()?.suite_follow()
    }
    fn logic(&mut self, ctx: &Context) {
        self.0
            .get_or_insert_with(|| {
                let manager = Manager::open(Some(self.1.clone())).expect("library");
                match &self.2 {
                    Some(folder) => {
                        let preferences = boxcraft_engine::PreferenceStore::open_at(folder);
                        Desktop::with_preferences(ctx, manager, None, preferences, None)
                    }
                    None => Desktop::new(ctx, manager, None),
                }
            })
            .logic(ctx);
    }
    fn ui(&mut self, ui: &mut Ui) {
        if let Some(desktop) = &mut self.0 {
            desktop.ui(ui);
        }
    }
}

/// The widget a step names. An open menu's item wins over a button of the same name behind it, and a
/// widget inside the window over one scrolled out of it. `enabled` asks only whether one can be
/// clicked yet, wherever the page has it.
fn find(fixture: &craft_ui::testing::Fixture, label: &str, enabled: bool) -> Option<craft_ui::testing::Target> {
    let tree = fixture.tree();
    let window = fixture.ctx().content_rect();
    let mut named: Vec<_> = tree
        .keys()
        .into_iter()
        .filter(|key| tree.name_of(*key) == Some(label) && !tree.is_disabled_key(*key))
        .filter_map(|key| Some((format!("{:?}", tree.role_of(key)?), fixture.target(key)?)))
        .filter(|(role, target)| !role.contains("Label") && (enabled || window.contains(target.center())))
        .collect();
    named.sort_by_key(|(role, _)| !role.contains("MenuItem"));
    named.first().map(|(_, target)| *target).or_else(|| fixture.by_label(label).filter(|_| !enabled))
}

/// Whether a pointer step at this target reaches the app. One outside the window lands nowhere, so the
/// walk logs it instead of carrying on as if the app had ignored the click.
fn on_screen(fixture: &craft_ui::testing::Fixture, target: &craft_ui::testing::Target) -> bool {
    fixture.ctx().content_rect().contains(target.center())
}

#[test]
#[ignore = "writes screenshots: set BOXCRAFT_SHOTS, BOXCRAFT_SHOTS_LIBRARY and BOXCRAFT_SHOTS_SCRIPT"]
fn walk_the_desktop_offscreen() {
    let out = PathBuf::from(std::env::var_os("BOXCRAFT_SHOTS").expect("BOXCRAFT_SHOTS"));
    let library = PathBuf::from(std::env::var_os("BOXCRAFT_SHOTS_LIBRARY").expect("BOXCRAFT_SHOTS_LIBRARY"));
    let script = std::fs::read_to_string(std::env::var_os("BOXCRAFT_SHOTS_SCRIPT").expect("script")).expect("script");
    std::fs::create_dir_all(&out).expect("output folder");
    // A walk can name a scratch preferences folder. Without one nothing is read or saved.
    let preferences = std::env::var_os("BOXCRAFT_SHOTS_PREFERENCES").map(PathBuf::from);
    let app = Rc::new(RefCell::new(Late(None, library, preferences)));
    let mut fixture = craft_ui::shell::app::fixture(Rc::clone(&app));
    fixture.window(egui::vec2(1000., 700.));
    fixture.record_paint();
    fixture.settle();
    let mut renderer = WgpuTestRenderer::new();
    let mut log = String::new();
    for line in script.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (step, rest) = line.split_once(' ').unwrap_or((line, ""));
        match step {
            "shot" => {
                fixture.idle(2);
                let mut paint = fixture.take_paint().expect("recorded paint");
                renderer.handle_delta(&mut paint.textures_delta);
                let image = renderer.render(fixture.ctx(), &paint).expect("render");
                let file = std::fs::File::create(out.join(format!("{rest}.png"))).expect("png");
                craft_png::write_8bit(file, image.width(), image.height(), craft_png::Layout::Rgba, image.as_raw())
                    .expect("encode");
                let tree = fixture.tree();
                let mut names: Vec<String> = tree
                    .keys()
                    .into_iter()
                    .filter_map(|key| {
                        Some(format!(
                            "{:?} {:?}{}",
                            tree.role_of(key)?,
                            tree.name_of(key)?,
                            if tree.is_disabled_key(key) { " (disabled)" } else { "" }
                        ))
                    })
                    .collect();
                names.dedup();
                std::fs::write(out.join(format!("{rest}.txt")), names.join("\n")).expect("labels");
            }
            "click" | "rclick" => match find(&fixture, rest, false) {
                Some(target) if !on_screen(&fixture, &target) => log += &format!("OFF SCREEN {rest}\n"),
                Some(target) if step == "click" => {
                    fixture.click(&target);
                    fixture.settle();
                }
                Some(target) => {
                    let at = target.center();
                    fixture.frame(vec![egui::Event::PointerMoved(at)]);
                    fixture.frame(vec![craft_ui::testing::pointer::secondary(at, true)]);
                    fixture.frame(vec![craft_ui::testing::pointer::secondary(at, false)]);
                    fixture.settle();
                }
                None => log += &format!("NOT FOUND {rest}\n"),
            },
            "double" => match fixture.by_label(rest) {
                Some(target) if !on_screen(&fixture, &target) => log += &format!("OFF SCREEN {rest}\n"),
                Some(target) => {
                    let pos = target.center();
                    // Apart from any click before it, so the two count as one double click.
                    fixture.advance(1.);
                    fixture.frame(vec![egui::Event::PointerMoved(pos)]);
                    for pressed in [true, false, true, false] {
                        let button = egui::PointerButton::Primary;
                        fixture.frame(vec![egui::Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: Default::default(),
                        }]);
                    }
                    fixture.settle();
                }
                None => log += &format!("NOT FOUND {rest}\n"),
            },
            "move" => {
                let mut xy = rest.split(' ').map(|n| n.parse::<f32>().expect("number"));
                fixture
                    .frame(vec![egui::Event::PointerMoved(egui::pos2(xy.next().expect("x"), xy.next().expect("y")))]);
                fixture.settle();
            }
            "scroll" => {
                let mut n = rest.split(' ').map(|n| n.parse::<f32>().expect("number"));
                let at = egui::pos2(n.next().expect("x"), n.next().expect("y"));
                fixture.frame(vec![egui::Event::PointerMoved(at)]);
                fixture.frame(vec![craft_ui::testing::pointer::wheel(n.next().expect("dy"))]);
                fixture.settle();
            }
            "at" => {
                let mut xy = rest.split(' ').map(|n| n.parse::<f32>().expect("number"));
                fixture.click_at(egui::pos2(xy.next().expect("x"), xy.next().expect("y")));
                fixture.settle();
            }
            "type" => {
                fixture.type_text(rest);
                fixture.settle();
            }
            // Key presses, as a guest reads them. `type` sends text, which only host fields read.
            "keys" => {
                for letter in rest.chars() {
                    let plain = "`1234567890-=[]\\;',./";
                    let shifted = "~!@#$%^&*()_+{}|:\"<>?";
                    let (base, shift) = match shifted.find(letter) {
                        Some(at) => (plain[at..].chars().next().expect("same length"), true),
                        None => (letter.to_ascii_lowercase(), letter.is_ascii_uppercase()),
                    };
                    let name = match base {
                        ' ' => "Space".into(),
                        '`' => "Backtick".into(),
                        '-' => "Minus".into(),
                        '=' => "Equals".into(),
                        '[' => "OpenBracket".into(),
                        ']' => "CloseBracket".into(),
                        '\\' => "Backslash".into(),
                        ';' => "Semicolon".into(),
                        '\'' => "Quote".into(),
                        ',' => "Comma".into(),
                        '.' => "Period".into(),
                        '/' => "Slash".into(),
                        other => other.to_ascii_uppercase().to_string(),
                    };
                    let modifiers = if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
                    fixture.key(egui::Key::from_name(&name).expect("key on a US keyboard"), modifiers);
                }
                fixture.settle();
            }
            "key" => {
                let key = egui::Key::from_name(rest).expect("key name");
                fixture.key(key, egui::Modifiers::NONE);
                fixture.settle();
            }
            "size" => {
                let mut xy = rest.split(' ').map(|n| n.parse::<f32>().expect("number"));
                fixture.window(egui::vec2(xy.next().expect("w"), xy.next().expect("h")));
                fixture.settle();
            }
            // A verification, an installation or a boot ends when its button can be clicked.
            "until" => {
                let (ms, label) = rest.split_once(' ').expect("until MS LABEL");
                let end = std::time::Instant::now() + std::time::Duration::from_millis(ms.parse().expect("ms"));
                while find(&fixture, label, true).is_none() {
                    if std::time::Instant::now() > end {
                        log += &format!("TIMED OUT {label}\n");
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    fixture.idle(3);
                }
            }
            "wait" => {
                std::thread::sleep(std::time::Duration::from_millis(rest.parse().expect("ms")));
                fixture.idle(3);
            }
            // macOS draws the main menu in the system menu bar, which no click reaches from here.
            #[cfg(target_os = "macos")]
            "menu" => {
                if !app.borrow_mut().0.as_mut().is_some_and(|desktop| desktop.choose_native_menu_item(rest)) {
                    log += &format!("UNAVAILABLE {rest}\n");
                }
                fixture.settle();
            }
            "iso" => {
                if let Some(desktop) = &mut app.borrow_mut().0 {
                    let selected = desktop.selection;
                    desktop.attach(selected, PathBuf::from(rest));
                }
                fixture.settle();
            }
            // File dialogs are not drawn here: the next one asked for answers with this path.
            "pick" => {
                if let Some(desktop) = &mut app.borrow_mut().0 {
                    let path = PathBuf::from(rest);
                    desktop
                        .dialogs
                        .set_override(Some(Box::new(move |_| craft_dialogs::Answer::Paths(vec![path.clone()]))));
                }
            }
            "host" => {
                let reason = match rest {
                    "disabled" => {
                        "Hyper-V · Hyper-V is not enabled. Turn on the Hyper-V Windows feature, then restart."
                    }
                    "denied" => {
                        "Hyper-V · Hyper-V needs permission for this account. Add it to the Hyper-V Administrators group, then sign out and back in."
                    }
                    _ => "",
                };
                if let Some(desktop) = &mut app.borrow_mut().0 {
                    desktop.host = Host::probe();
                    if !reason.is_empty() {
                        desktop.host.status = Status::Unavailable { reason: reason.into() };
                    }
                    if rest == "no-whpx" {
                        desktop.host.backend = "Hyper-V";
                        desktop.host.status = Status::NativeReady;
                        desktop.host.fallback = Some(format!(
                            "Guests run in Hyper-V. {}",
                            "Windows Hypervisor Platform is not turned on. Turn on the Windows Hypervisor Platform feature, then restart."
                        ));
                    }
                }
                fixture.settle();
            }
            other => log += &format!("UNKNOWN {other}\n"),
        }
    }
    std::fs::write(out.join("log.txt"), log).expect("log");
}

/// A control that is off says why when pointed at. The Machine menu's keys reach the manager without a
/// click, and a command that is off ignores its key.
#[test]
fn a_disabled_start_says_why_and_machine_keys_run_only_the_commands_that_are_on() {
    use craft_keymap::{Chord, Key, Mods};
    let folder = std::env::temp_dir().join(format!("boxcraft-keys-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("scratch folder");
    let library = folder.join("library.json");
    let mut manager = Manager::open(Some(library.clone())).expect("library");
    manager.create(boxcraft_engine::Definition { name: "Keys".into(), ..Default::default() }).expect("machine");
    let app = Rc::new(RefCell::new(Late(None, library, None)));
    let mut fixture = craft_ui::shell::app::fixture(Rc::clone(&app));
    fixture.window(egui::vec2(1000., 700.));
    fixture.settle();
    let asked = |app: &Rc<RefCell<Late>>| {
        let app = app.borrow();
        let desktop = app.0.as_ref().expect("desktop");
        (desktop.confirm_power.is_some(), desktop.confirm_remove)
    };
    // Start is off without an ISO, and pointing at it says what is missing.
    let start = fixture.by_label("Start from ISO").expect("start button");
    fixture.frame(vec![egui::Event::PointerMoved(start.center())]);
    fixture.advance(1.5);
    fixture.idle(3);
    let tree = fixture.tree();
    let tips: Vec<_> =
        tree.keys().into_iter().filter_map(|key| tree.name_of(key)).filter(|name| name.contains("ISO first")).collect();
    assert_eq!(tips.len(), 1, "{tips:?}");
    // The selected machine is powered off, so the reset key has nothing to reset.
    fixture.chord(Chord::new(Mods::CMD, Key::T));
    fixture.settle();
    assert_eq!(asked(&app), (false, false));
    // The remove key asks before anything is removed.
    fixture.chord(Chord::new(Mods::CMD, Key::R));
    fixture.settle();
    assert_eq!(asked(&app), (false, true));
    assert_eq!(app.borrow().0.as_ref().expect("desktop").manager.machines().len(), 1);
    drop(fixture);
    let _ = std::fs::remove_dir_all(folder);
}

/// Arm64 has no BIOS, so the New machine form turns that choice off and says why, and turns it back on for x86-64.
#[test]
fn the_bios_choice_is_off_with_a_reason_while_the_architecture_is_arm64() {
    use boxcraft_engine::{Architecture, Definition};
    let folder = std::env::temp_dir().join(format!("boxcraft-arm-bios-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("scratch folder");
    let app = Rc::new(RefCell::new(Late(None, folder.join("library.json"), None)));
    let mut fixture = craft_ui::shell::app::fixture(Rc::clone(&app));
    fixture.window(egui::vec2(1000., 900.));
    fixture.settle();
    let mut form = |architecture| {
        let config = Definition { architecture, ..Default::default() };
        app.borrow_mut().0.as_mut().expect("desktop").editor = Some(crate::editor::Editor::new(None, config));
        fixture.settle();
        let tree = fixture.tree();
        let bios = tree.keys().into_iter().find(|key| tree.name_of(*key) == Some("BIOS")).expect("BIOS choice");
        let off = tree.is_disabled_key(bios);
        fixture.frame(vec![egui::Event::PointerMoved(fixture.target(bios).expect("BIOS on screen").center())]);
        fixture.advance(1.5);
        fixture.idle(3);
        let tree = fixture.tree();
        let why =
            tree.keys().into_iter().filter_map(|key| tree.name_of(key)).any(|name| name.contains("UEFI firmware"));
        (off, why)
    };
    assert_eq!(form(Architecture::Aarch64), (true, true));
    assert_eq!(form(Architecture::X86_64), (false, false));
    drop(fixture);
    let _ = std::fs::remove_dir_all(folder);
}

/// Every action of a machine's page is in the row under its name: Shared folders follows Settings,
/// Remove ends the row, nothing is left under the sections, and a narrow window wraps the row.
#[test]
fn a_machines_actions_are_one_row_under_its_name_and_wrap_in_a_narrow_window() {
    let folder = std::env::temp_dir().join(format!("boxcraft-actions-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("scratch folder");
    let library = folder.join("library.json");
    let mut manager = Manager::open(Some(library.clone())).expect("library");
    manager.create(boxcraft_engine::Definition { name: "Actions".into(), ..Default::default() }).expect("machine");
    let app = Rc::new(RefCell::new(Late(None, library, None)));
    let mut fixture = craft_ui::shell::app::fixture(Rc::clone(&app));
    for width in [1000., 640.] {
        fixture.window(egui::vec2(width, 700.));
        fixture.settle();
        let tree = fixture.tree();
        let bounds = |role: &str, name: &str| -> Vec<egui::Rect> {
            let named = tree.keys().into_iter().filter(|key| tree.name_of(*key) == Some(name));
            let of_role =
                named.filter(|key| tree.role_of(*key).is_some_and(|found| format!("{found:?}").contains(role)));
            of_role.filter_map(|key| Some(fixture.target(key)?.rect)).collect()
        };
        // The page is to the right of the machine list, and its first section is under the row.
        let general = bounds("Label", "General").pop().expect("General section");
        let rows = tree.keys().into_iter().filter(|key| format!("{:?}", tree.role_of(*key)).contains("ListItem"));
        let list = rows.filter_map(|key| Some(fixture.target(key)?.rect)).next().expect("the machine's row");
        let mut page: Vec<(&str, egui::Rect)> = tree
            .keys()
            .into_iter()
            .filter(|key| tree.role_of(*key).is_some_and(|role| format!("{role:?}").contains("Button")))
            .filter_map(|key| Some((tree.name_of(key)?, fixture.target(key)?.rect)))
            .filter(|(_, rect)| rect.left() > list.right())
            .collect();
        // A section may carry its own button, as Shared folders does. No machine action is down there.
        let in_section = |name: &str| ["Add a folder…", "Change shared folders…"].contains(&name);
        let under: Vec<_> = page
            .iter()
            .filter(|(name, rect)| rect.top() > general.top() && !in_section(name))
            .map(|(name, _)| *name)
            .collect();
        assert!(under.is_empty(), "{width}: buttons under the sections: {under:?}");
        if crate::SHARES_HOST {
            // Shared folders is a section of its own with its button in it, not an action of the row.
            let section = bounds("Label", "Shared folders").pop().expect("Shared folders section");
            let add = bounds("Button", "Add a folder…").pop().expect("the section's button");
            assert!(section.top() > general.top() && add.top() > section.bottom(), "{width}: {section:?} {add:?}");
        }
        // The row itself: under the toolbar's buttons, which share one line.
        let toolbar = bounds("Button", "New").pop().expect("toolbar");
        page.retain(|(_, rect)| rect.top() > toolbar.bottom());
        page.sort_by(|a, b| (a.1.top(), a.1.left()).partial_cmp(&(b.1.top(), b.1.left())).expect("finite"));
        page.retain(|(name, _)| !in_section(name));
        let names: Vec<_> = page.iter().map(|(name, _)| *name).collect();
        assert!(names.contains(&"Settings") && !names.contains(&"Shared folders…"), "{width}: {names:?}");
        assert_eq!(names.last(), Some(&"Remove…"), "{width}: {names:?}");
        let window = fixture.ctx().content_rect();
        for (name, rect) in &page {
            assert!(window.contains_rect(*rect), "{width}: {name} is cut off at {rect:?}");
        }
        if width < 1000. {
            assert!(page.last().expect("row").1.top() > page[0].1.bottom(), "{width}: the row did not wrap");
        }
    }
    drop(fixture);
    let _ = std::fs::remove_dir_all(folder);
}
