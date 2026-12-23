//! Notification-area icon, global hotkey and show/hide of the main window (raw Win32, own message loop thread).
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const WM_HOTKEY_SET: u32 = WM_APP + 2;
const WM_TRAY_QUIT: u32 = WM_APP + 3;
pub const TITLE: PCWSTR = w!("Search Everything");

pub fn show_main() {
    unsafe {
        if let Ok(h) = FindWindowW(None, TITLE) {
            let _ = ShowWindow(h, SW_SHOW);
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
        }
    }
}
pub fn hide_main() { unsafe { if let Ok(h) = FindWindowW(None, TITLE) { let _ = ShowWindow(h, SW_HIDE); } } }
pub fn set_hotkey(on: bool) {
    unsafe { if let Ok(h) = FindWindowW(w!("EverythingRustTray"), None) { let _ = PostMessageW(Some(h), WM_HOTKEY_SET, WPARAM(on as usize), LPARAM(0)); } }
}
pub fn remove_icon() {
    unsafe { if let Ok(h) = FindWindowW(w!("EverythingRustTray"), None) { let _ = PostMessageW(Some(h), WM_TRAY_QUIT, WPARAM(0), LPARAM(0)); } }
}
pub fn spawn(hotkey: bool) { std::thread::spawn(move || run(hotkey)); }

fn nid(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut n = NOTIFYICONDATAW::default();
    n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hwnd; n.uID = 1;
    n
}

fn to_wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            match (lp.0 as u32) & 0xFFFF {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => show_main(),
                WM_RBUTTONUP => {
                    if let Ok(m) = CreatePopupMenu() {
                        let s1 = to_wide(crate::settings::tr("显示 Search Everything", "Show Search Everything"));
                        let s2 = to_wide(crate::settings::tr("立即同步云盘", "Sync cloud drives now"));
                        let s3 = to_wide(crate::settings::tr("退出", "Exit"));
                        let _ = AppendMenuW(m, MF_STRING, 1, PCWSTR(s1.as_ptr()));
                        let _ = AppendMenuW(m, MF_STRING, 2, PCWSTR(s2.as_ptr()));
                        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
                        let _ = AppendMenuW(m, MF_STRING, 3, PCWSTR(s3.as_ptr()));
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let _ = SetForegroundWindow(hwnd);
                        let _ = TrackPopupMenu(m, TPM_RIGHTBUTTON, pt.x, pt.y, Some(0), hwnd, None);
                        let _ = DestroyMenu(m);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wp.0 & 0xFFFF {
                1 => show_main(),
                2 => { std::thread::spawn(|| { crate::daemon::sync_cloud(); }); }
                3 => { let _ = Shell_NotifyIconW(NIM_DELETE, &nid(hwnd)); std::process::exit(0); }
                _ => {}
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if let Ok(h) = FindWindowW(None, TITLE) {
                if IsWindowVisible(h).as_bool() && GetForegroundWindow() == h { hide_main(); } else { show_main(); }
            }
            LRESULT(0)
        }
        WM_HOTKEY_SET => {
            let _ = UnregisterHotKey(Some(hwnd), 1);
            if wp.0 != 0 { let _ = RegisterHotKey(Some(hwnd), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32); }
            LRESULT(0)
        }
        WM_TRAY_QUIT => { let _ = Shell_NotifyIconW(NIM_DELETE, &nid(hwnd)); LRESULT(0) }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn run(hotkey: bool) {
    unsafe {
        let Ok(hm) = GetModuleHandleW(None) else { return };
        let hinst = HINSTANCE(hm.0);
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: w!("EverythingRustTray"), ..Default::default() };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EverythingRustTray"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(hinst), None) else { return };
        let mut n = nid(hwnd);
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        n.uCallbackMessage = WM_TRAY;
        n.hIcon = LoadIconW(Some(hinst), PCWSTR(1 as *const u16)).unwrap_or_default();
        let tip = crate::settings::tr("Search Everything - 由 Rust 驱动", "Search Everything - powered by Rust");
        for (i, c) in tip.encode_utf16().take(127).enumerate() { n.szTip[i] = c; }
        let _ = Shell_NotifyIconW(NIM_ADD, &n);
        if hotkey { let _ = RegisterHotKey(Some(hwnd), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32); }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

// ---- API parity with the macOS menu-bar module
pub fn init(_ctx: &eframe::egui::Context, _show_icon: bool, _hotkey: bool) {}
pub fn take_about() -> bool { false }
pub fn take_prefs() -> bool { false }
pub fn take_quit() -> bool { false }
pub fn take_shown() -> bool { false }
