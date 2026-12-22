//! Developer check: aitest install | index <folder>... | search <query>   (set EV_AI_DIR to a scratch folder first)
use std::sync::atomic::Ordering::Relaxed;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    assert!(std::env::var_os("EV_AI_DIR").is_some(), "set EV_AI_DIR");
    match a.first().map(String::as_str) {
        Some("install") => {
            let full = std::env::var_os("EV_AI_SMALL").is_none();
            let p = std::sync::Arc::new(ev_ai::files::Progress::default());
            let q = p.clone();
            if let Some(s) = a.get(1).and_then(|s| s.parse().ok()) { let c = p.clone(); std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(s)); c.cancel.store(true, Relaxed); }); }
            let h = std::thread::spawn(move || ev_ai::files::install(&q, full));
            while !p.finished.load(Relaxed) { println!("{:>4} MB  {}", p.done.load(Relaxed) / 1_000_000, p.note.lock().unwrap()); std::thread::sleep(std::time::Duration::from_secs(5)); }
            h.join().unwrap();
            println!("installed={} error={:?}", ev_ai::files::installed(), p.error.lock().unwrap());
        }
        Some("remove") => println!("{:?} installed={}", ev_ai::files::remove(), ev_ai::files::installed()),
        Some("busy") => {
            // busy for the first checks, then calm; "stop" from another process ends it
            ev_ai::Config { enabled: true, folders: a[1..].to_vec(), kinds: [true; 4], ..Default::default() }.save();
            let n = std::cell::Cell::new(0);
            ev_ai::run(&|_| { n.set(n.get() + 1); (n.get() < 2).then(|| format!("Paused: test {}", ev_ai::read_status().state)) });
            println!("asked {} times: {:?}", n.get(), ev_ai::read_status());
        }
        Some("stop") => { ev_ai::index::stop(); std::thread::sleep(std::time::Duration::from_secs(3)); println!("{:?}", ev_ai::read_status()); }
        Some("index") => {
            let t = std::time::Instant::now();
            ev_ai::Config { enabled: true, folders: a[1..].to_vec(), kinds: [true; 4], ..Default::default() }.save();
            ev_ai::run(&|_| None);
            println!("{:?} in {:.1} s", ev_ai::read_status(), t.elapsed().as_secs_f32());
            for (p, e) in ev_ai::store::files().0 { if !e.ok { println!("  no content: {p}"); } }
        }
        Some("search") => {
            let mut s = ev_ai::Searcher::default();
            for q in &a[1..] {
                let t = std::time::Instant::now();
                let r = s.search(q, 6);
                println!("\n== {q}   {:.0} ms", t.elapsed().as_secs_f32() * 1000.0);
                match r { Err(e) => println!("ERROR {e}"), Ok(h) => for x in h { println!("{} {:.2} [{}:{}] {}  {}", if x.strong { "*" } else { " " }, x.score, x.kind, x.loc, x.path.rsplit('\\').next().unwrap(), x.text.chars().take(90).collect::<String>()); } }
            }
        }
        _ => println!("install [stop after s] | index <folder>... | search <query>..."),
    }
}
