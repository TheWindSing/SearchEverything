#![cfg_attr(windows, windows_subsystem = "windows")]
/// Wording that differs between the two systems: os!("on Windows", "on the Mac").
#[cfg(windows)]
macro_rules! os { ($w:expr, $m:expr) => { $w }; }
#[cfg(not(windows))]
macro_rules! os { ($w:expr, $m:expr) => { $m }; }
mod daemon;
#[cfg(windows)]
#[path = "icons_win.rs"]
mod icons;
#[cfg(target_os = "macos")]
#[path = "icons_mac.rs"]
mod icons;
#[cfg(windows)]
#[path = "plat_win.rs"]
mod plat;
#[cfg(target_os = "macos")]
#[path = "plat_mac.rs"]
mod plat;
mod settings;
#[cfg(windows)]
#[path = "tray_win.rs"]
mod tray;
#[cfg(target_os = "macos")]
#[path = "tray_mac.rs"]
mod tray;
mod ui;
mod update;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("--daemon") => daemon::run(),
        Some("--login") => {
            ev_cloud::write_config_template();
            if let Some(p) = a.get(1) {
                if let Err(e) = ev_cloud::login(p) {
                    ui::message(&format!("Sign-in failed: {e}"));
                }
            }
        }
        #[cfg(windows)]
        Some("--ai-index") => ev_ai::run(&|limit| plat::busy_reason(limit)),
        Some("--update") => std::process::exit(update::run_headless()),
        Some("--shot") => ui::run(a.get(1).cloned(), false),
        _ => {
            let background = a.iter().any(|x| x == "--background");
            if !a.iter().any(|x| x == "--new") && !plat::single_instance() {
                if !background {
                    plat::request_show_existing();
                }
                return;
            }
            ui::run(None, background)
        }
    }
}
