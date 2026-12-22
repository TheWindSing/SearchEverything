//! The optional download: a pinned llama.cpp build and the two EmbeddingGemma 2 files, each checked by SHA-256.
use crate::root;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

pub struct File { pub name: &'static str, pub url: &'static str, pub bytes: u64, pub sha256: &'static str }
/// llama.cpp release b11461 (the version the index vectors are made with) and ggml-org's 8-bit model files at a fixed revision.
pub const FILES: [File; 3] = [
    File { name: "engine.zip", url: "https://github.com/ggml-org/llama.cpp/releases/download/b11461/llama-b11461-bin-win-vulkan-x64.zip", bytes: 33_377_638,
        sha256: "6b9ca8ad3e43ac3e166d1997875709e4547214bb5bf1c2ebfdd17a2350a8380c" },
    File { name: "embeddinggemma-2-Q8_0.gguf", url: "https://huggingface.co/ggml-org/embeddinggemma-2-GGUF/resolve/bfcd298762cc34d0357ece5ebdd31791a3a374d8/embeddinggemma-2-Q8_0.gguf", bytes: 309_855_456,
        sha256: "2188ac1deca4b77dffefd603c2776a9d76d9d74ec01841392982ebb840b09135" },
    File { name: "mmproj-embeddinggemma-2-Q8_0.gguf", url: "https://huggingface.co/ggml-org/embeddinggemma-2-GGUF/resolve/bfcd298762cc34d0357ece5ebdd31791a3a374d8/mmproj-embeddinggemma-2-Q8_0.gguf", bytes: 554_821_024,
        sha256: "c4a8a52691ecef40618438928bdf9e68379b854e24166f292592353db0aab64f" },
];
/// `media` adds the picture and sound part; without it documents work fully and pictures by the words in them.
pub fn total_bytes(media: bool) -> u64 { FILES[..if media { 3 } else { 2 }].iter().map(|f| f.bytes).sum() }
/// What is still to download.
pub fn missing_bytes(media: bool) -> u64 {
    let have = [engine_exe().exists(), text_model().exists(), media_model().exists()];
    FILES[..if media { 3 } else { 2 }].iter().zip(have).filter(|x| !x.1).map(|(f, _)| f.bytes - std::fs::metadata(root().join("download").join(format!("{}.part", f.name))).map(|m| m.len().min(f.bytes)).unwrap_or(0)).sum()
}
pub fn engine_exe() -> PathBuf { root().join("engine").join("llama-server.exe") }
pub fn text_model() -> PathBuf { root().join("models").join(FILES[1].name) }
pub fn media_model() -> PathBuf { root().join("models").join(FILES[2].name) }
/// Files get their final name only after the checksum matched, so being there is enough.
pub fn installed() -> bool { engine_exe().exists() && text_model().exists() }
pub fn has_media() -> bool { media_model().exists() }

#[derive(Default)]
pub struct Progress { pub done: AtomicU64, pub cancel: AtomicBool, pub finished: AtomicBool, pub note: Mutex<String>, pub error: Mutex<Option<String>> }

pub fn sha256(p: &std::path::Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut b = vec![0u8; 1 << 20];
    loop { let n = f.read(&mut b)?; if n == 0 { break; } h.update(&b[..n]); }
    Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect())
}

/// Download everything that is missing. Safe to stop and call again: partial files continue where they ended.
pub fn install(p: &Progress, media: bool) {
    let r = install_inner(p, media);
    if let Err(e) = r { *p.error.lock().unwrap() = Some(e); }
    p.finished.store(true, Ordering::Relaxed);
}
fn install_inner(p: &Progress, media: bool) -> Result<(), String> {
    let (models, parts) = (root().join("models"), root().join("download"));
    for d in [&models, &parts] { std::fs::create_dir_all(d).map_err(|e| format!("Cannot create {}: {e}", d.display()))?; }
    let mut base = 0u64;
    for (i, f) in FILES[..if media { 3 } else { 2 }].iter().enumerate() {
        let have = if i == 0 { engine_exe().exists() } else { models.join(f.name).exists() };
        if !have {
            let part = parts.join(format!("{}.part", f.name));
            let say = |s: &str| *p.note.lock().unwrap() = s.to_string();
            let mut tries = 0;
            loop {
                say(["Downloading the engine", "Downloading the model (text)", "Downloading the model (pictures and sound)"][i]);
                let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                if have > f.bytes { let _ = std::fs::remove_file(&part); }
                if have != f.bytes {
                    let r = ev_cloud::http::download(f.url, &part, f.bytes, &mut |n| { p.done.store(base + n, Ordering::Relaxed); !p.cancel.load(Ordering::Relaxed) });
                    if p.cancel.load(Ordering::Relaxed) { return Err("Download stopped. It continues where it left off next time.".into()); }
                    if let Err(e) = r {
                        tries += 1;
                        if tries >= 4 { return Err(format!("Download failed: {e}. Try again to continue where it stopped.")); }
                        say("Connection lost, trying again");
                        std::thread::sleep(std::time::Duration::from_secs(3 * tries));
                        continue;
                    }
                }
                say("Checking the download");
                if sha256(&part).map_err(|e| e.to_string())? == f.sha256 { break; }
                let _ = std::fs::remove_file(&part);
                tries += 1;
                if tries >= 2 { return Err("The downloaded file does not match its checksum, so it was deleted. Nothing was installed.".into()); }
            }
            if i == 0 { say("Unpacking"); unpack(&part)?; let _ = std::fs::remove_file(&part); }
            else { std::fs::rename(&part, models.join(f.name)).map_err(|e| e.to_string())?; }
        }
        base += f.bytes;
        p.done.store(base, Ordering::Relaxed);
    }
    let _ = std::fs::remove_dir(&parts);
    Ok(())
}
/// Only the server and its libraries are kept.
fn unpack(z: &std::path::Path) -> Result<(), String> {
    let e = |e: &dyn std::fmt::Display| format!("Cannot unpack the engine: {e}");
    let tmp = root().join("engine.new");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|x| e(&x))?;
    let mut a = zip::ZipArchive::new(std::fs::File::open(z).map_err(|x| e(&x))?).map_err(|x| e(&x))?;
    for i in 0..a.len() {
        let mut f = a.by_index(i).map_err(|x| e(&x))?;
        let name = f.name().rsplit(['/', '\\']).next().unwrap_or("").to_string();
        let l = name.to_lowercase();
        if !(l == "llama-server.exe" || l.ends_with(".dll") || l.starts_with("license")) { continue; }
        let mut out = std::fs::File::create(tmp.join(&name)).map_err(|x| e(&x))?;
        std::io::copy(&mut f, &mut out).map_err(|x| e(&x))?;
        out.flush().map_err(|x| e(&x))?;
    }
    let dst = root().join("engine");
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::rename(&tmp, &dst).map_err(|x| e(&x))
}
/// Delete engine, model and index (settings stay).
pub fn remove() -> Result<(), String> {
    for d in ["engine", "models", "download", "index"] {
        let p = root().join(d);
        if p.exists() { std::fs::remove_dir_all(&p).map_err(|e| format!("Cannot delete {}: {e}", p.display()))?; }
    }
    let _ = std::fs::remove_file(root().join("device.txt"));
    let _ = std::fs::remove_file(root().join("status.json"));
    Ok(())
}
