//! Background indexer.
//!  * macOS: folder walk of /Users, /Applications ... + live FSEvents updates -> local.bin; /Volumes/* and cloud folders -> mounted.bin (see `run` below)
//!  * NTFS drives (Windows): whole file table in seconds + live USN-journal updates (needs administrator) -> local.bin
//!  * other drives (Google Drive "G:", USB sticks, FAT...): folder walk, repeated every N minutes or on demand -> mounted.bin
//!  * cloud accounts through their APIs -> cloud.bin
use crate::settings::Settings;
#[cfg(windows)]
use ev_index::Index;
use std::path::PathBuf;
#[cfg(windows)]
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// ------------------------------------------------------------------ low-resource helpers (platform specific parts live in plat)
pub use crate::plat::{background_mode, busy_reason, trim_memory};
/// Bumped each time the window asks for a re-scan (macOS indexer; several threads compare against it).
pub(crate) static RESCAN_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn set_waiting(label: &str) {
    let old = read_status();
    write_status(false, old.last, 0, old.last_secs, label);
}
/// Block until the PC is calm (or an explicit re-scan is requested, or a 3 h cap passes). Not used for the first scan.
fn wait_until_calm() {
    let t0 = Instant::now();
    let gen0 = RESCAN_GEN.load(std::sync::atomic::Ordering::SeqCst);
    loop {
        let s = Settings::load();
        if !s.pause_busy || flag("rescan.flag").exists() || RESCAN_GEN.load(std::sync::atomic::Ordering::SeqCst) != gen0 || t0.elapsed() > Duration::from_secs(3 * 3600) { break; }
        match busy_reason(s.busy_cpu) {
            None => break,
            Some(r) => {
                set_waiting(&r);
                for _ in 0..40 {
                    std::thread::sleep(Duration::from_millis(500));
                    if flag("rescan.flag").exists() || RESCAN_GEN.load(std::sync::atomic::Ordering::SeqCst) != gen0 { break; }
                }
            }
        }
    }
    let old = read_status();
    if old.label.starts_with("Paused") { write_status(old.scanning, old.last, old.started, old.last_secs, ""); }
}
pub fn local_path() -> PathBuf { ev_cloud::data_dir().join("local.bin") }
pub fn mounted_path() -> PathBuf { ev_cloud::data_dir().join("mounted.bin") }
pub fn cloud_path() -> PathBuf { ev_cloud::data_dir().join("cloud.bin") }
fn flag(name: &str) -> PathBuf { ev_cloud::data_dir().join(name) }
fn take_flag(name: &str) -> bool { std::fs::remove_file(flag(name)).is_ok() }

fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }

/// status.json: scanning flag, last finish time, start time of the current scan, how long the last scan took, label.
static STATE: Mutex<(u32, i64, String)> = Mutex::new((0, 0, String::new()));
fn write_status(scanning: bool, last: i64, started: i64, last_secs: i64, label: &str) {
    let label = label.replace('"', "");
    std::fs::write(flag("status.json"), format!("{{\"scanning\":{scanning},\"last\":{last},\"started\":{started},\"last_secs\":{last_secs},\"label\":\"{label}\"}}")).ok();
}
pub fn scan_begin(label: &str) {
    let old = read_status();
    let mut st = STATE.lock().unwrap();
    if st.0 == 0 { st.1 = now(); }
    st.0 += 1;
    st.2 = label.to_string();
    write_status(true, old.last, st.1, old.last_secs, label);
}
pub fn scan_label(label: &str) {
    let old = read_status();
    let mut st = STATE.lock().unwrap();
    st.2 = label.to_string();
    write_status(true, old.last, st.1, old.last_secs, label);
}
pub fn scan_end() {
    let old = read_status();
    let mut st = STATE.lock().unwrap();
    st.0 = st.0.saturating_sub(1);
    if st.0 == 0 {
        let secs = (now() - st.1).max(1);
        write_status(false, now(), 0, secs, "");
    } else {
        write_status(true, old.last, st.1, old.last_secs, &st.2);
    }
}
#[derive(Default, Clone)]
pub struct Status { pub scanning: bool, pub last: i64, pub started: i64, pub last_secs: i64, pub label: String }
pub fn read_status() -> Status {
    let v: serde_json::Value = std::fs::read_to_string(flag("status.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    Status { scanning: v["scanning"].as_bool().unwrap_or(false), last: v["last"].as_i64().unwrap_or(0), started: v["started"].as_i64().unwrap_or(0), last_secs: v["last_secs"].as_i64().unwrap_or(0), label: v["label"].as_str().unwrap_or("").to_string() }
}

#[cfg(windows)]
fn fixed_drives() -> Vec<char> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    ('A'..='Z').filter(|c| {
        let p: Vec<u16> = format!("{c}:\\").encode_utf16().chain(Some(0)).collect();
        unsafe { GetDriveTypeW(PCWSTR(p.as_ptr())) == 3 }
    }).collect()
}

#[cfg(windows)]
pub fn run() {
    let walk: Arc<Mutex<Option<Vec<char>>>> = Arc::new(Mutex::new(None));

    // cloud sync: every 20 minutes (first run right away)
    std::thread::spawn(|| {
        let mut first = true;
        loop {
            if !first { wait_until_calm(); }
            first = false;
            background_mode(true);
            sync_cloud();
            background_mode(false);
            trim_memory();
            std::thread::sleep(Duration::from_secs(20 * 60));
        }
    });

    // folder-walk thread for drives without an NTFS file table
    let w2 = walk.clone();
    std::thread::spawn(move || {
        let mut seen: Option<Vec<char>> = None;
        loop {
            let drives = w2.lock().unwrap().clone();
            if let Some(d) = &drives {
                let first = !mounted_path().exists() || seen.is_none();
                if !first { wait_until_calm(); }
                scan_begin("other drives");
                if d.is_empty() {
                    let _ = std::fs::remove_file(mounted_path());
                } else {
                    if !first { background_mode(true); }
                    let mut ix = Index::default();
                    if let Some((nl, ne)) = Index::peek_counts(&mounted_path()) { ix.reserve_hint(nl + nl / 20, ne + ne / 20); }
                    for l in d { scan_label(&format!("Scanning {l}:")); ix.add_tree(&format!("{l}:\\"), 0, if first { 8 } else { 3 }); }
                    ix.compact();
                    ix.save_if_changed(&mounted_path()).ok();
                    drop(ix);
                    if !first { background_mode(false); }
                }
                scan_end();
                trim_memory();
                seen = drives.clone();
            }
            // wait: next interval, an explicit "re-scan now", or the first drive list arriving
            let s = Settings::load();
            let wait = if s.rescan_enabled { Duration::from_secs(s.rescan_minutes.max(1) as u64 * 60) } else { Duration::from_secs(u64::MAX / 4) };
            let start = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(500));
                if take_flag("rescan.flag") { break; }
                if start.elapsed() >= wait { break; }
                if *w2.lock().unwrap() != seen { break; }
            }
        }
    });

    loop {
        let mut ix = Index::default();
        if let Some((nl, ne)) = Index::peek_counts(&local_path()) { ix.reserve_hint(nl + nl / 20, ne + ne / 20); }
        let mut vols = Vec::new();
        let mut failed = Vec::new();
        scan_begin("this PC");
        for l in fixed_drives() {
            scan_label(&format!("Scanning {l}:"));
            let mut done = false;
            if let Ok(mut v) = ev_ntfs::Volume::open(l) {
                if v.scan_into(&mut ix, 0).is_ok() { vols.push(v); done = true; }
            }
            if !done { failed.push(l); }
        }
        ix.compact();
        ix.save_if_changed(&local_path()).ok();
        *walk.lock().unwrap() = Some(failed);
        if !vols.is_empty() { ix.fill_metadata(4); ix.save_if_changed(&local_path()).ok(); } // sizes/dates the MFT scan cannot give
        trim_memory();
        scan_end();
        let _ = std::fs::remove_file(flag("rebuild.flag"));
        let mut dirty = false;
        let mut last_save = Instant::now();
        let mut last_trim = Instant::now();
        let started = Instant::now();
        // live phase; rebuild from scratch every 12 h or on request
        while started.elapsed() < Duration::from_secs(12 * 3600) {
            for v in vols.iter_mut() {
                if let Ok(chs) = v.poll() { for c in chs { v.apply(&mut ix, 0, c); dirty = true; } }
            }
            if dirty && last_save.elapsed() > Duration::from_secs(300) {
                let s = Settings::load();
                if !s.pause_busy || busy_reason(s.busy_cpu).is_none() { ix.save_if_changed(&local_path()).ok(); dirty = false; last_save = Instant::now(); }
            }
            if flag("rebuild.flag").exists() { break; }
            if last_trim.elapsed() > Duration::from_secs(60) { trim_memory(); last_trim = Instant::now(); }
            std::thread::sleep(Duration::from_millis(1000));
        }
        if !flag("rebuild.flag").exists() { wait_until_calm(); }
    }
}


#[cfg(target_os = "macos")]
#[path = "daemon_mac.rs"]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::{is_hidden_volume, run};

pub fn sync_cloud() -> Vec<String> {
    let mut log = Vec::new();
    let mut parts = Vec::new();
    for (key, label, _) in ev_cloud::PROVIDERS {
        if ev_cloud::configured(key) && ev_cloud::signed_in(key) {
            match ev_cloud::sync(key) {
                Ok(ix) => { log.push(format!("{label}: {} items", ix.entries.len())); parts.push(ix); }
                Err(e) => log.push(format!("{label}: {e}")),
            }
        }
    }
    if !parts.is_empty() { let mut m = ev_cloud::merge(parts); m.compact(); m.save_if_changed(&cloud_path()).ok(); }
    log
}
