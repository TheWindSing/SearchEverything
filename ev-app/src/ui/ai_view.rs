//! AI search in the window: the optional download, its settings page, and results found by meaning.
use super::*;
use ev_ai::{files as dl, Config, Hit};
use std::sync::Arc;

type Thumb = (String, Option<([usize; 2], Vec<u8>)>);
pub(super) struct Ai {
    pub on: bool,
    pub prompt: bool,
    full: bool,
    pub cfg: Config,
    pub installed: bool,
    pub media: bool,
    job: Option<Arc<dl::Progress>>,
    pub st: ev_ai::Status,
    checked: Option<Instant>,
    asked: String,
    typed: String,
    typed_at: Instant,
    to: Option<Sender<String>>,
    from: Option<Receiver<(String, Result<Vec<Hit>, String>)>>,
    pub waiting: bool,
    pub hits: Vec<Hit>,
    pub err: Option<String>,
    kind: usize,
    sel: Option<usize>,
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
    tq: Option<Sender<String>>,
    tr: Option<Receiver<Thumb>>,
    sure: bool,
}
impl Default for Ai {
    fn default() -> Self {
        Ai { on: false, prompt: false, full: true, cfg: Config::load(), installed: dl::installed(), media: dl::has_media(), job: None, st: Default::default(), checked: None, asked: String::new(), typed: String::new(),
            typed_at: Instant::now(), to: None, from: None, waiting: false, hits: vec![], err: None, kind: 0, sel: None, thumbs: HashMap::new(), tq: None, tr: None, sure: false }
    }
}
fn mb(n: u64) -> String { format!("{:.0} MB", n as f64 / 1e6) }
fn default_folders() -> Vec<String> {
    use windows::Win32::UI::Shell::*;
    [FOLDERID_Documents, FOLDERID_Pictures, FOLDERID_Desktop, FOLDERID_Downloads].iter().filter_map(|id| unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s
    }).collect()
}
/// The helper is this program again, as a separate process that ends when the work is done.
pub(super) fn start_index() {
    use std::os::windows::process::CommandExt;
    if ev_ai::index::running() { return; }
    if let Ok(e) = std::env::current_exe() { let _ = std::process::Command::new(e).arg("--ai-index").creation_flags(0x0800_0000 | 0x4000).spawn(); }
}
/// Look for new and changed files once an hour while the app is open or in the tray.
pub(super) fn keep_fresh() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(120));
        loop {
            let s = ev_ai::read_status();
            if dl::installed() && Config::load().enabled && s.state != "stopped" && !s.running && now_secs() - s.finished > 3600 { start_index(); }
            std::thread::sleep(std::time::Duration::from_secs(600));
        }
    });
}
fn place(h: &Hit) -> Option<String> {
    use ev_ai::store::*;
    match h.kind {
        SOUND | FRAME => Some(format!("{} {}:{:02}", tr("位于", "at"), h.loc / 60, h.loc % 60)),
        _ if h.loc > 0 => Some(if is_zh() { format!("第 {} {}", h.loc, if h.path.to_lowercase().ends_with(".pptx") { "页幻灯片" } else { "页" }) } else { format!("{} {}", if h.path.to_lowercase().ends_with(".pptx") { "slide" } else { "page" }, h.loc) }),
        _ => None,
    }
}
fn bar(ui: &mut Ui, frac: f32, w: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 8.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 4.0, chipbg());
    ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2((w * frac.clamp(0.0, 1.0)).max(8.0), 8.0)), 4.0, acc());
}

impl App {
    fn ai_save(&mut self) {
        self.ai.cfg.pause_busy = self.settings.pause_busy;
        self.ai.cfg.busy_cpu = self.settings.busy_cpu;
        self.ai.cfg.save();
    }
    pub(super) fn ai_download(&mut self, full: bool) {
        let p = Arc::new(dl::Progress::default());
        self.ai.job = Some(p.clone());
        self.ai.err = None;
        std::thread::spawn(move || dl::install(&p, full));
    }
    pub(super) fn ai_toggle(&mut self) {
        if !self.ai.installed || !self.ai.cfg.enabled {
            if self.ai.installed { self.options = Some(Tab::Ai); } else { self.ai.prompt = true; }
            return;
        }
        self.ai.on = !self.ai.on;
        self.dash.on = false;
        self.focus_search = true;
        self.last_key = "\u{0}".into();
        if self.ai.on { self.hits.clear(); self.special = None; self.sel.clear(); self.ai.asked.clear(); self.ai.typed.clear(); }
        else { self.ai.to = None; self.ai.from = None; self.ai.waiting = false; } // the search helper ends with its channel
    }
    /// Called every frame: download progress, index status, search answers.
    pub(super) fn ai_poll(&mut self, ctx: &egui::Context) {
        if self.shot.is_none() && !self.settings.ai_prompted && !self.any_dialog() && !self.hidden && self.frames > 30 {
            self.settings.ai_prompted = true;
            self.settings.save();
            if !self.ai.installed { self.ai.prompt = true; }
        }
        if let Some(j) = self.ai.job.clone() {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
            if j.finished.load(Ordering::Relaxed) {
                self.ai.job = None;
                self.ai.installed = dl::installed();
                self.ai.media = dl::has_media();
                match j.error.lock().unwrap().take() {
                    Some(e) => self.ai.err = Some(e),
                    None => {
                        self.ai.prompt = false;
                        self.ai.cfg.enabled = true;
                        if self.ai.cfg.folders.is_empty() { self.ai.cfg.folders = default_folders(); }
                        self.ai_save();
                        start_index();
                        self.toast(tr("AI 搜索已就绪，正在后台读取您的文件。", "AI search is ready. It is now reading your files in the background."));
                    }
                }
            }
        }
        if (self.ai.installed || self.ai.on) && self.ai.checked.map_or(true, |t| t.elapsed().as_millis() > 1500) {
            self.ai.checked = Some(Instant::now());
            self.ai.st = ev_ai::read_status();
        }
        if !self.ai.on { return; }
        // ask after a short pause in typing
        let q = self.query.trim().to_string();
        if q != self.ai.typed { self.ai.typed = q.clone(); self.ai.typed_at = Instant::now(); }
        if q != self.ai.asked {
            if q.is_empty() { self.ai.asked.clear(); self.ai.hits.clear(); self.ai.waiting = false; }
            else if self.ai.typed_at.elapsed().as_millis() >= 350 {
                if self.ai.to.is_none() {
                    let (a, b) = channel::<String>();
                    let (c, d) = channel();
                    let cx = ctx.clone();
                    std::thread::spawn(move || {
                        let mut s = ev_ai::Searcher::default();
                        loop {
                            let mut q = match b.recv_timeout(std::time::Duration::from_secs(10)) {
                                Ok(q) => q,
                                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => { s.tick(); continue; }
                                Err(_) => return,
                            };
                            while let Ok(n) = b.try_recv() { q = n; }
                            let r = s.search(&q, 100);
                            if c.send((q, r)).is_err() { return; }
                            cx.request_repaint();
                        }
                    });
                    self.ai.to = Some(a);
                    self.ai.from = Some(d);
                }
                if let Some(t) = &self.ai.to { let _ = t.send(q.clone()); }
                self.ai.asked = q;
                self.ai.waiting = true;
            } else { ctx.request_repaint_after(std::time::Duration::from_millis(60)); }
        }
        let mut got = vec![];
        if let Some(r) = &self.ai.from { while let Ok(m) = r.try_recv() { got.push(m); } }
        for (q, r) in got {
            if q != self.ai.asked { continue; }
            self.ai.waiting = false;
            self.ai.sel = None;
            match r { Ok(h) => { self.ai.hits = h; self.ai.err = None; } Err(e) => { self.ai.hits.clear(); self.ai.err = Some(e); } }
        }
        let mut th = vec![];
        if let Some(r) = &self.ai.tr { while let Ok(m) = r.try_recv() { th.push(m); } }
        for (p, i) in th {
            let t = i.map(|(s, px)| ctx.load_texture("thumb", egui::ColorImage::from_rgba_unmultiplied(s, &px), egui::TextureOptions::LINEAR));
            if self.ai.thumbs.len() > 400 { self.ai.thumbs.clear(); }
            self.ai.thumbs.insert(p, t);
        }
    }
    fn thumb(&mut self, ctx: &egui::Context, p: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.ai.thumbs.get(p) { return t.clone(); }
        if self.ai.tq.is_none() {
            let (a, b) = channel::<String>();
            let (c, d) = channel::<Thumb>();
            let cx = ctx.clone();
            std::thread::spawn(move || {
                ev_ai::read::init_com();
                while let Ok(p) = b.recv() {
                    let im = ev_ai::read::Picture::open(&p).ok().and_then(|x| {
                        let k = (176.0 / x.w as f32).max(136.0 / x.h as f32).min(1.0);
                        let (w, h) = (((x.w as f32 * k) as usize).clamp(1, 1200), ((x.h as f32 * k) as usize).clamp(1, 1200));
                        let mut px = x.bgra(w, h).ok()?;
                        for q in px.chunks_exact_mut(4) { q.swap(0, 2); }
                        Some(([w, h], px))
                    });
                    if c.send((p, im)).is_err() { return; }
                    cx.request_repaint();
                }
            });
            self.ai.tq = Some(a);
            self.ai.tr = Some(d);
        }
        self.ai.thumbs.insert(p.to_string(), None);
        let _ = self.ai.tq.as_ref().unwrap().send(p.to_string());
        None
    }
    pub(super) fn ai_status_text(&self) -> String {
        let s = &self.ai.st;
        match s.state.as_str() {
            "looking" => tr("正在查找新文件...", "Looking for new files...").into(),
            "reading" => if is_zh() { format!("正在读取文件：{} / {}", thousands(s.done as usize), thousands(s.total as usize)) } else { format!("Reading your files: {} of {}", thousands(s.done as usize), thousands(s.total as usize)) },
            "paused" => format!("{} - {}", s.note, tr("电脑空闲时将继续读取", "reading continues when the PC is free")),
            "stopped" => if is_zh() { format!("已停止。{} 个文件已就绪。", thousands(s.files as usize)) } else { format!("Stopped. {} files ready to search.", thousands(s.files as usize)) },
            "error" => format!("{}: {}", tr("出错", "Problem"), s.note),
            "done" => if is_zh() { format!("已是最新。{} 个文件已就绪。", thousands(s.files as usize)) } else { format!("Up to date. {} files ready to search.", thousands(s.files as usize)) },
            _ => tr("尚未开始", "Not started yet").into(),
        }
    }

    // ---------------------------------------------------------------- results
    pub(super) fn ai_results(&mut self, ctx: &egui::Context, root: &mut Ui) {
        let k = fscale().max(1.0);
        let list: Vec<(usize, Hit)> = self.ai.hits.iter().cloned().enumerate().filter(|(_, h)| self.ai.kind == 0 || ev_ai::index::kind_of(&h.path).map(|x| x.0 as usize + 1) == Some(self.ai.kind)).collect();
        // keyboard
        if !self.any_dialog() && !list.is_empty() {
            let (up, down) = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown)));
            let at = self.ai.sel.and_then(|s| list.iter().position(|x| x.0 == s));
            if down { self.ai.sel = Some(list[at.map_or(0, |a| (a + 1).min(list.len() - 1))].0); }
            if up { self.ai.sel = Some(list[at.map_or(0, |a| a.saturating_sub(1))].0); }
        }
        let mut open: Option<(String, u8)> = None;
        if self.enter && !self.any_dialog() { if let Some(s) = self.ai.sel { open = list.iter().find(|x| x.0 == s).map(|x| (x.1.path.clone(), 0)); } }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bg())).show(root, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 14, top: 8, bottom: 6 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (i, (n, c)) in [(tr("全部", "All"), None), (tr("图片", "Pictures"), Some(6)), (tr("文档", "Documents"), Some(0)), (tr("音频", "Audio"), Some(2)), (tr("视频", "Videos"), Some(4))].into_iter().enumerate() {
                        if i > 0 && !self.ai.cfg.kinds[i - 1] { continue; }
                        if i > 2 && !self.ai.media { continue; }
                        if chip(ui, n, self.ai.kind == i, c.map(kind_color)) { self.ai.kind = i; }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.ai.waiting { ui.add(egui::Spinner::new().size(16.0)); ui.label(egui::RichText::new(tr("正在搜索...", "Searching...")).color(mut_())); }
                    });
                });
            });
            if list.is_empty() {
                ui.add_space(50.0);
                ui.vertical_centered(|ui| {
                    ui.set_max_width(560.0);
                    if let Some(e) = &self.ai.err { ui.label(egui::RichText::new(e).color(txt())); return; }
                    let q = self.query.trim().is_empty();
                    ui.label(egui::RichText::new(if q { tr("描述您要查找的内容", "Describe what you are looking for") } else if self.ai.waiting { tr("正在搜索...", "Searching...") } else { tr("未找到匹配该描述的文件", "Nothing matches this description") }).size(19.0 * fscale()).strong());
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(if q { tr("AI 搜索会理解文件内容，无需记住文件名。", "AI search looks inside your files, so the file name does not matter.") } else { tr("请尝试其他描述，或关闭 AI 以按文件名搜索。", "Try other words, or turn AI off to search by file name.") }).color(mut_()));
                    ui.add_space(12.0);
                    if q {
                        let exs = if is_zh() { ["躺在沙发上的猫", "提到宠物的租房合同", "打印机报错截图"] } else { ["a cat lying on a sofa", "rental agreement that mentions pets", "screenshot of a printer error"] };
                        for ex in exs {
                            if ui.add(egui::Button::new(format!("\u{201c}{ex}\u{201d}")).fill(chipbg())).clicked() { self.query = ex.into(); }
                        }
                    }
                    ui.add_space(14.0);
                    ui.label(egui::RichText::new(self.ai_status_text()).color(mut_()).size(12.5 * fscale()));
                });
                return;
            }
            let rh = 84.0 * k;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut was = true;
                for (n, (idx, h)) in list.iter().enumerate() {
                    if n == 0 || (was && !h.strong) {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0 * k), egui::Sense::hover());
                        ui.painter().text(pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, if h.strong { tr("最佳匹配", "Best matches") } else { tr("相关匹配", "Weaker matches") }, f(12.5), mut_());
                    }
                    was = h.strong;
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), rh), egui::Sense::click());
                    if self.ai.sel == Some(*idx) && ctx.input(|i| i.key_down(Key::ArrowDown) || i.key_down(Key::ArrowUp)) { ui.scroll_to_rect(r, None); }
                    if !ui.is_rect_visible(r) { continue; }
                    let name = h.path.rsplit('\\').next().unwrap_or(&h.path).to_string();
                    let kc = self.kmap.of(name.as_bytes()) as usize;
                    let hov = ui.rect_contains_pointer(r);
                    let p = ui.painter().clone();
                    if self.ai.sel == Some(*idx) { p.rect_filled(r, 0.0, selbg()); } else if hov { p.rect_filled(r, 0.0, hovbg()); }
                    // picture, or a tile in the colour of the kind
                    let t = egui::Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 8.0 * k), vec2(88.0 * k, 68.0 * k));
                    let tex = if ev_ai::index::kind_of(&name).map(|x| x.0) == Some(0) { self.thumb(ctx, &h.path) } else { None };
                    if let Some(x) = tex {
                        let (tw, th) = (x.size()[0] as f32, x.size()[1] as f32);
                        let want = t.width() / t.height();
                        let (u, v) = if tw / th > want { ((1.0 - want * th / tw) / 2.0, 0.0) } else { (0.0, (1.0 - tw / want / th) / 2.0) };
                        egui::Image::new((x.id(), t.size())).uv(egui::Rect::from_min_max(pos2(u, v), pos2(1.0 - u, 1.0 - v))).corner_radius(8).paint_at(ui, t);
                    } else {
                        p.rect_filled(t, 8.0, kind_tint(kc));
                        let e: String = name.rsplit_once('.').map(|x| x.1.to_uppercase()).unwrap_or_default().chars().take(5).collect();
                        p.text(t.center(), Align2::CENTER_CENTER, e, f(14.0), txt());
                    }
                    p.rect_filled(egui::Rect::from_min_size(pos2(r.left() + 5.0, t.top() + 6.0), vec2(4.0, t.height() - 12.0)), 2.0, kind_color(kc));
                    let x = t.right() + 14.0;
                    let right = r.right() - 16.0;
                    let one = |s: &str, fo: FontId, c: Color32, w: f32, rows: usize| { let mut j = egui::text::LayoutJob::simple(s.into(), fo, c, w.max(20.0)); j.wrap.max_rows = rows; j.wrap.break_anywhere = rows == 1; p.layout_job(j) };
                    let info = format!("{}   {}", human(h.size), &fmt_local(h.mtime, self.tz).get(..10).unwrap_or(""));
                    let ig = one(&info, f(12.0), mut_(), 260.0, 1);
                    let iw = ig.size().x;
                    if !hov { p.galley(pos2(right - iw, t.top() + 2.0), ig, mut_()); }
                    let ng = one(&name, FontId::new(14.5 * fscale(), FontFamily::Name("sb".into())), txt(), right - x - iw.max(250.0 * k) - 90.0, 1);
                    let nw = ng.size().x;
                    p.galley(pos2(x, t.top()), ng, txt());
                    if let Some(pl) = place(h) {
                        let g = one(&pl, f(12.0), txt(), 120.0, 1);
                        let b = egui::Rect::from_min_size(pos2(x + nw + 10.0, t.top()), g.size() + vec2(14.0, 4.0));
                        p.rect_filled(b, 7.0, kind_tint(kc));
                        p.galley(b.min + vec2(7.0, 2.0), g, txt());
                    }
                    let folder = h.path.strip_suffix(&name).unwrap_or("").trim_end_matches('\\');
                    p.galley(pos2(x, t.top() + 21.0 * k), one(folder, f(12.0), mut_(), right - x, 1), mut_());
                    if !h.text.is_empty() { p.galley(pos2(x, t.top() + 38.0 * k), one(&h.text, f(12.5), txt(), right - x, 2), txt()); }
                    if resp.clicked() { self.ai.sel = Some(*idx); }
                    if resp.double_clicked() { open = Some((h.path.clone(), 0)); }
                    if hov {
                        let mut bx = right;
                        for (a, tx) in [(2u8, tr("复制路径", "Copy path")), (1, tr("打开所在文件夹", "Show in folder")), (0, tr("打开", "Open"))] {
                            let g = p.layout_no_wrap(tx.into(), f(12.5), txt());
                            let b = egui::Rect::from_min_size(pos2(bx - g.size().x - 18.0, t.top() - 3.0), g.size() + vec2(18.0, 8.0));
                            let br = ui.interact(b, egui::Id::new(("aib", idx, a)), egui::Sense::click());
                            p.rect(b, 6.0, if br.hovered() { selbg() } else { bg() }, Stroke::new(1.0, lin()), egui::StrokeKind::Inside);
                            p.galley(b.min + vec2(9.0, 4.0), g, txt());
                            if br.clicked() { open = Some((h.path.clone(), a)); }
                            bx = b.left() - 6.0;
                        }
                    }
                }
                ui.add_space(12.0);
            });
        });
        if let Some((p, a)) = open {
            match a {
                2 => { ctx.copy_text(p); self.toast(tr("已复制路径", "Copied the path")); }
                1 => { use std::os::windows::process::CommandExt; let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{p}\"")).spawn(); }
                _ => { let _ = std::process::Command::new("explorer.exe").arg(&p).spawn(); }
            }
        }
    }

    // ---------------------------------------------------------------- download choice (prompt and settings)
    fn ai_offer(&mut self, ui: &mut Ui) {
        if let Some(j) = self.ai.job.clone() {
            let total = dl::total_bytes(self.ai.full);
            let done = j.done.load(Ordering::Relaxed);
            ui.label(egui::RichText::new(format!("{}   {} {} {}", j.note.lock().unwrap(), mb(done), tr("/", "of"), mb(total))).color(txt()));
            ui.add_space(4.0);
            bar(ui, done as f32 / total as f32, ui.available_width().min(520.0));
            ui.add_space(4.0);
            ui.label(egui::RichText::new(tr("下载期间可关闭此窗口并继续使用软件。", "You can close this window and keep using the app while it downloads.")).color(mut_()).size(12.5));
            return;
        }
        for (full, t, d) in [
            (true, tr("文档、图片、音频和视频", "Documents, pictures, audio and video"), tr("可通过画面内容查找照片；音频和视频可在“选项”中开启。", "Finds photos by what they show. Audio and video can be turned on in Options.")),
            (false, tr("仅文档", "Documents only"), tr("体积更小。图片和扫描件仍可通过其中的文字被搜到。", "Smaller. Pictures and scans are still found by the words in them.")),
        ] {
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.ai.full, full, egui::RichText::new(t).strong());
                let dl_txt = if is_zh() { format!("需下载 {}", mb(dl::missing_bytes(full))) } else { format!("{} download", mb(dl::missing_bytes(full))) };
                ui.label(egui::RichText::new(dl_txt).color(mut_()));
            });
            ui.horizontal(|ui| { ui.add_space(26.0); ui.add(egui::Label::new(egui::RichText::new(d).color(mut_()).size(13.0)).wrap()); });
            ui.add_space(4.0);
        }
        if let Some(e) = &self.ai.err { ui.add(egui::Label::new(egui::RichText::new(e).color(kind_color(7))).wrap()); }
    }
    pub(super) fn ai_prompt(&mut self, ctx: &egui::Context) {
        if !self.ai.prompt { return; }
        let (mut go, mut later, mut cancel) = (false, false, false);
        let closed = modal_window(ctx, tr("使用 AI 搜索文件内容？", "Search inside your files with AI?"), 540.0, |ui| {
            ui.add(egui::Label::new(tr("用自己的话描述文件内容（例如“猫的照片”或“关于宠物的合同”），即使忘了文件名也能找到。", "Describe a file in your own words, for example \u{201c}photo of a cat\u{201d} or \u{201c}contract about pets\u{201d}, and find it even if you forgot its name.")).wrap());
            ui.add_space(6.0);
            ui.add(egui::Label::new(egui::RichText::new(tr("此功能为可选项，需要一次性下载模型。下载后完全在本地运行，您的文件和搜索内容不会上传到任何地方。", "This is optional and needs a one-time download. Everything then runs on this PC: your files and searches are not sent anywhere.")).color(mut_())).wrap());
            ui.add_space(12.0);
            self.ai_offer(ui);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tr("您也可以稍后在“选项 > AI 搜索”中启用。", "You can also do this later in Options > AI search.")).color(mut_()).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.ai.job.is_some() {
                        if primary(ui, tr("关闭", "Close")) { later = true; }
                        if secondary(ui, tr("停止", "Stop")) { cancel = true; }
                    } else {
                        if primary(ui, tr("下载", "Download")) { go = true; }
                        if secondary(ui, tr("暂不", "Not now")) { later = true; }
                    }
                });
            });
        });
        if go { self.ai_download(self.ai.full); }
        if cancel { if let Some(j) = &self.ai.job { j.cancel.store(true, Ordering::Relaxed); } }
        if closed || later { self.ai.prompt = false; }
    }
    pub(super) fn ai_page(&mut self, ui: &mut Ui) {
        ui.label(egui::RichText::new(tr("AI 搜索", "AI search")).strong());
        ui.add(egui::Label::new(egui::RichText::new(tr("根据画面或文字内容查找文件。完全在本地运行，文件和搜索记录不会上传到任何地方。", "Finds files by what they show or say. It runs only on this PC; files and searches are not sent anywhere.")).color(mut_())).wrap());
        ui.add_space(8.0);
        if !self.ai.installed || self.ai.job.is_some() {
            self.ai_offer(ui);
            ui.add_space(8.0);
            if self.ai.job.is_some() {
                if secondary(ui, tr("停止", "Stop")) { if let Some(j) = &self.ai.job { j.cancel.store(true, Ordering::Relaxed); } }
            } else if primary(ui, tr("下载", "Download")) { self.ai_download(self.ai.full); }
            return;
        }
        let mut ch = false;
        ch |= ui.checkbox(&mut self.ai.cfg.enabled, tr("启用 AI 搜索（搜索框中的 AI 按钮）", "Use AI search (the AI button in the search box)")).changed();
        if ch && !self.ai.cfg.enabled { self.ai.on = false; self.ai.to = None; ev_ai::index::stop(); }
        ui.add_enabled_ui(self.ai.cfg.enabled, |ui| {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tr("要读取的文件夹", "Folders to read")).strong());
            let mut rm = None;
            egui::ScrollArea::vertical().max_height(104.0).id_salt("aif").show(ui, |ui| {
                for (i, d) in self.ai.cfg.folders.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(egui::RichText::new("\u{2715}").color(mut_())).frame(false)).on_hover_text(tr("从列表中移除（不会删除您的文件）", "Remove from the list (your files stay)")).clicked() { rm = Some(i); }
                        ui.add(egui::Label::new(d).truncate());
                    });
                }
            });
            if let Some(i) = rm { self.ai.cfg.folders.remove(i); ch = true; }
            if ui.button(tr("添加文件夹...", "Add folder...")).clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                    let p = p.display().to_string();
                    if !self.ai.cfg.folders.contains(&p) { self.ai.cfg.folders.push(p); ch = true; }
                }
            }
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tr("读取范围", "What to read")).strong());
            ui.horizontal(|ui| {
                ch |= ui.checkbox(&mut self.ai.cfg.kinds[1], tr("文档", "Documents")).changed();
                ch |= ui.checkbox(&mut self.ai.cfg.kinds[0], if self.ai.media { tr("图片", "Pictures") } else { tr("图片中的文字", "Words in pictures") }).changed();
                ui.add_enabled_ui(self.ai.media, |ui| {
                    ch |= ui.checkbox(&mut self.ai.cfg.kinds[2], tr("音频（较慢）", "Audio (slow)")).changed();
                    ch |= ui.checkbox(&mut self.ai.cfg.kinds[3], tr("视频（较慢）", "Video (slow)")).changed();
                });
            });
            if !self.ai.media {
                ui.horizontal(|ui| {
                    if ui.button(format!("{} ({})", tr("添加图片、音频和视频搜索", "Add picture, audio and video search"), mb(dl::missing_bytes(true)))).clicked() { self.ai.full = true; self.ai_download(true); }
                });
            }
            ui.add(egui::Label::new(egui::RichText::new(tr("不读取：仅在线云端文件、隐藏文件、程序和源码目录，以及文件名疑似包含密码或密钥的文件。", "Not read: online-only cloud files, hidden files, program and source code folders, and files whose names suggest passwords or keys.")).color(mut_()).size(12.5)).wrap());
        });
        ui.add_space(8.0);
        ui.separator();
        let s = self.ai.st.clone();
        let busy = s.running && matches!(s.state.as_str(), "looking" | "reading" | "paused");
        ui.add(egui::Label::new(self.ai_status_text()).wrap());
        if busy && s.total > 0 { bar(ui, s.done as f32 / s.total as f32, 420.0); }
        if s.files > 0 {
            let dev = if s.device.is_empty() { String::new() } else { format!("   |   {} {}", tr("运行于", "runs on the"), s.device) };
            let summary = if is_zh() {
                format!("{} 张图片，{} 份文档，{} 个音频，{} 个视频{}", s.kinds[0], s.kinds[1], s.kinds[2], s.kinds[3], dev)
            } else {
                format!("{} pictures, {} documents, {} audio, {} video{}", s.kinds[0], s.kinds[1], s.kinds[2], s.kinds[3], dev)
            };
            ui.label(egui::RichText::new(summary).color(mut_()).size(12.5));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if busy { if ui.button(tr("停止读取", "Stop reading")).clicked() { ev_ai::index::stop(); } }
            else if ui.add_enabled(self.ai.cfg.enabled, egui::Button::new(tr("立即读取新文件", "Read new files now"))).clicked() { self.ai_save(); start_index(); self.ai.checked = None; }
            if self.ai.sure {
                ui.label(tr("确定删除模型和 AI 索引？您的个人文件将保留。", "Delete the model and the AI index? Your own files stay."));
                if ui.button(tr("删除", "Delete")).clicked() { self.ai.sure = false; self.ai_remove(); }
                if ui.button(tr("保留", "Keep")).clicked() { self.ai.sure = false; }
            } else if ui.button(tr("移除 AI 搜索...", "Remove AI search...")).clicked() { self.ai.sure = true; }
        });
        if ch {
            self.ai_save();
            // a running helper has the old choice; the next one starts with the new
            if self.ai.cfg.enabled {
                std::thread::spawn(|| {
                    ev_ai::index::stop();
                    for _ in 0..100 { if !ev_ai::index::running() { break; } std::thread::sleep(std::time::Duration::from_millis(200)); }
                    start_index();
                });
            }
        }
    }
    fn ai_remove(&mut self) {
        self.ai.on = false;
        self.ai.to = None;
        self.ai.from = None;
        self.ai.cfg.enabled = false;
        self.ai.hits.clear();
        self.ai_save();
        ev_ai::index::stop();
        for _ in 0..50 { if !ev_ai::index::running() { break; } std::thread::sleep(std::time::Duration::from_millis(100)); }
        let mut r = dl::remove();
        for _ in 0..10 { if r.is_ok() { break; } std::thread::sleep(std::time::Duration::from_millis(200)); r = dl::remove(); }
        self.ai.installed = dl::installed();
        self.ai.media = dl::has_media();
        self.ai.st = Default::default();
        match r { Ok(()) => self.toast(tr("已移除 AI 搜索", "AI search was removed")), Err(e) => self.toast(&e) }
    }
}
