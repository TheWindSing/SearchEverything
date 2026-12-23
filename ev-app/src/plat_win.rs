//! Windows implementations of the platform layer (kept from the original Windows build).
use std::time::Duration;

pub const HOTKEY_LABEL: &str = "Ctrl+Alt+Space";

pub fn message(text: &str) {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_OK};
    let t: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let c: Vec<u16> = "Search Everything".encode_utf16().chain(Some(0)).collect();
    unsafe { MessageBoxW(None, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_OK); }
}
pub fn open_url(u: &str) { ev_cloud::open_in_browser(u); }
pub fn open_path(p: &str) { let _ = std::process::Command::new("explorer.exe").arg(p).spawn(); }
pub fn reveal(p: &str) { let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{p}")).spawn(); }
pub fn tz_offset() -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    unsafe {
        let mut t = TIME_ZONE_INFORMATION::default();
        let id = GetTimeZoneInformation(&mut t);
        let bias = t.Bias + if id == 2 { t.DaylightBias } else { t.StandardBias };
        -(bias as i64) * 60
    }
}
pub fn load_fonts(fonts: &mut eframe::egui::FontDefinitions) -> Vec<String> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let mut fam = vec![];
    for (key, file) in [("ui", "segoeui.ttf"), ("sym", "seguisym.ttf"), ("cjk", "msyh.ttc"), ("cjk2", "simsun.ttc"), ("sbf", "seguisb.ttf")] {
        if let Ok(d) = std::fs::read(format!("{win}\\Fonts\\{file}")) {
            fonts.font_data.insert(key.into(), std::sync::Arc::new(eframe::egui::FontData::from_owned(d)));
            if key != "sbf" { fam.push(key.to_string()); }
        }
    }
    fam
}
pub fn set_startup(on: bool) {
    use std::os::windows::process::CommandExt;
    if let Ok(e) = std::env::current_exe() {
        let key = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
        let mut c = std::process::Command::new("reg");
        if on { c.args(["add", key, "/v", "EverythingRust", "/t", "REG_SZ", "/d", &format!("\"{}\" --background", e.display()), "/f"]); }
        else { c.args(["delete", key, "/v", "EverythingRust", "/f"]); }
        let _ = c.creation_flags(0x0800_0000).spawn();
    }
}
pub fn single_instance() -> bool {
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
pub fn request_show_existing() { crate::tray::show_main(); }
pub fn try_lock(_name: &str) -> bool { true }

fn ft(f: windows::Win32::Foundation::FILETIME) -> u64 { ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64 }
pub fn cpu_percent() -> u32 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;
    let sample = || {
        let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)); }
        (ft(i), ft(k) + ft(u))
    };
    let (i1, t1) = sample();
    std::thread::sleep(Duration::from_millis(700));
    let (i2, t2) = sample();
    let dt = t2.saturating_sub(t1);
    if dt == 0 { 0 } else { (100u64.saturating_sub(i2.saturating_sub(i1) * 100 / dt)) as u32 }
}
pub fn busy_reason(cpu_limit: u32) -> Option<String> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut p = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut p).is_ok() {
            if p.SystemStatusFlag == 1 { return Some("Paused: battery saver is on".into()); }
            if p.ACLineStatus == 0 && p.BatteryLifePercent <= 20 { return Some("Paused: battery is low".into()); }
        }
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m).is_ok() && m.dwMemoryLoad >= 90 { return Some("Paused: PC is low on memory".into()); }
    }
    let c = cpu_percent();
    if c >= cpu_limit { return Some(format!("Paused: PC is busy ({c}% CPU)")); }
    None
}
pub fn trim_memory() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe { let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); }
}
pub fn background_mode(on: bool) {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetPriorityClass, PROCESS_MODE_BACKGROUND_BEGIN, PROCESS_MODE_BACKGROUND_END};
    unsafe { let _ = SetPriorityClass(GetCurrentProcess(), if on { PROCESS_MODE_BACKGROUND_BEGIN } else { PROCESS_MODE_BACKGROUND_END }); }
}
pub fn is_cloud_placeholder(path: &str) -> bool {
    use std::os::windows::fs::MetadataExt;
    match std::fs::metadata(path) { Ok(m) => m.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) != 0, Err(_) => true }
}
/// Returns `true` when Windows is using Dark mode for apps (`AppsUseLightTheme == 0`).
pub fn system_dark() -> bool {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: isize,
            lpSubKey: *const u16,
            lpValue: *const u16,
            dwFlags: u32,
            pdwType: *mut u32,
            pvData: *mut core::ffi::c_void,
            pcbData: *mut u32,
        ) -> i32;
    }
    const HKEY_CURRENT_USER: isize = (-2147483647i32) as isize;
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
        .encode_utf16()
        .collect();
    let value: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
    let mut data: u32 = 1;
    let mut size: u32 = core::mem::size_of::<u32>() as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            core::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    if rc == 0 { data == 0 } else { false }
}
