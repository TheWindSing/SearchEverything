//! Updates from the project's GitHub releases: ask GitHub once a day which release is the newest, and (only when the user
//! says so) download it, compare it with the SHA-256 GitHub lists for that file, install it and start again.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const REPO: &str = "amsaleque/SearchEverything";
#[cfg(windows)]
const ASSET: &str = "SearchEverything-Setup.exe";
#[cfg(not(windows))]
const ASSET: &str = "SearchEverything.dmg";

/// The running version (`EV_TEST_VERSION` at build time makes a test build that believes it is older).
pub fn version() -> &'static str { option_env!("EV_TEST_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")) }
pub fn releases_page() -> String { format!("https://github.com/{REPO}/releases/latest") }

#[derive(Clone, Debug, PartialEq)]
pub struct Release { pub version: String, pub notes: String, url: String, sha: String, size: u64 }

impl Release {
    /// Made-up release for screenshots.
    pub fn sample() -> Release { Release { version: "0.7.0".into(), notes: String::new(), url: String::new(), sha: String::new(), size: 1 } }
}
fn nums(v: &str) -> Option<Vec<u32>> {
    let n: Vec<u32> = v.trim().trim_start_matches('v').split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    (n.len() == 3).then_some(n)
}
pub fn newer(a: &str, than: &str) -> bool { matches!((nums(a), nums(than)), (Some(a), Some(b)) if a > b) }

fn parse(v: &Value) -> Result<Release, String> {
    let version = v["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    if nums(&version).is_none() { return Err("GitHub gave no version number".into()); }
    let a = v["assets"].as_array().and_then(|l| l.iter().find(|a| a["name"].as_str() == Some(ASSET))).ok_or("this release has no file for this system")?;
    let url = a["browser_download_url"].as_str().unwrap_or("").to_string();
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) { return Err("unexpected download address".into()); }
    let sha = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or("").to_lowercase();
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("the release has no checksum".into()); }
    let size = a["size"].as_u64().filter(|s| (1..500_000_000).contains(s)).ok_or("the release has no file size")?;
    Ok(Release { version, notes: v["body"].as_str().unwrap_or("").chars().take(4000).collect(), url, sha, size })
}
/// The newest release, or None when this version is already the newest.
pub fn check() -> Result<Option<Release>, String> {
    let v = ev_cloud::http::get_json(&format!("https://api.github.com/repos/{REPO}/releases/latest"), &[], None)?;
    if !newer(v["tag_name"].as_str().unwrap_or(""), version()) { return Ok(None); }
    parse(&v).map(Some)
}

fn sha256(p: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let (mut h, mut b) = (Sha256::new(), vec![0u8; 256 * 1024]);
    loop {
        let n = f.read(&mut b).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        h.update(&b[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
fn folder() -> PathBuf {
    let d = ev_cloud::data_dir().join("update");
    std::fs::create_dir_all(&d).ok();
    d
}
/// Download the release and check it. A damaged or changed file is deleted and never run.
pub fn fetch(r: &Release, tick: &mut dyn FnMut(u64) -> bool) -> Result<PathBuf, String> {
    let file = folder().join(ASSET);
    let part = folder().join("download.part");
    std::fs::remove_file(&part).ok();
    ev_cloud::http::download(&r.url, &part, r.size, tick)?;
    if sha256(&part)? != r.sha {
        std::fs::remove_file(&part).ok();
        return Err("the downloaded file did not pass its check, so it was deleted".into());
    }
    std::fs::remove_file(&file).ok();
    std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Can this copy replace itself? (Not the portable Windows program, not a Mac app started from the disk image.)
#[cfg(windows)]
pub fn can_install() -> bool { std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("unins000.exe").exists())).unwrap_or(false) }
/// Starts the installer without its pages. Windows asks for administrator permission; the installer closes this program and opens the new one.
#[cfg(windows)]
pub fn install(file: &Path, startup: bool) -> Result<(), String> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let f: Vec<u16> = file.to_string_lossy().encode_utf16().chain(Some(0)).collect();
    // keep the user's own choice about starting with Windows
    let a: Vec<u16> = format!("/SILENT /SP- /SUPPRESSMSGBOXES /NORESTART /MERGETASKS=\"{}startup\"", if startup { "" } else { "!" }).encode_utf16().chain(Some(0)).collect();
    let r = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(f.as_ptr()), PCWSTR(a.as_ptr()), PCWSTR::null(), SW_SHOWNORMAL) };
    if r.0 as usize > 32 { Ok(()) } else { Err("the installer was not started (permission was not given)".into()) }
}

#[cfg(target_os = "macos")]
fn bundle() -> Option<PathBuf> {
    let e = std::env::current_exe().ok()?;
    let b = e.parent()?.parent()?.parent()?.to_path_buf(); // X.app/Contents/MacOS/program
    let s = b.to_string_lossy().into_owned();
    (s.ends_with(".app") && !s.starts_with("/Volumes/") && !s.contains("/AppTranslocation/")).then_some(b)
}
#[cfg(target_os = "macos")]
pub fn can_install() -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Some(d) = bundle().and_then(|b| b.parent().map(|p| p.to_path_buf())) else { return false };
    let Ok(c) = std::ffi::CString::new(d.as_os_str().as_bytes()) else { return false };
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}
/// Copies the app out of the disk image next to the installed one, checks it, swaps the two and opens the new one after this program has ended.
#[cfg(target_os = "macos")]
pub fn install(file: &Path, _startup: bool) -> Result<(), String> {
    use std::process::Command;
    let app = bundle().ok_or("the app is not in a normal folder")?;
    let dir = app.parent().ok_or("no folder")?.to_path_buf();
    let mnt = folder().join("image");
    std::fs::create_dir_all(&mnt).ok();
    let run = |c: &mut Command, what: &str| -> Result<(), String> {
        let o = c.output().map_err(|e| format!("{what}: {e}"))?;
        if o.status.success() { Ok(()) } else { Err(format!("{what}: {}", String::from_utf8_lossy(&o.stderr).trim())) }
    };
    run(Command::new("hdiutil").args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]).arg(&mnt).arg(file), "cannot open the disk image")?;
    let (new, old) = (dir.join(".SearchEverything-new.app"), dir.join(".SearchEverything-old.app"));
    std::fs::remove_dir_all(&new).ok();
    std::fs::remove_dir_all(&old).ok();
    let copied = run(Command::new("ditto").arg(mnt.join("SearchEverything.app")).arg(&new), "cannot copy the new version")
        .and_then(|_| run(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(&new), "the new version is damaged"));
    let _ = Command::new("hdiutil").args(["detach", "-force"]).arg(&mnt).output();
    if let Err(e) = copied { std::fs::remove_dir_all(&new).ok(); return Err(e); }
    std::fs::rename(&app, &old).map_err(|e| format!("cannot replace the app: {e}"))?;
    if let Err(e) = std::fs::rename(&new, &app) {
        let _ = std::fs::rename(&old, &app); // put the old version back
        return Err(format!("cannot replace the app: {e}"));
    }
    std::fs::remove_dir_all(&old).ok();
    // wait for this program to end, then open the new one
    Command::new("/bin/sh").args(["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.3; done; open \"$2\"", "sh", &std::process::id().to_string()]).arg(&app)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

// ------------------------------------------------------------------ state shared with the window
#[derive(Clone, Default, PartialEq)]
pub enum State { #[default] Idle, Checking, Newest, Available, Downloading(f32), Installing, Quit, Failed(String) }
#[derive(Default)]
pub struct Shared { pub state: State, pub release: Option<Release> }
pub type Handle = Arc<Mutex<Shared>>;

pub fn start_check(h: &Handle, wake: impl Fn() + Send + 'static) {
    { let mut s = h.lock().unwrap(); if matches!(s.state, State::Checking | State::Downloading(_) | State::Installing | State::Quit) { return; } s.state = State::Checking; }
    let h = h.clone();
    std::thread::spawn(move || {
        let r = check();
        let mut s = h.lock().unwrap();
        match r {
            Ok(Some(r)) => { s.release = Some(r); s.state = State::Available; }
            Ok(None) => { s.release = None; s.state = State::Newest; }
            Err(e) => s.state = State::Failed(format!("Could not check for updates: {e}")),
        }
        drop(s);
        wake();
    });
}
pub fn start_install(h: &Handle, startup: bool, wake: impl Fn() + Send + 'static) {
    let r = { let mut s = h.lock().unwrap(); let Some(r) = s.release.clone() else { return }; if matches!(s.state, State::Downloading(_) | State::Installing | State::Quit) { return; } s.state = State::Downloading(0.0); r };
    let h = h.clone();
    std::thread::spawn(move || {
        let size = r.size.max(1) as f32;
        let res = fetch(&r, &mut |n| { h.lock().unwrap().state = State::Downloading(n as f32 / size); wake(); true })
            .and_then(|f| { h.lock().unwrap().state = State::Installing; wake(); install(&f, startup) });
        h.lock().unwrap().state = match res {
            Ok(()) if cfg!(windows) => State::Installing, // the installer closes this program
            Ok(()) => State::Quit,
            Err(e) => State::Failed(format!("The update was not installed: {e}")),
        };
        wake();
    });
}
/// `--update`: the same steps without a window (also used by the automatic test after each release). The exit code says how it went.
pub fn run_headless() -> i32 {
    let say = |t: String| { std::fs::write(folder().join("last.txt"), &t).ok(); println!("{t}"); };
    match check() {
        Ok(None) => { say(format!("{} is the newest version", version())); 0 }
        Ok(Some(r)) if can_install() => match fetch(&r, &mut |_| true).and_then(|f| install(&f, crate::settings::Settings::load().startup)) {
            Ok(()) => { say(format!("updating {} to {}", version(), r.version)); 0 }
            Err(e) => { say(format!("failed: {e}")); 1 }
        },
        Ok(Some(r)) => { say(format!("version {} is available, but this copy cannot replace itself", r.version)); 2 }
        Err(e) => { say(format!("failed: {e}")); 1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn versions() {
        assert!(newer("v0.6.1", "0.6.0") && newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.99"));
        assert!(!newer("v0.6.0", "0.6.0") && !newer("0.5.9", "0.6.0") && !newer("", "0.6.0") && !newer("v1.x.0", "0.6.0"));
    }
    #[test]
    fn only_a_complete_release_is_accepted() {
        let good = json!({"tag_name": "v9.0.0", "body": "n", "assets": [{"name": ASSET, "size": 10, "digest": format!("sha256:{}", "a".repeat(64)),
            "browser_download_url": format!("https://github.com/{REPO}/releases/download/v9.0.0/{ASSET}")}]});
        assert_eq!(parse(&good).unwrap().version, "9.0.0");
        for (k, v) in [("digest", json!(null)), ("browser_download_url", json!("https://example.com/x.exe")), ("name", json!("other.zip")), ("size", json!(0))] {
            let mut bad = good.clone();
            bad["assets"][0][k] = v;
            assert!(parse(&bad).is_err(), "{k}");
        }
    }
}
