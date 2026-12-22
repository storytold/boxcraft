#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use boxcraft_engine::PreferenceStore;
use boxcraft_ui_egui::Desktop;
use clap::Parser;
use craft_behavior::placement::{Defaults, Placement};
use craft_ui::shell::app::{AppSpec, run};
use std::path::PathBuf;

// eframe sets the running macOS Dock icon from AppSpec, independently of the bundle icon.
#[cfg(target_os = "macos")]
const APP_ICON: &[u8] = include_bytes!("../../../assets/boxcraft-icon-macos.png");
#[cfg(not(target_os = "macos"))]
const APP_ICON: &[u8] = include_bytes!("../../../assets/boxcraft-icon.png");

#[derive(Parser)]
#[command(version, about = "BoxCraft virtual machine manager")]
struct Args {
    /// Open an alternate machine library.
    #[arg(long)]
    library: Option<PathBuf>,
    /// Run the SSH provider over stdio without opening a window.
    #[arg(long, conflicts_with_all = ["iso", "inspect"])]
    serve_provider: bool,
    /// Allow supported disk start and power operations in provider mode.
    #[arg(long, requires = "serve_provider")]
    allow_provider_power: bool,
    /// Start guided setup from this local ISO. Never starts a VM automatically.
    #[arg(long)]
    iso: Option<PathBuf>,
    /// Preview an OVF or OVA descriptor without importing it.
    #[arg(long, conflicts_with = "iso")]
    inspect: Option<PathBuf>,
}

fn start_maximized(spec: &AppSpec) {
    // The shared shell reads the "main" placement before it creates the window.
    // Keep its normal size for Restore, while overriding any saved window mode.
    let mut store = spec.placement.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut root = store.get("main").unwrap_or_else(|| Placement::new(spec.defaults.size, 1.));
    root.maximized = true;
    root.fullscreen = false;
    store.set("main", &root);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The update helper starts this binary again after an update. It finishes here and opens no window.
    if let Some(done) = boxcraft_ui_egui::finish_update(&std::env::args_os().skip(1).collect::<Vec<_>>()) {
        return done.map_err(Into::into);
    }
    let args = Args::parse();
    if args.serve_provider {
        // As the CLI: the library chosen in the preferences unless one is named. Nothing is written.
        let library = args.library.or_else(|| PreferenceStore::read().0.library());
        return boxcraft_provider::serve(library, args.allow_provider_power);
    }
    let preferences = PreferenceStore::open();
    let (manager, note) = boxcraft_ui_egui::open_library(args.library, preferences.get())?;
    let spec =
        AppSpec::new("ai.storyteller.boxcraft", "BoxCraft", Defaults::new([1000., 700.], [790., 520.])).icon(APP_ICON);
    start_maximized(&spec);
    run(spec, move |ctx| {
        let mut desktop = Desktop::with_preferences(ctx, manager, args.iso, preferences, note);
        if let Some(path) = args.inspect {
            desktop.preview_appliance(path);
        }
        desktop
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_ui::shell::app::native_options;

    #[test]
    fn starts_maximized_without_replacing_the_normal_window_size() {
        let spec = AppSpec::new("ai.storyteller.boxcraft.test", "BoxCraft", Defaults::new([1000., 700.], [790., 520.]));
        start_maximized(&spec);
        let first = native_options(&spec).viewport;
        assert_eq!(first.maximized, Some(true));
        assert_eq!(first.fullscreen, Some(false));
        assert_eq!(first.inner_size.map(|size| [size.x, size.y]), Some([1000., 700.]));

        let mut saved = Placement::new([850., 550.], 1.);
        saved.fullscreen = true;
        spec.placement.lock().unwrap().set("main", &saved);
        start_maximized(&spec);
        let restored = native_options(&spec).viewport;
        assert_eq!(restored.maximized, Some(true));
        assert_eq!(restored.fullscreen, Some(false));
        assert_eq!(restored.inner_size.map(|size| [size.x, size.y]), Some([850., 550.]));
    }
}
