//! BoxCraft Web: browser-only remote client for `boxcraft-server web`.
//!
//! Browsers cannot access local hypervisors or disk images; this build connects strictly to an
//! authenticated remote `boxcraft-server web` instance.
mod state;
mod ui;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(target_arch = "wasm32")]
fn main() {
    web::start();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let _ = (state::STATUS_MAX_AGE_SECS, ui::show);
    eprintln!(
        "boxcraft-web is the WebAssembly browser client. Build with `trunk build --release` in apps/boxcraft-web or `packaging/web/package.sh`."
    );
}
