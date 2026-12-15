use std::collections::HashSet;
fn main() {
    let p = std::env::args().nth(1).unwrap();
    let ix = ev_index::Index::load(std::path::Path::new(&p)).unwrap();
    let mut seen: HashSet<&[u8]> = HashSet::new();
    let (mut total, mut uniq, mut un) = (0usize, 0usize, 0usize);
    for e in ix.entries.iter() {
        let n = &ix.names[e.name_off as usize..e.name_off as usize + e.name_len as usize];
        total += n.len();
        if seen.insert(n) { uniq += n.len(); un += 1; }
    }
    println!("entries {} names_total {} MB unique {} MB ({} unique names)  arena {} MB", ix.entries.len(), total >> 20, uniq >> 20, un, ix.names.len() >> 20);
}
