use std::time::Instant;
fn main() {
    let p = std::env::args().nth(1).expect("path");
    let t = Instant::now();
    let ix = ev_index::Index::load(std::path::Path::new(&p)).unwrap();
    let a = t.elapsed();
    let o = ix.name_order();
    let bad = o.windows(2).filter(|w| ix.cmp_lname(w[0], &ix, w[1]) == std::cmp::Ordering::Greater).count();
    println!("out-of-order pairs: {bad}");
    println!("entries {}  load {:?}  name_order {:?}  order_len {}", ix.entries.len(), a, t.elapsed() - a, o.len());
}
