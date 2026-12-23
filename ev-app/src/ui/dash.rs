//! Dashboard: what has been scanned, by kind, size, drive and day. Also the colour of each file kind.
use super::*;
use ev_index::{Stats, KINDS, KIND_EXTS, KIND_NAMES};

const KIND_LABELS: [&str; KINDS] = ["文档", "压缩包", "音乐与音频", "代码", "视频", "表格与数据", "图片", "程序", "其他"];
const KIND_SHORT: [&str; KINDS] = ["文档", "压缩包", "音频", "代码", "视频", "表格", "图片", "程序", "其他"];
fn kind_name(i: usize) -> &'static str { if is_zh() { KIND_LABELS[i] } else { KIND_NAMES[i] } }
fn kind_short(i: usize) -> &'static str { if is_zh() { KIND_SHORT[i] } else { KIND_NAMES[i].split(" & ").next().unwrap_or("") } }

/// One fixed colour per file kind (same order as `KIND_NAMES`), checked for colour-blind separation in both themes.
pub(super) fn kind_color(k: usize) -> Color32 {
    const L: [(u8, u8, u8); KINDS] = [(37, 125, 224), (244, 114, 48), (0, 184, 148), (242, 166, 0), (238, 127, 172), (0, 138, 23), (106, 76, 226), (236, 70, 71), (148, 155, 166)];
    const D: [(u8, u8, u8); KINDS] = [(51, 140, 237), (231, 102, 36), (0, 168, 136), (210, 142, 5), (226, 77, 139), (10, 172, 35), (152, 135, 239), (235, 98, 99), (125, 132, 143)];
    pick(L[k.min(KINDS - 1)], D[k.min(KINDS - 1)])
}
/// The kind's colour as a quiet background.
pub(super) fn kind_tint(k: usize) -> Color32 { mix(bg(), kind_color(k), if dk() { 0.26 } else { 0.14 }) }
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}
/// Colour of a filter chip (index into FILTERS), if it stands for one kind or one place.
pub(super) fn filter_color(i: usize) -> Option<Color32> {
    match i { 1 => Some(kind_color(2)), 2 => Some(kind_color(1)), 3 => Some(kind_color(0)), 4 => Some(kind_color(7)), 6 => Some(kind_color(6)), 7 => Some(kind_color(4)), _ => None }
}
fn sb(s: f32) -> FontId { FontId::new(s * fscale(), FontFamily::Name("sb".into())) }
fn canvas() -> Color32 { pick((243, 244, 248), (20, 22, 25)) }
fn track() -> Color32 { pick((234, 236, 241), (50, 54, 62)) }

pub(super) struct Dash {
    pub on: bool,
    range: usize,
    st: Stats,
    per_src: [(u64, u64); 3],
    top: Vec<(u64, String, (u8, u32))>,
    drives: Vec<(String, u64, u64)>,
    pub(super) stamp: Option<[Option<SystemTime>; 3]>,
    day: i64,
}
impl Default for Dash {
    fn default() -> Self { Dash { on: false, range: 1, st: Stats::default(), per_src: [(0, 0); 3], top: vec![], drives: vec![], stamp: None, day: 0 } }
}
const RANGES: [(&str, &str, usize, &str, &str); 4] = [
    ("7天", "7D", 7, "7 天", "7 days"),
    ("30天", "30D", 30, "30 天", "30 days"),
    ("90天", "90D", 90, "90 天", "90 days"),
    ("1年", "1Y", 364, "1 年", "year"),
];

fn compact(n: u64) -> String {
    if n < 100_000 { thousands(n as usize) } else if n < 1_000_000 { format!("{:.0}K", n as f64 / 1e3) } else { format!("{:.2}M", n as f64 / 1e6) }
}
#[cfg(windows)]
fn drives() -> Vec<(String, u64, u64)> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW};
    // made-up drives for documentation screenshots
    if std::env::var_os("EV_TEST_DRIVES").is_some() { return vec![("C:".into(), 312 << 30, 476 << 30), ("D:".into(), 1450 << 30, 1863 << 30)]; }
    ('A'..='Z').filter_map(|c| unsafe {
        let p: Vec<u16> = format!("{c}:\\").encode_utf16().chain(Some(0)).collect();
        if GetDriveTypeW(PCWSTR(p.as_ptr())) != 3 { return None; }
        let (mut free, mut total) = (0u64, 0u64);
        GetDiskFreeSpaceExW(PCWSTR(p.as_ptr()), None, Some(&mut total), Some(&mut free)).ok()?;
        (total > 0).then_some((format!("{c}:"), total - free, total))
    }).collect()
}
/// The start-up disk and every drive in /Volumes.
#[cfg(target_os = "macos")]
fn drives() -> Vec<(String, u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let one = |name: String, p: &std::path::Path| {
        let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
        let mut s: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 { return None; }
        let (b, total) = (s.f_bsize as u64, s.f_blocks as u64 * s.f_bsize as u64);
        (total > 0).then(|| (name, total.saturating_sub(s.f_bavail as u64 * b), total))
    };
    let mut v: Vec<_> = one("Mac".into(), std::path::Path::new("/")).into_iter().collect();
    for e in std::fs::read_dir("/Volumes").into_iter().flatten().flatten() {
        // the start-up disk is a link in /Volumes
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) && !crate::daemon::is_hidden_volume(&e.path()) { v.extend(one(e.file_name().to_string_lossy().into_owned(), &e.path())); }
    }
    v
}
fn day_label(ago: usize, tz: i64) -> String {
    let d = ev_index::fmt_date(now_secs() + tz - ago as i64 * 86_400);
    let p: Vec<usize> = d.split(['-', ' ']).filter_map(|x| x.parse().ok()).collect();
    if is_zh() {
        format!("{}月{}日", p.get(1).copied().unwrap_or(1).clamp(1, 12), p.get(2).copied().unwrap_or(1))
    } else {
        const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        format!("{} {}", M[p.get(1).copied().unwrap_or(1).clamp(1, 12) - 1], p.get(2).copied().unwrap_or(1))
    }
}

fn card(ui: &mut Ui, w: f32, h: f32, body: impl FnOnce(&mut Ui, egui::Rect)) {
    let (r, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    ui.painter().rect(r, 14.0, bg(), Stroke::new(1.0, lin()), egui::StrokeKind::Inside);
    body(ui, r.shrink(18.0));
}
fn badge(ui: &Ui, right: f32, y: f32, text: &str, c: Color32) {
    let g = ui.painter().layout_no_wrap(text.into(), sb(12.0), txt());
    let r = egui::Rect::from_min_size(pos2(right - g.size().x - 16.0, y - 2.0), vec2(g.size().x + 16.0, g.size().y + 6.0));
    ui.painter().rect_filled(r, 7.0, mix(bg(), c, if dk() { 0.3 } else { 0.15 }));
    ui.painter().galley(pos2(r.left() + 8.0, r.top() + 3.0), g, txt());
}
/// Thin columns on a baseline; oldest on the left, the newest one in the full colour.
fn spark(ui: &Ui, r: egui::Rect, v: &[f64], c: Color32) {
    let max = v.iter().cloned().fold(0.0, f64::max).max(1.0);
    let step = r.width() / v.len() as f32;
    let bw = (step - 3.0).clamp(2.0, 9.0);
    for (i, x) in v.iter().enumerate() {
        let h = ((*x / max) as f32 * r.height()).max(3.0);
        let x0 = r.left() + step * i as f32;
        ui.painter().rect_filled(egui::Rect::from_min_max(pos2(x0, r.bottom() - h), pos2(x0 + bw, r.bottom())), 2.0, if i + 1 == v.len() { c } else { mix(bg(), c, 0.42) });
    }
}
/// Newest-first daily values -> oldest-first bins.
fn bins(v: impl Fn(usize) -> f64, days: usize, n: usize) -> Vec<f64> {
    let per = days.div_ceil(n);
    (0..n).rev().map(|b| (b * per..((b + 1) * per).min(days)).map(&v).sum()).collect()
}
fn elide(ui: &Ui, s: &str, font: FontId, w: f32, c: Color32) -> std::sync::Arc<egui::Galley> {
    let mut j = egui::text::LayoutJob::simple_singleline(s.into(), font, c);
    j.wrap = egui::text::TextWrapping::truncate_at_width(w.max(10.0));
    ui.painter().layout_job(j)
}

impl App {
    fn refresh_stats(&mut self) {
        let stamp = [self.srcs[0].mtime, self.srcs[1].mtime, self.srcs[2].mtime];
        let day = (now_secs() + self.tz) / 86_400;
        if self.dash.stamp == Some(stamp) && self.dash.day == day { return; }
        let mut all = Stats::default();
        let mut top = Vec::new();
        for (i, s) in self.srcs.iter().enumerate() {
            let st = s.ix.stats(now_secs(), self.tz);
            self.dash.per_src[i] = (st.files(), st.bytes());
            for (sz, id) in &st.top { top.push((*sz, (i as u8, *id))); }
            all.add(&st);
        }
        top.sort_by(|a: &(u64, (u8, u32)), b| b.cmp(a));
        top.truncate(6);
        self.dash.top = top.into_iter().map(|(sz, h)| { let ix = &self.srcs[h.0 as usize].ix; (sz, ix.name(&ix.entries[h.1 as usize]).to_string(), h) }).collect();
        self.dash.st = all;
        self.dash.drives = drives();
        self.dash.stamp = Some(stamp);
        self.dash.day = day;
    }

    pub(super) fn dashboard(&mut self, ctx: &egui::Context, root: &mut Ui, _acts: &mut Vec<Act>) {
        let t0 = Instant::now();
        self.refresh_stats();
        if std::env::var_os("EV_TEST").is_some() && t0.elapsed().as_millis() > 1 { let _ = std::fs::write(ev_cloud::data_dir().join("stats_ms.txt"), format!("{} ms", t0.elapsed().as_millis())); }
        let k = fscale().max(1.0);
        let mut show: Option<String> = None;
        let mut open: Option<(u8, u32)> = None;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(canvas())).show(root, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 16, bottom: 20 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(14.0, 14.0);
                    let full = ui.available_width();
                    let st = &self.dash.st;
                    // ------------------------------------------------ title + range
                    ui.horizontal(|ui| {
                        let hour = ((now_secs() + self.tz).rem_euclid(86_400)) / 3600;
                        let hi = if hour < 5 { tr("夜深了", "Good night") } else if hour < 12 { tr("早上好", "Good morning") } else if hour < 18 { tr("下午好", "Good afternoon") } else { tr("晚上好", "Good evening") };
                        ui.label(egui::RichText::new(hi).font(sb(25.0)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::Frame::new().fill(track()).corner_radius(9).inner_margin(egui::Margin::same(3)).show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for (i, r) in RANGES.iter().enumerate().rev() {
                                    let on = self.dash.range == i;
                                    let (rr, resp) = ui.allocate_exact_size(vec2(40.0 * k, 26.0 * k), egui::Sense::click());
                                    if on { ui.painter().rect_filled(rr, 7.0, bg()); }
                                    ui.painter().text(rr.center(), Align2::CENTER_CENTER, if is_zh() { r.0 } else { r.1 }, if on { sb(13.0) } else { f(13.0) }, if on || resp.hovered() { acc() } else { txt() });
                                    if resp.on_hover_text(format!("{} {}", tr("最近", "Last"), if is_zh() { r.3 } else { r.4 })).clicked() { self.dash.range = i; }
                                }
                            });
                        });
                    });
                    let (_, _, days, rname_zh, rname_en) = RANGES[self.dash.range];
                    let rname = if is_zh() { rname_zh } else { rname_en };
                    let two = full >= 700.0;
                    let w = if two { (full - 14.0) / 2.0 } else { full };
                    let sum = |v: &[u32]| v[..days].iter().map(|x| *x as u64).sum::<u64>();
                    let pair = |ui: &mut Ui, a: &mut dyn FnMut(&mut Ui), b: &mut dyn FnMut(&mut Ui)| {
                        if two { ui.horizontal_top(|ui| { a(ui); b(ui); }); } else { a(ui); b(ui); }
                    };
                    let head = |ui: &Ui, r: egui::Rect, t: &str| { ui.painter().text(r.min, Align2::LEFT_TOP, t, f(14.0), mut_()); };
                    let big = |ui: &Ui, r: egui::Rect, v: &str, sub: &str| {
                        ui.painter().text(pos2(r.left(), r.bottom() - 18.0 * k), Align2::LEFT_BOTTOM, v, sb(29.0), txt());
                        ui.painter().text(pos2(r.left(), r.bottom()), Align2::LEFT_BOTTOM, sub, f(13.0), mut_());
                    };
                    let h1 = 142.0 * k;
                    let n = if days == 7 { 7 } else { 18 };
                    // ------------------------------------------------ files / size
                    pair(ui, &mut |ui| card(ui, w, h1, |ui, r| {
                        head(ui, r, tr("已索引文件", "Files indexed"));
                        badge(ui, r.right(), r.top(), &format!("{} {}", compact(st.dirs), tr("个文件夹", "folders")), acc());
                        let sub = if is_zh() { format!("近 {rname} 变动 {} 个", thousands(sum(&st.day_n) as usize)) } else { format!("{} changed in {rname}", thousands(sum(&st.day_n) as usize)) };
                        big(ui, r, &compact(st.files()), &sub);
                        spark(ui, egui::Rect::from_min_max(pos2(r.left() + r.width() * 0.56, r.top() + 34.0 * k), r.max), &bins(|i| st.day_n[i] as f64, days, n), acc());
                    }), &mut |ui| card(ui, w, h1, |ui, r| {
                        head(ui, r, tr("文件总大小", "Total file size"));
                        let tot = st.bytes().max(1);
                        ui.painter().text(pos2(r.left(), r.top() + 22.0 * k), Align2::LEFT_TOP, human(st.bytes()), sb(29.0), txt());
                        let chg = if is_zh() { format!("近 {rname} 变动 {}", human(st.day_sz[..days].iter().sum())) } else { format!("{} changed in {rname}", human(st.day_sz[..days].iter().sum())) };
                        ui.painter().text(pos2(r.right(), r.top() + 40.0 * k), Align2::RIGHT_TOP, chg, f(13.0), mut_());
                        let bar = egui::Rect::from_min_size(pos2(r.left(), r.bottom() - 30.0 * k), vec2(r.width(), 10.0));
                        ui.painter().rect_filled(bar, 5.0, track());
                        let parts: Vec<usize> = (0..KINDS).filter(|i| st.size[*i] as f64 / tot as f64 > 0.004).collect();
                        let usable = bar.width() - 2.0 * parts.len().saturating_sub(1) as f32;
                        let shown: u64 = parts.iter().map(|i| st.size[*i]).sum::<u64>().max(1);
                        let mut x = bar.left();
                        let mut lx = r.left();
                        for &i in &parts {
                            let pw = usable * (st.size[i] as f64 / shown as f64) as f32;
                            let seg = egui::Rect::from_min_size(pos2(x, bar.top()), vec2(pw, bar.height()));
                            ui.painter().rect_filled(seg, 3.0, kind_color(i));
                            ui.interact(seg.expand2(vec2(0.0, 6.0)), ui.id().with(("seg", i)), egui::Sense::hover()).on_hover_text(format!("{}\n{}  ({:.1}%)", kind_name(i), human(st.size[i]), st.size[i] as f64 * 100.0 / tot as f64));
                            x += pw + 2.0;
                        }
                        // the largest kinds are named first; the rest have their tooltip
                        let mut names = parts.clone();
                        names.sort_by(|a, b| st.size[*b].cmp(&st.size[*a]));
                        for i in names {
                            let short = kind_short(i);
                            let g = ui.painter().layout_no_wrap(short.into(), f(11.5), mut_());
                            if lx + g.size().x + 14.0 > r.right() { break; }
                            ui.painter().circle_filled(pos2(lx + 4.0, r.bottom() - 6.0 * k), 4.0, kind_color(i));
                            let gw = g.size().x;
                            ui.painter().galley(pos2(lx + 11.0, r.bottom() - 6.0 * k - g.size().y / 2.0), g, mut_());
                            lx += gw + 21.0;
                        }
                    }));
                    // ------------------------------------------------ photos & videos / drives
                    let rows = self.dash.drives.len().clamp(1, 4) as f32;
                    let h2 = h1.max((52.0 + rows * 34.0) * k + 20.0);
                    pair(ui, &mut |ui| card(ui, w, h2, |ui, r| {
                        head(ui, r, tr("照片与视频", "Photos & videos"));
                        badge(ui, r.right(), r.top(), &human(st.size[4] + st.size[6]), kind_color(6));
                        if h2 > h1 + 24.0 {
                            let mut x = r.left();
                            for (i, t) in [(6, tr("张图片", "pictures")), (4, tr("个视频", "videos"))] {
                                ui.painter().circle_filled(pos2(x + 4.5, r.top() + 37.0 * k), 4.5, kind_color(i));
                                x = ui.painter().text(pos2(x + 15.0, r.top() + 37.0 * k), Align2::LEFT_CENTER, format!("{} {t}", compact(st.count[i])), f(13.0), txt()).right() + 18.0;
                            }
                        }
                        let sub = if is_zh() { format!("近 {rname} 变动 {} 个", thousands(sum(&st.day_media) as usize)) } else { format!("{} changed in {rname}", thousands(sum(&st.day_media) as usize)) };
                        big(ui, r, &compact(st.count[4] + st.count[6]), &sub);
                        spark(ui, egui::Rect::from_min_max(pos2(r.left() + r.width() * 0.56, r.bottom() - 74.0 * k), r.max), &bins(|i| st.day_media[i] as f64, days, n), kind_color(6));
                    }), &mut |ui| card(ui, w, h2, |ui, r| {
                        head(ui, r, tr(os!("本机磁盘", "此 Mac 磁盘"), os!("Drives on this PC", "Drives on this Mac")));
                        let mut y = r.top() + 30.0 * k;
                        for (c, used, total) in self.dash.drives.iter().take(4) {
                            let fr = *used as f32 / *total as f32;
                            ui.painter().text(pos2(r.left(), y), Align2::LEFT_TOP, format!("{c}"), sb(13.5), txt());
                            let cap = if is_zh() {
                                format!("可用 {} / 共 {}{}", human(total - used), human(*total), if fr > 0.9 { "  \u{26A0} 空间不足" } else { "" })
                            } else {
                                format!("{} free of {}{}", human(total - used), human(*total), if fr > 0.9 { "  \u{26A0} almost full" } else { "" })
                            };
                            ui.painter().text(pos2(r.right(), y), Align2::RIGHT_TOP, cap, f(12.5), mut_());
                            let b = egui::Rect::from_min_size(pos2(r.left(), y + 20.0 * k), vec2(r.width(), 7.0));
                            ui.painter().rect_filled(b, 3.5, mix(bg(), acc(), 0.16));
                            ui.painter().rect_filled(egui::Rect::from_min_size(b.min, vec2(b.width() * fr, 7.0)), 3.5, if fr > 0.9 { Color32::from_rgb(217, 119, 6) } else { acc() });
                            y += 34.0 * k;
                        }
                    }));
                    // ------------------------------------------------ by type / activity
                    let h3 = (92.0 + KINDS as f32 * 38.0) * k + 24.0;
                    pair(ui, &mut |ui| card(ui, w, h3, |ui, r| {
                        ui.painter().text(r.min, Align2::LEFT_TOP, tr("按类型统计存储", "Storage by type"), sb(16.0), txt());
                        ui.painter().text(pos2(r.right(), r.top() + 2.0), Align2::RIGHT_TOP, tr("点击类型查看对应文件", "click a type to list its files"), f(12.0), mut_());
                        ui.painter().text(pos2(r.left(), r.top() + 28.0 * k), Align2::LEFT_TOP, human(st.bytes()), sb(27.0), txt());
                        let sub = if is_zh() { format!("{} 个文件，{} 个文件夹", compact(st.files()), compact(st.dirs)) } else { format!("{} files in {} folders", compact(st.files()), compact(st.dirs)) };
                        ui.painter().text(pos2(r.left(), r.top() + 62.0 * k), Align2::LEFT_TOP, sub, f(13.0), mut_());
                        let mut order: Vec<usize> = (0..KINDS - 1).collect();
                        order.sort_by(|a, b| st.size[*b].cmp(&st.size[*a]));
                        order.push(KINDS - 1);
                        let tot = st.bytes().max(1) as f64;
                        let mut y = r.top() + 90.0 * k;
                        for i in order {
                            let row = egui::Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 36.0 * k));
                            let resp = ui.interact(row, ui.id().with(("type", i)), if i < KINDS - 1 { egui::Sense::click() } else { egui::Sense::hover() });
                            if resp.hovered() { ui.painter().rect_filled(row.expand2(vec2(8.0, 0.0)), 7.0, hovbg()); }
                            let fr = (st.size[i] as f64 / tot) as f32;
                            let ty = y + 4.0;
                            ui.painter().circle_filled(pos2(r.left() + 5.0, ty + 9.0 * k), 4.5, kind_color(i));
                            let g = elide(ui, kind_name(i), f(13.5), r.width() * 0.4, txt());
                            ui.painter().galley(pos2(r.left() + 16.0, ty), g, txt());
                            let x2 = r.right() - 78.0 * k;
                            if r.width() > 330.0 { ui.painter().text(pos2(x2 - 52.0 * k, ty), Align2::RIGHT_TOP, format!("{} {}", compact(st.count[i]), tr("个文件", "files")), f(12.5), mut_()); }
                            ui.painter().text(pos2(x2, ty), Align2::RIGHT_TOP, format!("{:.1}%", fr * 100.0), f(12.5), mut_());
                            ui.painter().text(pos2(r.right(), ty), Align2::RIGHT_TOP, human(st.size[i]), sb(13.5), txt());
                            let b = egui::Rect::from_min_size(pos2(r.left(), y + 24.0 * k), vec2(r.width(), 7.0));
                            ui.painter().rect_filled(b, 3.5, track());
                            if st.size[i] > 0 { ui.painter().rect_filled(egui::Rect::from_min_size(b.min, vec2((b.width() * fr).max(7.0), 7.0)), 3.5, kind_color(i)); }
                            if resp.on_hover_text(format!("{}\n{} {}, {}", kind_name(i), thousands(st.count[i] as usize), tr("个文件", "files"), human(st.size[i]))).clicked() { show = Some(format!("ext:{}", KIND_EXTS[i])); }
                            y += 38.0 * k;
                        }
                    }), &mut |ui| card(ui, w, h3, |ui, r| {
                        ui.painter().text(r.min, Align2::LEFT_TOP, tr("文件活跃度", "File activity"), sb(16.0), txt());
                        let per = if days > 100 { 7 } else { 1 };
                        let sub = if is_zh() { format!("每{}修改文件数  \u{2022}  近 {rname}", if per == 7 { "周" } else { "天" }) } else { format!("files last changed per {}  \u{2022}  last {rname}", if per == 7 { "week" } else { "day" }) };
                        ui.painter().text(pos2(r.right(), r.top() + 2.0), Align2::RIGHT_TOP, sub, f(12.0), mut_());
                        let tot_n = sum(&st.day_n);
                        let busiest = (0..days).max_by_key(|i| st.day_n[*i]).unwrap_or(0);
                        let tb = egui::Rect::from_min_size(pos2(r.left(), r.top() + 32.0 * k), vec2(r.width(), 62.0 * k));
                        ui.painter().rect_stroke(tb, 10.0, Stroke::new(1.0, lin()), egui::StrokeKind::Inside);
                        for (i, (a, b)) in [(tr("变动数", "Changed"), compact(tot_n)), (tr("变动大小", "Size"), human(st.day_sz[..days].iter().sum())), (tr("最活跃日", "Busiest day"), if tot_n == 0 { "-".into() } else { day_label(busiest, self.tz) }), (tr("日均", "Average / day"), compact(tot_n / days as u64))].into_iter().enumerate() {
                            let x = tb.left() + tb.width() / 4.0 * i as f32;
                            if i > 0 { ui.painter().line_segment([pos2(x, tb.top()), pos2(x, tb.bottom())], Stroke::new(1.0, lin())); }
                            let g = elide(ui, a, f(12.0), tb.width() / 4.0 - 14.0, mut_());
                            ui.painter().galley(pos2(x + 10.0, tb.top() + 9.0), g, mut_());
                            let g = elide(ui, &b, sb(16.0), tb.width() / 4.0 - 12.0, txt());
                            ui.painter().galley(pos2(x + 10.0, tb.bottom() - 9.0 - g.size().y), g, txt());
                        }
                        let plot = egui::Rect::from_min_max(pos2(r.left(), tb.bottom() + 26.0 * k), pos2(r.right(), r.bottom() - 20.0 * k));
                        let nb = days / per;
                        let v = bins(|i| st.day_n[i] as f64, days, nb);
                        let vs = bins(|i| st.day_sz[i] as f64, days, nb);
                        let max = v.iter().cloned().fold(0.0, f64::max).max(1.0);
                        ui.painter().text(pos2(plot.left(), plot.top() - 4.0), Align2::LEFT_BOTTOM, if is_zh() { format!("峰值 {}", compact(max as u64)) } else { format!("{} max", compact(max as u64)) }, f(11.5), mut_());
                        for g in [0.0, 0.5, 1.0] { let y = plot.bottom() - plot.height() * g; ui.painter().line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0, track())); }
                        let step = plot.width() / nb as f32;
                        let bw = (step - 2.0).min(24.0).max(1.5);
                        let hov = ui.interact(plot, ui.id().with("act"), egui::Sense::hover());
                        let at = hov.hover_pos().map(|p| (((p.x - plot.left()) / step) as usize).min(nb - 1));
                        for (i, x) in v.iter().enumerate() {
                            let h = ((*x / max) as f32 * plot.height()).max(if *x > 0.0 { 3.0 } else { 1.5 });
                            let x0 = plot.left() + step * i as f32 + (step - bw) / 2.0;
                            let c = if at.is_none() || at == Some(i) { acc() } else { mix(bg(), acc(), 0.5) };
                            let rr = (bw / 2.0).min(4.0) as u8;
                            ui.painter().rect_filled(egui::Rect::from_min_max(pos2(x0, plot.bottom() - h), pos2(x0 + bw, plot.bottom())), egui::CornerRadius { nw: rr, ne: rr, sw: 0, se: 0 }, c);
                        }
                        if let Some(i) = at {
                            let ago = (nb - 1 - i) * per;
                            hov.on_hover_ui_at_pointer(|ui| {
                                let dt = if per == 7 {
                                    if is_zh() { format!("截至 {} 当周", day_label(ago, self.tz)) } else { format!("Week to {}", day_label(ago, self.tz)) }
                                } else { day_label(ago, self.tz) };
                                ui.label(egui::RichText::new(dt).font(sb(13.5)));
                                ui.label(format!("{}   {}", tr("文件数", "Files"), thousands(v[i] as usize)));
                                ui.label(format!("{}     {}", tr("大小", "Size"), human(vs[i] as u64)));
                            });
                        }
                        ui.painter().text(pos2(plot.left(), r.bottom()), Align2::LEFT_BOTTOM, day_label(days - 1, self.tz), f(12.0), mut_());
                        ui.painter().text(pos2(plot.center().x, r.bottom()), Align2::CENTER_BOTTOM, day_label(days / 2, self.tz), f(12.0), mut_());
                        ui.painter().text(pos2(r.right(), r.bottom()), Align2::RIGHT_BOTTOM, tr("今天", "Today"), f(12.0), mut_());
                    }));
                    // ------------------------------------------------ largest / places
                    let h4 = (34.0 + 6.0 * 34.0) * k + 36.0;
                    pair(ui, &mut |ui| card(ui, w, h4, |ui, r| {
                        ui.painter().text(r.min, Align2::LEFT_TOP, tr("最大文件", "Largest files"), sb(16.0), txt());
                        let km = ev_index::KindMap::default();
                        let mut y = r.top() + 32.0 * k;
                        for (sz, name, h) in &self.dash.top {
                            let row = egui::Rect::from_min_size(pos2(r.left() - 8.0, y), vec2(r.width() + 16.0, 32.0 * k));
                            let resp = ui.interact(row, ui.id().with(("top", h)), egui::Sense::click());
                            if resp.hovered() { ui.painter().rect_filled(row, 7.0, hovbg()); }
                            ui.painter().rect_filled(egui::Rect::from_min_size(pos2(r.left(), y + 6.0 * k), vec2(4.0, 20.0 * k)), 2.0, kind_color(km.of(name.as_bytes())));
                            let g = elide(ui, name, f(13.5), r.width() - 100.0 * k, txt());
                            ui.painter().galley(pos2(r.left() + 13.0, row.center().y - g.size().y / 2.0), g, txt());
                            ui.painter().text(pos2(r.right(), row.center().y), Align2::RIGHT_CENTER, human(*sz), sb(13.5), txt());
                            if resp.on_hover_text(format!("{}\n{}", self.srcs[h.0 as usize].ix.path(h.1), tr("点击在文件夹中显示", "Click to show it in its folder"))).clicked() { open = Some(*h); }
                            y += 34.0 * k;
                        }
                    }), &mut |ui| card(ui, w, h4, |ui, r| {
                        ui.painter().text(r.min, Align2::LEFT_TOP, tr("文件分布", "Where your files are"), sb(16.0), txt());
                        let mut y = r.top() + 36.0 * k;
                        let max = self.dash.per_src.iter().map(|x| x.0).max().unwrap_or(1).max(1);
                        for (i, t) in [tr(os!("本机 (NTFS 磁盘)", "此 Mac"), os!("This PC (NTFS drives)", "This Mac")), tr("其他磁盘与同步文件夹", "Other drives and synced folders"), tr("云盘账号", "Cloud accounts")].iter().enumerate() {
                            let (nf, sz) = self.dash.per_src[i];
                            ui.painter().text(pos2(r.left(), y), Align2::LEFT_TOP, *t, f(13.5), txt());
                            ui.painter().text(pos2(r.right(), y), Align2::RIGHT_TOP, format!("{} {}  \u{2022}  {}", compact(nf), tr("个文件", "files"), human(sz)), f(12.5), mut_());
                            let b = egui::Rect::from_min_size(pos2(r.left(), y + 22.0 * k), vec2(r.width(), 7.0));
                            ui.painter().rect_filled(b, 3.5, track());
                            if nf > 0 { ui.painter().rect_filled(egui::Rect::from_min_size(b.min, vec2((b.width() * nf as f32 / max as f32).max(7.0), 7.0)), 3.5, acc()); }
                            y += 46.0 * k;
                        }
                        ui.painter().text(pos2(r.left(), y + 6.0), Align2::LEFT_TOP, format!("{} {}", thousands(st.online as usize), tr("个文件仅在线存储", "files are online only")), f(13.0), mut_());
                        ui.painter().text(pos2(r.left(), y + 26.0 * k), Align2::LEFT_TOP, if self.scan.last > 0 { format!("{} {}", tr("上次扫描", "Last scan"), fmt_local(self.scan.last, self.tz)) } else { tr("尚未扫描", "Not scanned yet").into() }, f(13.0), mut_());
                    }));
                });
            });
        });
        if let Some(q) = show { self.query = q; self.filter = 0; self.dash.on = false; self.sort = (2, false); self.last_key = "\u{0}".into(); }
        if let Some(h) = open { self.open_row(h, true); }
        let _ = ctx;
    }
}
