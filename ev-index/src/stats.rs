//! File kinds and whole-index statistics for the dashboard (one parallel pass, nothing kept but the totals).
use crate::{Index, DELETED, DIR, ONLINE, SIZE_UNKNOWN};
use std::sync::Mutex;

pub const KINDS: usize = 9;
pub const DAYS: usize = 366;
/// Fixed order: it is also the colour order, so a kind keeps its colour everywhere.
pub const KIND_NAMES: [&str; KINDS] = ["Documents", "Archives", "Music & audio", "Code", "Videos", "Spreadsheets & data", "Pictures", "Programs", "Other"];
pub const KIND_EXTS: [&str; KINDS - 1] = [
    "pdf;doc;docx;docm;dot;dotx;odt;rtf;txt;md;tex;epub;mobi;ppt;pptx;pptm;pps;ppsx;odp;key;pages;chm;log;gdoc;gslides",
    "zip;7z;rar;tar;gz;tgz;bz2;xz;zst;cab;iso;img;vhd;vhdx;jar;arj;lzh",
    "mp3;wav;flac;m4a;aac;ogg;opus;wma;aif;aiff;mid;midi;amr;ape",
    "c;h;cc;cpp;cxx;hpp;cs;java;kt;py;ipynb;js;mjs;cjs;ts;tsx;jsx;rs;go;rb;php;swift;r;m;sh;ps1;bat;cmd;html;htm;css;scss;vue;sql;lua;pl;yml;yaml;toml;ini;xml",
    "mp4;mkv;mov;avi;wmv;webm;flv;m4v;mpg;mpeg;3gp;m2ts;mts;vob;ogv;rmvb",
    "xls;xlsx;xlsm;xlsb;ods;csv;tsv;json;jsonl;db;sqlite;parquet;sav;dta;mdb;accdb;gsheet",
    "jpg;jpeg;png;gif;webp;bmp;tif;tiff;heic;heif;avif;svg;ico;psd;ai;raw;cr2;cr3;nef;arw;dng",
    "exe;msi;dll;sys;msix;appx;scr;apk;ocx;drv;com;so;dylib",
];

/// Extension -> kind, as a sorted table of 8-byte keys (binary search, no hashing per file).
pub struct KindMap(Vec<(u64, u8)>);
fn key(ext: &[u8]) -> Option<u64> {
    if ext.is_empty() || ext.len() > 8 { return None; }
    let mut k = 0u64;
    for b in ext { k = (k << 8) | b.to_ascii_lowercase() as u64; }
    Some(k)
}
impl Default for KindMap {
    fn default() -> Self {
        let mut v = Vec::new();
        for (i, l) in KIND_EXTS.iter().enumerate() { for e in l.split(';') { if let Some(k) = key(e.as_bytes()) { v.push((k, i as u8)); } } }
        v.sort();
        KindMap(v)
    }
}
impl KindMap {
    pub fn of(&self, name: &[u8]) -> usize {
        let tail = &name[name.len().saturating_sub(9)..];
        let Some(p) = tail.iter().rposition(|b| *b == b'.') else { return KINDS - 1 };
        let Some(k) = key(&tail[p + 1..]) else { return KINDS - 1 };
        self.0.binary_search_by_key(&k, |x| x.0).map(|i| self.0[i].1 as usize).unwrap_or(KINDS - 1)
    }
}

#[derive(Clone)]
pub struct Stats {
    pub count: [u64; KINDS],
    pub size: [u64; KINDS],
    pub dirs: u64,
    pub online: u64,
    /// Files last modified N days ago (0 = today): number, bytes, and how many of them are pictures or videos.
    pub day_n: Vec<u32>,
    pub day_sz: Vec<u64>,
    pub day_media: Vec<u32>,
    /// Largest files as (bytes, entry id), biggest first.
    pub top: Vec<(u64, u32)>,
}
impl Default for Stats {
    fn default() -> Self { Stats { count: [0; KINDS], size: [0; KINDS], dirs: 0, online: 0, day_n: vec![0; DAYS], day_sz: vec![0; DAYS], day_media: vec![0; DAYS], top: vec![] } }
}
impl Stats {
    pub fn files(&self) -> u64 { self.count.iter().sum() }
    pub fn bytes(&self) -> u64 { self.size.iter().sum() }
    pub fn add(&mut self, o: &Stats) {
        for i in 0..KINDS { self.count[i] += o.count[i]; self.size[i] += o.size[i]; }
        self.dirs += o.dirs;
        self.online += o.online;
        for i in 0..DAYS { self.day_n[i] += o.day_n[i]; self.day_sz[i] += o.day_sz[i]; self.day_media[i] += o.day_media[i]; }
    }
}
const TOP: usize = 8;
fn keep_top(t: &mut Vec<(u64, u32)>) { t.sort_by(|a, b| b.cmp(a)); t.truncate(TOP); }

impl Index {
    /// `now`: current unix time, `tz`: local offset in seconds.
    pub fn stats(&self, now: i64, tz: i64) -> Stats {
        let today = (now + tz).div_euclid(86_400);
        let n = self.entries.len();
        let nt = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).min(8);
        let chunk = n.div_ceil(nt).max(1);
        let map = KindMap::default();
        let total = Mutex::new(Stats::default());
        std::thread::scope(|sc| {
            for t in 0..nt {
                let (map, total) = (&map, &total);
                sc.spawn(move || {
                    let mut s = Stats::default();
                    for i in (t * chunk).min(n)..((t + 1) * chunk).min(n) {
                        let e = &self.entries[i];
                        if e.flags & DELETED != 0 { continue; }
                        if e.flags & DIR != 0 { s.dirs += 1; continue; }
                        let k = map.of(&self.names[e.name_off as usize..e.name_off as usize + e.name_len as usize]);
                        s.count[k] += 1;
                        if e.flags & ONLINE != 0 { s.online += 1; }
                        if e.flags & SIZE_UNKNOWN != 0 { continue; }
                        let sz = e.size();
                        s.size[k] += sz;
                        if s.top.len() < TOP || sz > s.top.last().map_or(0, |x| x.0) { s.top.push((sz, i as u32)); keep_top(&mut s.top); }
                        let ago = today - (e.mtime() + tz).div_euclid(86_400);
                        if e.mtime() > 0 && (0..DAYS as i64).contains(&ago) {
                            s.day_n[ago as usize] += 1;
                            s.day_sz[ago as usize] += sz;
                            if k == 4 || k == 6 { s.day_media[ago as usize] += 1; }
                        }
                    }
                    let mut g = total.lock().unwrap();
                    g.add(&s);
                    g.top.extend(s.top);
                    keep_top(&mut g.top);
                });
            }
        });
        total.into_inner().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kinds() {
        let m = KindMap::default();
        for (n, k) in [("a.PDF", 0), ("x.tar.gz", 1), ("s.flac", 2), ("main.rs", 3), ("v.mp4", 4), ("t.xlsx", 5), ("p.HEIC", 6), ("i.exe", 7), ("noext", 8), ("a.b.unknownlong", 8), (".gz", 1), ("", 8)] {
            assert_eq!(m.of(n.as_bytes()), k, "{n}");
        }
    }
    #[test]
    fn totals() {
        let mut ix = Index::default();
        let now = 1_800_000_000;
        let d = ix.push("C:", u32::MAX, 0, now, DIR, 0);
        ix.push("a.jpg", d, 100, now, 0, 0);
        ix.push("b.mp4", d, 5000, now - 86_400 * 3, 0, 0);
        ix.push("c.txt", d, 7, now - 86_400 * 900, 0, 0);
        let s = ix.stats(now, 0);
        assert_eq!((s.files(), s.bytes(), s.dirs), (3, 5107, 1));
        assert_eq!((s.day_n[0], s.day_n[3], s.day_media[3], s.day_n.iter().sum::<u32>()), (1, 1, 1, 2));
        assert_eq!(s.top[0].0, 5000);
    }
}
