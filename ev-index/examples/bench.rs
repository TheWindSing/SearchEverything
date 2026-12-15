use std::time::Instant;
use ev_index::{Index, Opts};
fn main() {
    let p = std::env::args().nth(1).expect("path");
    let cache = std::env::temp_dir().join("ev_bench_cache");
    let ix = Index::open(std::path::Path::new(&p), &cache).unwrap();
    println!("entries {} mapped {}", ix.entries.len(), ix.entries.is_mapped());
    let o = Opts::default();
    for q in ["", "a", "e", "the", "thesis", "thesis ext:docx", "pd", "*.mp3", "ext:pdf", "report 2024", "zzzzqq", "regex:^img_\\d+"] {
        let _ = ix.search_ordered(q, o, usize::MAX, None);
        let t = Instant::now();
        let mut n = 0;
        for _ in 0..5 { n = ix.search_ordered(q, o, usize::MAX, None).len(); }
        println!("{:>18}  {:>8} hits  {:>7.1} ms", format!("{q:?}"), n, t.elapsed().as_secs_f64() * 200.0);
    }
    // incremental: narrow an existing result list
    let base = ix.search_ordered("the", o, usize::MAX, None);
    let t = Instant::now();
    let narrowed = ix.search_ordered("thesis", o, usize::MAX, None);
    println!("full scan 'thesis' {:.1} ms ({} hits); base 'the' has {} hits", t.elapsed().as_secs_f64() * 1000.0, narrowed.len(), base.len());
}
