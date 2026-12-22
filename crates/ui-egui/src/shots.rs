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
struct Late(Option<Desktop>, PathBuf);
impl ShellApp for Late {
    fn frame_input(&mut self) -> FrameInput {
        self.0.as_mut().map_or_else(|| FrameInput::new(Default::default()), ShellApp::frame_input)
    }
    fn suite_follow(&mut self) -> Option<&mut SuiteFollow> {
        self.0.as_mut()?.suite_follow()
    }
    fn logic(&mut self, ctx: &Context) {
        self.0
            .get_or_insert_with(|| Desktop::new(ctx, Manager::open(Some(self.1.clone())).expect("library"), None))
            .logic(ctx);
    }
    fn ui(&mut self, ui: &mut Ui) {
        if let Some(desktop) = &mut self.0 {
            desktop.ui(ui);
        }
    }
}

#[test]
#[ignore = "writes screenshots: set BOXCRAFT_SHOTS, BOXCRAFT_SHOTS_LIBRARY and BOXCRAFT_SHOTS_SCRIPT"]
fn walk_the_desktop_offscreen() {
    let out = PathBuf::from(std::env::var_os("BOXCRAFT_SHOTS").expect("BOXCRAFT_SHOTS"));
    let library = PathBuf::from(std::env::var_os("BOXCRAFT_SHOTS_LIBRARY").expect("BOXCRAFT_SHOTS_LIBRARY"));
    let script = std::fs::read_to_string(std::env::var_os("BOXCRAFT_SHOTS_SCRIPT").expect("script")).expect("script");
    std::fs::create_dir_all(&out).expect("output folder");
    let app = Rc::new(RefCell::new(Late(None, library)));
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
            "click" => match fixture.by_label(rest) {
                Some(target) => {
                    fixture.click(&target);
                    fixture.settle();
                }
                None => log += &format!("NOT FOUND {rest}\n"),
            },
            "at" => {
                let mut xy = rest.split(' ').map(|n| n.parse::<f32>().expect("number"));
                fixture.click_at(egui::pos2(xy.next().expect("x"), xy.next().expect("y")));
                fixture.settle();
            }
            "type" => {
                fixture.type_text(rest);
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
