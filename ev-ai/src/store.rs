//! The AI index on disk. Append-only and read as a stream, so it costs no memory while nobody searches.
//! `files.log`: one JSON line per file version (written last, so a crash never leaves half a file visible).
//! `segs.bin`: fixed records (file, place, kind, text position, 8-bit vector). `text.bin`: passages for exact words.
use crate::{engine::DIM, root};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;

pub const HEAD: usize = 32;
pub const REC: usize = HEAD + DIM;
pub const PICTURE: u8 = 0;
pub const TEXT: u8 = 1;
pub const PAGE: u8 = 2;
pub const SOUND: u8 = 3;
pub const FRAME: u8 = 4;

pub struct Seg { pub kind: u8, pub loc: u32, pub vec: Option<Vec<f32>>, pub text: String }
#[derive(Clone)]
pub struct Rec { pub file: u32, pub loc: u32, pub kind: u8, pub has_vec: bool, pub scale: f32, pub off: u64, pub len: u32 }
impl Rec {
    fn put(&self, o: &mut Vec<u8>) {
        o.extend_from_slice(&self.file.to_le_bytes()); o.extend_from_slice(&self.loc.to_le_bytes());
        o.extend_from_slice(&[self.kind, self.has_vec as u8, 0, 0]); o.extend_from_slice(&self.scale.to_le_bytes());
        o.extend_from_slice(&self.off.to_le_bytes()); o.extend_from_slice(&self.len.to_le_bytes()); o.extend_from_slice(&[0; 4]);
    }
    pub fn get(b: &[u8]) -> Rec {
        let u = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        Rec { file: u(0), loc: u(4), kind: b[8], has_vec: b[9] == 1, scale: f32::from_bits(u(12)), off: u64::from_le_bytes(b[16..24].try_into().unwrap()), len: u(24) }
    }
}
#[derive(Clone, Debug)]
pub struct Entry { pub id: u32, pub mtime: i64, pub size: u64, pub kind: u8, pub ok: bool }

pub fn dir() -> PathBuf { root().join("index") }
/// The current version of every indexed file, by path.
pub fn files() -> (HashMap<String, Entry>, u32) {
    let (mut m, mut next) = (HashMap::new(), 1u32);
    let Ok(f) = File::open(dir().join("files.log")) else { return (m, next) };
    for l in BufReader::new(f).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
        let Some(p) = v["p"].as_str() else { continue };
        let id = v["i"].as_u64().unwrap_or(0) as u32;
        next = next.max(id + 1);
        if v["x"].as_bool() == Some(true) { m.remove(p); continue; }
        m.insert(p.to_string(), Entry { id, mtime: v["m"].as_i64().unwrap_or(0), size: v["s"].as_u64().unwrap_or(0), kind: v["k"].as_u64().unwrap_or(0) as u8, ok: v["ok"].as_bool().unwrap_or(false) });
    }
    (m, next)
}
fn line(p: &str, e: &Entry) -> String { format!("{}\n", json!({"i": e.id, "p": p, "m": e.mtime, "s": e.size, "k": e.kind, "ok": e.ok})) }

pub struct Writer { log: File, segs: File, text: File, text_len: u64, pub next: u32 }
impl Writer {
    pub fn open(next: u32) -> std::io::Result<Writer> {
        std::fs::create_dir_all(dir())?;
        let o = |n: &str| OpenOptions::new().create(true).append(true).open(dir().join(n));
        let segs = o("segs.bin")?;
        // a crash can leave part of a record at the end
        let n = segs.metadata()?.len();
        if n % REC as u64 != 0 { OpenOptions::new().write(true).open(dir().join("segs.bin"))?.set_len(n - n % REC as u64)?; }
        let mut log = o("files.log")?;
        if log.metadata()?.len() > 0 { log.write_all(b"\n")?; }
        let text = o("text.bin")?;
        let text_len = text.metadata()?.len();
        Ok(Writer { log, segs, text, text_len, next })
    }
    pub fn add(&mut self, path: &str, mtime: i64, size: u64, kind: u8, segs: &[Seg], ok: bool) -> std::io::Result<Entry> {
        let e = Entry { id: self.next, mtime, size, kind, ok };
        self.next += 1;
        let (mut b, mut t) = (Vec::with_capacity(segs.len() * REC), Vec::new());
        for s in segs {
            let max = s.vec.as_ref().map(|v| v.iter().fold(0f32, |a, x| a.max(x.abs()))).unwrap_or(0.0).max(1e-9);
            Rec { file: e.id, loc: s.loc, kind: s.kind, has_vec: s.vec.is_some(), scale: max / 127.0, off: self.text_len + t.len() as u64, len: s.text.len() as u32 }.put(&mut b);
            match &s.vec { Some(v) => b.extend(v.iter().map(|x| (x / max * 127.0).round() as i8 as u8)), None => b.resize(b.len() + DIM, 0) }
            t.extend_from_slice(s.text.as_bytes());
        }
        self.text.write_all(&t)?;
        self.text_len += t.len() as u64;
        self.segs.write_all(&b)?;
        self.log.write_all(line(path, &e).as_bytes())?;
        Ok(e)
    }
    pub fn gone(&mut self, path: &str) -> std::io::Result<()> { self.log.write_all(format!("{}\n", json!({"p": path, "x": true, "i": 0})).as_bytes()) }
}
/// Every record, with its raw vector bytes.
pub fn scan(f: &mut dyn FnMut(Rec, &[u8])) -> std::io::Result<()> {
    let Ok(s) = File::open(dir().join("segs.bin")) else { return Ok(()) };
    let mut r = BufReader::with_capacity(REC * 512, s);
    let mut b = vec![0u8; REC];
    while r.read_exact(&mut b).is_ok() { f(Rec::get(&b), &b[HEAD..]); }
    Ok(())
}
/// Drop what belongs to changed or deleted files once it is more than a quarter of the index.
pub fn compact() -> std::io::Result<()> {
    let (m, _) = files();
    let live: std::collections::HashSet<u32> = m.values().map(|e| e.id).collect();
    let (mut all, mut dead) = (0u64, 0u64);
    scan(&mut |r, _| { all += 1; if !live.contains(&r.file) { dead += 1; } })?;
    if dead * 4 < all || dead < 200 { return Ok(()); }
    let d = dir();
    let text = File::open(d.join("text.bin"))?;
    let (mut so, mut to) = (BufWriter::new(File::create(d.join("segs.new"))?), BufWriter::new(File::create(d.join("text.new"))?));
    let (mut off, mut err) = (0u64, None);
    scan(&mut |mut r, v| {
        if err.is_some() || !live.contains(&r.file) { return; }
        let go = (|| { let t = read_at(&text, r.off, r.len)?; to.write_all(&t)?; r.off = off; off += t.len() as u64; let mut h = Vec::new(); r.put(&mut h); so.write_all(&h)?; so.write_all(v) })();
        if let Err(e) = go { err = Some(e); }
    })?;
    if let Some(e) = err { return Err(e); }
    so.flush()?; to.flush()?;
    drop((so, to, text));
    let mut lo = BufWriter::new(File::create(d.join("files.new"))?);
    for (p, e) in &m { lo.write_all(line(p, e).as_bytes())?; }
    lo.flush()?; drop(lo);
    // If this is interrupted the ids no longer fit; removing the log first makes the next run start clean instead of wrong.
    std::fs::remove_file(d.join("files.log"))?;
    std::fs::rename(d.join("segs.new"), d.join("segs.bin"))?;
    std::fs::rename(d.join("text.new"), d.join("text.bin"))?;
    std::fs::rename(d.join("files.new"), d.join("files.log"))
}
pub fn read_at(f: &File, off: u64, len: u32) -> std::io::Result<Vec<u8>> {
    use std::os::windows::fs::FileExt;
    let mut b = vec![0u8; len as usize];
    let mut n = 0;
    while n < b.len() { let k = f.seek_read(&mut b[n..], off + n as u64)?; if k == 0 { return Err(std::io::ErrorKind::UnexpectedEof.into()); } n += k; }
    Ok(b)
}
