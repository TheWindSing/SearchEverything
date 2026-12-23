//! Extra features: content search, fuzzy fallback, folder compare.
use super::*;
use std::collections::HashMap as Map;
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;

// ------------------------------------------------------------------ content search
pub(super) struct CJob {
    pub rx: Receiver<Vec<(u8, u32)>>,
    pub done: Arc<AtomicUsize>,
    pub total: usize,
}

/// Split `content:word` / `content:"a b"` out of the query.
pub(super) fn split_content(q: &str) -> (String, Option<String>) {
    if let Some(p) = q.find("content:") {
        let before = &q[..p];
        let after = &q[p + 8..];
        let (val, rest) = if let Some(a) = after.strip_prefix('"') {
            match a.find('"') {
                Some(e) => (a[..e].to_string(), &a[e + 1..]),
                None => (a.to_string(), ""),
            }
        } else {
            match after.find(' ') {
                Some(e) => (after[..e].to_string(), &after[e..]),
                None => (after.to_string(), ""),
            }
        };
        let v = val.trim().to_lowercase();
        return (format!("{before} {rest}"), if v.is_empty() { None } else { Some(v) });
    }
    (q.to_string(), None)
}

fn strip_tags(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                o.push(' ');
            }
            _ if !in_tag => o.push(c),
            _ => {}
        }
    }
    o
}

fn file_contains(path: &str, needle: &str) -> bool {
    use std::io::Read;
    // never touch cloud placeholders: reading them would download the file
    if crate::plat::is_cloud_placeholder(path) { return false; }
    let ext = path.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp") {
        let Ok(f) = std::fs::File::open(path) else { return false };
        let Ok(mut z) = zip::ZipArchive::new(f) else { return false };
        for i in 0..z.len().min(400) {
            let Ok(mut e) = z.by_index(i) else { continue };
            let n = e.name().to_lowercase();
            if !(n.ends_with(".xml") && (n.contains("document") || n.contains("slide") || n.contains("sharedstrings") || n.contains("content"))) {
                continue;
            }
            let mut buf = Vec::new();
            if e.by_ref().take(30_000_000).read_to_end(&mut buf).is_err() {
                continue;
            }
            if strip_tags(&String::from_utf8_lossy(&buf)).to_lowercase().contains(needle) {
                return true;
            }
        }
        return false;
    }
    let Ok(f) = std::fs::File::open(path) else { return false };
    let mut buf = Vec::new();
    if f.take(20_000_000).read_to_end(&mut buf).is_err() {
        return false;
    }
    if buf.iter().take(4096).any(|b| *b == 0) {
        return false; // binary
    }
    String::from_utf8_lossy(&buf).to_lowercase().contains(needle)
}

pub(super) fn start_content(cands: Vec<((u8, u32), String)>, term: String, ctx: egui::Context) -> CJob {
    let total = cands.len();
    let (tx, rx) = channel();
    let done = Arc::new(AtomicUsize::new(0));
    let cands = Arc::new(cands);
    let nt = 8usize;
    for t in 0..nt {
        let (tx, done, cands, term, ctx) = (tx.clone(), done.clone(), cands.clone(), term.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut batch = Vec::new();
            let mut i = t;
            while i < cands.len() {
                if file_contains(&cands[i].1, &term) {
                    batch.push(cands[i].0);
                }
                done.fetch_add(1, Ordering::Relaxed);
                if batch.len() >= 20 {
                    let _ = tx.send(std::mem::take(&mut batch));
                    ctx.request_repaint();
                }
                i += nt;
            }
            let _ = tx.send(batch);
            ctx.request_repaint();
        });
    }
    CJob { rx, done, total }
}

// ------------------------------------------------------------------ fuzzy
pub(super) fn fuzzy_ok(q: &str) -> bool {
    let q = q.trim();
    q.len() >= 3 && q.len() <= 40 && !q.contains(':') && !q.contains('*') && !q.contains('?') && !q.contains('|') && !q.contains('"')
}

/// Names containing the query letters in order (e.g. "prjtl" finds "Project Timeline"), best matches first.
/// Result list packed into 4 bytes per hit (2 bits source, 30 bits entry id) instead of 8.
#[derive(Default)]
pub struct Hits(pub Vec<u32>);
pub fn pk(h: (u8, u32)) -> u32 { ((h.0 as u32) << 30) | (h.1 & 0x3FFF_FFFF) }
pub fn upk(v: u32) -> (u8, u32) { ((v >> 30) as u8, v & 0x3FFF_FFFF) }
impl Hits {
    pub fn from_vec(v: Vec<(u8, u32)>) -> Hits { Hits(v.into_iter().map(pk).collect()) }
    pub fn len(&self) -> usize { self.0.len() }
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
    pub fn clear(&mut self) { self.0 = Vec::new(); }
    pub fn get(&self, i: usize) -> Option<(u8, u32)> { self.0.get(i).map(|v| upk(*v)) }
    pub fn iter(&self) -> impl Iterator<Item = (u8, u32)> + '_ { self.0.iter().map(|v| upk(*v)) }
    pub fn extend(&mut self, it: impl IntoIterator<Item = (u8, u32)>) { self.0.extend(it.into_iter().map(pk)); }
    pub fn reverse(&mut self) { self.0.reverse(); }
    pub fn sort_by(&mut self, mut f: impl FnMut(&(u8, u32), &(u8, u32)) -> std::cmp::Ordering) { self.0.sort_by(|a, b| f(&upk(*a), &upk(*b))); }
}

pub(super) fn fuzzy_hits(srcs: &[Src; 3], q: &str) -> Vec<(u8, u32)> {
    let pat: Vec<u8> = q.to_lowercase().bytes().filter(|b| *b != b' ').collect();
    if pat.len() < 3 {
        return vec![];
    }
    let mut best: Vec<(u32, (u8, u32))> = Vec::new();
    for (si, s) in srcs.iter().enumerate() {
        for id in 0..s.ix.entries.len() as u32 {
            let name = s.ix.lname_of(id);
            if name.len() < pat.len() {
                continue;
            }
            // greedy subsequence
            let mut pi = 0;
            let mut first = 0;
            let mut last = 0;
            for (ni, b) in name.iter().enumerate() {
                if *b == pat[pi] {
                    if pi == 0 {
                        first = ni;
                    }
                    pi += 1;
                    last = ni;
                    if pi == pat.len() {
                        break;
                    }
                }
            }
            if pi < pat.len() {
                continue;
            }
            let span = (last - first + 1 - pat.len()) as u32;
            let score = span * 4 + first as u32 + name.len() as u32 / 4;
            if span as usize > pat.len() * 2 {
                continue;
            }
            best.push((score, (si as u8, id)));
            if best.len() > 200_000 {
                best.sort_by_key(|b| b.0);
                best.truncate(2000);
            }
        }
    }
    best.sort_by_key(|b| b.0);
    best.truncate(500);
    best.into_iter().map(|b| b.1).collect()
}

// ------------------------------------------------------------------ compare folders
#[derive(Default)]
pub(super) struct Cmp {
    pub a: String,
    pub b: String,
    pub only_a: Vec<String>,
    pub only_b: Vec<String>,
    pub diff: Vec<String>,
    pub same: usize,
}

fn walk(root: &str) -> Map<String, u64> {
    let mut out = Map::new();
    let mut stack = vec![std::path::PathBuf::from(root)];
    let base = root.len();
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                stack.push(p);
            } else {
                let rel = p.to_string_lossy()[base..].trim_start_matches(ev_index::SEP).to_lowercase();
                out.insert(rel, m.len());
            }
            if out.len() > 2_000_000 {
                return out;
            }
        }
    }
    out
}

pub(super) fn compare(a: String, b: String) -> Cmp {
    let (wa, wb) = (walk(&a), walk(&b));
    let mut c = Cmp { a, b, ..Default::default() };
    for (k, v) in &wa {
        match wb.get(k) {
            None => c.only_a.push(k.clone()),
            Some(v2) if v2 != v => c.diff.push(k.clone()),
            _ => c.same += 1,
        }
    }
    for k in wb.keys() {
        if !wa.contains_key(k) {
            c.only_b.push(k.clone());
        }
    }
    c.only_a.sort();
    c.only_b.sort();
    c.diff.sort();
    c
}

impl App {
    pub(super) fn start_compare(&mut self, ctx: &egui::Context) {
        let Some(a) = rfd::FileDialog::new().set_title(tr("对比文件夹：选择第一个文件夹", "Compare: pick the FIRST folder")).pick_folder() else { return };
        let Some(b) = rfd::FileDialog::new().set_title(tr("对比文件夹：选择第二个文件夹", "Compare: pick the SECOND folder")).pick_folder() else { return };
        let (tx, rx) = channel();
        self.cmp_rx = Some(rx);
        self.cmp = None;
        self.toast(tr("正在对比文件夹...", "Comparing folders..."));
        let c = ctx.clone();
        std::thread::spawn(move || {
            let r = compare(a.to_string_lossy().to_string(), b.to_string_lossy().to_string());
            let _ = tx.send(r);
            c.request_repaint();
        });
    }

    pub(super) fn compare_dialog(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.cmp_rx {
            if let Ok(c) = rx.try_recv() {
                self.cmp = Some(c);
                self.cmp_rx = None;
            }
        }
        let mut close = false;
        let mut copy: Option<String> = None;
        if let Some(c) = &self.cmp {
            let closed = modal_window(ctx, tr("对比文件夹", "Compare folders"), 760.0, |ui| {
                ui.label(egui::RichText::new(format!("A: {}", c.a)).color(mut_()).size(12.5));
                ui.label(egui::RichText::new(format!("B: {}", c.b)).color(mut_()).size(12.5));
                ui.add_space(4.0);
                let summary = if is_zh() {
                    format!("{} 个相同文件，{} 个仅在 A 中，{} 个仅在 B 中，{} 个大小不同", thousands(c.same), thousands(c.only_a.len()), thousands(c.only_b.len()), thousands(c.diff.len()))
                } else {
                    format!("{} identical files, {} only in A, {} only in B, {} with a different size", thousands(c.same), thousands(c.only_a.len()), thousands(c.only_b.len()), thousands(c.diff.len()))
                };
                ui.label(summary);
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (title, list) in [(tr("仅在 A 中", "Only in A"), &c.only_a), (tr("仅在 B 中", "Only in B"), &c.only_b), (tr("大小不同", "Different size"), &c.diff)] {
                        if list.is_empty() {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(format!("{title} ({})", thousands(list.len()))).strong().color(acc()));
                            if ui.small_button(tr("复制列表", "Copy list")).clicked() {
                                copy = Some(list.join("\r\n"));
                            }
                        });
                        for p in list.iter().take(300) {
                            ui.label(egui::RichText::new(p).size(12.5));
                        }
                        if list.len() > 300 {
                            let more = if is_zh() { format!("... 还有 {} 项（请使用“复制列表”）", thousands(list.len() - 300)) } else { format!("... and {} more (use Copy list)", thousands(list.len() - 300)) };
                            ui.label(egui::RichText::new(more).color(mut_()));
                        }
                        ui.add_space(6.0);
                    }
                });
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, tr("关闭", "Close")) {
                        close = true;
                    }
                });
            });
            if closed {
                close = true;
            }
        }
        if let Some(t) = copy {
            ctx.copy_text(t);
            self.toast(tr("已复制列表", "Copied list"));
        }
        if close {
            self.cmp = None;
        }
    }
}
