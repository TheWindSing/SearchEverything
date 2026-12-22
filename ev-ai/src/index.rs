//! The indexing helper: walks the chosen folders, reads new and changed files, and ends when everything is done.
use crate::engine::{choose_device, Media, Server};
use crate::read::{self, Picture};
use crate::store::{self, Seg, Writer};
use crate::{files as dl, root, Config};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Clone, Default, Debug)]
pub struct Status { pub running: bool, pub state: String, pub note: String, pub done: u64, pub total: u64, pub files: u64, pub kinds: [u64; 4], pub device: String, pub finished: i64 }
fn lock() -> std::io::Result<std::fs::File> {
    std::fs::create_dir_all(root())?;
    std::fs::OpenOptions::new().create(true).write(true).truncate(false).share_mode(0).open(root().join("indexer.lock"))
}
pub fn running() -> bool { root().join("indexer.lock").exists() && lock().is_err() }
pub fn read_status() -> Status {
    let v: Value = std::fs::read(root().join("status.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let n = |k: &str| v[k].as_u64().unwrap_or(0);
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let mut kinds = [0; 4];
    for (i, k) in kinds.iter_mut().enumerate() { *k = v["kinds"][i].as_u64().unwrap_or(0); }
    let mut st = Status { running: running(), state: s("state"), note: s("note"), done: n("done"), total: n("total"), files: n("files"), kinds, device: s("device"), finished: v["finished"].as_i64().unwrap_or(0) };
    if !st.running && matches!(st.state.as_str(), "looking" | "reading" | "paused") { st.state = "stopped".into(); }
    st
}
pub fn stop() { let _ = std::fs::write(root().join("stop"), b""); }
fn stopping() -> bool { root().join("stop").exists() }
fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }

struct Report { s: Status, last: Option<Instant> }
impl Report {
    fn write(&mut self, force: bool) {
        if !force && self.last.is_some_and(|t| t.elapsed() < Duration::from_millis(700)) { return; }
        self.last = Some(Instant::now());
        let s = &self.s;
        let v = json!({"state": s.state, "note": s.note, "done": s.done, "total": s.total, "files": s.files, "kinds": s.kinds, "device": s.device, "finished": s.finished});
        let t = root().join("status.new");
        if std::fs::write(&t, v.to_string()).is_ok() { let _ = std::fs::rename(&t, root().join("status.json")); }
    }
}

/// 0 pictures, 1 documents, 2 audio, 3 video
pub fn kind_of(name: &str) -> Option<(u8, String)> {
    let ext = name.rsplit_once('.')?.1.to_lowercase();
    let k = match ext.as_str() {
        "jpg" | "jpeg" | "jfif" | "png" | "webp" | "bmp" | "gif" | "tif" | "tiff" | "heic" | "heif" | "avif" => 0,
        "pdf" | "docx" | "pptx" | "xlsx" | "odt" | "ods" | "odp" | "rtf" | "txt" | "md" | "html" | "htm" => 1,
        "mp3" | "m4a" | "wav" | "flac" | "aac" | "wma" | "ogg" | "opus" => 2,
        "mp4" | "mov" | "m4v" | "avi" | "wmv" | "mkv" | "webm" => 3,
        _ => return None,
    };
    Some((k, ext))
}
/// Names that usually hold passwords or keys are never read.
fn secret(l: &str) -> bool {
    l.starts_with(".env") || l.starts_with("id_rsa") || l.starts_with("id_ed25519")
        || ["password", "passwort", "secret", "credential", "private key", "private_key", "privatekey", "recovery code", "recovery key", "seed phrase", "api key", "api_key", "apikey", "token"].iter().any(|w| l.contains(w))
}
const SKIP_DIRS: [&str; 16] = ["node_modules", "venv", "site-packages", "__pycache__", "target", "$recycle.bin", "system volume information", "appdata", "my drive", "shared drives", "google drive", "windows", "program files", "program files (x86)", "programdata", "vendor"];
const PROJECT: [&str; 8] = [".git", "package.json", "Cargo.toml", "pyproject.toml", "go.mod", "pom.xml", "CMakeLists.txt", "build.gradle"];
const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const LINK: u32 = 0x400;
const CLOUD: u32 = 0x1000 | 0x40000 | 0x400000;

struct Job { path: String, ext: String, kind: u8, mtime: i64, size: u64 }
fn walk(d: &Path, top: bool, kinds: &[bool; 4], out: &mut Vec<Job>, seen: &mut HashSet<String>, depth: usize) {
    if depth > 40 || stopping() || !seen.insert(d.to_string_lossy().to_lowercase()) { return; }
    let Ok(rd) = std::fs::read_dir(d) else { return };
    let items: Vec<_> = rd.flatten().collect();
    // source code has its own tools; its pictures and texts would only be noise
    if !top && items.iter().any(|e| PROJECT.iter().any(|p| e.file_name().eq_ignore_ascii_case(p))) { return; }
    for e in items {
        let Ok(m) = e.metadata() else { continue };
        let a = m.file_attributes();
        let name = e.file_name().to_string_lossy().into_owned();
        let l = name.to_lowercase();
        if a & (HIDDEN | SYSTEM) != 0 || l.starts_with('.') || l.starts_with("~$") { continue; }
        if m.is_dir() {
            if a & LINK != 0 && a & CLOUD == 0 && std::fs::symlink_metadata(e.path()).map(|m| m.file_type().is_symlink()).unwrap_or(true) { continue; }
            if !SKIP_DIRS.contains(&l.as_str()) { walk(&e.path(), false, kinds, out, seen, depth + 1); }
            continue;
        }
        // online-only cloud files would have to be downloaded
        if a & CLOUD != 0 || secret(&l) { continue; }
        let Some((k, ext)) = kind_of(&name) else { continue };
        let max = [150u64 << 20, 200 << 20, 1 << 30, 20 << 30][k as usize];
        if !kinds[k as usize] || m.len() < 16 || m.len() > max { continue; }
        out.push(Job { path: e.path().to_string_lossy().into_owned(), ext, kind: k, mtime: (m.last_write_time() / 10_000_000) as i64 - 11_644_473_600, size: m.len() });
    }
}

struct Eng { srv: Option<Server>, gpu: Option<bool>, threads: usize, fails: u32 }
impl Eng {
    fn get(&mut self) -> Result<&mut Server, String> {
        if self.srv.as_mut().is_some_and(|s| !s.alive()) { self.srv = None; }
        if self.srv.is_none() {
            if self.gpu.is_none() { let (g, s) = choose_device(self.threads); self.gpu = Some(g); self.srv = s; }
            if self.srv.is_none() { self.srv = Some(Server::start(true, self.gpu == Some(true), self.threads)?); }
        }
        Ok(self.srv.as_mut().unwrap())
    }
    /// Vectors for a batch. When the batch fails, each item is tried alone and a bad one stays without a vector.
    fn embed(&mut self, items: &[Media]) -> Result<Vec<Option<Vec<f32>>>, String> {
        let s = self.get()?;
        match s.embed(items) {
            Ok(v) => { self.fails = 0; return Ok(v.into_iter().map(Some).collect()); }
            Err(e) if items.len() == 1 && e.starts_with("model:") => return Ok(vec![None]),
            Err(_) => {}
        }
        let mut out = vec![];
        for i in items {
            let one = std::slice::from_ref(i);
            match self.get()?.embed(one) {
                Ok(mut v) => out.push(Some(v.remove(0))),
                Err(e) if e.starts_with("model:") => out.push(match i {
                    // too long for the model: its first half still says what it is about
                    Media::Text(t) if t.len() > 400 => { let h: String = t.chars().take(t.chars().count() / 2).collect(); self.get()?.embed(&[Media::Text(&h)]).ok().map(|mut v| v.remove(0)) }
                    _ => None,
                }),
                Err(_) => { self.fails += 1; if self.fails > 5 { return Err("The AI engine keeps stopping".into()); } self.srv = None; out.push(None) }
            }
        }
        Ok(out)
    }
    fn texts(&mut self, title: &str, list: Vec<(u32, String)>, out: &mut Vec<Seg>) -> Result<(), String> {
        for c in list.chunks(4) {
            let full: Vec<Option<String>> = c.iter().map(|(_, t)| read::wordy(t).then(|| format!("title: {title} | text: {t}"))).collect();
            let items: Vec<Media> = full.iter().flatten().map(|t| Media::Text(t)).collect();
            let mut v = if items.is_empty() { vec![] } else { self.embed(&items)? }.into_iter();
            for ((loc, t), f) in c.iter().zip(&full) { out.push(Seg { kind: store::TEXT, loc: *loc, vec: if f.is_some() { v.next().flatten() } else { None }, text: t.clone() }); }
        }
        Ok(())
    }
}
/// `Err` stops the run (engine trouble); a file that cannot be read gives Ok(None).
fn process(j: &Job, e: &mut Eng) -> Result<Option<Vec<Seg>>, String> {
    let name = Path::new(&j.path).file_stem().map(|s| s.to_string_lossy().replace(['_', '-'], " ")).unwrap_or_default();
    let mut out = vec![];
    match (j.kind, j.ext.as_str()) {
        (0, _) if !dl::has_media() => {
            let Ok(p) = Picture::open(&j.path) else { return Ok(None) };
            if p.w.min(p.h) < 128 { return Ok(Some(out)); }
            e.texts(&name, read::chunks(&p.text(), 1200, 150, 4).into_iter().map(|c| (0, c)).collect(), &mut out)?;
        }
        (0, x) => {
            let Ok(p) = Picture::open(&j.path) else { return Ok(None) };
            if p.w.min(p.h) < 128 { return Ok(Some(out)); }
            let l = name.to_lowercase();
            let screen = l.contains("screen") || (x == "png" && p.w.max(p.h) >= 800);
            let Ok(b) = p.for_model(if screen { 280 } else { 140 }) else { return Ok(None) };
            let v = e.embed(&[Media::File(&b)])?.remove(0);
            let text: String = read::chunks(&p.text(), 4000, 0, 1).pop().unwrap_or_default();
            out.push(Seg { kind: store::PICTURE, loc: 0, vec: v, text });
        }
        (1, "pdf") => {
            let Ok(d) = read::Pdf::open(&j.path) else { return Ok(None) };
            for i in 0..d.pages.min(30) {
                if stopping() { return Err("stop".into()); }
                let Ok(p) = d.page(i) else { continue };
                let t = p.text();
                if t.chars().filter(|c| !c.is_whitespace()).count() >= 200 {
                    e.texts(&name, read::chunks(&t.replace('\n', " "), 1200, 150, 12).into_iter().map(|c| (i + 1, c)).collect(), &mut out)?;
                } else if !dl::has_media() {
                    if !t.trim().is_empty() { out.push(Seg { kind: store::TEXT, loc: i + 1, vec: None, text: t.trim().to_string() }); }
                } else if let Ok(b) = p.for_model(280) {
                    let v = e.embed(&[Media::File(&b)])?.remove(0);
                    out.push(Seg { kind: store::PAGE, loc: i + 1, vec: v, text: t.trim().to_string() });
                }
            }
        }
        (1, x) => {
            let Ok(d) = read::document(&j.path, x) else { return Ok(None) };
            let mut list = vec![];
            for (loc, t) in d { for c in read::chunks(&t, 1200, 150, 200) { if list.len() < 300 { list.push((loc, c)); } } }
            e.texts(&name, list, &mut out)?;
        }
        (k, _) => {
            let mut stop = None;
            let mut any = false;
            if k == 3 {
                any |= read::media::frames(&j.path, 24, &mut |t, p| {
                    let v = match e.embed(&[Media::File(&p.for_model(70)?)]) { Ok(mut v) => v.remove(0), Err(x) => { stop = Some(x); return Ok(false); } };
                    out.push(Seg { kind: store::FRAME, loc: t as u32, vec: v, text: String::new() });
                    Ok(!stopping())
                }).is_ok();
            }
            if stop.is_none() && !stopping() {
                any |= read::media::sound(&j.path, if k == 3 { 20 } else { 40 }, &mut |t, w| {
                    let v = match e.embed(&[Media::File(&w)]) { Ok(mut v) => v.remove(0), Err(x) => { stop = Some(x); return Ok(false); } };
                    out.push(Seg { kind: store::SOUND, loc: t as u32, vec: v, text: String::new() });
                    Ok(!stopping())
                }).is_ok();
            }
            if let Some(s) = stop { return Err(s); }
            if stopping() { return Err("stop".into()); }
            if !any { return Ok(None); }
        }
    }
    Ok(Some(out))
}

/// Runs until everything is indexed, the user stops it, or the engine fails. `busy` says why the PC should be left alone.
pub fn run(busy: &dyn Fn(u32) -> Option<String>) {
    let Ok(_lock) = lock() else { return };
    let _ = std::fs::remove_file(root().join("stop"));
    let cfg = Config::load();
    if !cfg.enabled || !dl::installed() { return; }
    read::init_com();
    let mut r = Report { s: Status { state: "looking".into(), ..read_status() }, last: None };
    r.s.note.clear();
    r.write(true);
    if let Err(e) = go(&cfg, busy, &mut r) {
        if e == "stop" { r.s.state = "stopped".into(); } else { r.s.state = "error".into(); r.s.note = e; }
    } else { r.s.state = "done".into(); r.s.note.clear(); r.s.finished = now(); }
    r.write(true);
    let _ = std::fs::remove_file(root().join("stop"));
}
fn go(cfg: &Config, busy: &dyn Fn(u32) -> Option<String>, r: &mut Report) -> Result<(), String> {
    let io = |e: std::io::Error| format!("Cannot write the AI index: {e}");
    store::compact().map_err(io)?;
    let (mut known, next) = store::files();
    let mut w = Writer::open(next).map_err(io)?;
    let mut kinds = cfg.kinds;
    let flag = store::dir().join("with-media");
    if !dl::has_media() { kinds[2] = false; kinds[3] = false; }
    else if !flag.exists() {
        // the picture part is new: pictures and PDFs were read without it
        for (p, e) in known.iter_mut() { if e.kind == 0 || p.to_lowercase().ends_with(".pdf") { e.mtime = -1; } }
    }
    let (mut jobs, mut seen) = (vec![], HashSet::new());
    let mut missing = vec![];
    for f in &cfg.folders {
        let p = Path::new(f);
        if p.is_dir() { walk(p, true, &kinds, &mut jobs, &mut seen, 0); } else { missing.push(f.to_lowercase()); }
    }
    if stopping() { return Err("stop".into()); }
    let have: HashSet<&str> = jobs.iter().map(|j| j.path.as_str()).collect();
    // a drive that is not connected right now keeps its entries
    let gone: Vec<String> = known.keys().filter(|p| !have.contains(p.as_str()) && !missing.iter().any(|m| p.to_lowercase().starts_with(m.as_str()))).cloned().collect();
    for g in gone { w.gone(&g).map_err(io)?; known.remove(&g); }
    drop(have);
    jobs.retain(|j| known.get(&j.path).map_or(true, |e| e.mtime != j.mtime || e.size != j.size));
    jobs.sort_by_key(|j| (j.kind >= 2, std::cmp::Reverse(j.mtime)));
    let count = |r: &mut Report, known: &std::collections::HashMap<String, store::Entry>| {
        r.s.kinds = [0; 4];
        for e in known.values().filter(|e| e.ok) { r.s.kinds[e.kind as usize & 3] += 1; }
        r.s.files = r.s.kinds.iter().sum();
    };
    count(r, &known);
    (r.s.done, r.s.total, r.s.state) = (0, jobs.len() as u64, "reading".into());
    r.write(true);
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let mut e = Eng { srv: None, gpu: None, threads: (cores / 3).clamp(1, 6), fails: 0 };
    let mut checked: Option<Instant> = None;
    for j in &jobs {
        if stopping() { return Err("stop".into()); }
        if cfg.pause_busy && checked.map_or(true, |t| t.elapsed() > Duration::from_secs(20)) {
            let t0 = Instant::now();
            while let Some(why) = busy(cfg.busy_cpu) {
                (r.s.state, r.s.note) = ("paused".into(), why);
                r.write(true);
                if t0.elapsed() > Duration::from_secs(60) { e.srv = None; } // give the memory back during a long pause
                for _ in 0..10 { if stopping() { return Err("stop".into()); } std::thread::sleep(Duration::from_secs(1)); }
            }
            checked = Some(Instant::now());
            r.s.note.clear();
        }
        r.s.state = "reading".into();
        r.write(false);
        let segs = process(j, &mut e)?;
        let ok = segs.as_ref().is_some_and(|s| !s.is_empty());
        let en = w.add(&j.path, j.mtime, j.size, j.kind, segs.as_deref().unwrap_or(&[]), ok).map_err(io)?;
        if known.insert(j.path.clone(), en).map_or(true, |o| !o.ok) && ok { r.s.kinds[j.kind as usize] += 1; r.s.files += 1; }
        r.s.done += 1;
        if r.s.device.is_empty() { if let Some(g) = e.gpu { r.s.device = if g { "graphics card" } else { "processor" }.into(); } }
    }
    count(r, &known);
    if dl::has_media() { let _ = std::fs::write(&flag, b""); }
    Ok(())
}
