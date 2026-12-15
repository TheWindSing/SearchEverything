#![windows_subsystem = "windows"]
mod daemon;
mod icons;
mod settings;
mod tray;
mod ui;

fn single_instance() -> bool {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    unsafe {
        let h = CreateMutexW(None, true, w!("Local\\EverythingRustGUI"));
        let dup = GetLastError() == ERROR_ALREADY_EXISTS;
        std::mem::forget(h);
        !dup
    }
}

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
        Some("--shot") => ui::run(a.get(1).cloned(), false),
        _ => {
            let background = a.iter().any(|x| x == "--background");
            if !a.iter().any(|x| x == "--new") && !single_instance() {
                if !background {
                    tray::show_main();
                }
                return;
            }
            ui::run(None, background)
        }
    }
}
