// Builds a made-up index (no real files) for documentation screenshots.
use ev_index::Index;
fn main() {
    let out = std::env::args().nth(1).expect("output path");
    let mut ix = Index::default();
    ix.begin_build();
    let mut seed: u64 = 12345;
    let mut rnd = |n: u64| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) % n };
    let base = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 - 86_400 * 700;
    let drive = ix.push("C:", u32::MAX, 0, base, 1, 0);
    let users = ix.push("Users", drive, 0, base, 1, 0);
    let me = ix.push("Demo", users, 0, base, 1, 0);
    let tree: &[(&str, &[(&str, u64)])] = &[
        ("Documents", &[("Thesis draft v3.docx", 482_000), ("Thesis references.bib", 38_000), ("Thesis figures.pptx", 6_400_000), ("Annual report 2025.pdf", 2_900_000), ("Annual report 2024.pdf", 2_700_000), ("Meeting notes.txt", 4_200), ("Budget 2026.xlsx", 96_000), ("Invoice 0042.pdf", 120_000), ("Invoice 0043.pdf", 118_000), ("Project proposal.docx", 310_000), ("Lab protocol thesis methods.docx", 74_000)]),
        ("Pictures", &[("Holiday 001.jpg", 3_800_000), ("Holiday 002.jpg", 4_100_000), ("Holiday 003.jpg", 3_900_000), ("Logo draft.png", 220_000), ("Screenshot 2026-03-02.png", 540_000), ("Team photo.jpg", 5_200_000)]),
        ("Music", &[("Morning Light.mp3", 7_900_000), ("Slow River.mp3", 8_400_000), ("Night Drive.flac", 31_000_000), ("Podcast episode 12.mp3", 52_000_000)]),
        ("Videos", &[("Conference talk.mp4", 640_000_000), ("Demo recording.mp4", 210_000_000), ("Tutorial intro.mov", 95_000_000)]),
        ("Downloads", &[("setup-installer.exe", 76_000_000), ("dataset.zip", 410_000_000), ("paper-draft.pdf", 1_800_000), ("thesis-template.zip", 3_100_000), ("readme.txt", 1_100)]),
        ("Projects", &[("search-engine/Cargo.toml", 900), ("search-engine/src/main.rs", 14_000), ("search-engine/src/index.rs", 52_000), ("website/index.html", 8_000), ("website/style.css", 12_000), ("notes/ideas.md", 3_400), ("notes/thesis outline.md", 5_800)]),
    ];
    let mut n = 0u64;
    for (dir, files) in tree {
        let d = ix.push(dir, me, 0, base + 86_400 * 30, 1, 0);
        let mut subs: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
        for (f, sz) in *files {
            let (par, name) = match f.split_once('/') {
                Some((sd, rest)) => { let sid = *subs.entry(sd.to_string()).or_insert_with(|| ix.push(sd, d, 0, base + 86_400 * 40, 1, 0)); match rest.split_once('/') { Some((s2, r2)) => { let k = format!("{sd}/{s2}"); let id = *subs.entry(k).or_insert_with(|| ix.push(s2, sid, 0, base, 1, 0)); (id, r2) } None => (sid, rest) } }
                None => (d, *f),
            };
            ix.push(name, par, *sz, base + 86_400 * (rnd(700) as i64) + n as i64, 0, 0); n += 1;
        }
    }
    // filler so the counts look real
    let words = ["report", "summary", "draft", "notes", "backup", "photo", "scan", "invoice", "plan", "thesis", "data", "export", "final", "old", "copy"];
    let exts = ["docx", "pdf", "txt", "jpg", "png", "xlsx", "csv", "mp3", "zip", "md"];
    let arch = ix.push("Archive", me, 0, base, 1, 0);
    for i in 0..4000 {
        let name = format!("{} {} {:03}.{}", words[rnd(15) as usize], words[rnd(15) as usize], i % 1000, exts[rnd(10) as usize]);
        ix.push(&name, arch, 1000 + rnd(9_000_000), base + 86_400 * (700 - (rnd(700) * rnd(700) / 700) as i64) - rnd(80_000) as i64, 0, 0);
    }
    // a few cloud files so the source badges show
    for (src, label) in [(1u8, "Google Drive"), (2, "OneDrive"), (3, "Dropbox")] {
        let root = ix.push(label, u32::MAX, 0, base, 1, src);
        for f in ["Shared thesis comments.docx", "Team budget.xlsx", "Conference slides.pptx", "Field notes.pdf"] {
            ix.push(f, root, 40_000 + rnd(3_000_000), base + 86_400 * rnd(400) as i64, 2, src);
        }
    }
    ix.compact();
    ix.save(std::path::Path::new(&out)).unwrap();
    println!("demo index: {} entries", ix.entries.len());
}
