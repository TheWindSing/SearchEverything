//! Compact in-memory file index with instant parallel search. Sources (local walk, NTFS, cloud) all feed `Builder`.
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::Mutex;
mod stats;
pub use stats::*;

/// Path separator of the platform the index describes (`\\` on Windows, `/` on macOS).
#[cfg(windows)]
pub const SEP: char = '\\';
#[cfg(not(windows))]
pub const SEP: char = '/';
/// Directory part of a full path as produced by `Index::path` ("" when there is none).
pub fn parent_of(path: &str) -> &str {
    match path.rfind(SEP) { Some(0) if SEP == '/' && path.len() > 1 => "/", Some(i) => &path[..i], None => "" }
}

/// `parent` + separator + `name` (no doubled separator when the parent is a root such as "/").
pub fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_string() } else if parent.ends_with(SEP) { format!("{parent}{name}") } else { format!("{parent}{SEP}{name}") }
}

pub const DIR: u8 = 1;
pub const ONLINE: u8 = 2; // not present on disk (cloud-only)
pub const DELETED: u8 = 4;
pub const SIZE_UNKNOWN: u8 = 8; // MFT scan gives no size/date; filled lazily
pub const NONASCII: u8 = 16; // name has non-ASCII characters: its lowercase form lives in `extra`

/// 20 bytes per file. Size is exact below 2 GiB and rounded to 1 KiB above that (up to 2 TiB); mtime is unix seconds (1970..2106).
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Entry {
    pub name_off: u32,
    pub parent: u32, // u32::MAX = root
    size_enc: u32,
    mtime_s: u32,
    pub name_len: u16,
    pub flags: u8,
    pub source: u8, // 0 local, 1 gdrive, 2 onedrive, 3 dropbox ...
}
impl Entry {
    pub fn size(&self) -> u64 { let v = self.size_enc; if v & 0x8000_0000 != 0 { ((v & 0x7FFF_FFFF) as u64) << 10 } else { v as u64 } }
    pub fn set_size(&mut self, s: u64) { self.size_enc = if s < 0x8000_0000 { s as u32 } else { 0x8000_0000 | ((s >> 10).min(0x7FFF_FFFF) as u32) }; }
    pub fn mtime(&self) -> i64 { self.mtime_s as i64 }
    pub fn set_mtime(&mut self, m: i64) { self.mtime_s = m.clamp(0, u32::MAX as i64) as u32; }
}


// ------------------------------------------------------------------ storage that can live in a memory-mapped file
/// Keeps a mapped file alive; when the last user goes away it unmaps and deletes its private link file.
pub struct Mapped { map: Option<memmap2::Mmap>, base: *const u8, path: Option<std::path::PathBuf> }
unsafe impl Send for Mapped {}
unsafe impl Sync for Mapped {}
impl Drop for Mapped {
    fn drop(&mut self) {
        self.map = None;
        if let Some(p) = self.path.take() { let _ = fs::remove_file(p); }
    }
}
/// A slice that is either owned (being built) or a window into a mapped file (read-only searching: no private copy of the data).
pub enum Store<T: Copy + 'static> { Own(Vec<T>), Map { m: std::sync::Arc<Mapped>, off: usize, len: usize } }
impl<T: Copy + 'static> Default for Store<T> { fn default() -> Self { Store::Own(Vec::new()) } }
impl<T: Copy + 'static> std::ops::Deref for Store<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        match self {
            Store::Own(v) => v,
            Store::Map { m, off, len } => unsafe { std::slice::from_raw_parts(m.base.add(*off) as *const T, *len) },
        }
    }
}
impl<T: Copy + 'static> std::ops::DerefMut for Store<T> {
    fn deref_mut(&mut self) -> &mut [T] { self.own() }
}
impl<T: Copy + 'static> Store<T> {
    /// Copy a mapped window into private memory (only builders/updaters need this).
    pub fn own(&mut self) -> &mut Vec<T> {
        if let Store::Map { .. } = self { let v: Vec<T> = self.to_vec(); *self = Store::Own(v); }
        match self { Store::Own(v) => v, _ => unreachable!() }
    }
    pub fn push(&mut self, x: T) { self.own().push(x) }
    pub fn pop(&mut self) -> Option<T> { self.own().pop() }
    pub fn extend_from_slice(&mut self, x: &[T]) { self.own().extend_from_slice(x) }
    pub fn reserve(&mut self, n: usize) { if let Store::Own(v) = self { v.reserve(n) } }
    pub fn shrink_to_fit(&mut self) { if let Store::Own(v) = self { v.shrink_to_fit() } }
    pub fn is_mapped(&self) -> bool { matches!(self, Store::Map { .. }) }
}
const _: () = assert!(std::mem::size_of::<Entry>() == 20 && std::mem::align_of::<Entry>() == 4);

#[derive(Default)]
pub struct Index {
    pub names: Store<u8>,  // original names, concatenated
    pub extra: std::collections::HashMap<u32, Vec<u8>>, // name_off -> lowercase bytes, only for non-ASCII names (ASCII is folded on the fly)
    pub entries: Store<Entry>,
    pub roots: Vec<String>,
    pub links: std::collections::HashMap<u32, String>, // cloud entry -> web URL
    pub dedup: Option<std::collections::HashMap<u64, u32>>, // only while building: name hash -> offset (equal names share storage)
    pub sorted: bool, // entries are stored in lowercase-name order (no separate order table needed)
}

impl Index {
    pub fn name(&self, e: &Entry) -> &str {
        std::str::from_utf8(&self.names[e.name_off as usize..e.name_off as usize + e.name_len as usize]).unwrap_or("?")
    }
    fn name_bytes(&self, e: &Entry) -> &[u8] { &self.names[e.name_off as usize..e.name_off as usize + e.name_len as usize] }
    /// Lowercase name without keeping a second copy of every name in memory.
    fn with_lname<R>(&self, e: &Entry, f: impl FnOnce(&[u8]) -> R) -> R {
        if e.flags & NONASCII != 0 { if let Some(v) = self.extra.get(&e.name_off) { return f(v); } }
        let n = self.name_bytes(e);
        if n.len() <= 64 {
            let mut b = [0u8; 64];
            for (i, c) in n.iter().enumerate() { b[i] = c.to_ascii_lowercase(); }
            f(&b[..n.len()])
        } else {
            let v: Vec<u8> = n.iter().map(|c| c.to_ascii_lowercase()).collect();
            f(&v)
        }
    }
    fn lname_cow(&self, e: &Entry) -> std::borrow::Cow<'_, [u8]> {
        if e.flags & NONASCII != 0 { if let Some(v) = self.extra.get(&e.name_off) { return std::borrow::Cow::Borrowed(v); } }
        std::borrow::Cow::Owned(self.name_bytes(e).iter().map(|c| c.to_ascii_lowercase()).collect())
    }
    /// Compare two entries' lowercase names (possibly from different indexes).
    pub fn cmp_lname(&self, a: u32, other: &Index, b: u32) -> std::cmp::Ordering {
        let (ea, eb) = (&self.entries[a as usize], &other.entries[b as usize]);
        if (ea.flags | eb.flags) & NONASCII == 0 {
            self.name_bytes(ea).iter().map(|c| c.to_ascii_lowercase()).cmp(other.name_bytes(eb).iter().map(|c| c.to_ascii_lowercase()))
        } else {
            self.lname_cow(ea).cmp(&other.lname_cow(eb))
        }
    }
    /// Give back unused capacity (the vectors grow by doubling while scanning).
    /// (names bytes, entries) of a saved index, read from its header only.
    pub fn peek_counts(p: &Path) -> Option<(usize, usize)> {
        let mut f = fs::File::open(p).ok()?;
        let mut h = [0u8; 24];
        f.read_exact(&mut h).ok()?;
        if &h[..5] != b"EVIDX" { return None; }
        Some((u64::from_le_bytes(h[8..16].try_into().ok()?) as usize, u64::from_le_bytes(h[16..24].try_into().ok()?) as usize))
    }
    /// Reserve room up front (from the previous scan) so growing by doubling does not briefly need twice the memory.
    pub fn reserve_hint(&mut self, names: usize, entries: usize) { self.names.reserve(names); self.entries.reserve(entries); }
    /// Start a bulk build: equal names are stored once (call `compact` when done).
    pub fn begin_build(&mut self) { if self.dedup.is_none() { self.dedup = Some(std::collections::HashMap::new()); } }
    pub fn compact(&mut self) {
        self.dedup = None;
        self.names.shrink_to_fit(); self.entries.shrink_to_fit(); self.extra.shrink_to_fit();
    }
    pub fn push(&mut self, name: &str, parent: u32, size: u64, mtime: i64, flags: u8, source: u8) -> u32 {
        let n = if name.len() > u16::MAX as usize { &name[..u16::MAX as usize] } else { name };
        self.sorted = false;
        let h = n.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
        let shared = match &self.dedup {
            Some(m) => m.get(&h).copied().filter(|&o| self.names.get(o as usize..o as usize + n.len()) == Some(n.as_bytes())),
            None => None,
        };
        let off = match shared {
            Some(o) => o,
            None => {
                let o = self.names.len() as u32;
                self.names.extend_from_slice(n.as_bytes());
                if let Some(m) = &mut self.dedup { m.insert(h, o); }
                o
            }
        };
        let mut flags = flags & !NONASCII;
        if !n.is_ascii() { self.extra.entry(off).or_insert_with(|| n.to_lowercase().into_bytes()); flags |= NONASCII; }
        let mut e = Entry { name_off: off, parent, size_enc: 0, mtime_s: 0, name_len: n.len() as u16, flags, source };
        e.set_size(size); e.set_mtime(mtime);
        self.entries.push(e);
        (self.entries.len() - 1) as u32
    }
    pub fn remove(&mut self, id: u32) { self.entries[id as usize].flags |= DELETED; }
    pub fn rename(&mut self, id: u32, name: &str, parent: u32) {
        let flags = self.entries[id as usize].flags;
        let (size, mtime, source) = { let e = &self.entries[id as usize]; (e.size(), e.mtime(), e.source) };
        let nid = self.push(name, parent, size, mtime, flags & !DELETED, source);
        let ne = self.entries[nid as usize];
        self.entries.pop();
        // reuse slot `id` with the new name bytes (old bytes become garbage until the next rebuild)
        self.entries[id as usize] = Entry { parent, flags: (flags & !(DELETED | NONASCII)) | (ne.flags & NONASCII), ..ne };
    }
    pub fn path(&self, id: u32) -> String {
        let mut parts = Vec::new();
        let mut cur = id;
        while cur != u32::MAX {
            let e = &self.entries[cur as usize];
            parts.push(self.name(e));
            cur = e.parent;
        }
        parts.reverse();
        let mut s = String::new();
        for (i, p) in parts.iter().enumerate() {
            if i > 0 && !s.ends_with('\\') && !s.ends_with('/') { s.push(SEP); }
            s.push_str(p);
        }
        s
    }

    // ---------------------------------------------------------------- walking
    /// Index a directory tree with `threads` workers. `root` becomes the top entry (e.g. "C:\\").
    pub fn add_tree(&mut self, root: &str, source: u8, threads: usize) { self.add_tree_skip(root, source, threads, &|_| false) }
    /// Like `add_tree`, but folders for which `skip(full_path)` is true are left out (with everything below them).
    pub fn add_tree_skip(&mut self, root: &str, source: u8, threads: usize, skip: &(dyn Fn(&str) -> bool + Sync)) {
        self.begin_build();
        let root_id = self.push(root, u32::MAX, 0, 0, DIR, source);
        struct Shared { queue: Vec<(String, u32)>, busy: usize, out: Vec<(u32, String, u64, i64, u8)> }
        let st = Mutex::new(Shared { queue: vec![(root.to_string(), root_id)], busy: 0, out: Vec::new() });
        // ids must be assigned centrally, so workers only collect (parent, name, size, mtime, flags) per directory
        // and the dispatcher turns them into entries; to keep it simple each worker returns batches.
        let batches: Mutex<Vec<(u32, Vec<(String, u64, i64, u8)>)>> = Mutex::new(Vec::new());
        let me = Mutex::new(std::mem::take(self));
        let cv = std::sync::Condvar::new();
        let _ = &st;
        let shared = Mutex::new((vec![(root.to_string(), root_id)], 0usize));
        std::thread::scope(|sc| {
            for _ in 0..threads.max(1) {
                sc.spawn(|| loop {
                    let job = {
                        let mut g = shared.lock().unwrap();
                        loop {
                            if let Some(j) = g.0.pop() { g.1 += 1; break Some(j); }
                            if g.1 == 0 { cv.notify_all(); break None; }
                            g = cv.wait(g).unwrap();
                        }
                    };
                    let Some((path, id)) = job else { return };
                    let mut items: Vec<(String, u64, i64, u8)> = Vec::new();
                    if let Ok(rd) = fs::read_dir(&path) {
                        for de in rd.flatten() {
                            let Ok(ft) = de.file_type() else { continue };
                            if ft.is_symlink() { continue; }
                            let name = de.file_name().to_string_lossy().into_owned();
                            let (size, mtime) = de.metadata().map(|m| (m.len(), mtime_of(&m))).unwrap_or((0, 0));
                            items.push((name, size, mtime, if ft.is_dir() { DIR } else { 0 }));
                        }
                    }
                    // register entries (short critical section), then queue subdirs
                    let mut subdirs = Vec::new();
                    {
                        let mut idx = me.lock().unwrap();
                        for (name, size, mtime, fl) in &items {
                            if fl & DIR != 0 {
                                let full = Path::new(&path).join(name).to_string_lossy().into_owned();
                                if skip(&full) { continue; }
                                let nid = idx.push(name, id, *size, *mtime, *fl, source);
                                subdirs.push((full, nid));
                            } else {
                                idx.push(name, id, *size, *mtime, *fl, source);
                            }
                        }
                    }
                    let mut g = shared.lock().unwrap();
                    g.0.extend(subdirs);
                    g.1 -= 1;
                    cv.notify_all();
                });
            }
        });
        *self = me.into_inner().unwrap();
        let _ = batches;
    }

    // ---------------------------------------------------------------- search
    pub fn search(&self, query: &str, limit: usize) -> Vec<u32> { self.search_opts(query, Opts::default(), limit) }

    /// Everything-style query. space=AND, `a|b`=OR, "quoted phrase", -not, *?, ext:a;b, size:>1mb, dm:today|2days|>2024-01-01,
    /// path:, dir:, file:, src:local|cloud|google|onedrive|dropbox, regex:...
    pub fn search_opts(&self, query: &str, o: Opts, limit: usize) -> Vec<u32> { self.search_ordered(query, o, limit, None) }

    /// Entry ids sorted by lowercase name (ascending). Precompute once per index load.
    pub fn name_order(&self) -> Vec<u32> { if self.sorted { Vec::new() } else { self.sort_order() } }
    /// Ids in lowercase-name order (always computed).
    pub fn sort_order(&self) -> Vec<u32> {
        let n = self.entries.len();
        // 8-byte lowercase prefix per entry: most comparisons are decided without touching the names
        let keys: Vec<u64> = self.entries.iter().map(|e| self.with_lname(e, |l| (0..8).fold(0u64, |k, j| (k << 8) | *l.get(j).unwrap_or(&0) as u64))).collect();
        let cmp = |a: &u32, b: &u32| keys[*a as usize].cmp(&keys[*b as usize]).then_with(|| self.cmp_lname(*a, self, *b));
        let mut v: Vec<u32> = (0..n as u32).collect();
        let nt = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).clamp(1, 8);
        let chunk = n.div_ceil(nt).max(1);
        std::thread::scope(|sc| { for part in v.chunks_mut(chunk) { let cmp = &cmp; sc.spawn(move || part.sort_unstable_by(cmp)); } });
        let mut width = chunk;
        while width < n {
            let mut out = Vec::with_capacity(n);
            for pair in v.chunks(2 * width) {
                let (x, y) = pair.split_at(width.min(pair.len()));
                let (mut i, mut j) = (0, 0);
                while i < x.len() && j < y.len() { if cmp(&y[j], &x[i]) == std::cmp::Ordering::Less { out.push(y[j]); j += 1 } else { out.push(x[i]); i += 1 } }
                out.extend_from_slice(&x[i..]); out.extend_from_slice(&y[j..]);
            }
            v = out; width *= 2;
        }
        v
    }
    pub fn lname_of(&self, id: u32) -> std::borrow::Cow<'_, [u8]> { self.lname_cow(&self.entries[id as usize]) }

    /// Like `search_opts`, but candidates are visited in `order` (e.g. `name_order()`), so hits come back sorted.
    pub fn search_ordered(&self, query: &str, o: Opts, limit: usize, order: Option<&[u32]>) -> Vec<u32> {
        let q = Query::parse(query, o);
        let n = order.map(|x| x.len()).unwrap_or(self.entries.len());
        let nt = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).min(16);
        let chunk = n.div_ceil(nt).max(1);
        let results: Mutex<Vec<(usize, Vec<u32>)>> = Mutex::new(Vec::new());
        std::thread::scope(|sc| {
            for t in 0..nt {
                let (q, results) = (&q, &results);
                sc.spawn(move || {
                    let (a, b) = (t * chunk, ((t + 1) * chunk).min(n));
                    let mut out = Vec::new();
                    for i in a..b {
                        let id = match order { Some(ord) => ord[i], None => i as u32 };
                        if q.matches(self, id, o) { out.push(id); if out.len() >= limit { break; } }
                    }
                    results.lock().unwrap().push((t, out));
                });
            }
        });
        let mut r = results.into_inner().unwrap();
        r.sort_by_key(|x| x.0);
        r.into_iter().flat_map(|x| x.1).take(limit).collect()
    }

    /// Files with the same name and size (size must be known). Returns groups of ids, biggest files first.
    pub fn duplicates(&self, min_size: u64, max_groups: usize) -> Vec<Vec<u32>> {
        let mut map: std::collections::HashMap<(u64, u64), Vec<u32>> = std::collections::HashMap::new();
        for (i, e) in self.entries.iter().enumerate() {
            if e.flags & (DIR | DELETED | SIZE_UNKNOWN) != 0 || e.size() < min_size.max(1) { continue; }
            let h = self.with_lname(e, |l| l.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3)));
            map.entry((h, e.size())).or_default().push(i as u32);
        }
        let mut g: Vec<(u64, Vec<u32>)> = map.into_iter().filter(|(_, v)| v.len() > 1).map(|((_, sz), v)| (sz, v)).collect();
        g.sort_by(|a, b| b.0.cmp(&a.0));
        g.into_iter().take(max_groups).map(|x| x.1).collect()
    }

    /// Fill in size/date for entries the MFT scan could not provide (slow, run in the background).
    pub fn fill_metadata(&mut self, threads: usize) {
        let todo: Vec<u32> = self.entries.iter().enumerate().filter(|(_, e)| e.flags & SIZE_UNKNOWN != 0 && e.flags & DELETED == 0).map(|(i, _)| i as u32).collect();
        if todo.is_empty() { return; }
        let chunk = todo.len().div_ceil(threads.max(1)).max(1);
        let out: Mutex<Vec<(u32, u64, i64)>> = Mutex::new(Vec::with_capacity(todo.len()));
        let this: &Index = self;
        std::thread::scope(|sc| {
            for part in todo.chunks(chunk) {
                let out = &out;
                sc.spawn(move || {
                    let mut local = Vec::with_capacity(part.len());
                    for &id in part {
                        if let Ok(m) = fs::metadata(this.path(id)) { local.push((id, m.len(), mtime_of(&m))); }
                    }
                    out.lock().unwrap().extend(local);
                });
            }
        });
        for (id, size, mt) in out.into_inner().unwrap() {
            let e = &mut self.entries[id as usize];
            e.set_size(size); e.set_mtime(mt); e.flags &= !SIZE_UNKNOWN;
        }
    }

    // ---------------------------------------------------------------- memory-mapped open
    fn map_file(p: &Path, owner: Option<std::path::PathBuf>) -> io::Result<Index> {
        let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
        let f = fs::File::open(p)?;
        let m = unsafe { memmap2::Mmap::map(&f)? };
        drop(f);
        if m.len() < 64 || &m[..6] != b"EVIDX5" { return Err(bad("not a v5 index")); }
        let rd = |o: usize| u64::from_le_bytes(m[o..o + 8].try_into().unwrap()) as usize;
        let (nl, ne, names_off, extra_off, links_off) = (rd(8), rd(16), rd(24), rd(32), rd(40));
        if 64usize.saturating_add(ne.saturating_mul(20)) > names_off || names_off.saturating_add(nl) > m.len() || extra_off > m.len() || links_off > m.len() || extra_off > links_off {
            return Err(bad("bad v5 sizes"));
        }
        let rd32 = |o: usize| -> Option<u32> { m.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())) };
        let mut extra = std::collections::HashMap::new();
        let mut pos = extra_off;
        for _ in 0..rd32(pos).unwrap_or(0) {
            let (Some(off), Some(l)) = (rd32(pos + 4), rd32(pos + 8)) else { break };
            let l = l as usize;
            let Some(b) = m.get(pos + 12..pos + 12 + l) else { break };
            extra.insert(off, b.to_vec());
            pos += 12 + l;
        }
        let mut links = std::collections::HashMap::new();
        pos = links_off;
        for _ in 0..rd32(pos).unwrap_or(0) {
            let (Some(id), Some(l)) = (rd32(pos + 4), rd32(pos + 8)) else { break };
            let l = l as usize;
            let Some(b) = m.get(pos + 12..pos + 12 + l) else { break };
            links.insert(id, String::from_utf8_lossy(b).into_owned());
            pos += 12 + l;
        }
        let base = m.as_ptr();
        let mm = std::sync::Arc::new(Mapped { map: Some(m), base, path: owner });
        Ok(Index {
            names: Store::Map { m: mm.clone(), off: names_off, len: nl },
            entries: Store::Map { m: mm, off: 64, len: ne },
            extra, roots: vec![], links, dedup: None, sorted: true,
        })
    }
    /// Open an index for searching. A v5 file is memory-mapped through a private hard link (the indexer may replace the
    /// original at any time), so the data is shared with the OS file cache and not copied into this process. Older
    /// formats are loaded into memory.
    pub fn open(p: &Path, cache: &Path) -> io::Result<Index> {
        let mut h = [0u8; 6];
        fs::File::open(p)?.read_exact(&mut h)?;
        if &h != b"EVIDX5" { return Self::load(p); }
        fs::create_dir_all(cache)?;
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "ix".into());
        let link = cache.join(format!("{stem}.{}.{}.map", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = fs::remove_file(&link);
        if fs::hard_link(p, &link).is_err() { fs::copy(p, &link)?; }
        match Self::map_file(&link, Some(link.clone())) {
            Ok(ix) => Ok(ix),
            Err(e) => { let _ = fs::remove_file(&link); Err(e) }
        }
    }
    /// Remove leftover link files (the ones still mapped by a running process simply fail to delete).
    pub fn clean_cache(cache: &Path) {
        if let Ok(rd) = fs::read_dir(cache) {
            for e in rd.flatten() { if e.path().extension().map_or(false, |x| x == "map") { let _ = fs::remove_file(e.path()); } }
        }
    }

    // ---------------------------------------------------------------- persistence
    fn write_to<W: Write>(&self, mut w: W) -> io::Result<()> {
        // Entries are written in name order, and the names themselves are laid out in the same order, so a scan reads
        // both arrays front to back (fast, cache friendly) and readers need no order table.
        let order = if self.sorted { (0..self.entries.len() as u32).collect() } else { self.sort_order() };
        let n = order.len();
        let mut inv = vec![0u32; n];
        for (i, &o) in order.iter().enumerate() { inv[o as usize] = i as u32; }
        // pass 1: new name offsets (equal names inside a run of equal lowercase names share one copy)
        let mut new_offs: Vec<u32> = Vec::with_capacity(n);
        let mut total: u32 = 0;
        let mut run_key: Vec<u8> = Vec::new();
        let mut run: Vec<(u32, u32)> = Vec::new();
        let mut extra_new: std::collections::HashMap<u32, &[u8]> = std::collections::HashMap::new();
        for &o in &order {
            let e = &self.entries[o as usize];
            let same = self.with_lname(e, |l| run_key == l);
            if !same { run_key.clear(); self.with_lname(e, |l| run_key.extend_from_slice(l)); run.clear(); }
            let nw = match run.iter().find(|(old, _)| *old == e.name_off) {
                Some(&(_, nw)) => nw,
                None => { let nw = total; total += e.name_len as u32; run.push((e.name_off, nw)); nw }
            };
            if e.flags & NONASCII != 0 { if let Some(v) = self.extra.get(&e.name_off) { extra_new.insert(nw, &v[..]); } }
            new_offs.push(nw);
        }
        let mut extra_buf: Vec<u8> = Vec::new();
        extra_buf.extend_from_slice(&(extra_new.len() as u32).to_le_bytes());
        for (off, v) in &extra_new { extra_buf.extend_from_slice(&off.to_le_bytes()); extra_buf.extend_from_slice(&(v.len() as u32).to_le_bytes()); extra_buf.extend_from_slice(v); }
        let mut links_buf: Vec<u8> = Vec::new();
        links_buf.extend_from_slice(&(self.links.len() as u32).to_le_bytes());
        for (id, u) in &self.links { links_buf.extend_from_slice(&inv.get(*id as usize).copied().unwrap_or(u32::MAX).to_le_bytes()); links_buf.extend_from_slice(&(u.len() as u32).to_le_bytes()); links_buf.extend_from_slice(u.as_bytes()); }
        // v5 layout (little endian, mappable): 64-byte header | entries (20 B each) | names | extra | links
        let names_len = total as usize;
        let names_off = (64 + n * 20 + 7) & !7;
        let extra_off = (names_off + names_len + 7) & !7;
        let links_off = extra_off + extra_buf.len();
        w.write_all(b"EVIDX5\0\0")?;
        for v in [names_len, n, names_off, extra_off, links_off] { w.write_all(&(v as u64).to_le_bytes())?; }
        w.write_all(&[0u8; 16])?;
        for (i, &o) in order.iter().enumerate() {
            let e = &self.entries[o as usize];
            let parent = if e.parent == u32::MAX { u32::MAX } else { inv.get(e.parent as usize).copied().unwrap_or(u32::MAX) };
            w.write_all(&new_offs[i].to_le_bytes())?; w.write_all(&parent.to_le_bytes())?;
            w.write_all(&e.size_enc.to_le_bytes())?; w.write_all(&e.mtime_s.to_le_bytes())?;
            w.write_all(&e.name_len.to_le_bytes())?; w.write_all(&[e.flags, e.source])?;
        }
        w.write_all(&vec![0u8; names_off - (64 + n * 20)])?;
        // pass 2: the name bytes, in the same order
        let mut cur: u32 = 0;
        for (i, &o) in order.iter().enumerate() {
            if new_offs[i] == cur {
                let e = &self.entries[o as usize];
                w.write_all(self.name_bytes(e))?;
                cur += e.name_len as u32;
            }
        }
        w.write_all(&vec![0u8; extra_off - (names_off + names_len)])?;
        w.write_all(&extra_buf)?;
        w.write_all(&links_buf)?;
        w.flush()
    }
    pub fn save(&self, p: &Path) -> io::Result<()> { self.write_to(io::BufWriter::with_capacity(1 << 20, fs::File::create(p)?)) }
    /// Write via a temp file and replace `p` only when the content really differs (no needless disk writes, and the
    /// GUI is not told to reload an index that did not change). Returns true when the file was replaced.
    pub fn save_if_changed(&self, p: &Path) -> io::Result<bool> {
        let tmp = p.with_extension("tmp");
        self.write_to(io::BufWriter::with_capacity(1 << 20, fs::File::create(&tmp)?))?;
        let same = (|| -> io::Result<bool> {
            let (ma, mb) = (fs::metadata(&tmp)?, match fs::metadata(p) { Ok(m) => m, Err(_) => return Ok(false) });
            if ma.len() != mb.len() { return Ok(false); }
            let (mut a, mut b) = (io::BufReader::with_capacity(1 << 20, fs::File::open(&tmp)?), io::BufReader::with_capacity(1 << 20, fs::File::open(p)?));
            let (mut x, mut y) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
            loop {
                let n = a.read(&mut x)?;
                if n == 0 { return Ok(true); }
                b.read_exact(&mut y[..n])?;
                if x[..n] != y[..n] { return Ok(false); }
            }
        })().unwrap_or(false);
        if same { let _ = fs::remove_file(&tmp); Ok(false) } else { fs::rename(&tmp, p)?; Ok(true) }
    }
    /// Streams the file (no whole-file buffer), so peak memory is just the finished index.
    pub fn load(p: &Path) -> io::Result<Index> {
        let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
        {
            let mut h = [0u8; 6];
            fs::File::open(p)?.read_exact(&mut h)?;
            if &h == b"EVIDX5" {
                let mut ix = Self::map_file(p, None)?;
                ix.names.own(); ix.entries.own();
                return Ok(ix);
            }
        }
        let mut r = io::BufReader::with_capacity(1 << 20, fs::File::open(p)?);
        let mut h = [0u8; 24];
        r.read_exact(&mut h)?;
        let ver = match &h[..6] { b"EVIDX1" => 1, b"EVIDX2" => 2, b"EVIDX3" => 3, b"EVIDX4" => 4, _ => return Err(bad("bad index")) };
        let v1 = ver == 1;
        let nl = u64::from_le_bytes(h[8..16].try_into().unwrap()) as usize;
        let ne = u64::from_le_bytes(h[16..24].try_into().unwrap()) as usize;
        if nl > (1 << 33) || ne > (1 << 32) { return Err(bad("bad index sizes")); }
        let mut names = vec![0u8; nl];
        r.read_exact(&mut names)?;
        if v1 { io::copy(&mut io::Read::by_ref(&mut r).take(nl as u64), &mut io::sink())?; }
        let mut entries = Vec::with_capacity(ne);
        let mut extra = std::collections::HashMap::new();
        let mut rec = [0u8; 28];
        for _ in 0..ne {
            let mut e = if ver >= 3 {
                r.read_exact(&mut rec[..20])?;
                Entry {
                    name_off: u32::from_le_bytes(rec[0..4].try_into().unwrap()), parent: u32::from_le_bytes(rec[4..8].try_into().unwrap()),
                    size_enc: u32::from_le_bytes(rec[8..12].try_into().unwrap()), mtime_s: u32::from_le_bytes(rec[12..16].try_into().unwrap()),
                    name_len: u16::from_le_bytes(rec[16..18].try_into().unwrap()), flags: rec[18] & !NONASCII, source: rec[19],
                }
            } else {
                r.read_exact(&mut rec)?;
                let mut e = Entry {
                    name_off: u32::from_le_bytes(rec[0..4].try_into().unwrap()), parent: u32::from_le_bytes(rec[6..10].try_into().unwrap()),
                    size_enc: 0, mtime_s: 0, name_len: u16::from_le_bytes(rec[4..6].try_into().unwrap()), flags: rec[26] & !NONASCII, source: rec[27],
                };
                e.set_size(u64::from_le_bytes(rec[10..18].try_into().unwrap()));
                e.set_mtime(i64::from_le_bytes(rec[18..26].try_into().unwrap()));
                e
            };
            let (o, l) = (e.name_off as usize, e.name_len as usize);
            if o + l > nl { return Err(bad("name out of range")); }
            if !names[o..o + l].is_ascii() {
                e.flags |= NONASCII;
                extra.insert(e.name_off, String::from_utf8_lossy(&names[o..o + l]).to_lowercase().into_bytes());
            }
            entries.push(e);
        }
        let mut links = std::collections::HashMap::new();
        let mut c = [0u8; 4];
        if r.read_exact(&mut c).is_ok() {
            for _ in 0..u32::from_le_bytes(c) {
                let mut hd = [0u8; 6];
                if r.read_exact(&mut hd).is_err() { break; }
                let id = u32::from_le_bytes(hd[0..4].try_into().unwrap());
                let mut u = vec![0u8; u16::from_le_bytes(hd[4..6].try_into().unwrap()) as usize];
                if r.read_exact(&mut u).is_err() { break; }
                links.insert(id, String::from_utf8_lossy(&u).into_owned());
            }
        }
        Ok(Index { names: Store::Own(names), extra, entries: Store::Own(entries), roots: vec![], links, dedup: None, sorted: ver == 4 })
    }
}

fn mtime_of(m: &fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0)
}

// -------------------------------------------------------------------- query
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Opts { pub case: bool, pub word: bool, pub path: bool, pub regex: bool }

enum SrcT { Local, Cloud, Id(u8) }
enum Term {
    Name { lo: Vec<u8>, orig: Vec<u8>, on_path: bool },
    Wild { lo: Vec<u8>, orig: Vec<u8>, on_path: bool },
    Re(regex_lite::Regex, bool),
    Ext(Vec<Vec<u8>>), Path(Vec<u8>), Size(std::cmp::Ordering, u64), Dir, File, Date(i64, i64), Src(SrcT),
    Or(Vec<Term>),
}
struct Query { terms: Vec<(Term, bool)> } // (term, negated)

fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new(); let mut cur = String::new(); let mut q = false;
    for c in s.chars() {
        if c == '"' { q = !q; continue; }
        if c.is_whitespace() && !q { if !cur.is_empty() { out.push(std::mem::take(&mut cur)); } } else { cur.push(c); }
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

fn now_secs() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y }; let era = y.div_euclid(400); let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 }; let doy = (153 * mp + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468; let era = z.div_euclid(146097); let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); let mp = (5 * doy + 2) / 153; let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; (if m <= 2 { y + 1 } else { y }, m, d)
}

fn parse_date(x: &str) -> Term {
    let day = 86400i64; let now = now_secs(); let today = now - now.rem_euclid(day);
    let (op, rest) = if let Some(r) = x.strip_prefix(">=") { (">=", r) } else if let Some(r) = x.strip_prefix("<=") { ("<=", r) }
        else if let Some(r) = x.strip_prefix('>') { (">", r) } else if let Some(r) = x.strip_prefix('<') { ("<", r) } else { ("", x) };
    let dow = (today / day + 3).rem_euclid(7); // 0 = Monday
    let (y, m, _) = civil_from_days(today / day);
    let month0 = days_from_civil(y, m, 1) * day;
    let next_month0 = if m == 12 { days_from_civil(y + 1, 1, 1) } else { days_from_civil(y, m + 1, 1) } * day;
    let range = match rest {
        "today" => Some((today, today + day)), "yesterday" => Some((today - day, today)),
        "thisweek" => Some((today - dow * day, today - dow * day + 7 * day)), "lastweek" => Some((today - dow * day - 7 * day, today - dow * day)),
        "thismonth" => Some((month0, next_month0)), "thisyear" => Some((days_from_civil(y, 1, 1) * day, days_from_civil(y + 1, 1, 1) * day)),
        _ => None,
    };
    let (lo, hi) = if let Some(r) = range { r } else {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let unit = rest[digits.len()..].trim_end_matches('s');
        let mul = match unit { "second" | "sec" => 1, "minute" | "min" => 60, "hour" => 3600, "day" => day, "week" => 7 * day, "month" => 30 * day, "year" => 365 * day, _ => 0 };
        if mul > 0 && !digits.is_empty() {
            let t = now - digits.parse::<i64>().unwrap_or(0) * mul;
            return Term::Date(match op { "<" | "<=" => i64::MIN, _ => t }, match op { "<" | "<=" => t, _ => i64::MAX });
        }
        let p: Vec<i64> = rest.split(|c| c == '-' || c == '/').filter_map(|v| v.parse().ok()).collect();
        if p.len() == 3 { let (yy, mm, dd) = if p[0] > 31 { (p[0], p[1], p[2]) } else { (p[2], p[0], p[1]) }; let d0 = days_from_civil(yy, mm, dd) * day; (d0, d0 + day) }
        else if p.len() == 1 && p[0] > 1000 { (days_from_civil(p[0], 1, 1) * day, days_from_civil(p[0] + 1, 1, 1) * day) }
        else { (0, 0) }
    };
    match op { ">" => Term::Date(hi, i64::MAX), ">=" => Term::Date(lo, i64::MAX), "<" => Term::Date(i64::MIN, lo), "<=" => Term::Date(i64::MIN, hi), _ => Term::Date(lo, hi) }
}

fn make_re(p: &str, case: bool) -> Term {
    let pat = if case { p.to_string() } else { format!("(?i){p}") };
    match regex_lite::Regex::new(&pat) { Ok(r) => Term::Re(r, false), Err(_) => Term::Name { lo: Vec::new(), orig: Vec::new(), on_path: false } }
}

fn parse_term(tok: &str, o: Opts) -> Term {
    if tok.contains('|') && !tok.starts_with("regex:") {
        return Term::Or(tok.split('|').filter(|t| !t.is_empty()).map(|t| parse_term(t, o)).collect());
    }
    let low = tok.to_lowercase();
    if let Some(x) = low.strip_prefix("ext:") { return Term::Ext(x.split(|c| c == ';' || c == ',').map(|e| e.trim_start_matches('.').as_bytes().to_vec()).collect()); }
    if let Some(x) = low.strip_prefix("path:") { return Term::Path(x.as_bytes().to_vec()); }
    if low == "dir:" || low == "folder:" { return Term::Dir; }
    if low == "file:" { return Term::File; }
    if let Some(x) = low.strip_prefix("size:") { return parse_size(x); }
    if let Some(x) = low.strip_prefix("dm:").or_else(|| low.strip_prefix("datemodified:")) { return parse_date(x); }
    if low == "cloud:" { return Term::Src(SrcT::Cloud); }
    if low == "local:" { return Term::Src(SrcT::Local); }
    if let Some(x) = low.strip_prefix("src:") {
        return Term::Src(match x { "local" => SrcT::Local, "cloud" => SrcT::Cloud, "google" | "gdrive" | "googledrive" => SrcT::Id(1), "onedrive" => SrcT::Id(2), "dropbox" => SrcT::Id(3), _ => SrcT::Local });
    }
    if let Some(x) = tok.strip_prefix("regex:") { return make_re(x, o.case); }
    let on_path = o.path || tok.contains(SEP);
    if o.regex { return match make_re(tok, o.case) { Term::Re(r, _) => Term::Re(r, o.path), t => t }; }
    if low.contains('*') || low.contains('?') { Term::Wild { lo: low.into_bytes(), orig: tok.as_bytes().to_vec(), on_path } }
    else { Term::Name { lo: low.into_bytes(), orig: tok.as_bytes().to_vec(), on_path } }
}

impl Query {
    fn parse(s: &str, o: Opts) -> Query {
        let mut terms = Vec::new();
        for tok in tokens(s) {
            let (neg, t) = if let Some(t) = tok.strip_prefix('-') { (true, t.to_string()) } else { (false, tok) };
            if t.is_empty() { continue; }
            terms.push((parse_term(&t, o), neg));
        }
        Query { terms }
    }
    fn matches(&self, ix: &Index, id: u32, o: Opts) -> bool {
        let e = &ix.entries[id as usize];
        if e.flags & DELETED != 0 { return false; }
        for (t, neg) in &self.terms { if term_matches(t, ix, id, e, o) == *neg { return false; } }
        true
    }
}

fn term_matches(t: &Term, ix: &Index, id: u32, e: &Entry, o: Opts) -> bool {
    match t {
        Term::Name { lo, orig, on_path } => {
            if *on_path {
                let p = ix.path(id);
                if o.case { text_find(p.as_bytes(), orig, o.word) } else { text_find(p.to_lowercase().as_bytes(), lo, o.word) }
            } else if o.case { text_find(&ix.names[e.name_off as usize..e.name_off as usize + e.name_len as usize], orig, o.word) }
            else if !o.word && e.flags & NONASCII == 0 { find_ci(ix.name_bytes(e), lo) }
            else { ix.with_lname(e, |l| text_find(l, lo, o.word)) }
        }
        Term::Wild { lo, orig, on_path } => {
            if *on_path { let p = ix.path(id); if o.case { wild(orig, p.as_bytes()) } else { wild(lo, p.to_lowercase().as_bytes()) } }
            else if o.case { wild(orig, &ix.names[e.name_off as usize..e.name_off as usize + e.name_len as usize]) } else { ix.with_lname(e, |l| wild(lo, l)) }
        }
        Term::Re(r, on_path) => if *on_path { r.is_match(&ix.path(id)) } else { r.is_match(ix.name(e)) },
        Term::Ext(list) => ix.with_lname(e, |ln| list.iter().any(|x| !x.is_empty() && ln.len() > x.len() && ln[ln.len() - x.len() - 1] == b'.' && &ln[ln.len() - x.len()..] == x.as_slice())),
        Term::Path(p) => ix.path(id).to_lowercase().as_bytes().windows(p.len().max(1)).any(|w| w == p.as_slice()),
        Term::Size(ord, v) => e.size().cmp(v) == *ord,
        Term::Dir => e.flags & DIR != 0,
        Term::File => e.flags & DIR == 0,
        Term::Date(lo, hi) => { let m = e.mtime(); m >= *lo && m < *hi && m > 0 }
        Term::Src(SrcT::Local) => e.source == 0,
        Term::Src(SrcT::Cloud) => e.source != 0,
        Term::Src(SrcT::Id(n)) => e.source == *n,
        Term::Or(v) => v.iter().any(|t| term_matches(t, ix, id, e, o)),
    }
}

/// ASCII case-insensitive substring test; `n` is already lowercase. No copying, first byte found with a tight scan.
fn find_ci(h: &[u8], n: &[u8]) -> bool {
    if n.is_empty() { return true; }
    if n.len() > h.len() { return false; }
    let (f, fu) = (n[0], n[0].to_ascii_uppercase());
    let last = h.len() - n.len();
    let mut i = 0;
    while i <= last {
        match h[i..=last].iter().position(|&c| c == f || c == fu) {
            None => return false,
            Some(p) => {
                i += p;
                if h[i + 1..i + n.len()].iter().zip(&n[1..]).all(|(a, b)| a.to_ascii_lowercase() == *b) { return true; }
                i += 1;
            }
        }
    }
    false
}

fn text_find(h: &[u8], n: &[u8], word: bool) -> bool {
    if n.is_empty() { return true; }
    if !word { return find(h, n); }
    if n.len() > h.len() { return false; }
    let is_w = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80;
    let mut i = 0;
    while i + n.len() <= h.len() {
        if &h[i..i + n.len()] == n && (i == 0 || !is_w(h[i - 1])) && (i + n.len() == h.len() || !is_w(h[i + n.len()])) { return true; }
        i += 1;
    }
    false
}

fn parse_size(x: &str) -> Term {
    let (ord, rest) = if let Some(r) = x.strip_prefix('>') { (std::cmp::Ordering::Greater, r) } else if let Some(r) = x.strip_prefix('<') { (std::cmp::Ordering::Less, r) } else { (std::cmp::Ordering::Equal, x) };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let unit = &rest[digits.len()..];
    let mul = match unit { "kb" | "k" => 1u64 << 10, "mb" | "m" => 1 << 20, "gb" | "g" => 1 << 30, _ => 1 };
    Term::Size(ord, digits.parse::<u64>().unwrap_or(0) * mul)
}

fn find(h: &[u8], n: &[u8]) -> bool {
    if n.is_empty() { return true; }
    if n.len() > h.len() { return false; }
    let f = n[0];
    let last = h.len() - n.len();
    let mut i = 0;
    while i <= last {
        if h[i] == f && &h[i..i + n.len()] == n { return true; }
        i += 1;
    }
    false
}

fn wild(p: &[u8], s: &[u8]) -> bool {
    // match anywhere unless anchored by absence of leading/trailing '*' (Everything matches whole name for wildcards)
    let (mut pi, mut si, mut star, mut mark) = (0usize, 0usize, usize::MAX, 0usize);
    while si < s.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == s[si]) { pi += 1; si += 1; }
        else if pi < p.len() && p[pi] == b'*' { star = pi; mark = si; pi += 1; }
        else if star != usize::MAX { pi = star + 1; mark += 1; si = mark; }
        else { return false; }
    }
    while pi < p.len() && p[pi] == b'*' { pi += 1; }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_basics() {
        let mut ix = Index::default();
        let r = ix.push(&format!("C:{SEP}"), u32::MAX, 0, 0, DIR, 0);
        let d = ix.push("Photos", r, 0, 0, DIR, 0);
        ix.push("Cat.PNG", d, 2_000_000, 5, 0, 0);
        ix.push("notes.txt", d, 10, 5, 0, 0);
        assert_eq!(ix.search("cat ext:png", 10).len(), 1);
        assert_eq!(ix.search("*.txt", 10).len(), 1);
        assert_eq!(ix.search("size:>1mb", 10).len(), 1);
        assert_eq!(ix.search("-cat file:", 10).len(), 1);
        assert_eq!(ix.search("cat|notes file:", 10).len(), 2);
        assert_eq!(ix.search("\"cat.png\"", 10).len(), 1);
        assert_eq!(ix.search("ext:png;txt", 10).len(), 2);
        assert_eq!(ix.search_opts("CAT", Opts { case: true, ..Default::default() }, 10).len(), 0);
        assert_eq!(ix.search_opts("^notes\\.t.t$", Opts { regex: true, ..Default::default() }, 10).len(), 1);
        assert_eq!(ix.search_opts("photos", Opts { path: true, ..Default::default() }, 10).len(), 3);
        assert_eq!(ix.search("dm:2024", 10).len(), 0);
        assert_eq!(ix.search("src:local file:", 10).len(), 2);
        assert_eq!(ix.path(2), format!("C:{SEP}Photos{SEP}Cat.PNG"));
        let p = std::env::temp_dir().join("ev_test.idx");
        ix.save(&p).unwrap();
        assert_eq!(Index::load(&p).unwrap().entries.len(), 4);
        assert_eq!(fmt_date(parse_rfc3339("2024-05-17T09:30:12Z")), "2024-05-17 09:30");
    }
}

/// "2026-12-13 14:05" from unix seconds (UTC), no external crates.
pub fn fmt_date(t: i64) -> String {
    if t <= 0 { return String::new(); }
    let days = t.div_euclid(86400); let secs = t.rem_euclid(86400);
    let z = days + 719468; let era = z.div_euclid(146097); let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400; let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153; let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", secs / 3600, secs % 3600 / 60)
}
/// Parse RFC3339 like 2024-05-17T09:30:12.123Z -> unix seconds.
pub fn parse_rfc3339(s: &str) -> i64 {
    let b = s.as_bytes();
    if b.len() < 19 { return 0; }
    let n = |a: usize, l: usize| s[a..a + l].parse::<i64>().unwrap_or(0);
    let (y, m, d, hh, mm, ss) = (n(0, 4), n(5, 2), n(8, 2), n(11, 2), n(14, 2), n(17, 2));
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400); let yoe = y2.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146097 + doe - 719468) * 86400 + hh * 3600 + mm * 60 + ss
}

#[cfg(test)]
mod roundtrip_tests {
    use super::*;
    #[test]
    fn sorted_roundtrip_keeps_paths_search_and_sharing() {
        let mut ix = Index::default();
        ix.begin_build();
        let root = ix.push(&format!("C:{SEP}"), u32::MAX, 0, 0, DIR, 0);
        let a = ix.push("Zeta", root, 0, 0, DIR, 0);
        let b = ix.push("alpha", root, 0, 0, DIR, 0);
        for d in [a, b] {
            ix.push("report.DOCX", d, 5_000_000_000, 1_700_000_000, 0, 0);
            ix.push("\u{00C9}COLE notes.txt", d, 12, 1_600_000_000, 0, 0);
        }
        let before = ix.names.len();
        ix.compact();
        assert!(ix.names.len() == before, "compact keeps names");
        assert_eq!(ix.names.windows(11).filter(|w| *w == b"report.DOCX").count(), 1, "equal names are stored once");
        let p = std::env::temp_dir().join("ev_roundtrip_test.bin");
        ix.save(&p).unwrap();
        let ld = Index::load(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert!(ld.sorted && ld.name_order().is_empty());
        let mut x: Vec<String> = (0..ix.entries.len() as u32).map(|i| ix.path(i)).collect();
        let mut y: Vec<String> = (0..ld.entries.len() as u32).map(|i| ld.path(i)).collect();
        x.sort(); y.sort();
        assert_eq!(x, y);
        let names: Vec<String> = ld.entries.iter().map(|e| ld.name(e).to_lowercase()).collect();
        assert!(names.windows(2).all(|w| w[0] <= w[1]), "entries stored in name order: {names:?}");
        // mapped open: same answers, shared storage, link cleaned up on drop, original replaceable meanwhile
        let cache = std::env::temp_dir().join("ev_map_cache_test");
        let p2 = std::env::temp_dir().join("ev_roundtrip_test2.bin");
        ix.save(&p2).unwrap();
        {
            let mp = Index::open(&p2, &cache).unwrap();
            assert!(mp.entries.is_mapped() && mp.names.is_mapped() && mp.sorted);
            assert_eq!(mp.search("report ext:docx", 10).len(), 2);
            assert_eq!(mp.search("\u{00E9}cole", 10).len(), 2);
            let mut y2: Vec<String> = (0..mp.entries.len() as u32).map(|i| mp.path(i)).collect();
            y2.sort();
            assert_eq!(x, y2);
            let t = p2.with_extension("tmp2");
            ix.save(&t).unwrap();
            fs::rename(&t, &p2).expect("indexer can replace the file while it is mapped");
            assert_eq!(mp.search("report", 10).len(), 2);
            assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
        }
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 0, "link removed when the index is dropped");
        let _ = fs::remove_file(&p2); let _ = fs::remove_dir(&cache);
        assert_eq!(ld.search("report ext:docx", 10).len(), 2);
        assert_eq!(ld.search("\u{00E9}cole", 10).len(), 2, "non-ASCII is case-insensitive");
        assert_eq!(ld.search("size:>4gb", 10).len(), 2);
        let e = ld.entries.iter().find(|e| ld.name(e) == "report.DOCX").unwrap();
        assert!(e.size() > 4_900_000_000 && e.size() < 5_100_000_000 && e.mtime() == 1_700_000_000);
    }
}
