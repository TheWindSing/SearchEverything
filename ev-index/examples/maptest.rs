use std::{fs, io::Write};
fn main() {
    let d = std::env::temp_dir().join("ev_maptest"); let _ = fs::create_dir_all(&d);
    let (a, link, tmp) = (d.join("a.bin"), d.join("a.map"), d.join("a.tmp"));
    for f in [&a, &link, &tmp] { let _ = fs::remove_file(f); }
    fs::File::create(&a).unwrap().write_all(&vec![7u8; 1 << 20]).unwrap();
    println!("hardlink: {:?}", fs::hard_link(&a, &link).is_ok());
    let m = unsafe { memmap2::Mmap::map(&fs::File::open(&link).unwrap()).unwrap() };
    println!("mapped first byte {}", m[0]);
    fs::File::create(&tmp).unwrap().write_all(&vec![9u8; 1 << 20]).unwrap();
    println!("rename over original while the link is mapped: {:?}", fs::rename(&tmp, &a));
    println!("mapped still reads {} ; original now reads {}", m[5], fs::read(&a).unwrap()[5]);
    drop(m);
    println!("delete link after unmap: {:?}", fs::remove_file(&link));
    let _ = fs::remove_file(&a);
}
