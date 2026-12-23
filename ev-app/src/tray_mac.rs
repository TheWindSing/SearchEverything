//! Menu-bar icon (template image), native application menu (About / Preferences / Quit), global hotkey Cmd+Option+Space,
//! and show / hide of the main window. Showing and hiding go straight to AppKit so they work while the egui window is hidden
//! (a hidden window gets no redraws).
use dispatch2::DispatchQueue;
use global_hotkey::{hotkey::{Code as HCode, HotKey, Modifiers as HMods}, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSWindow};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use tray_icon::menu::{accelerator::{Accelerator, Code, Modifiers}, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub const TITLE: &str = "Search Everything";
static CTX: OnceLock<eframe::egui::Context> = OnceLock::new();
static WANT_ABOUT: AtomicBool = AtomicBool::new(false);
static WANT_PREFS: AtomicBool = AtomicBool::new(false);
static WANT_QUIT: AtomicBool = AtomicBool::new(false);
static WANT_SHOW_FOCUS: AtomicBool = AtomicBool::new(false);

thread_local! {
    static TRAY: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
    static HOTKEY: RefCell<Option<(GlobalHotKeyManager, HotKey)>> = const { RefCell::new(None) };
}

/// Run `f` on the main thread, after the current event has been handled.
fn on_main(f: impl FnOnce(MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || { if let Some(m) = MainThreadMarker::new() { f(m); } });
}
fn main_windows(app: &NSApplication) -> Vec<objc2::rc::Retained<NSWindow>> {
    app.windows().iter().filter(|w| w.title().to_string() == TITLE).collect()
}
fn wake() { if let Some(c) = CTX.get() { c.request_repaint(); } }

pub fn show_main() {
    on_main(|mtm| {
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        for w in main_windows(&app) {
            if w.isMiniaturized() { w.deminiaturize(None); }
            w.makeKeyAndOrderFront(None);
        }
        WANT_SHOW_FOCUS.store(true, Ordering::Relaxed);
        wake();
    });
}
pub fn hide_main() {
    on_main(|mtm| {
        let app = NSApplication::sharedApplication(mtm);
        for w in main_windows(&app) { w.orderOut(None); }
    });
}
fn toggle_main() {
    on_main(|mtm| {
        let app = NSApplication::sharedApplication(mtm);
        let visible = main_windows(&app).iter().any(|w| w.isVisible() && w.isKeyWindow());
        if visible { for w in main_windows(&app) { w.orderOut(None); } } else { show_main(); }
    });
}

pub fn set_hotkey(on: bool) {
    on_main(move |_| {
        HOTKEY.with(|h| {
            let mut h = h.borrow_mut();
            if let Some((m, k)) = h.take() { let _ = m.unregister(k); }
            if on {
                if let Ok(m) = GlobalHotKeyManager::new() {
                    let k = HotKey::new(Some(HMods::SUPER | HMods::ALT), HCode::Space);
                    if m.register(k).is_ok() { *h = Some((m, k)); }
                }
            }
        });
    });
}
pub fn remove_icon() { TRAY.with(|t| { t.borrow_mut().take(); }); }

/// Flags set by the native menu; the UI polls them every frame.
pub fn take_about() -> bool { WANT_ABOUT.swap(false, Ordering::Relaxed) }
pub fn take_prefs() -> bool { WANT_PREFS.swap(false, Ordering::Relaxed) }
pub fn take_quit() -> bool { WANT_QUIT.swap(false, Ordering::Relaxed) }
pub fn take_shown() -> bool { WANT_SHOW_FOCUS.swap(false, Ordering::Relaxed) }

fn quit_app() {
    WANT_QUIT.store(true, Ordering::Relaxed);
    wake();
    // a hidden window gets no frames, so do not wait for the UI forever
    std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_millis(700)); std::process::exit(0); });
}

/// Create the menu-bar icon, the application menu and the hotkey. Must run on the main thread inside the event loop (eframe's creator closure).
pub fn init(ctx: &eframe::egui::Context, show_icon: bool, hotkey: bool) {
    let _ = CTX.set(ctx.clone());
    // ---- application menu
    let menu = Menu::new();
    let app_menu = Submenu::new(TITLE, true);
    let about = MenuItem::with_id("about", crate::settings::tr("关于 Search Everything", "About Search Everything"), true, None);
    let prefs = MenuItem::with_id("prefs", crate::settings::tr("偏好设置...", "Preferences..."), true, Some(Accelerator::new(Some(Modifiers::SUPER), Code::Comma)));
    let quit = MenuItem::with_id("quit", crate::settings::tr("退出 Search Everything", "Quit Search Everything"), true, Some(Accelerator::new(Some(Modifiers::SUPER), Code::KeyQ)));
    let _ = app_menu.append_items(&[&about, &PredefinedMenuItem::separator(), &prefs, &PredefinedMenuItem::separator(), &PredefinedMenuItem::hide(None), &PredefinedMenuItem::hide_others(None), &PredefinedMenuItem::show_all(None), &PredefinedMenuItem::separator(), &quit]);
    let _ = menu.append(&app_menu);
    menu.init_for_nsapp();
    std::mem::forget(menu);

    // ---- menu-bar icon
    if show_icon {
        let m = Menu::new();
        let show = MenuItem::with_id("t_show", crate::settings::tr("显示 Search Everything", "Show Search Everything"), true, None);
        let rescan = MenuItem::with_id("t_rescan", crate::settings::tr("立即重新扫描", "Re-scan now"), true, None);
        let sync = MenuItem::with_id("t_sync", crate::settings::tr("立即同步云盘", "Sync cloud drives now"), true, None);
        let exit = MenuItem::with_id("t_exit", crate::settings::tr("退出", "Exit"), true, None);
        let _ = m.append_items(&[&show, &rescan, &sync, &PredefinedMenuItem::separator(), &exit]);
        let icon = Icon::from_rgba(include_bytes!("tray.rgba").to_vec(), 44, 44).ok();
        let mut b = TrayIconBuilder::new().with_menu(Box::new(m)).with_tooltip(crate::settings::tr("Search Everything - 由 Rust 驱动", "Search Everything - powered by Rust")).with_icon_as_template(true);
        if let Some(i) = icon { b = b.with_icon(i); }
        match b.build() { Ok(t) => TRAY.with(|c| *c.borrow_mut() = Some(t)), Err(e) => eprintln!("menu-bar icon failed: {e}") }
    }

    MenuEvent::set_event_handler(Some(move |e: MenuEvent| match e.id.0.as_str() {
        "about" => { WANT_ABOUT.store(true, Ordering::Relaxed); show_main(); }
        "prefs" => { WANT_PREFS.store(true, Ordering::Relaxed); show_main(); }
        "quit" | "t_exit" => quit_app(),
        "t_show" => show_main(),
        "t_rescan" => { std::fs::write(ev_cloud::data_dir().join("rescan.flag"), b"1").ok(); }
        "t_sync" => { std::thread::spawn(|| { crate::daemon::sync_cloud(); }); }
        _ => {}
    }));
    GlobalHotKeyEvent::set_event_handler(Some(|e: GlobalHotKeyEvent| { if e.state == HotKeyState::Pressed { toggle_main(); } }));
    set_hotkey(hotkey);

    // another launch (Finder, LaunchAgent) asks us to come to the front through this flag file
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_millis(700));
        if std::fs::remove_file(ev_cloud::data_dir().join("show.flag")).is_ok() { show_main(); }
    });
}
