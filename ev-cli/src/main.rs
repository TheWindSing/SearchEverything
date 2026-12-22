use ev_index::Index;
use std::path::PathBuf;
use std::time::Instant;

fn idx_path() -> PathBuf {
    #[cfg(windows)]
    return PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("EverythingRust").join("index.bin");
    #[cfg(not(windows))]
    return PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join("Library/Application Support/EverythingRust").join("index.bin");
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        #[cfg(windows)]
        Some("mft") => {
            // fast path: needs an Administrator terminal.  ev mft C D [--watch]
            let watch = a.iter().any(|x| x == "--watch");
            let letters: Vec<char> = a[1..].iter().filter(|x| !x.starts_with("--")).filter_map(|x| x.chars().next()).collect();
            let t = Instant::now();
            let mut ix = Index::default();
            let mut vols = Vec::new();
            for l in letters.iter().copied() {
                match ev_ntfs::Volume::open(l.to_ascii_uppercase()) {
                    Ok(mut v) => match v.scan_into(&mut ix, 0) { Ok(n) => { println!("{}: {} entries", l, n); vols.push(v); } Err(e) => eprintln!("{e}") },
                    Err(e) => eprintln!("{e}"),
                }
            }
            println!("MFT scan: {} entries in {:.1}s", ix.entries.len(), t.elapsed().as_secs_f64());
            if ix.entries.len() > 0 { let p = idx_path(); std::fs::create_dir_all(p.parent().unwrap()).ok(); ix.save(&p).unwrap(); }
            while watch && !vols.is_empty() {
                for v in vols.iter_mut() {
                    if let Ok(chs) = v.poll() { for c in chs { v.apply(&mut ix, 0, c); } }
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
                if let Some(first) = std::env::args().nth(0) { let _ = first; }
            }
        }
        Some("index") => {
            let roots: Vec<&str> = if a.len() > 1 { a[1..].iter().map(|s| s.as_str()).collect() } else { vec![if cfg!(windows) { "C:\\" } else { "/Users" }] };
            let t = Instant::now();
            let mut ix = Index::default();
            for r in roots { ix.add_tree(r, 0, 16); }
            let p = idx_path();
            std::fs::create_dir_all(p.parent().unwrap()).ok();
            ix.save(&p).unwrap();
            println!("indexed {} entries in {:.1}s -> {}", ix.entries.len(), t.elapsed().as_secs_f64(), p.display());
        }
        Some(_) => {
            let q = a.join(" ");
            let t0 = Instant::now();
            let ix = match Index::load(&idx_path()) { Ok(i) => i, Err(e) => { eprintln!("no index ({e}); run: ev index <folder> ..."); return; } };
            let load = t0.elapsed();
            let t = Instant::now();
            let hits = ix.search(&q, 50);
            let took = t.elapsed();
            for id in &hits { let e = &ix.entries[*id as usize]; println!("{:>12}  {}", if e.flags & 1 != 0 { "<dir>".into() } else { e.size().to_string() }, ix.path(*id)); }
            eprintln!("{} shown | {} entries | load {:?} | search {:?}", hits.len(), ix.entries.len(), load, took);
        }
        None => eprintln!("usage: ev index [folders...]   |   ev <query>   (ext:png size:>1mb path:x -not *.txt dir: file:)"),
    }
}
