//! Everything that is specific to macOS: data folders, LaunchAgent, system fonts, power / CPU / memory state,
//! Finder integration, single-instance lock, memory trimming.
use std::ffi::c_void;
use std::path::PathBuf;
use std::time::Duration;

pub const HOTKEY_LABEL: &str = "Cmd+Option+Space";
pub const AGENT_LABEL: &str = "com.saleque.everythingrust";

pub fn home() -> PathBuf { PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into())) }

// ------------------------------------------------------------------ dialogs / Finder
pub fn message(text: &str) {
    rfd::MessageDialog::new().set_title("Search Everything").set_description(text).set_level(rfd::MessageLevel::Info).show();
}
pub fn open_url(u: &str) { ev_cloud::open_in_browser(u); }
/// Open a file or folder with its default application (`open <path>`).
pub fn open_path(p: &str) { let _ = std::process::Command::new("open").arg(p).spawn(); }
/// Show the item selected in a Finder window (`open -R <path>`).
pub fn reveal(p: &str) { let _ = std::process::Command::new("open").args(["-R", p]).spawn(); }

// ------------------------------------------------------------------ time zone
pub fn tz_offset() -> i64 {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm.tm_gmtoff as i64
    }
}

// ------------------------------------------------------------------ fonts: system fonts, memory-mapped (no private copy)
fn map_font(path: &str) -> Option<&'static [u8]> {
    let f = std::fs::File::open(path).ok()?;
    let m = unsafe { memmap2::Mmap::map(&f).ok()? };
    let s: &'static [u8] = unsafe { std::slice::from_raw_parts(m.as_ptr(), m.len()) };
    std::mem::forget(m); // lives for the whole process; the pages are shared file cache the OS can drop
    Some(s)
}
pub fn load_fonts(fonts: &mut eframe::egui::FontDefinitions) -> Vec<String> {
    let mut fam = vec![];
    for (key, file, idx) in [
        ("ui", "/System/Library/Fonts/SFNS.ttf", 0u32),
        ("sym", "/System/Library/Fonts/Apple Symbols.ttf", 0),
        ("hel", "/System/Library/Fonts/Helvetica.ttc", 0),
        ("cjk", "/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
        ("jp", "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", 0),
        ("kr", "/System/Library/Fonts/AppleSDGothicNeo.ttc", 0),
        ("ding", "/System/Library/Fonts/ZapfDingbats.ttf", 0), // the close button's cross is only in this one
    ] {
        if let Some(d) = map_font(file) {
            let mut fd = eframe::egui::FontData::from_static(d);
            fd.index = idx;
            fonts.font_data.insert(key.into(), std::sync::Arc::new(fd));
            fam.push(key.to_string());
        }
    }
    fam
}

// ------------------------------------------------------------------ start at login (LaunchAgent)
pub fn agent_plist() -> PathBuf { home().join("Library/LaunchAgents").join(format!("{AGENT_LABEL}.plist")) }
fn xml(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }
fn launchctl(args: &[&str]) { let _ = std::process::Command::new("launchctl").args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status(); }
/// Turn "start at login" on or off. Writes / removes ~/Library/LaunchAgents/com.saleque.everythingrust.plist and loads / unloads it.
/// Only an executable inside an .app bundle is registered, so a development build never installs itself.
pub fn set_startup(on: bool) {
    if std::env::var_os("EV_NO_STARTUP").is_some() { return; }
    let plist = agent_plist();
    let domain = format!("gui/{}", unsafe { libc::getuid() });
    if on {
        let Ok(exe) = std::env::current_exe() else { return };
        let exe = exe.to_string_lossy().into_owned();
        if !exe.contains(".app/Contents/MacOS/") { return; }
        let body = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{AGENT_LABEL}</string>\n  <key>ProgramArguments</key>\n  <array><string>{}</string><string>--background</string></array>\n  <key>RunAtLoad</key><true/>\n  <key>ProcessType</key><string>Interactive</string>\n  <key>LimitLoadToSessionType</key><string>Aqua</string>\n</dict>\n</plist>\n", xml(&exe));
        if std::fs::read_to_string(&plist).map(|c| c == body).unwrap_or(false) { return; } // already registered
        if let Some(d) = plist.parent() { let _ = std::fs::create_dir_all(d); }
        if std::fs::write(&plist, body).is_ok() {
            let p = plist.to_string_lossy().into_owned();
            launchctl(&["bootout", &format!("{domain}/{AGENT_LABEL}")]);
            launchctl(&["bootstrap", &domain, &p]);
        }
    } else {
        launchctl(&["bootout", &format!("{domain}/{AGENT_LABEL}")]);
        let _ = std::fs::remove_file(&plist);
    }
}

// ------------------------------------------------------------------ single instance (lock file)
static LOCKS: std::sync::Mutex<Vec<std::fs::File>> = std::sync::Mutex::new(Vec::new());
/// Take the exclusive lock `name` in the data folder; the lock lives as long as the process.
pub fn try_lock(name: &str) -> bool {
    use std::os::fd::AsRawFd;
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(ev_cloud::data_dir().join(name)) else { return true };
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 { return false; }
    LOCKS.lock().unwrap().push(f);
    true
}
pub fn single_instance() -> bool { try_lock("gui.lock") }
/// Ask the running instance to come to the front (it polls this flag file).
pub fn request_show_existing() { let _ = std::fs::write(ev_cloud::data_dir().join("show.flag"), b"1"); }

// ------------------------------------------------------------------ resources
extern "C" {
    fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
    fn mach_host_self() -> u32;
    fn host_processor_info(host: u32, flavor: i32, count: *mut u32, info: *mut *mut i32, info_cnt: *mut u32) -> i32;
    fn vm_deallocate(task: u32, addr: usize, size: usize) -> i32;
    static mach_task_self_: u32;
}
/// Give freed heap pages back to the system (the allocator keeps them otherwise); the OS then compresses / reuses them.
pub fn trim_memory() { unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0); } }

fn cpu_ticks() -> (u64, u64) {
    unsafe {
        let (mut n, mut cnt) = (0u32, 0u32);
        let mut info: *mut i32 = std::ptr::null_mut();
        if host_processor_info(mach_host_self(), 2 /* PROCESSOR_CPU_LOAD_INFO */, &mut n, &mut info, &mut cnt) != 0 || info.is_null() { return (0, 0); }
        let (mut idle, mut total) = (0u64, 0u64);
        for c in std::slice::from_raw_parts(info, cnt as usize).chunks_exact(4) {
            let t: Vec<u64> = c.iter().map(|x| *x as u32 as u64).collect(); // user, system, idle, nice
            idle += t[2];
            total += t.iter().sum::<u64>();
        }
        vm_deallocate(mach_task_self_, info as usize, cnt as usize * 4);
        (idle, total)
    }
}
/// Whole-Mac CPU load over a short window, in percent (host_processor_info).
pub fn cpu_percent() -> u32 {
    let (i1, t1) = cpu_ticks();
    std::thread::sleep(Duration::from_millis(700));
    let (i2, t2) = cpu_ticks();
    let dt = t2.saturating_sub(t1);
    if dt == 0 { 0 } else { 100u64.saturating_sub(i2.saturating_sub(i1) * 100 / dt) as u32 }
}
fn memory_pressure() -> i32 {
    let mut v: i32 = 0;
    let mut len = std::mem::size_of::<i32>();
    let r = unsafe { libc::sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr(), &mut v as *mut i32 as *mut c_void, &mut len, std::ptr::null_mut(), 0) };
    if r == 0 { v } else { 1 }
}
fn low_power_mode() -> bool {
    use objc2_foundation::NSProcessInfo;
    NSProcessInfo::processInfo().isLowPowerModeEnabled()
}
/// (on battery, percent) from `pmset -g batt`.
fn battery() -> (bool, u32) {
    let Ok(o) = std::process::Command::new("pmset").args(["-g", "batt"]).output() else { return (false, 100) };
    let t = String::from_utf8_lossy(&o.stdout);
    let on_batt = t.contains("'Battery Power'");
    let pct = t.split('%').next().and_then(|h| h.rsplit(|c: char| !c.is_ascii_digit()).next()).and_then(|d| d.parse().ok()).unwrap_or(100);
    (on_batt, pct)
}
/// Why background work should wait right now (None = the Mac is calm).
pub fn busy_reason(cpu_limit: u32) -> Option<String> {
    if low_power_mode() { return Some("Paused: Low Power Mode is on".into()); }
    let (on_batt, pct) = battery();
    if on_batt && pct <= 20 { return Some("Paused: battery is low".into()); }
    if memory_pressure() >= 2 { return Some("Paused: Mac is low on memory".into()); }
    let c = cpu_percent();
    if c >= cpu_limit { return Some(format!("Paused: PC is busy ({c}% CPU)")); }
    None
}
/// Low CPU / disk priority for periodic work (the indexer runs in its own process, so this never slows the window).
pub fn background_mode(on: bool) {
    const PRIO_DARWIN_PROCESS: i32 = 4;
    const PRIO_DARWIN_BG: i32 = 0x1000;
    unsafe { libc::setpriority(PRIO_DARWIN_PROCESS as _, 0, if on { PRIO_DARWIN_BG } else { 0 }); }
}

// ------------------------------------------------------------------ cloud placeholders
/// True when reading the file could download it: iCloud `.icloud` stubs and File Provider "dataless" files (OneDrive, Dropbox, Google Drive).
pub fn is_cloud_placeholder(path: &str) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    let name = path.rsplit('/').next().unwrap_or("");
    if name.starts_with('.') && name.ends_with(".icloud") { return true; }
    match std::fs::symlink_metadata(path) { Ok(m) => m.st_flags() & SF_DATALESS != 0, Err(_) => true }
}
/// Returns `true` when macOS is using Dark appearance (`AppleInterfaceStyle == "Dark"`).
pub fn system_dark() -> bool {
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim().eq_ignore_ascii_case("Dark"))
        .unwrap_or(false)
}
