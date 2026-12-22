//! Meaning first, exact words second. The scores follow DigUp's formula.
use crate::engine::{Server, DIM};
use crate::store::{self, Rec};
use crate::root;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Hit { pub path: String, pub kind: u8, pub loc: u32, pub text: String, pub score: f32, pub strong: bool, pub size: u64, pub mtime: i64 }
/// Keeps the small text-only engine for a minute after a search, then lets it go.
#[derive(Default)]
pub struct Searcher { srv: Option<(Server, Instant)> }

const STOP: &str = " a an the of in on at to for from with by and or is are was were be been it its this that these those my your our their his her i you we they me where what which who when how find show all any some about do does did have has had file files ";
const HINTS: [(&str, u8); 26] = [("photo", 0), ("photos", 0), ("picture", 0), ("pictures", 0), ("image", 0), ("images", 0), ("screenshot", 0), ("screenshots", 0), ("selfie", 0), ("document", 1), ("documents", 1), ("pdf", 1), ("report", 1),
    ("letter", 1), ("contract", 1), ("invoice", 1), ("slides", 1), ("presentation", 1), ("song", 2), ("music", 2), ("audio", 2), ("recording", 2), ("sound", 2), ("video", 3), ("videos", 3), ("clip", 3)];

fn words(q: &str) -> Vec<String> {
    let mut v: Vec<String> = q.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !STOP.contains(&format!(" {w} "))).map(String::from).collect();
    v.sort(); v.dedup();
    v
}
/// Codes, numbers and IDs should be found letter by letter.
fn lookup(w: &[String]) -> bool {
    !w.is_empty() && w.iter().any(|x| x.chars().filter(|c| c.is_ascii_digit()).count() >= 3 && (x.len() >= 5 || x.chars().any(|c| c.is_alphabetic())))
}
/// How much of the query is in the text: a whole word counts 1, the start of a longer word 0.8 (plurals, endings).
fn coverage(low: &str, w: &[String]) -> f32 {
    if w.is_empty() { return 0.0; }
    let s: f32 = w.iter().map(|x| {
        let (mut best, mut at) = (0f32, 0);
        while let Some(p) = low[at..].find(x.as_str()) {
            let (a, b) = (at + p, at + p + x.len());
            if !low[..a].chars().next_back().is_some_and(char::is_alphanumeric) {
                if !low[b..].chars().next().is_some_and(char::is_alphanumeric) { return 1.0; }
                if x.chars().count() >= 4 { best = 0.8; }
            }
            at = b;
        }
        best
    }).sum();
    s / w.len() as f32
}
fn excerpt(t: &str, w: &[String]) -> String {
    let c: Vec<char> = t.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    let low: String = c.iter().map(|x| x.to_lowercase().next().unwrap_or(*x)).collect();
    let at = w.iter().filter_map(|x| low.find(x.as_str())).min().map(|b| low[..b].chars().count()).unwrap_or(0);
    let mut a = at.saturating_sub(60);
    while a > 0 && c[a - 1] != ' ' { a -= 1; }
    let s: String = c[a.min(c.len())..].iter().take(260).collect();
    format!("{}{}{}", if a > 0 { "… " } else { "" }, s, if a + 260 < c.len() { " …" } else { "" })
}

impl Searcher {
    pub fn tick(&mut self) { if self.srv.as_ref().is_some_and(|s| s.1.elapsed() > Duration::from_secs(60)) { self.srv = None; } }
    pub fn loaded(&self) -> bool { self.srv.is_some() }
    pub fn close(&mut self) { self.srv = None; }

    pub fn search(&mut self, q: &str, limit: usize) -> Result<Vec<Hit>, String> {
        if self.srv.as_mut().is_some_and(|s| !s.0.alive()) { self.srv = None; }
        if self.srv.is_none() {
            let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) / 2;
            self.srv = Some((Server::start(false, false, n.clamp(1, 8))?, Instant::now()));
        }
        let v = self.srv.as_ref().unwrap().0.query(q)?;
        self.srv.as_mut().unwrap().1 = Instant::now();
        rank(q, &v, limit).map_err(|e| e.to_string())
    }
}
fn rank(q: &str, v: &[f32], limit: usize) -> std::io::Result<Vec<Hit>> {
    let (files, _) = store::files();
    let by: HashMap<u32, (&String, &store::Entry)> = files.iter().map(|(p, e)| (e.id, (p, e))).collect();
    let w = words(q);
    let mut recs: Vec<(Rec, f32, f32)> = vec![]; // record, similarity, words
    store::scan(&mut |r, b| {
        if !by.contains_key(&r.file) { return; }
        let mut s = f32::NAN;
        if r.has_vec {
            let mut acc = [0f32; 8];
            for (x, y) in v.chunks_exact(8).zip(b[..DIM].chunks_exact(8)) { for i in 0..8 { acc[i] += x[i] * (y[i] as i8) as f32; } }
            s = acc.iter().sum::<f32>() * r.scale;
        }
        recs.push((r, s, 0.0));
    })?;
    if recs.is_empty() { return Ok(vec![]); }
    let text = std::fs::File::open(root().join("index").join("text.bin"))?;
    if !w.is_empty() {
        let n = (recs.len() / 4 + 1).max(500);
        std::thread::scope(|sc| for part in recs.chunks_mut(n) {
            let (text, w) = (&text, &w);
            sc.spawn(move || for (r, _, c) in part.iter_mut().filter(|x| x.0.len > 0) {
                if let Ok(t) = store::read_at(text, r.off, r.len) { *c = coverage(&String::from_utf8_lossy(&t).to_lowercase(), w); }
            });
        });
    }
    // each kind has its own typical similarity; compare every segment with its own kind
    let mean = |k: Option<u8>| { let (mut s, mut n) = (0f64, 0u32); for (r, x, _) in &recs { if !x.is_nan() && k.map_or(true, |k| k == r.kind) { s += *x as f64; n += 1; } } (if n > 0 { (s / n as f64) as f32 } else { 0.0 }, n) };
    let all = mean(None);
    let m: Vec<f32> = (0..5).map(|k| { let x = mean(Some(k)); if x.1 >= 20 { x.0 } else { all.0 } }).collect();
    let (mut s1, mut s2, mut n) = (0f64, 0f64, 0f64);
    for (r, x, _) in &recs { if !x.is_nan() { let c = (*x - m[r.kind as usize % 5]) as f64; s1 += c; s2 += c * c; n += 1.0; } }
    let mu = if n > 0.0 { s1 / n } else { 0.0 };
    let sd = ((s2 / n.max(1.0) - mu * mu).max(0.0).sqrt()).max(0.02);
    let gate = if n >= 60.0 { 2.0 } else { 1.0 }; // with few files nothing can stand out that far
    let look = lookup(&w);
    let hint: Vec<u8> = q.to_lowercase().split_whitespace().filter_map(|x| HINTS.iter().find(|h| h.0 == x).map(|h| h.1)).collect();
    let mut names: HashMap<u32, f32> = HashMap::new();
    let mut best: HashMap<u32, (f32, usize, bool)> = HashMap::new();
    for (i, (r, x, c)) in recs.iter().enumerate() {
        let (p, e) = by[&r.file];
        let nm = *names.entry(r.file).or_insert_with(|| coverage(&p.rsplit('\\').next().unwrap_or(p).to_lowercase().replace(['_', '-', '.'], " "), &w));
        let c = c.max(nm);
        let z = if x.is_nan() { 0.0 } else { (((*x - m[r.kind as usize % 5]) as f64 - mu) / sd) as f32 };
        if !(z >= gate || c >= 0.5) { continue; }
        let (a, b) = if look { (0.5, 4.0) } else { (1.0, 2.0) };
        let s = a * z.max(0.0) + b * c.powf(1.5) + if hint.contains(&e.kind) { 1.0 } else { 0.0 };
        let o = best.entry(r.file).or_insert((f32::MIN, i, false));
        // only "best match" when it clearly stands out or the words are there
        let clear = c >= 0.5 || z >= if n >= 60.0 { 2.6 } else { 1.8 };
        if s > o.0 { *o = (s, i, clear); }
    }
    let mut l: Vec<(f32, usize, bool)> = best.into_values().collect();
    l.sort_by(|a, b| b.0.total_cmp(&a.0));
    l.truncate(limit);
    let top = l.first().map(|x| x.0).unwrap_or(0.0);
    Ok(l.into_iter().map(|(s, i, clear)| {
        let r = &recs[i].0;
        let (p, e) = by[&r.file];
        let t = store::read_at(&text, r.off, r.len).map(|b| excerpt(&String::from_utf8_lossy(&b), &w)).unwrap_or_default();
        Hit { path: p.clone(), kind: r.kind, loc: r.loc, text: t, score: s, strong: clear && s >= top * 0.5, size: e.size, mtime: e.mtime }
    }).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn word_rules() {
        let w = words("Where is the lease about pets?");
        assert_eq!(w, ["lease", "pets"]);
        assert_eq!(coverage("the lease says: no pets", &w), 1.0);
        assert!((coverage("leases only", &w) - 0.4).abs() < 1e-6);
        assert_eq!(coverage("release petsy", &["lease".into()]), 0.0);
        assert!(lookup(&words("INV-20931")) && !lookup(&words("beach 2024 sunset")) == !lookup(&words("beach 2024 sunset")));
        assert!(excerpt("Straße ÄÖÜ text about Pets here", &["pets".into()]).contains("Pets"));
    }
}
