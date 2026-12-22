//! macOS background indexer (runs as `EverythingRust --daemon`, started by the app, in its own low-priority process).
//!  * local.bin   : /Users, /Applications, /opt, /usr/local - folder walk, then live updates from FSEvents (the `notify` crate)
//!  * mounted.bin : external volumes in /Volumes and cloud folders (Google Drive, OneDrive, Dropbox, iCloud Drive) - walked on a timer
//!  * cloud.bin   : cloud accounts through their APIs (see sync_cloud)
//! Skipped on purpose: /System, /private/var, /dev, .Trash. Folders the app has no permission to read (Mail, Safari, ... without
//! Full Disk Access) are simply left out.
use super::*;
use ev_index::{Index, DELETED, DIR};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

fn fnv(s: &str) -> u64 { s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) }

/// Folders that are never indexed.
fn skip_dir(p: &str) -> bool {
    let name = p.rsplit('/').next().unwrap_or("");
    if matches!(name, ".Trash" | ".Trashes" | ".Spotlight-V100" | ".fseventsd" | ".DocumentRevisions-V100" | ".TemporaryItems" | ".MobileBackups") { return true; }
    if matches!(p, "/System" | "/private" | "/dev" | "/Volumes" | "/cores") { return true; }
    // cloud folders are walked into mounted.bin instead
    p.ends_with("/Library/CloudStorage") || p.ends_with("/Library/Mobile Documents")
}
fn skip_event(p: &str, data: &str) -> bool {
    p.starts_with(data) || p.contains("/.Trash") || p.contains("/Library/CloudStorage") || p.contains("/Library/Mobile Documents")
        || p.contains("/.Spotlight-V100") || p.contains("/.fseventsd") || p.contains("/.DocumentRevisions-V100") || p.starts_with("/private/") || p.starts_with("/System/")
}

fn local_roots() -> Vec<String> {
    // EV_ROOTS=/a:/b : index only these folders (testing; the external-volume / cloud walk is off then)
    if let Ok(r) = std::env::var("EV_ROOTS") { return r.split(':').filter(|x| !x.is_empty()).map(String::from).collect(); }
    ["/Users", "/Applications", "/opt", "/usr/local"].iter().filter(|p| std::path::Path::new(p).is_dir()).map(|s| s.to_string()).collect()
}
/// External volumes and cloud folders (not the boot volume, which is a symlink in /Volumes).
fn mounted_roots() -> Vec<String> {
    let mut v = Vec::new();
    if std::env::var_os("EV_ROOTS").is_some() { return v; }
    if let Ok(rd) = std::fs::read_dir("/Volumes") {
        for e in rd.flatten() {
            let p = e.path();
            if std::fs::symlink_metadata(&p).map(|m| m.file_type().is_symlink()).unwrap_or(true) { continue; }
            if p.is_dir() && !is_hidden_volume(&p) { v.push(p.to_string_lossy().into_owned()); }
        }
    }
    let home = crate::plat::home();
    if let Ok(rd) = std::fs::read_dir(home.join("Library/CloudStorage")) {
        for e in rd.flatten() { if e.path().is_dir() { v.push(e.path().to_string_lossy().into_owned()); } }
    }
    let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    if icloud.is_dir() { v.push(icloud.to_string_lossy().into_owned()); }
    v.sort();
    v
}

/// System volumes macOS hides from the Finder (Recovery, Preboot, VM, Update ...: mount flag "nobrowse"). Walking them can block.
pub fn is_hidden_volume(p: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    const MNT_DONTBROWSE: u32 = 0x0010_0000;
    let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { return true };
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 { return true; }
    st.f_flags & MNT_DONTBROWSE != 0
}

fn watch_parent() {
    let ppid = unsafe { libc::getppid() };
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(2));
        if unsafe { libc::getppid() } != ppid { std::process::exit(0); } // the app quit: so do we
    });
}
/// Turns the `rescan.flag` file the window writes into a counter every thread can compare against.
fn watch_rescan_flag() {
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_millis(500));
        if take_flag("rescan.flag") { RESCAN_GEN.fetch_add(1, Ordering::SeqCst); }
    });
}

// ------------------------------------------------------------------ live updates
struct Live { ix: Index, dirs: HashMap<u64, u32> }
impl Live {
    fn new(ix: Index) -> Live {
        let mut dirs = HashMap::new();
        for id in 0..ix.entries.len() as u32 {
            let e = &ix.entries[id as usize];
            if e.flags & DIR != 0 && e.flags & DELETED == 0 { dirs.insert(fnv(&ix.path(id)), id); }
        }
        Live { ix, dirs }
    }
    fn add_subtree(&mut self, dir: &str, id: u32) {
        let mut stack = vec![(dir.to_string(), id)];
        while let Some((d, pid)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for de in rd.flatten() {
                let Ok(ft) = de.file_type() else { continue };
                if ft.is_symlink() { continue; }
                let name = de.file_name().to_string_lossy().into_owned();
                let (size, mtime) = de.metadata().map(|m| (m.len(), mtime(&m))).unwrap_or((0, 0));
                if ft.is_dir() {
                    let full = format!("{d}/{name}");
                    if skip_dir(&full) { continue; }
                    let nid = self.ix.push(&name, pid, 0, mtime, DIR, 0);
                    self.dirs.insert(fnv(&full), nid);
                    stack.push((full, nid));
                } else {
                    self.ix.push(&name, pid, size, mtime, 0, 0);
                }
            }
        }
    }
    /// Apply a batch of changed paths. Returns true when something changed.
    fn apply(&mut self, paths: &mut Vec<String>) -> bool {
        paths.sort_by_key(|p| p.len()); // parents before children
        paths.dedup();
        let items: Vec<(String, u32, String)> = paths.iter().filter_map(|p| {
            let par = ev_index::parent_of(p);
            let pid = *self.dirs.get(&fnv(par))?;
            Some((p.clone(), pid, p[par.len()..].trim_start_matches('/').to_string()))
        }).collect();
        if items.is_empty() { return false; }
        let wanted: HashSet<u32> = items.iter().map(|x| x.1).collect();
        let mut kids: HashMap<(u32, u64), u32> = HashMap::new();
        for (i, e) in self.ix.entries.iter().enumerate() {
            if e.flags & DELETED == 0 && wanted.contains(&e.parent) { kids.insert((e.parent, fnv(self.ix.name(e))), i as u32); }
        }
        let (mut changed, mut dir_removed) = (false, false);
        for (path, pid, name) in items {
            let key = (pid, fnv(&name));
            match std::fs::symlink_metadata(&path) {
                Ok(m) if !m.file_type().is_symlink() => {
                    let isdir = m.is_dir();
                    if isdir && skip_dir(&path) { continue; }
                    let (size, mt) = (if isdir { 0 } else { m.len() }, mtime(&m));
                    match kids.get(&key) {
                        Some(&id) => { let e = &mut self.ix.entries[id as usize]; e.set_size(size); e.set_mtime(mt); }
                        None => {
                            let nid = self.ix.push(&name, pid, size, mt, if isdir { DIR } else { 0 }, 0);
                            kids.insert(key, nid);
                            if isdir { self.dirs.insert(fnv(&path), nid); self.add_subtree(&path, nid); }
                        }
                    }
                    changed = true;
                }
                Ok(_) => {}
                Err(_) => {
                    if let Some(id) = kids.remove(&key) {
                        if self.ix.entries[id as usize].flags & DIR != 0 { self.dirs.remove(&fnv(&path)); dir_removed = true; }
                        self.ix.remove(id);
                        changed = true;
                    }
                }
            }
        }
        if dir_removed { // children are stored after their parent: one forward pass hides everything below a removed folder
            for i in 0..self.ix.entries.len() {
                let par = self.ix.entries[i].parent;
                if par != u32::MAX && self.ix.entries[par as usize].flags & DELETED != 0 { self.ix.entries[i].flags |= DELETED; }
            }
        }
        changed
    }
}
fn mtime(m: &std::fs::Metadata) -> i64 { m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0) }

pub fn run() {
    if !crate::plat::try_lock("daemon.lock") { return; } // one indexer per user
    watch_parent();
    watch_rescan_flag();

    // cloud sync: every 20 minutes (first run right away)
    std::thread::spawn(|| {
        let mut first = true;
        loop {
            if !first { wait_until_calm(); }
            first = false;
            sync_cloud();
            trim_memory();
            std::thread::sleep(Duration::from_secs(20 * 60));
        }
    });

    // external volumes + cloud folders: walked on a timer (no file table, FSEvents on a network / cloud folder is unreliable)
    std::thread::spawn(|| {
        let mut gen = RESCAN_GEN.load(Ordering::SeqCst);
        let mut first = true;
        loop {
            if !first { wait_until_calm(); }
            let roots = mounted_roots();
            scan_begin("other drives");
            if roots.is_empty() {
                let _ = std::fs::remove_file(mounted_path());
            } else {
                if !first { background_mode(true); }
                let mut ix = Index::default();
                if let Some((nl, ne)) = Index::peek_counts(&mounted_path()) { ix.reserve_hint(nl + nl / 20, ne + ne / 20); }
                for r in &roots {
                    scan_label(&format!("Scanning {}", r.rsplit('/').next().unwrap_or(r)));
                    ix.add_tree_skip(r, 0, if first { 8 } else { 2 }, &skip_dir);
                }
                ix.compact();
                ix.save_if_changed(&mounted_path()).ok();
                drop(ix);
                if !first { background_mode(false); }
            }
            scan_end();
            trim_memory();
            first = false;
            let s = Settings::load();
            let wait = if s.rescan_enabled { Duration::from_secs(s.rescan_minutes.max(1) as u64 * 60) } else { Duration::from_secs(u64::MAX / 4) };
            let start = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(500));
                if RESCAN_GEN.load(Ordering::SeqCst) != gen { gen = RESCAN_GEN.load(Ordering::SeqCst); break; }
                if start.elapsed() >= wait { break; }
            }
        }
    });

    // this Mac: first walk, then FSEvents
    let data = ev_cloud::data_dir().to_string_lossy().into_owned();
    let save_secs: u64 = std::env::var("EV_SAVE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
    let mut first = true;
    loop {
        let gen = RESCAN_GEN.load(Ordering::SeqCst);
        let mut ix = Index::default();
        if let Some((nl, ne)) = Index::peek_counts(&local_path()) { ix.reserve_hint(nl + nl / 20, ne + ne / 20); }
        if !first { background_mode(true); }
        scan_begin("this Mac");
        for r in local_roots() {
            scan_label(&format!("Scanning {r}"));
            ix.add_tree_skip(&r, 0, if first { 16 } else { 3 }, &skip_dir);
        }
        ix.compact();
        ix.save_if_changed(&local_path()).ok();
        scan_end();
        if !first { background_mode(false); }
        let _ = std::fs::remove_file(flag("rebuild.flag"));
        first = false;
        trim_memory();

        // live phase
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let watcher = {
            use notify::{RecursiveMode, Watcher};
            let tx = tx.clone();
            let mut w = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
                if let Ok(ev) = ev { for p in ev.paths { let _ = tx.send(p.to_string_lossy().into_owned()); } }
            }).ok();
            if let Some(w) = w.as_mut() { for r in local_roots() { let _ = w.watch(std::path::Path::new(&r), RecursiveMode::Recursive); } }
            w
        };
        let mut live = Live::new(ix);
        let mut pending: HashSet<String> = HashSet::new();
        let (mut dirty, mut overflow) = (false, false);
        let (mut last_apply, mut last_save, mut last_trim) = (Instant::now(), Instant::now(), Instant::now());
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(12 * 3600) {
            match rx.recv_timeout(Duration::from_millis(1000)) {
                Ok(p) => { if !skip_event(&p, &data) { pending.insert(p); } while let Ok(p) = rx.try_recv() { if !skip_event(&p, &data) { pending.insert(p); } if pending.len() > 300_000 { overflow = true; pending.clear(); } } }
                Err(_) => {}
            }
            if overflow { break; } // far too many changes at once: walk again
            if !pending.is_empty() && last_apply.elapsed() > Duration::from_secs(5) {
                let mut v: Vec<String> = pending.drain().collect();
                if live.apply(&mut v) { dirty = true; }
                last_apply = Instant::now();
            }
            if dirty && last_save.elapsed() > Duration::from_secs(save_secs) {
                let s = Settings::load();
                if !s.pause_busy || busy_reason(s.busy_cpu).is_none() { live.ix.save_if_changed(&local_path()).ok(); dirty = false; last_save = Instant::now(); }
            }
            if flag("rebuild.flag").exists() || RESCAN_GEN.load(Ordering::SeqCst) != gen { break; }
            if last_trim.elapsed() > Duration::from_secs(60) { trim_memory(); last_trim = Instant::now(); }
        }
        drop(watcher);
        if dirty { live.ix.save_if_changed(&local_path()).ok(); }
        drop(live);
        trim_memory();
        if !flag("rebuild.flag").exists() && RESCAN_GEN.load(Ordering::SeqCst) == gen { wait_until_calm(); }
    }
}
