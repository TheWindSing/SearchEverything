use crate::daemon::{cloud_path, local_path, mounted_path};
use crate::settings::{Settings, ThemeMode};
use crate::tray;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontFamily, FontId, Key, Modifiers, Stroke, Ui};
use ev_index::{Index, Opts, DIR, SIZE_UNKNOWN};
use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{channel, Receiver, Sender};
#[cfg(windows)]
mod ai_view;
#[cfg(not(windows))]
#[path = "ui/ai_none.rs"]
mod ai_view;
mod dash;
mod update_view;
mod dialogs;
mod features;
use ai_view::*;
use dash::*;
use dialogs::*;
use features::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime};

static DARK: AtomicBool = AtomicBool::new(false);
static FONT_PCT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);
/// Text scale chosen in View > Text Size (1.0 = normal). Applies to the list, headers, details, menus and dialogs.
fn fscale() -> f32 { FONT_PCT.load(Ordering::Relaxed) as f32 / 100.0 }
fn dk() -> bool { DARK.load(Ordering::Relaxed) }
fn pick(l: (u8, u8, u8), d: (u8, u8, u8)) -> Color32 { let c = if dk() { d } else { l }; Color32::from_rgb(c.0, c.1, c.2) }
fn acc() -> Color32 { pick((37, 99, 235), (110, 160, 255)) }
fn lin() -> Color32 { pick((229, 231, 235), (52, 56, 64)) }
fn pane() -> Color32 { pick((247, 248, 250), (35, 38, 43)) }
fn txt() -> Color32 { pick((31, 35, 40), (230, 232, 235)) }
fn mut_() -> Color32 { pick((107, 114, 128), (154, 161, 171)) }
fn selbg() -> Color32 { pick((219, 234, 254), (31, 58, 102)) }
fn hovbg() -> Color32 { pick((243, 244, 246), (42, 46, 53)) }
fn bg() -> Color32 { pick((255, 255, 255), (27, 29, 33)) }
fn chipbg() -> Color32 { pick((238, 241, 245), (43, 47, 54)) }
fn on_acc() -> Color32 { if dk() { Color32::from_rgb(10, 20, 45) } else { Color32::WHITE } }
fn markbg() -> Color32 { pick((254, 240, 138), (110, 90, 0)) }
fn src_color(i: u8) -> Color32 { match i { 1 => Color32::from_rgb(26, 115, 232), 2 => Color32::from_rgb(0, 120, 212), 3 => Color32::from_rgb(0, 97, 255), _ => Color32::from_rgb(107, 114, 128) } }


const COLS: [&str; 5] = ["Name", "Path", "Size", "Date Modified", "Source"];

pub fn message(text: &str) { crate::plat::message(text) }
fn open_url(u: &str) { crate::plat::open_url(u) }

const FILTERS: [(&str, &str); 10] = [
    ("Everything", ""),
    ("Audio", "ext:aac;ac3;aif;aifc;aiff;au;cda;dts;fla;flac;it;m1a;m2a;m3u;m4a;mid;midi;mka;mod;mp2;mp3;mpa;ogg;ra;rmi;snd;spc;umx;voc;wav;wma;xm"),
    ("Compressed", "ext:7z;ace;arj;bz2;cab;gz;gzip;jar;r00;r01;r02;r03;r04;rar;tar;tgz;z;zip"),
    ("Document", "ext:c;cc;chm;cpp;csv;cxx;doc;docm;docx;dot;dotm;dotx;h;hpp;htm;html;hxx;ini;java;lua;mht;mhtml;ods;odt;odp;pdf;potx;potm;ppam;ppsm;ppsx;pps;ppt;pptm;pptx;rtf;sldm;sldx;thmx;txt;vsd;vsdm;vsdx;vst;vstm;vstx;wbk;wps;wri;xlam;xls;xlsb;xlsm;xlsx;xltm;xltx;xml"),
    ("Executable", os!("ext:bat;cmd;exe;msi;scr", "ext:app;command;dmg;pkg;sh;exe;msi")),
    ("Folder", "dir:"),
    ("Picture", "ext:ani;bmp;gif;ico;jpe;jpeg;jpg;pcx;png;psd;tga;tif;tiff;webp;wmf"),
    ("Video", "ext:3g2;3gp;3gp2;3gpp;amr;asf;avi;bdmv;bik;d2v;divx;drc;dsa;dsm;dss;dsv;evo;f4v;flc;fli;flic;flv;hdmov;ifo;ivf;m1v;m2p;m2t;m2ts;m2v;m4b;m4p;m4v;mkv;mp2v;mp4;mpe;mpeg;mpg;mpls;mpv2;mpv4;mov;mts;ogm;ogv;pss;pva;qt;ram;ratdvd;rm;rmm;rmvb;roq;rpm;smil;smk;swf;tp;tpr;ts;vob;vp6;webm;wm;wmp;wmv"),
    ("Cloud drives", "cloud:"),
    (os!("This PC only", "This Mac only"), "local:"),
];

struct Src {
    ix: Index,
    order: Vec<u32>,
    mtime: Option<SystemTime>,
    path: std::path::PathBuf,
    loading: bool,
}
impl Src {
    fn new(path: std::path::PathBuf) -> Src {
        Src { ix: Index::default(), order: vec![], mtime: None, path, loading: false }
    }
}

enum Msg {
    Log(String),
    Loaded(usize, Box<Index>, Vec<u32>, Option<SystemTime>),
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    General,
    Search,
    View,
    Indexes,
    Cloud,
    Ai,
}
#[derive(Clone, Copy, PartialEq)]
enum Help {
    Syntax,
    Regex,
    About,
}

/// AI search is available in this build.
const AI: bool = cfg!(windows);

enum Act {
    NewWindow,
    Export,
    #[cfg(windows)]
    RunAdmin,
    Hide,
    Exit,
    CopyFull,
    CopyPath,
    CopyName,
    CopyLink,
    SelectAll,
    Invert,
    Options(Tab),
    Dupes,
    SyncCloud,
    Rebuild,
    Refresh,
    Rescan,
    Bookmark(usize),
    AddBookmark,
    Organize,
    Filter(usize),
    Help(Help),
    Sort(u8),
    SortDir(bool),
    WinSize(f32, f32),
    Zoom(f32),
    Font(i32),
    FullScreen,
    Recent,
    Open(bool),
    Toggled,
    Theme(ThemeMode),
    NewTab,
    CloseTab(usize),
    SwitchTab(usize),
    Compare,
    Dashboard,
    AiToggle,
    CheckUpdate,
    Update,
    Details,
    Props,
    Shortcuts,
    OpenWeb,
}

struct App {
    srcs: [Src; 3],
    scan: crate::daemon::Status,
    settings: Settings,
    query: String,
    last_key: String,
    filter: usize,
    hits: Hits,
    special: Option<Hits>,
    took_ms: f64,
    sel: BTreeSet<usize>,
    anchor: usize,
    scroll_to: Option<usize>,
    scroll_off: f32,
    view_h: f32,
    last_check: Instant,
    last_theme_check: Instant,
    meta: HashMap<(u8, u32), (u64, i64)>,
    textures: HashMap<String, Option<egui::TextureHandle>>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    log: Vec<String>,
    sort: (u8, bool),
    options: Option<Tab>,
    help: Option<Help>,
    bm_add: Option<String>,
    bm_org: bool,
    cloud_edit: [(String, String); 3],
    fullscreen: bool,
    tz: i64,
    shot: Option<String>,
    frames: u32,
    focus_search: bool,
    toasts: Vec<(String, Instant)>,
    confirm: Option<Confirm>,
    props: Option<(u8, u32)>,
    shortcuts: bool,
    welcome: bool,
    logo: Option<egui::TextureHandle>,
    enter: bool,
    bm_focus: bool,
    tabs: Vec<(String, usize)>,
    cur_tab: usize,
    tabs_saved: Instant,
    cjob: Option<CJob>,
    cmp: Option<Cmp>,
    cmp_rx: Option<Receiver<Cmp>>,
    was_focused: bool,
    hidden: bool,
    hidden_since: Instant,
    unloaded: bool,
    select_all: bool,
    fuzzy: bool,
    ctx_clone: Option<egui::Context>,
    dash: Dash,
    ai: Ai,
    up: crate::update::Handle,
    up_asked: bool,
    up_timer: Instant,
    kmap: ev_index::KindMap,
    dash_q: String,
}
#[derive(Clone, Copy, PartialEq)]
enum Confirm { Rebuild, Exit }


fn f(s: f32) -> FontId {
    FontId::new(s * fscale(), FontFamily::Proportional)
}

fn resolve_dark(mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::System => crate::plat::system_dark(),
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    }
}

fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::empty();
    let fam = crate::plat::load_fonts(&mut fonts);
    let mut semi = fam.clone();
    if fonts.font_data.contains_key("sbf") { semi.insert(0, "sbf".into()); }
    fonts.families.insert(FontFamily::Name("sb".into()), semi);
    fonts.families.insert(FontFamily::Proportional, fam.clone());
    fonts.families.insert(FontFamily::Monospace, fam);
    ctx.set_fonts(fonts);
    apply_theme(ctx);
}

fn apply_theme(ctx: &egui::Context) {
    ctx.set_theme(if dk() { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
    let mut v = if dk() { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = bg();
    v.window_fill = bg();
    v.extreme_bg_color = bg();
    v.faint_bg_color = pane();
    v.override_text_color = Some(txt());
    v.selection.bg_fill = selbg();
    v.selection.stroke = Stroke::new(1.0, acc());
    v.menu_corner_radius = 8.into();
    v.window_corner_radius = 12.into();
    v.window_stroke = Stroke::new(1.0, lin());
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if dk() { 150 } else { 55 }) };
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(if dk() { 130 } else { 45 }) };
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, lin());
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.fg_stroke = Stroke::new(1.5, txt());
    }
    v.widgets.hovered.bg_fill = hovbg();
    v.widgets.hovered.weak_bg_fill = hovbg();
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, acc());
    v.widgets.active.bg_fill = selbg();
    v.widgets.active.weak_bg_fill = selbg();
    v.widgets.inactive.weak_bg_fill = chipbg();
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, lin());
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.corner_radius = 6.into();
    }
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 5.0);
        s.spacing.button_padding = vec2(10.0, 4.0);
        let k = fscale();
        s.spacing.interact_size.y = 26.0 * k.max(1.0);
        for (ts, fid) in s.text_styles.iter_mut() {
            fid.size = match ts { egui::TextStyle::Heading => 20.0, egui::TextStyle::Small => 11.0, _ => 14.0 } * k;
        }
    });
}

fn set_startup(on: bool) { crate::plat::set_startup(on) }

fn tz_offset() -> i64 { crate::plat::tz_offset() }
fn fmt_local(t: i64, off: i64) -> String {
    if t <= 0 {
        return String::new();
    }
    let s = ev_index::fmt_date(t + off); // "YYYY-MM-DD HH:MM"
    let (d, hm) = s.split_once(' ').unwrap_or(("", ""));
    let p: Vec<&str> = d.split('-').collect();
    let (h, m) = hm.split_once(':').unwrap_or(("0", "0"));
    let h: u32 = h.parse().unwrap_or(0);
    let (h12, ap) = (if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" });
    let n = |i: usize| p.get(i).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
    format!("{}/{}/{} {}:{} {}", n(1), n(2), p.first().unwrap_or(&""), h12, m, ap)
}
fn merge_sorted(srcs: &[Src; 3], a: Vec<u32>, b: Vec<u32>) -> Vec<u32> {
    if a.is_empty() { return b; }
    if b.is_empty() { return a; }
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let take_a = if i >= a.len() { false } else if j >= b.len() { true } else {
            { let (x, y) = (upk(a[i]), upk(b[j])); srcs[x.0 as usize].ix.cmp_lname(x.1, &srcs[y.0 as usize].ix, y.1) != std::cmp::Ordering::Greater }
        };
        if take_a { out.push(a[i]); i += 1 } else { out.push(b[j]); j += 1 }
    }
    out
}
fn now_secs() -> i64 {
    SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
fn dur(s: i64) -> String {
    if s < 60 { format!("{s} s") } else { format!("{} min {} s", s / 60, s % 60) }
}
fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            o.push(',');
        }
        o.push(c);
    }
    o
}
fn human(n: u64) -> String {
    if n < 1024 {
        return format!("{n} bytes");
    }
    let u = ["KB", "MB", "GB", "TB"];
    let mut v = n as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < 3 {
        v /= 1024.0;
        i += 1;
    }
    format!("{} {}", if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }, u[i])
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> App {
        let (tx, rx) = channel();
        let settings = Settings::load();
        DARK.store(resolve_dark(settings.theme), Ordering::Relaxed);
        FONT_PCT.store(settings.font_pct, Ordering::Relaxed);
        setup(&cc.egui_ctx);
        cc.egui_ctx.set_zoom_factor(settings.zoom);
        let mut a = App {
            srcs: [Src::new(local_path()), Src::new(mounted_path()), Src::new(cloud_path())],
            scan: Default::default(),
            settings,
            query: String::new(),
            last_key: "\u{0}".into(),
            filter: 0,
            hits: Hits::default(),
            special: None,
            took_ms: 0.0,
            sel: BTreeSet::new(),
            anchor: 0,
            scroll_to: None,
            scroll_off: 0.0,
            view_h: 400.0,
            last_check: Instant::now() - std::time::Duration::from_secs(10),
            last_theme_check: Instant::now(),
            meta: HashMap::new(),
            textures: HashMap::new(),
            tx,
            rx,
            log: vec![],
            sort: (0, true),
            options: None,
            help: None,
            bm_add: None,
            bm_org: false,
            cloud_edit: Default::default(),
            fullscreen: false,
            tz: tz_offset(),
            shot: None,
            frames: 0,
            focus_search: true,
            toasts: vec![],
            confirm: None,
            props: None,
            shortcuts: false,
            welcome: false,
            logo: None,
            enter: false,
            bm_focus: true,
            tabs: vec![(String::new(), 0)],
            cur_tab: 0,
            tabs_saved: Instant::now(),
            cjob: None,
            cmp: None,
            cmp_rx: None,
            was_focused: true,
            hidden: false,
            hidden_since: Instant::now(),
            unloaded: false,
            select_all: false,
            fuzzy: false,
            ctx_clone: Some(cc.egui_ctx.clone()),
            dash: Dash::default(),
            ai: Ai::default(),
            up: Default::default(),
            up_asked: false,
            up_timer: Instant::now(),
            kmap: Default::default(),
            dash_q: String::new(),
        };
        Index::clean_cache(&ev_cloud::data_dir().join("cache"));
        if !a.settings.tabs.is_empty() {
            a.tabs = a.settings.tabs.iter().map(|q| (q.clone(), 0)).collect();
            a.cur_tab = a.settings.tab_cur.min(a.tabs.len() - 1);
            a.query = a.tabs[a.cur_tab].0.clone();
        }
        if a.settings.show_tray && std::env::args().any(|x| x == "--background") { a.hidden = true; a.unloaded = true; }
        let testing = std::env::args().any(|x| x == "--shot") || std::env::var_os("EV_TEST").is_some();
        if !testing { keep_fresh(); }
        if !a.settings.welcomed && !testing {
            a.settings.startup = true;
            set_startup(true);
        }
        DARK.store(resolve_dark(a.settings.theme), Ordering::Relaxed);
        apply_theme(&cc.egui_ctx);
        a.welcome = !a.settings.welcomed;
        a.settings.show_filter = true;
        if let Ok(q) = std::env::var("EV_TEST_QUERY") {
            a.query = q;
        }
        if let Ok(t) = std::env::var("EV_TEST") {
            for k in t.split(',') {
                match k {
                    "dark" => { a.settings.theme = ThemeMode::Dark; DARK.store(true, Ordering::Relaxed); apply_theme(&cc.egui_ctx); }
                    "nowelcome" => a.welcome = false,
                    "dash" => { a.welcome = false; a.dash.on = true; a.dash_q = a.query.clone(); }
                    "ai" => { a.welcome = false; a.ai.on = true; }
                    "aiprompt" => { a.welcome = false; a.ai.prompt = true; }
                    "update" => { let mut u = a.up.lock().unwrap(); u.release = Some(crate::update::Release::sample()); u.state = crate::update::State::Available; }
                    "general" => { a.welcome = false; a.options = Some(Tab::General); }
                    "aioptions" => { a.welcome = false; a.options = Some(Tab::Ai); }
                    "aigo" => { a.welcome = false; a.options = Some(Tab::Ai); a.ai_download(true); }
                    "about" => { a.welcome = false; a.help = Some(Help::About) }
                    "syntax" => { a.welcome = false; a.help = Some(Help::Syntax) }
                    "shortcuts" => { a.welcome = false; a.shortcuts = true }
                    "organize" => { a.welcome = false; a.bm_org = true }
                    "rebuild" => { a.welcome = false; a.confirm = Some(Confirm::Rebuild) }
                    "options" => { a.welcome = false; a.options = Some(Tab::Indexes) }
                    _ => {}
                }
            }
        }
        a
    }
    fn opts(&self) -> Opts {
        Opts { case: self.settings.case, word: self.settings.word, path: self.settings.path, regex: self.settings.regex }
    }

    fn poll_sources(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Log(l) => self.log.push(l),
                Msg::Loaded(i, ix, order, mt) => {
                    let s = &mut self.srcs[i];
                    s.ix = *ix;
                    s.order = order;
                    s.mtime = mt;
                    s.loading = false;
                    self.unloaded = false;
                    self.meta.clear();
                    self.last_key = "\u{0}".into();
                    crate::daemon::trim_memory();
                }
            }
        }
        if self.last_check.elapsed().as_secs() >= 2 {
            self.last_check = Instant::now();
            self.scan = crate::daemon::read_status();
            for i in 0..3 {
                let s = &mut self.srcs[i];
                let m = std::fs::metadata(&s.path).and_then(|m| m.modified()).ok();
                if m.is_some() && m != s.mtime && !s.loading && !self.hidden {
                    s.loading = true;
                    let (tx, path) = (self.tx.clone(), s.path.clone());
                    std::thread::spawn(move || {
                        if let Ok(ix) = Index::open(&path, &ev_cloud::data_dir().join("cache")) {
                            let o = ix.name_order();
                            let _ = tx.send(Msg::Loaded(i, Box::new(ix), o, m));
                        }
                    });
                }
            }
        }
    }

    fn key(&self) -> String {
        format!("{}\u{1}{}\u{1}{:?}", self.query, self.filter, self.opts())
    }

    fn run_search(&mut self) {
        let t = Instant::now();
        let o = self.opts();
        let (rest, cterm) = split_content(&self.query);
        let full = format!("{} {}", FILTERS[self.filter].1, rest);
        let mut lists: Vec<Vec<u32>> = Vec::new();
        for (si, s) in self.srcs.iter().enumerate() {
            let ord = if s.order.len() == s.ix.entries.len() { Some(&s.order[..]) } else { None };
            lists.push(s.ix.search_ordered(&full, o, usize::MAX, ord).into_iter().map(|id| pk((si as u8, id))).collect());
        }
        let mut out: Vec<u32> = Vec::new();
        for l in lists { out = merge_sorted(&self.srcs, out, l); }
        self.hits = Hits(out);
        self.cjob = None;
        self.fuzzy = false;
        if let Some(t) = cterm {
            let cands: Vec<((u8, u32), String)> = self.hits.iter().filter(|h| h.0 != 2 && self.srcs[h.0 as usize].ix.entries[h.1 as usize].flags & (DIR | ev_index::ONLINE) == 0).map(|h| (h, self.srcs[h.0 as usize].ix.path(h.1))).filter(|(_, p)| !p.contains(os!(os!("\\Google Drive\\", "\\My Drive\\"), "/My Drive/")) && !p.contains(os!("\\Shared drives\\", "/Shared drives/")) && !p.contains("\\My Drive\\")).take(40_000).collect();
            self.cjob = Some(start_content(cands, t, self.ctx_clone.clone().expect("ctx")));
            self.hits.clear();
        } else if self.hits.is_empty() && fuzzy_ok(&self.query) {
            self.hits = Hits::from_vec(fuzzy_hits(&self.srcs, &self.query));
            if !self.hits.is_empty() {
                self.fuzzy = true;
                self.toast("No exact matches - showing similar names");
            }
        }
        self.special = None;
        self.apply_sort();
        self.took_ms = t.elapsed().as_secs_f64() * 1000.0;
        self.last_key = self.key();
        self.sel.clear();
    }
    fn apply_sort(&mut self) {
        let (col, asc) = self.sort;
        let srcs = &self.srcs;
        if col != 0 && self.hits.len() <= 500_000 {
            let key = |h: &(u8, u32)| {
                let ix = &srcs[h.0 as usize].ix;
                let e = &ix.entries[h.1 as usize];
                (ix.path(h.1).to_lowercase(), e.size(), e.mtime(), h.0)
            };
            self.hits.sort_by(|a, b| {
                let (ka, kb) = (key(a), key(b));
                match col {
                    1 => ka.0.cmp(&kb.0),
                    2 => ka.1.cmp(&kb.1),
                    3 => ka.2.cmp(&kb.2),
                    _ => ka.3.cmp(&kb.3),
                }
            });
        }
        if !asc {
            self.hits.reverse();
        }
    }

    fn rows(&self) -> &Hits {
        self.special.as_ref().unwrap_or(&self.hits)
    }

    fn info(&mut self, h: (u8, u32)) -> (String, String, u64, i64, bool, u8) {
        let ix = &self.srcs[h.0 as usize].ix;
        let e = ix.entries[h.1 as usize];
        let (mut size, mut mt) = (e.size(), e.mtime());
        let path = ix.path(h.1);
        if e.flags & SIZE_UNKNOWN != 0 {
            if let Some(m) = self.meta.get(&h) {
                size = m.0;
                mt = m.1;
            } else if let Ok(m) = std::fs::metadata(&path) {
                let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
                self.meta.insert(h, (m.len(), t));
                size = m.len();
                mt = t;
            }
        }
        let parent = ev_index::parent_of(&path).to_string();
        (ix.name(&e).to_string(), parent, size, mt, e.flags & DIR != 0, e.source)
    }
    fn full_path(&self, h: (u8, u32)) -> String {
        self.srcs[h.0 as usize].ix.path(h.1)
    }

    fn icon(&mut self, ctx: &egui::Context, name: &str, dir: bool, local: bool, path: &str) -> Option<egui::TextureHandle> {
        let ext = name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
        let per_file = local && matches!(ext.as_str(), "app" | "exe" | "ico" | "icns" | "lnk" | "dmg" | "pkg" | "prefpane");
        let key = if dir { "<dir>".to_string() } else if per_file { path.to_string() } else { format!(".{ext}") };
        if let Some(t) = self.textures.get(&key) {
            return t.clone();
        }
        let shell_name = if dir { "folder".to_string() } else if per_file { path.to_string() } else { format!("file.{ext}") };
        let tex = crate::icons::load(&shell_name, dir, per_file).map(|(n, rgba)| {
            ctx.load_texture(&key, egui::ColorImage::from_rgba_unmultiplied([n, n], &rgba), egui::TextureOptions::LINEAR)
        });
        self.textures.insert(key, tex.clone());
        tex
    }

    fn open_row(&self, h: (u8, u32), parent: bool) {
        let ix = &self.srcs[h.0 as usize].ix;
        if let Some(u) = ix.links.get(&h.1) {
            open_url(u);
            return;
        }
        let p = ix.path(h.1);
        if parent { crate::plat::reveal(&p); } else { crate::plat::open_path(&p); }
    }

    fn selected(&self) -> Vec<(u8, u32)> {
        let r = self.rows();
        self.sel.iter().filter_map(|i| r.get(*i)).collect()
    }

    fn names_of(&self, f: impl Fn(&Self, (u8, u32)) -> Option<String>) -> String {
        self.selected().into_iter().filter_map(|h| f(self, h)).collect::<Vec<_>>().join(if cfg!(windows) { "\r\n" } else { "\n" })
    }

    fn act(&mut self, ctx: &egui::Context, a: Act) {
        match a {
            Act::NewWindow => {
                if let Ok(e) = std::env::current_exe() {
                    let _ = std::process::Command::new(e).arg("--new").spawn();
                }
            }
            Act::Export => self.export(),
            #[cfg(windows)]
            Act::RunAdmin => {
                if let Ok(e) = std::env::current_exe() {
                    let _ = std::process::Command::new("powershell")
                        .args(["-NoProfile", "-Command", &format!("Start-Process -FilePath '{}' -Verb RunAs", e.display())])
                        .spawn();
                }
            }
            Act::Hide => self.hide(ctx),
            Act::Exit => {
                self.sync_tabs(true);
                tray::remove_icon();
                self.settings.save();
                std::process::exit(0);
            }
            Act::CopyFull => {
                let t = self.names_of(|s, h| Some(s.full_path(h)));
                ctx.copy_text(t);
                self.toast("Copied full path");
            }
            Act::CopyPath => {
                let t = self.names_of(|s, h| Some(ev_index::parent_of(&s.full_path(h)).to_string()));
                ctx.copy_text(t);
                self.toast("Copied path");
            }
            Act::CopyName => {
                let t = self.names_of(|s, h| {
                    let ix = &s.srcs[h.0 as usize].ix;
                    Some(ix.name(&ix.entries[h.1 as usize]).to_string())
                });
                ctx.copy_text(t);
                self.toast("Copied name");
            }
            Act::CopyLink => {
                let t = self.names_of(|s, h| s.srcs[h.0 as usize].ix.links.get(&h.1).cloned());
                let none = t.is_empty();
                ctx.copy_text(t);
                self.toast(if none { "No web link for this item" } else { "Copied web link" });
            }
            Act::SelectAll => {
                self.sel = (0..self.rows().len()).collect();
            }
            Act::Invert => {
                let n = self.rows().len();
                let old = std::mem::take(&mut self.sel);
                self.sel = (0..n).filter(|i| !old.contains(i)).collect();
            }
            Act::Options(t) => {
                self.options = Some(t);
                for (i, (k, _, _)) in ev_cloud::PROVIDERS.iter().enumerate() {
                    self.cloud_edit[i] = ev_cloud::get_client(k);
                }
            }
            Act::Dupes => {
                let mut out = Vec::new();
                for (si, s) in self.srcs.iter().enumerate() {
                    for g in s.ix.duplicates(1, 20000) {
                        for id in g {
                            out.push((si as u8, id));
                        }
                    }
                }
                self.special = Some(Hits::from_vec(out));
                self.sel.clear();
            }
            Act::SyncCloud => {
                self.toast("Syncing cloud drives...");
                let tx = self.tx.clone();
                let c = ctx.clone();
                std::thread::spawn(move || {
                    for l in crate::daemon::sync_cloud() {
                        let _ = tx.send(Msg::Log(l));
                    }
                    c.request_repaint();
                });
            }
            Act::Rescan => {
                std::fs::write(ev_cloud::data_dir().join("rescan.flag"), b"1").ok();
                self.scan.scanning = true;
                self.scan.started = 0;
                self.log.push("Re-scanning drives...".into());
                self.toast("Re-scanning drives...");
            }
            Act::Rebuild => {
                self.toast("Rebuilding the index...");
                std::fs::write(ev_cloud::data_dir().join("rebuild.flag"), b"1").ok();
                std::fs::write(ev_cloud::data_dir().join("rescan.flag"), b"1").ok();
                self.log.push("Index rebuild requested (done by the background indexer)".into());
            }
            Act::Refresh => {
                self.last_key = "\u{0}".into();
                self.last_check = Instant::now() - std::time::Duration::from_secs(10);
            }
            Act::Bookmark(i) => {
                if let Some((_, q)) = self.settings.bookmarks.get(i) {
                    self.query = q.clone();
                    self.filter = 0;
                }
            }
            Act::AddBookmark => {
                self.bm_add = Some(self.query.clone());
                self.bm_focus = true;
            }
            Act::Organize => self.bm_org = true,
            Act::Filter(i) => { self.filter = i; self.dash.on = false; }
            Act::Help(h) => self.help = Some(h),
            Act::Sort(c) => {
                self.sort.0 = c;
                self.last_key = "\u{0}".into();
            }
            Act::SortDir(asc) => {
                self.sort.1 = asc;
                self.last_key = "\u{0}".into();
            }
            Act::WinSize(w, h) => ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(w, h))),
            Act::Font(d) => {
                let p = if d == 0 { 100 } else { (self.settings.font_pct as i32 + d).clamp(60, 220) as u32 };
                self.settings.font_pct = p;
                FONT_PCT.store(p, Ordering::Relaxed);
                apply_theme(ctx);
                self.settings.save();
            }
            Act::Zoom(d) => {
                self.settings.zoom = if d == 0.0 { 1.0 } else { (self.settings.zoom + d).clamp(0.6, 2.5) };
                ctx.set_zoom_factor(self.settings.zoom);
                self.settings.save();
            }
            Act::FullScreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            }
            Act::Recent => {
                self.query = "dm:7days file:".into();
                self.filter = 0;
                self.sort = (3, false);
            }
            Act::Open(parent) => {
                for h in self.selected().into_iter().take(10) {
                    self.open_row(h, parent);
                }
            }
            Act::Theme(m) => {
                self.settings.theme = m;
                DARK.store(resolve_dark(m), Ordering::Relaxed);
                apply_theme(ctx);
                self.settings.save();
            }
            Act::NewTab => self.new_tab(),
            Act::CloseTab(i) => self.close_tab(i),
            Act::SwitchTab(i) => self.switch_tab(i),
            Act::Compare => self.start_compare(ctx),
            Act::CheckUpdate => { self.up_asked = true; self.settings.update_skip.clear(); let c = ctx.clone(); crate::update::start_check(&self.up, move || c.request_repaint()); }
            Act::Update => self.update_now(ctx),
            Act::AiToggle => if AI { self.ai_toggle() },
            Act::Dashboard => { self.dash.on = !self.dash.on; self.dash_q = self.query.clone(); }
            Act::Details => {
                self.settings.details = !self.settings.details;
                self.settings.save();
            }
            Act::Props => {
                self.props = self.selected().first().copied();
            }
            Act::Shortcuts => self.shortcuts = true,
            Act::OpenWeb => {
                for h in self.selected().into_iter().take(5) {
                    if let Some(u) = self.srcs[h.0 as usize].ix.links.get(&h.1) { open_url(u); }
                }
            }
            Act::Toggled => {
                self.settings.save();
                self.last_key = "\u{0}".into();
            }
        }
    }
    fn store_tab(&mut self) {
        let i = self.cur_tab.min(self.tabs.len() - 1);
        self.tabs[i] = (self.query.clone(), self.filter);
    }
    fn load_tab(&mut self) {
        self.query = self.tabs[self.cur_tab].0.clone();
        self.filter = self.tabs[self.cur_tab].1;
        self.focus_search = true;
        self.cjob = None;
    }
    fn switch_tab(&mut self, i: usize) {
        if i >= self.tabs.len() || i == self.cur_tab { return; }
        self.store_tab();
        self.cur_tab = i;
        self.load_tab();
    }
    fn new_tab(&mut self) {
        self.store_tab();
        self.tabs.push((String::new(), 0));
        self.cur_tab = self.tabs.len() - 1;
        self.load_tab();
    }
    fn close_tab(&mut self, i: usize) {
        if self.tabs.len() <= 1 || i >= self.tabs.len() { return; }
        self.store_tab();
        self.tabs.remove(i);
        if i < self.cur_tab { self.cur_tab -= 1; }
        self.cur_tab = self.cur_tab.min(self.tabs.len() - 1);
        self.load_tab();
    }
    fn sync_tabs(&mut self, force: bool) {
        self.store_tab();
        let q: Vec<String> = self.tabs.iter().map(|t| t.0.clone()).collect();
        if (q != self.settings.tabs || self.cur_tab != self.settings.tab_cur) && (force || self.tabs_saved.elapsed().as_secs() >= 3) {
            self.settings.tabs = q;
            self.settings.tab_cur = self.cur_tab;
            self.settings.save();
            self.tabs_saved = Instant::now();
        }
    }
    fn toast(&mut self, t: &str) {
        self.toasts.push((t.to_string(), Instant::now()));
    }
    fn any_dialog(&self) -> bool {
        self.cmp.is_some() || self.help.is_some() || self.bm_add.is_some() || self.bm_org || self.options.is_some() || self.confirm.is_some() || self.props.is_some() || self.shortcuts || self.welcome || self.ai.prompt
    }
    fn close_dialogs(&mut self) {
        self.cmp = None; self.help = None; self.bm_add = None; self.bm_org = false; self.options = None; self.confirm = None; self.props = None; self.shortcuts = false; self.ai.prompt = false;
        if self.welcome { self.welcome = false; self.settings.welcomed = true; self.settings.save(); }
    }
    fn hide(&mut self, ctx: &egui::Context) {
        self.sync_tabs(true);
        if self.settings.show_tray && self.settings.close_to_tray {
            self.settings.save();
            tray::hide_main();
            self.hidden = true;
            self.hidden_since = Instant::now();
            crate::daemon::trim_memory();
            if self.settings.free_min > 0 {
                let (c, secs) = (ctx.clone(), self.settings.free_min as u64 * 60 + 2);
                std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(secs)); c.request_repaint(); });
            }
        } else {
            self.act(ctx, Act::Exit);
        }
    }
    fn export(&self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name("results.csv").save_file() {
            let mut s = String::from("Name,Path,Size,Date Modified\r\n");
            for h in self.rows().iter().take(1_000_000) {
                let ix = &self.srcs[h.0 as usize].ix;
                let e = &ix.entries[h.1 as usize];
                let full = ix.path(h.1);
                let par = ev_index::parent_of(&full);
                s.push_str(&format!("\"{}\",\"{}\",{},{}\r\n", ix.name(e).replace('"', "\"\""), par.replace('"', "\"\""), e.size(), fmt_local(e.mtime(), self.tz)));
            }
            std::fs::write(p, s).ok();
        }
    }
}

// ------------------------------------------------------------------ menu helpers
fn mi(ui: &mut Ui, text: &str, sc: &str, enabled: bool) -> bool {
    let mut b = egui::Button::new(text);
    if !sc.is_empty() {
        b = b.shortcut_text(sc);
    }
    let r = ui.add_enabled(enabled, b);
    if r.clicked() {
        ui.close();
        true
    } else {
        false
    }
}
fn mc(ui: &mut Ui, on: &mut bool, text: &str, sc: &str) -> bool {
    let t = format!("{}  {}", if *on { "\u{2713}" } else { "\u{2003}" }, text);
    if mi(ui, &t, sc, true) {
        *on = !*on;
        true
    } else {
        false
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { bg().to_normalized_gamma_f32() }
    fn ui(&mut self, root: &mut Ui, _: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let ctx = &ctx;
        self.poll_sources();
        self.ai_poll(ctx);
        self.update_poll(ctx);
        if tray::take_about() { self.welcome = false; self.help = Some(Help::About); }
        if tray::take_prefs() { self.welcome = false; self.options = Some(Tab::General); }
        if tray::take_quit() { self.act(&ctx, Act::Exit); }
        if tray::take_shown() { self.hidden = false; self.focus_search = true; self.select_all = true; }
        let mut cdone = false;
        if let Some(j) = &self.cjob {
            while let Ok(b) = j.rx.try_recv() {
                self.hits.extend(b);
            }
            cdone = j.done.load(Ordering::Relaxed) >= j.total;
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if cdone {
            self.cjob = None;
            self.apply_sort();
        }
        let foc = ctx.input(|i| i.focused);
        if foc { self.hidden = false; }
        if self.hidden && !self.unloaded && self.settings.free_min > 0 && self.hidden_since.elapsed().as_secs() >= self.settings.free_min as u64 * 60 && self.srcs.iter().all(|s| !s.loading) {
            for s in self.srcs.iter_mut() { s.ix = Index::default(); s.order = Vec::new(); s.mtime = None; }
            self.hits.clear(); self.sel.clear(); self.meta.clear(); self.cjob = None;
            self.last_key = "\u{0}".into();
            self.unloaded = true;
            crate::daemon::trim_memory();
        }
        if foc && !self.was_focused {
            self.focus_search = true;
            self.select_all = true;
        }
        if self.settings.theme == ThemeMode::System && ((foc && !self.was_focused) || self.last_theme_check.elapsed().as_secs() >= 2) {
            self.last_theme_check = Instant::now();
            let d = crate::plat::system_dark();
            if d != dk() {
                DARK.store(d, Ordering::Relaxed);
                apply_theme(ctx);
            }
        }
        self.was_focused = foc;
        self.sync_tabs(false);
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
        self.frames += 1;
        if self.frames <= 6 && self.settings.show_tray && std::env::args().any(|a| a == "--background") { tray::hide_main(); self.hidden = true; }

        if std::env::var("EV_TEST").map(|t| t.contains("select")).unwrap_or(false) && self.frames == 100 {
            self.sel = [1usize].into_iter().collect();
            if std::env::var("EV_TEST").map(|t| t.contains("props")).unwrap_or(false) { self.props = self.selected().first().copied(); }
        }
        if let Some(path) = self.shot.clone() {
            ctx.request_repaint();
            if self.frames == std::env::var("EV_TEST_FRAMES").ok().and_then(|x| x.parse().ok()).unwrap_or(150) {
                let cb = egui::ScreenshotCallback::new(move |im| {
                    let (w, h) = (im.width() as u32, im.height() as u32);
                    let mut out = Vec::new();
                    out.extend_from_slice(&w.to_le_bytes());
                    out.extend_from_slice(&h.to_le_bytes());
                    out.extend_from_slice(im.as_raw());
                    let _ = std::fs::write(&path, out);
                    std::process::exit(0);
                });
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(cb));
            }
        }
        // close / minimise -> tray
        if ctx.input(|i| i.viewport().close_requested()) && self.settings.show_tray && self.settings.close_to_tray {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide(ctx);
        }
        if self.settings.minimize_to_tray && self.settings.show_tray && ctx.input(|i| i.viewport().minimized) == Some(true) {
            tray::hide_main();
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        }

        let mut acts: Vec<Act> = Vec::new();

        // keyboard shortcuts
        let (ctrl_f, ci, cb, cu, cr, f5, esc, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::F),
                i.consume_key(Modifiers::COMMAND, Key::I),
                i.consume_key(Modifiers::COMMAND, Key::B),
                i.consume_key(Modifiers::COMMAND, Key::U),
                i.consume_key(Modifiers::COMMAND, Key::R),
                i.consume_key(Modifiers::NONE, Key::F5),
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        self.enter = enter;
        if ctrl_f {
            self.focus_search = true;
        }
        if ci {
            self.settings.case = !self.settings.case;
            acts.push(Act::Toggled);
        }
        if cb {
            self.settings.word = !self.settings.word;
            acts.push(Act::Toggled);
        }
        if cu {
            self.settings.path = !self.settings.path;
            acts.push(Act::Toggled);
        }
        if cr {
            self.settings.regex = !self.settings.regex;
            acts.push(Act::Toggled);
        }
        if f5 {
            acts.push(Act::Refresh);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F5)) {
            acts.push(Act::Rescan);
        }
        if enter && !self.sel.is_empty() && !self.any_dialog() && !ctx.egui_wants_keyboard_input() {
            acts.push(Act::Open(false));
        }
        if esc {
            if self.any_dialog() {
                self.close_dialogs();
            } else if !self.query.is_empty() {
                self.query.clear();
            } else {
                acts.push(Act::Hide);
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::D)) {
            acts.push(Act::Dashboard);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::J)) {
            acts.push(Act::AiToggle);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::T)) {
            acts.push(Act::NewTab);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::W)) {
            acts.push(Act::CloseTab(self.cur_tab));
        }
        {
            let cs = Modifiers::COMMAND | Modifiers::SHIFT;
            let (up, dn, rs, wheel) = ctx.input_mut(|i| {
                let w = if i.modifiers.alt && i.modifiers.command { i.smooth_scroll_delta.y } else { 0.0 };
                (i.consume_key(cs, Key::Equals) || i.consume_key(cs, Key::Plus), i.consume_key(cs, Key::Minus), i.consume_key(cs, Key::Num0), w)
            });
            if up { acts.push(Act::Font(10)); }
            if dn { acts.push(Act::Font(-10)); }
            if rs { acts.push(Act::Font(0)); }
            if wheel > 0.5 { acts.push(Act::Font(10)); } else if wheel < -0.5 { acts.push(Act::Font(-10)); }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            acts.push(Act::Shortcuts);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::P)) {
            acts.push(Act::Details);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::Enter)) {
            acts.push(Act::Props);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W)) {
            acts.push(Act::Hide);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Q)) {
            acts.push(Act::Exit);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::P)) {
            acts.push(Act::Options(Tab::General));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::E)) {
            acts.push(Act::Export);
        }
        let n_rows = self.rows().len();
        let (up, down, pgup, pgdn, home, end) = if self.ai.on && !self.dash.on { Default::default() } else { ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::PageUp),
                i.consume_key(Modifiers::NONE, Key::PageDown),
                i.consume_key(Modifiers::CTRL, Key::Home),
                i.consume_key(Modifiers::CTRL, Key::End),
            )
        }) };
        let shift = ctx.input(|i| i.modifiers.shift);
        if n_rows > 0 && (up || down || pgup || pgdn || home || end) {
            let cur = self.sel.iter().next_back().copied();
            let page = ((self.view_h / 28.0) as usize).max(1);
            let nxt = if up {
                cur.map(|c| c.saturating_sub(1)).unwrap_or(0)
            } else if down {
                cur.map(|c| (c + 1).min(n_rows - 1)).unwrap_or(0)
            } else if pgup {
                cur.unwrap_or(0).saturating_sub(page)
            } else if pgdn {
                (cur.unwrap_or(0) + page).min(n_rows - 1)
            } else if home {
                0
            } else {
                n_rows - 1
            };
            if shift {
                let (a, b) = (self.anchor.min(nxt), self.anchor.max(nxt));
                self.sel = (a..=b).collect();
            } else {
                self.sel = [nxt].into_iter().collect();
                self.anchor = nxt;
            }
            self.scroll_to = Some(nxt);
        }

        if !self.ai.on && self.key() != self.last_key {
            self.run_search();
        }
        // typing leaves the dashboard
        if self.dash.on && self.query != self.dash_q { self.dash.on = false; }

        // ---------------------------------------------------------------- menu bar
        egui::Panel::top("menubar").exact_size(26.0 * fscale().max(1.0)).frame(egui::Frame::new().fill(bg()).inner_margin(egui::Margin::symmetric(2, 0))).show(root, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    ui.set_min_width(240.0);
                    if mi(ui, "New Tab", os!("Ctrl+T", "Cmd+T"), true) {
                        acts.push(Act::NewTab);
                    }
                    if mi(ui, "Close Tab", os!("Ctrl+Shift+W", "Cmd+Shift+W"), true) {
                        acts.push(Act::CloseTab(self.cur_tab));
                    }
                    if mi(ui, "New Search Window", os!("Ctrl+N", "Cmd+N"), true) {
                        acts.push(Act::NewWindow);
                    }
                    ui.separator();
                    mi(ui, "Open File List...", os!("Ctrl+O", "Cmd+O"), false);
                    mi(ui, "Close File List", "", false);
                    ui.separator();
                    if mi(ui, "Export...", os!("Ctrl+E", "Cmd+E"), true) {
                        acts.push(Act::Export);
                    }
                    ui.separator();
                    #[cfg(windows)]
                    {
                        if mi(ui, "Run as Administrator", "", true) {
                            acts.push(Act::RunAdmin);
                        }
                        ui.separator();
                    }
                    if mi(ui, "Close", os!("Ctrl+W", "Cmd+W"), true) {
                        acts.push(Act::Hide);
                    }
                    if mi(ui, "Exit", os!("Ctrl+Q", "Cmd+Q"), true) {
                        acts.push(Act::Exit);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    ui.set_min_width(260.0);
                    mi(ui, "Cut", os!("Ctrl+X", "Cmd+X"), false);
                    if mi(ui, "Copy", os!("Ctrl+C", "Cmd+C"), true) {
                        acts.push(Act::CopyFull);
                    }
                    mi(ui, "Paste", os!("Ctrl+V", "Cmd+V"), false);
                    ui.separator();
                    if mi(ui, "Select All", os!("Ctrl+A", "Cmd+A"), true) {
                        acts.push(Act::SelectAll);
                    }
                    if mi(ui, "Invert Selection", os!("Ctrl+Shift+I", "Cmd+Shift+I"), true) {
                        acts.push(Act::Invert);
                    }
                    ui.separator();
                    if mi(ui, "Copy Full Path and Name", "", true) {
                        acts.push(Act::CopyFull);
                    }
                    if mi(ui, "Copy Path", "", true) {
                        acts.push(Act::CopyPath);
                    }
                    if mi(ui, "Copy Name", "", true) {
                        acts.push(Act::CopyName);
                    }
                    if mi(ui, "Copy Web Link (cloud files)", "", true) {
                        acts.push(Act::CopyLink);
                    }
                });
                ui.menu_button("View", |ui| {
                    ui.set_min_width(240.0);
                    if mc(ui, &mut self.settings.show_filter, "Filter Bar", "") {
                        acts.push(Act::Toggled);
                    }
                    let mut db = self.dash.on;
                    if mc(ui, &mut db, "Dashboard", os!("Ctrl+D", "Cmd+D")) {
                        acts.push(Act::Dashboard);
                    }
                    let mut ai = self.ai.on;
                    if AI && mc(ui, &mut ai, "AI Search", "Ctrl+J") {
                        acts.push(Act::AiToggle);
                    }
                    let mut dt = self.settings.details;
                    if mc(ui, &mut dt, "Details Pane", os!("Alt+P", "Option+P")) {
                        acts.push(Act::Details);
                    }
                    ui.menu_button("Theme", |ui| {
                        let mut s = self.settings.theme == ThemeMode::System;
                        if mc(ui, &mut s, "Follow System", "") { acts.push(Act::Theme(ThemeMode::System)); }
                        let mut l = self.settings.theme == ThemeMode::Light;
                        if mc(ui, &mut l, "Light", "") { acts.push(Act::Theme(ThemeMode::Light)); }
                        let mut d = self.settings.theme == ThemeMode::Dark;
                        if mc(ui, &mut d, "Dark", "") { acts.push(Act::Theme(ThemeMode::Dark)); }
                    });
                    if mc(ui, &mut self.settings.show_status, "Status Bar", "") {
                        acts.push(Act::Toggled);
                    }
                    ui.separator();
                    ui.menu_button("Window Size", |ui| {
                        if mi(ui, "Small", os!("Alt+1", "Option+1"), true) {
                            acts.push(Act::WinSize(700.0, 450.0));
                        }
                        if mi(ui, "Medium", os!("Alt+2", "Option+2"), true) {
                            acts.push(Act::WinSize(1000.0, 650.0));
                        }
                        if mi(ui, "Large", os!("Alt+3", "Option+3"), true) {
                            acts.push(Act::WinSize(1400.0, 850.0));
                        }
                    });
                    ui.menu_button("Text Size", |ui| {
                        if mi(ui, "Larger", os!("Ctrl+Shift+=", "Cmd+Shift+="), true) { acts.push(Act::Font(10)); }
                        if mi(ui, "Smaller", os!("Ctrl+Shift+-", "Cmd+Shift+-"), true) { acts.push(Act::Font(-10)); }
                        if mi(ui, "Normal", os!("Ctrl+Shift+0", "Cmd+Shift+0"), true) { acts.push(Act::Font(0)); }
                        ui.label(egui::RichText::new(format!("Now {}%", self.settings.font_pct)).weak());
                    });
                    ui.menu_button("Zoom", |ui| {
                        if mi(ui, "Zoom In", os!("Ctrl++", "Cmd++"), true) {
                            acts.push(Act::Zoom(0.1));
                        }
                        if mi(ui, "Zoom Out", os!("Ctrl+-", "Cmd+-"), true) {
                            acts.push(Act::Zoom(-0.1));
                        }
                        if mi(ui, "Reset", os!("Ctrl+0", "Cmd+0"), true) {
                            acts.push(Act::Zoom(0.0));
                        }
                    });
                    ui.separator();
                    ui.menu_button("Sort By", |ui| {
                        for (i, n) in COLS.iter().enumerate() {
                            let mut on = self.sort.0 as usize == i;
                            if mc(ui, &mut on, n, "") {
                                acts.push(Act::Sort(i as u8));
                            }
                        }
                        ui.separator();
                        let mut a = self.sort.1;
                        if mc(ui, &mut a, "Ascending", "") {
                            acts.push(Act::SortDir(true));
                        }
                        let mut d = !self.sort.1;
                        if mc(ui, &mut d, "Descending", "") {
                            acts.push(Act::SortDir(false));
                        }
                    });
                    ui.menu_button("Columns", |ui| {
                        for (i, n) in COLS.iter().enumerate() {
                            if i > 0 && mc(ui, &mut self.settings.col_vis[i], n, "") {
                                acts.push(Act::Toggled);
                            }
                        }
                    });
                    ui.separator();
                    if mi(ui, "Refresh", "F5", true) {
                        acts.push(Act::Refresh);
                    }
                    if mi(ui, "Full Screen", "F11", true) {
                        acts.push(Act::FullScreen);
                    }
                    let mut top = self.settings.always_on_top;
                    if mc(ui, &mut top, "Always on Top", os!("Ctrl+Shift+A", "Cmd+Shift+A")) {
                        self.settings.always_on_top = top;
                        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
                        acts.push(Act::Toggled);
                    }
                });
                ui.menu_button("Search", |ui| {
                    ui.set_min_width(260.0);
                    if mc(ui, &mut self.settings.case, "Match Case", os!("Ctrl+I", "Cmd+I")) {
                        acts.push(Act::Toggled);
                    }
                    if mc(ui, &mut self.settings.word, "Match Whole Word", os!("Ctrl+B", "Cmd+B")) {
                        acts.push(Act::Toggled);
                    }
                    if mc(ui, &mut self.settings.path, "Match Path", os!("Ctrl+U", "Cmd+U")) {
                        acts.push(Act::Toggled);
                    }
                    mi(ui, "\u{2003}  Match Diacritics", os!("Ctrl+M", "Cmd+M"), false);
                    if mc(ui, &mut self.settings.regex, "Enable Regex", os!("Ctrl+R", "Cmd+R")) {
                        acts.push(Act::Toggled);
                    }
                    ui.separator();
                    for (i, (n, _)) in FILTERS.iter().enumerate() {
                        let mut on = self.filter == i;
                        if mc(ui, &mut on, n, "") {
                            acts.push(Act::Filter(i));
                        }
                    }
                    ui.separator();
                    if mi(ui, "Recent Files (last 7 days)", "", true) {
                        acts.push(Act::Recent);
                    }
                });
                ui.menu_button("Bookmarks", |ui| {
                    ui.set_min_width(240.0);
                    if mi(ui, "Add to Bookmarks...", "", true) {
                        acts.push(Act::AddBookmark);
                    }
                    if mi(ui, "Organize Bookmarks...", os!("Ctrl+M", "Cmd+M"), true) {
                        acts.push(Act::Organize);
                    }
                    ui.separator();
                    for (i, (n, _)) in self.settings.bookmarks.iter().enumerate() {
                        if mi(ui, n, "", true) {
                            acts.push(Act::Bookmark(i));
                        }
                    }
                });
                ui.menu_button("Tools", |ui| {
                    ui.set_min_width(240.0);
                    if mi(ui, "Options...", os!("Ctrl+P", "Cmd+P"), true) {
                        acts.push(Act::Options(Tab::General));
                    }
                    ui.separator();
                    if mi(ui, "Cloud Accounts...", "", true) {
                        acts.push(Act::Options(Tab::Cloud));
                    }
                    if mi(ui, "Sync Cloud Drives Now", "", true) {
                        acts.push(Act::SyncCloud);
                    }
                    ui.separator();
                    if AI && mi(ui, "AI Search Settings...", "", true) {
                        acts.push(Act::Options(Tab::Ai));
                    }
                    if mi(ui, "Compare Two Folders...", "", true) {
                        acts.push(Act::Compare);
                    }
                    if mi(ui, "Find Duplicate Files", "", true) {
                        acts.push(Act::Dupes);
                    }
                    if mi(ui, "Re-scan Drives Now", os!("Ctrl+F5", "Cmd+F5"), true) {
                        acts.push(Act::Rescan);
                    }
                    if mi(ui, "Rebuild Index...", "", true) {
                        self.confirm = Some(Confirm::Rebuild);
                    }
                });
                ui.menu_button("Help", |ui| {
                    ui.set_min_width(220.0);
                    if mi(ui, "Search Syntax", "", true) {
                        acts.push(Act::Help(Help::Syntax));
                    }
                    if mi(ui, "Regex Syntax", "", true) {
                        acts.push(Act::Help(Help::Regex));
                    }
                    if mi(ui, "Cloud Setup Guide", "", true) {
                        acts.push(Act::Options(Tab::Cloud));
                    }
                    ui.separator();
                    if mi(ui, "Keyboard Shortcuts", "F1", true) {
                        acts.push(Act::Shortcuts);
                    }
                    if mi(ui, "Welcome Tour", "", true) {
                        self.welcome = true;
                    }
                    ui.separator();
                    if mi(ui, "Check for Updates...", "", true) {
                        acts.push(Act::CheckUpdate);
                    }
                    if mi(ui, "About Search Everything", "", true) {
                        acts.push(Act::Help(Help::About));
                    }
                });
            });
        });

        self.update_bar(root, &mut acts);
        egui::Panel::top("tabs").exact_size(36.0 * fscale().max(1.0)).frame(egui::Frame::new().fill(bg()).inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 0 })).show(root, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let n = self.tabs.len();
                {
                    let g = ui.painter().layout_no_wrap("Dashboard".into(), f(13.0), txt());
                    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 42.0, 28.0), egui::Sense::click());
                    let on = self.dash.on;
                    ui.painter().rect_filled(r, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, if on { selbg() } else if resp.hovered() { hovbg() } else { chipbg() });
                    for (j, (h, k)) in [(6.0, 0), (11.0, 4), (8.0, 2)].into_iter().enumerate() {
                        let x = r.left() + 12.0 + j as f32 * 5.0;
                        ui.painter().rect_filled(egui::Rect::from_min_max(pos2(x, r.center().y + 5.5 - h), pos2(x + 3.5, r.center().y + 5.5)), 1.0, kind_color(k));
                    }
                    ui.painter().text(pos2(r.left() + 31.0, r.center().y), Align2::LEFT_CENTER, "Dashboard", f(13.0), if on { acc() } else { txt() });
                    if resp.on_hover_text("Your files by type, size and activity").clicked() { acts.push(Act::Dashboard); }
                }
                for i in 0..n {
                    let title = if i == self.cur_tab { self.query.clone() } else { self.tabs[i].0.clone() };
                    let mut label: String = if title.trim().is_empty() { "New search".to_string() } else { title.chars().take(22).collect() };
                    if title.chars().count() > 22 { label.push('\u{2026}'); }
                    let g = ui.painter().layout_no_wrap(label.clone(), f(13.0), txt());
                    let w = g.size().x + if n > 1 { 40.0 } else { 24.0 };
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), egui::Sense::click());
                    let cur = i == self.cur_tab && !self.dash.on;
                    let fill = if cur { selbg() } else if resp.hovered() { hovbg() } else { chipbg() };
                    ui.painter().rect_filled(r, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, fill);
                    ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, &label, f(13.0), if cur { acc() } else { txt() });
                    let xr = egui::Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(18.0, 18.0));
                    if n > 1 {
                        ui.painter().text(xr.center(), Align2::CENTER_CENTER, "\u{2715}", f(10.5), mut_());
                    }
                    if resp.clicked() {
                        let on_x = n > 1 && resp.interact_pointer_pos().map_or(false, |p| xr.contains(p));
                        self.dash.on = false;
                        acts.push(if on_x { Act::CloseTab(i) } else { Act::SwitchTab(i) });
                    }
                    if resp.middle_clicked() {
                        acts.push(Act::CloseTab(i));
                    }
                }
                let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::click());
                if resp.hovered() { ui.painter().rect_filled(r, 8.0, hovbg()); }
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "+", f(18.0), mut_());
                if resp.on_hover_text(os!("New tab (Ctrl+T)", "New tab (Cmd+T)")).clicked() {
                    acts.push(Act::NewTab);
                }
            });
        });

        egui::Panel::top("search").exact_size(58.0 * fscale().max(1.0)).frame(egui::Frame::new().fill(bg()).inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 12 })).show(root, |ui| {
            let id = ui.make_persistent_id("q");
            let w = ui.available_width();
            let focused = ui.memory(|m| m.has_focus(id));
            let mut toggled = false;
            egui::Frame::new()
                .fill(if dk() { chipbg() } else { pane() })
                .stroke(Stroke::new(if focused { 1.5 } else { 1.0 }, if focused { acc() } else { lin() }))
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(10, 0))
                .show(ui, |ui| {
                    ui.set_width(w - 26.0);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(20.0, 30.0), egui::Sense::hover());
                        let c = ir.center() + vec2(-1.5, -1.5);
                        ui.painter().circle_stroke(c, 6.0, Stroke::new(1.8, mut_()));
                        ui.painter().line_segment([c + vec2(4.4, 4.4), c + vec2(9.0, 9.0)], Stroke::new(2.0, mut_()));
                        let tw = (ui.available_width() - 30.0 - 6.0 - 4.0 * 34.0 - 14.0 - 56.0).max(60.0);
                        let r = ui.add_sized(
                            [tw, 30.0],
                            egui::TextEdit::singleline(&mut self.query)
                                .id(id)
                                .frame(egui::Frame::NONE)
                                .hint_text(egui::RichText::new(if self.ai.on { "Describe what is in the file" } else { os!("Search files on this PC and in your cloud drives", "Search files on this Mac and in your cloud drives") }).color(mut_()))
                                .font(f(15.0))
                                .vertical_align(egui::Align::Center),
                        );
                        if self.focus_search || self.frames < 3 {
                            r.request_focus();
                            self.focus_search = false;
                        }
                        if self.select_all {
                            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                                let n = self.query.chars().count();
                                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                                st.store(ui.ctx(), id);
                            }
                            self.select_all = false;
                        }
                        if !self.query.is_empty() {
                            let (cr, cresp) = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::click());
                            if cresp.hovered() {
                                ui.painter().rect_filled(cr, 13.0, hovbg());
                            }
                            ui.painter().text(cr.center(), Align2::CENTER_CENTER, "\u{2715}", f(12.0), mut_());
                            if cresp.on_hover_text("Clear (Esc)").clicked() {
                                self.query.clear();
                                self.focus_search = true;
                            }
                        } else {
                            ui.add_space(30.0);
                        }
                        ui.add_space(2.0);
                        if AI {
                            let on = self.ai.on;
                            let (r, resp) = ui.allocate_exact_size(vec2(46.0, 26.0), egui::Sense::click());
                            let c = kind_color(6);
                            ui.painter().rect(r, 13.0, if on { c } else if resp.hovered() { kind_tint(6) } else { Color32::TRANSPARENT }, Stroke::new(1.2, c), egui::StrokeKind::Inside);
                            // a small four-pointed star
                            let m = pos2(r.left() + 14.0, r.center().y);
                            let ink = if on { if dk() { Color32::from_rgb(20, 14, 45) } else { Color32::WHITE } } else { c };
                            for (dx, dy) in [(0.0f32, -5.0f32), (5.0, 0.0), (0.0, 5.0), (-5.0, 0.0)] {
                                let s = if dx == 0.0 { vec2(1.5, 0.0) } else { vec2(0.0, 1.5) };
                                ui.painter().add(egui::Shape::convex_polygon(vec![m + vec2(dx, dy), m + s, m - s], ink, Stroke::NONE));
                            }
                            ui.painter().text(pos2(r.left() + 22.0, r.center().y), Align2::LEFT_CENTER, "AI", f(13.0), if on { ink } else { txt() });
                            if resp.on_hover_text("AI search: find files by what is in them (Ctrl+J)").clicked() { acts.push(Act::AiToggle); }
                        }
                        ui.add_space(2.0);
                        toggled |= tbtn(ui, "Aa", &mut self.settings.case, os!("Match case (Ctrl+I)", "Match case (Cmd+I)"));
                        toggled |= tbtn(ui, "ab", &mut self.settings.word, os!("Match whole word (Ctrl+B)", "Match whole word (Cmd+B)"));
                        toggled |= tbtn(ui, "\\", &mut self.settings.path, os!("Match path (Ctrl+U)", "Match path (Cmd+U)"));
                        toggled |= tbtn(ui, ".*", &mut self.settings.regex, os!("Regular expressions (Ctrl+R)", "Regular expressions (Cmd+R)"));
                    });
                });
            if toggled {
                self.settings.save();
                self.last_key = "\u{0}".into();
            }
        });

        if self.settings.show_filter && (!self.ai.on || self.dash.on) {
            egui::Panel::top("filterbar").exact_size(46.0 * fscale().max(1.0)).frame(egui::Frame::new().fill(bg()).inner_margin(egui::Margin { left: 12, right: 12, top: 6, bottom: 10 })).show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (i, (n, _)) in FILTERS.iter().enumerate() {
                        if i == 8 {
                            ui.add_space(6.0);
                        }
                        let label = match i {
                            0 => "All",
                            9 => os!("This PC", "This Mac"),
                            _ => n,
                        };
                        if chip(ui, label, self.filter == i && !self.dash.on, filter_color(i)) {
                            acts.push(Act::Filter(i));
                        }
                    }
                });
            });
        }

        let any_cloud = ev_cloud::PROVIDERS.iter().any(|(k, _, _)| ev_cloud::signed_in(k));
        if !self.settings.banner_dismissed && !any_cloud && !self.welcome && !self.dash.on && !self.ai.on {
            egui::Panel::top("banner").exact_size(42.0).frame(egui::Frame::new().fill(selbg()).inner_margin(egui::Margin::symmetric(14, 6))).show(root, |ui| {
                ui.horizontal_centered(|ui| {
                    let msg = if !self.srcs[1].ix.entries.is_empty() {
                        os!("Google Drive on this PC is already searchable. Connect your accounts to also find online-only and shared files.", "Google Drive on this Mac is already searchable. Connect your accounts to also find online-only and shared files.")
                    } else {
                        os!("Connect Google Drive, OneDrive or Dropbox to search files that are not synced to this PC.", "Connect Google Drive, OneDrive or Dropbox to search files that are not synced to this Mac.")
                    };
                    ui.label(egui::RichText::new(msg).color(acc()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new("Dismiss").frame(false)).clicked() {
                            self.settings.banner_dismissed = true;
                            self.settings.save();
                        }
                        if ui.add(egui::Button::new("Connect cloud drives").fill(bg())).clicked() {
                            acts.push(Act::Options(Tab::Cloud));
                        }
                    });
                });
            });
        }

        if self.settings.show_status {
            egui::Panel::bottom("status").exact_size(32.0 * fscale().max(1.0)).frame(egui::Frame::new().fill(pane()).stroke(Stroke::new(1.0, lin())).inner_margin(egui::Margin::symmetric(8, 2))).show(root, |ui| {
                let r = ui.max_rect();
                let cy = r.center().y;
                let n = self.rows().len();
                let count = if self.special.is_some() { format!("{} duplicate files", thousands(n)) } else { format!("{} object{}", thousands(n), if n == 1 { "" } else { "s" }) };
                let count = if n == 0 && self.srcs.iter().any(|s| s.loading) { "Loading index...".to_string() } else if let Some(j) = &self.cjob { format!("Searching file contents {} / {}  -  {} found", thousands(j.done.load(Ordering::Relaxed).min(j.total)), thousands(j.total), thousands(n)) } else if self.fuzzy { format!("{count}  (similar names)") } else { count };
                let count = if self.ai.on && !self.dash.on { format!("{} found by AI", thousands(self.ai.hits.len())) } else { count };
                ui.painter().text(pos2(r.left(), cy), Align2::LEFT_CENTER, count, f(13.0), txt());
                if self.ai.on && !self.dash.on && self.ai.st.state != "done" { ui.painter().text(pos2(r.left() + 220.0, cy), Align2::LEFT_CENTER, self.ai_status_text(), f(13.0), mut_()); }
                let sel = self.selected();
                let mid = if sel.is_empty() {
                    String::new()
                } else {
                    let mut tot = 0u64;
                    for h in sel.iter().take(2000) {
                        let ix = &self.srcs[h.0 as usize].ix;
                        let e = &ix.entries[h.1 as usize];
                        if e.flags & DIR == 0 {
                            tot += self.meta.get(h).map(|m| m.0).unwrap_or(e.size());
                        }
                    }
                    if sel.len() == 1 {
                        format!("1 object selected  {}", if tot > 0 { human(tot) } else { String::new() })
                    } else {
                        format!("{} objects selected  {}", thousands(sel.len()), human(tot))
                    }
                };
                ui.painter().text(pos2(r.left() + 220.0, cy), Align2::LEFT_CENTER, mid, f(13.0), txt());
                if sel.len() == 1 {
                    let clip = egui::Rect::from_min_max(pos2(r.left() + 480.0, r.top()), pos2((r.right() - 330.0).max(r.left() + 480.0), r.bottom()));
                    ui.painter().with_clip_rect(clip).text(pos2(r.left() + 480.0, cy), Align2::LEFT_CENTER, self.full_path(sel[0]), f(13.0), mut_());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let busy = self.scan.scanning;
                    let txt_btn = if busy { "\u{27F3}  Scanning" } else { "\u{27F3}  Re-scan" };
                    let b = egui::Button::new(egui::RichText::new(txt_btn).size(13.0).strong().color(on_acc())).fill(if busy { mut_() } else { acc() }).corner_radius(14);
                    if ui.add_sized([112.0, 24.0], b).on_hover_text(os!("Re-scan Google Drive and other non-NTFS drives now (Ctrl+F5)", "Re-scan external drives and cloud folders now (Cmd+F5)")).clicked() && !busy {
                        acts.push(Act::Rescan);
                    }
                    if busy {
                        let el = if self.scan.started > 0 { (now_secs() - self.scan.started).max(0) } else { 0 };
                        let exp = self.scan.last_secs;
                        let (frac, eta) = if exp > 0 && el > 0 { (((el as f32) / (exp as f32)).min(0.97), format!("about {} left", dur(((exp - el).max(1)) as i64))) } else { (-1.0, format!("{} elapsed", dur(el))) };
                        ui.label(egui::RichText::new(format!("{}  \u{2022}  {}", self.scan.label, eta)).size(12.0).color(mut_()));
                        let (r, _) = ui.allocate_exact_size(vec2(130.0, 8.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 4.0, lin());
                        if frac >= 0.0 {
                            ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2(r.width() * frac, r.height())), 4.0, acc());
                        } else {
                            let t = ui.input(|i| i.time) as f32;
                            let x = r.left() + (t * 90.0) % (r.width() + 40.0) - 40.0;
                            let seg = egui::Rect::from_min_max(pos2(x.max(r.left()), r.top()), pos2((x + 40.0).min(r.right()), r.bottom()));
                            if seg.width() > 0.0 { ui.painter().rect_filled(seg, 4.0, acc()); }
                        }
                        ui.label(egui::RichText::new(if frac >= 0.0 { format!("{:.0}%", frac * 100.0) } else { "Scanning".into() }).size(12.0).color(txt()));
                        ctx.request_repaint_after(std::time::Duration::from_millis(250));
                    } else {
                        if self.scan.label.starts_with("Paused") {
                            ui.label(egui::RichText::new(format!("\u{25CF} {}", self.scan.label)).size(12.0).color(Color32::from_rgb(217, 119, 6)));
                        } else {
                            ui.label(egui::RichText::new("\u{25CF} Ready").size(12.0).color(Color32::from_rgb(22, 163, 74)));
                        }
                        if self.scan.last > 0 {
                            ui.label(egui::RichText::new(format!("Last scan {}  |  {:.0} ms", fmt_local(self.scan.last, self.tz), self.took_ms)).size(12.0).color(mut_()));
                        }
                    }
                });
            });
        }

        if self.dash.on {
            self.dashboard(ctx, root, &mut acts);
            self.dialogs(ctx, &mut acts);
            for a in acts { self.act(ctx, a); }
            return;
        }
        if self.ai.on {
            self.ai_results(ctx, root);
            self.dialogs(ctx, &mut acts);
            for a in acts { self.act(ctx, a); }
            return;
        }
        // ---------------------------------------------------------------- details pane
        let first = self.selected().first().copied();
        let det = first.map(|h| (h, self.info(h)));
        let nsel = self.sel.len();
        if self.settings.details {
            egui::Panel::right("details").exact_size(280.0).frame(egui::Frame::new().fill(pane()).stroke(Stroke::new(1.0, lin())).inner_margin(egui::Margin::same(16))).show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Details").strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new("Hide  \u{203a}").frame(false)).on_hover_text(os!("Hide the details pane (Alt+P)", "Hide the details pane (Option+P)")).clicked() { acts.push(Act::Details); }
                    });
                });
                ui.add_space(4.0);
                match &det {
                None => {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("No item selected").size(15.0).color(mut_()));
                        ui.label(egui::RichText::new("Select a file to see its details, open it, or copy its path.").color(mut_()).size(12.5));
                    });
                }
                Some((h, (name, parent, size, mt, is_dir, src))) => {
                    let full = if *src == 0 { ev_index::join(&parent, &name) } else { String::new() };
                    ui.horizontal(|ui| {
                        if let Some(t) = self.icon(ctx, name, *is_dir, *src == 0, &full) {
                            ui.image((t.id(), vec2(40.0, 40.0)));
                        }
                        ui.add(egui::Label::new(egui::RichText::new(name).size(16.0).strong()).wrap());
                    });
                    let ext = name.rsplit_once('.').map(|x| x.1.to_uppercase()).unwrap_or_default();
                    let kind = if *is_dir { "Folder".to_string() } else if ext.is_empty() { "File".to_string() } else { format!("{ext} file") };
                    ui.horizontal(|ui| {
                        let k = self.kmap.of(name.as_bytes());
                        egui::Frame::new().fill(if *is_dir { chipbg() } else { kind_tint(k) }).corner_radius(7).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if !*is_dir {
                                    let (r, _) = ui.allocate_exact_size(vec2(9.0, 9.0), egui::Sense::hover());
                                    ui.painter().circle_filled(r.center(), 4.5, kind_color(k));
                                }
                                ui.label(egui::RichText::new(&kind).size(12.5));
                            });
                        });
                        if nsel > 1 { ui.label(egui::RichText::new(format!("{nsel} items selected")).color(mut_())); }
                    });
                    ui.add_space(8.0);
                    let bw = ui.available_width();
                    if ui.add_sized([bw, 32.0], egui::Button::new(egui::RichText::new("Open").color(on_acc())).fill(acc())).clicked() {
                        acts.push(Act::Open(false));
                    }
                    let hw = (bw - 8.0) / 2.0;
                    ui.horizontal(|ui| {
                        if ui.add_sized([hw, 28.0], egui::Button::new("Show in folder")).clicked() {
                            acts.push(Act::Open(true));
                        }
                        if ui.add_sized([hw, 28.0], egui::Button::new("Copy path")).clicked() {
                            acts.push(Act::CopyFull);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.add_sized([hw, 28.0], egui::Button::new("Properties")).clicked() {
                            acts.push(Act::Props);
                        }
                        if self.srcs[h.0 as usize].ix.links.contains_key(&h.1) && ui.add_sized([hw, 28.0], egui::Button::new("Open in browser")).clicked() {
                            acts.push(Act::OpenWeb);
                        }
                    });
                    ui.add_space(8.0);
                    ui.separator();
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        let kv = |ui: &mut Ui, k: &str, v: String| {
                            ui.label(egui::RichText::new(k).color(mut_()).size(12.0));
                            ui.add(egui::Label::new(egui::RichText::new(v).size(13.5)).wrap());
                            ui.add_space(4.0);
                        };
                        if !*is_dir {
                            kv(ui, "Size", if *size >= 1024 { format!("{}  ({} bytes)", human(*size), thousands(*size as usize)) } else { human(*size) });
                        }
                        kv(ui, "Date modified", fmt_local(*mt, self.tz));
                        kv(ui, "Location", parent.clone());
                        kv(ui, "Source", [os!("This PC", "This Mac"), "Google Drive", "OneDrive", "Dropbox"].get(*src as usize).copied().unwrap_or("").to_string());
                    });
                }
                }
            });
        } else {
            egui::Panel::right("details_handle").exact_size(26.0).frame(egui::Frame::new().fill(pane()).stroke(Stroke::new(1.0, lin())).inner_margin(egui::Margin::symmetric(2, 6))).show(root, |ui| {
                if ui.add(egui::Button::new("\u{2039}").frame(false)).on_hover_text(os!("Show the details pane (Alt+P)", "Show the details pane (Option+P)")).clicked() { acts.push(Act::Details); }
            });
        }

        // ---------------------------------------------------------------- results list
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bg())).show(root, |ui| {
            let rh = (28.0 * fscale()).max(24.0);
            let terms: Vec<String> = if self.settings.regex {
                vec![]
            } else {
                self.query.split_whitespace().filter(|t| !t.contains(':') && !t.starts_with('-') && !t.contains('|') && !t.contains('*') && !t.contains('?')).map(|t| t.trim_matches('"').to_lowercase()).filter(|t| !t.is_empty()).collect()
            };
            let vis: Vec<usize> = (0..5).filter(|i| self.settings.col_vis[*i]).collect();
            let mut cw = self.settings.cols;
            if vis.contains(&1) {
                let others: f32 = vis.iter().filter(|&&i| i != 1).map(|&i| cw[i]).sum();
                cw[1] = (ui.available_width() - others - 6.0).clamp(120.0, cw[1].max(120.0));
            }
            let total_w: f32 = vis.iter().map(|i| cw[*i]).sum();
            let tw = ui.available_width().max(total_w);
            let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), egui::Sense::hover());
            ui.painter().line_segment([pos2(hr.left(), hr.bottom()), pos2(hr.right(), hr.bottom())], Stroke::new(1.0, lin()));
            let mut x = hr.left();
            let mut xs: Vec<(usize, f32)> = Vec::new();
            for &c in &vis {
                xs.push((c, x));
                let w = cw[c];
                let r = egui::Rect::from_min_size(pos2(x, hr.top()), vec2(w - 4.0, 24.0));
                let resp = ui.interact(r, ui.id().with(("hd", c)), egui::Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, hovbg());
                }
                let arrow = if self.sort.0 as usize == c {
                    if self.sort.1 {
                        "  \u{25B2}"
                    } else {
                        "  \u{25BC}"
                    }
                } else {
                    ""
                };
                let p = ui.painter().with_clip_rect(r);
                if c == 2 {
                    p.text(pos2(r.right() - 6.0, r.center().y), Align2::RIGHT_CENTER, format!("{}{}", COLS[c], arrow), f(14.0), txt());
                } else {
                    p.text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, format!("{}{}", COLS[c], arrow), f(14.0), txt());
                }
                if resp.clicked() {
                    if self.sort.0 as usize == c {
                        acts.push(Act::SortDir(!self.sort.1));
                    } else {
                        acts.push(Act::Sort(c as u8));
                        acts.push(Act::SortDir(true));
                    }
                }
                resp.context_menu(|ui| {
                    for (i, n) in COLS.iter().enumerate() {
                        if i > 0 && mc(ui, &mut self.settings.col_vis[i], n, "") {
                            acts.push(Act::Toggled);
                        }
                    }
                });
                let sp = egui::Rect::from_min_size(pos2(x + w - 4.0, hr.top()), vec2(8.0, 24.0));
                let sr = ui.interact(sp, ui.id().with(("sp", c)), egui::Sense::drag());
                if sr.hovered() || sr.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                if sr.dragged() {
                    self.settings.cols[c] = (self.settings.cols[c] + sr.drag_delta().x).max(40.0);
                }
                if sr.drag_stopped() {
                    self.settings.save();
                }
                ui.painter().line_segment([pos2(x + w - 1.0, hr.top() + 3.0), pos2(x + w - 1.0, hr.bottom() - 3.0)], Stroke::new(1.0, lin()));
                x += w;
            }
            if self.rows().is_empty() {
                let r = ui.available_rect_before_wrap();
                let no_index = self.srcs.iter().all(|s| s.ix.entries.is_empty());
                let (t1, t2) = if no_index {
                    ("Building your index".to_string(), "The first scan of your drives takes a minute. Results appear as soon as it is ready.".to_string())
                } else if self.cjob.is_some() {
                    ("Searching inside files".to_string(), os!("Matching files appear here as they are found. Only files stored on this PC are searched, never cloud placeholders.", "Matching files appear here as they are found. Only files stored on this Mac are searched, never cloud placeholders.").to_string())
                } else if self.query.is_empty() {
                    ("Nothing to show".to_string(), "Pick a different filter above.".to_string())
                } else {
                    ("No results".to_string(), format!("Nothing matches \"{}\". Check the spelling, or press F1 for search syntax.", self.query))
                };
                ui.painter().text(pos2(r.center().x, r.top() + 90.0), Align2::CENTER_CENTER, t1, f(20.0), txt());
                ui.painter().text(pos2(r.center().x, r.top() + 120.0), Align2::CENTER_CENTER, t2, f(13.5), mut_());
            }
            let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(r) = self.scroll_to.take() {
                let off = self.scroll_off;
                if (r as f32) * rh < off {
                    sa = sa.vertical_scroll_offset(r as f32 * rh);
                } else if (r as f32 + 1.0) * rh > off + self.view_h {
                    sa = sa.vertical_scroll_offset((r as f32 + 1.0) * rh - self.view_h);
                }
            }
            let nrows = self.rows().len();
            let focused = ctx.input(|i| i.focused);
            let out = sa.show_rows(ui, rh, nrows, |ui, range| {
                for row in range {
                    let Some(h) = self.rows().get(row) else { continue };
                    let (name, parent, size, mt, is_dir, src) = self.info(h);
                    let (rect, resp) = ui.allocate_exact_size(vec2(tw, rh), egui::Sense::click());
                    let selected = self.sel.contains(&row);
                    if selected {
                        ui.painter().rect_filled(rect.shrink2(vec2(4.0, 1.0)), 6.0, if focused { selbg() } else { chipbg() });
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect.shrink2(vec2(4.0, 1.0)), 6.0, hovbg());
                    }
                    let full = if src == 0 { ev_index::join(&parent, &name) } else { String::new() };
                    for &(c, cx) in &xs {
                        let w = cw[c];
                        let p = ui.painter().with_clip_rect(egui::Rect::from_min_size(pos2(cx, rect.top()), vec2(w - 4.0, rh)));
                        let y = rect.center().y;
                        match c {
                            0 => {
                                let kd = self.kmap.of(name.as_bytes());
                                if !is_dir { p.rect_filled(egui::Rect::from_min_size(pos2(cx + 1.0, rect.top() + 4.0), vec2(4.0, rh - 8.0)), 2.0, kind_color(kd)); }
                                if let Some(t) = self.icon(ctx, &name, is_dir, src == 0, &full) {
                                    let isz = (16.0 * fscale()).clamp(14.0, 32.0);
                                    p.image(t.id(), egui::Rect::from_min_size(pos2(cx + 8.0, y - isz / 2.0), vec2(isz, isz)), egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                }
                                let mut pill = 0.0;
                                if !is_dir && w > 190.0 {
                                    if let Some((_, e)) = name.rsplit_once('.').filter(|(_, e)| !e.is_empty() && e.len() <= 6 && e.is_ascii()) {
                                        let g = p.layout_no_wrap(e.to_uppercase(), f(10.5), txt());
                                        let right = cx + w - if src != 0 { 40.0 } else { 12.0 };
                                        let pr = egui::Rect::from_min_max(pos2(right - g.size().x - 12.0, y - g.size().y / 2.0 - 2.0), pos2(right, y + g.size().y / 2.0 + 2.0));
                                        p.rect_filled(pr, 5.0, kind_tint(kd));
                                        p.galley(pos2(pr.left() + 6.0, pr.top() + 2.0), g, txt());
                                        pill = cx + w - pr.left() + 6.0;
                                    }
                                }
                                let g = p.layout_job(name_job(&name, &terms, txt()));
                                let p = p.with_clip_rect(egui::Rect::from_min_size(pos2(cx, rect.top()), vec2(w - 4.0 - pill, rh)));
                                p.galley(pos2(cx + 12.0 + (16.0 * fscale()).clamp(14.0, 32.0), y - g.size().y / 2.0), g, txt());
                                let p = ui.painter();
                                if src != 0 && w > 150.0 {
                                    let br = egui::Rect::from_center_size(pos2(cx + w - 24.0, y), vec2(18.0, 16.0));
                                    p.rect_filled(br, 4.0, src_color(src));
                                    p.text(br.center(), Align2::CENTER_CENTER, ["", "G", "O", "D"][src as usize % 4], f(10.0), Color32::WHITE);
                                }
                            }
                            1 => {
                                p.text(pos2(cx + 6.0, y), Align2::LEFT_CENTER, &parent, f(14.0), txt());
                            }
                            2 => {
                                if !is_dir {
                                    p.text(pos2(cx + w - 6.0, y), Align2::RIGHT_CENTER, human(size), f(14.0), txt());
                                }
                            }
                            3 => {
                                p.text(pos2(cx + 6.0, y), Align2::LEFT_CENTER, fmt_local(mt, self.tz), f(14.0), txt());
                            }
                            _ => {
                                p.text(pos2(cx + 6.0, y), Align2::LEFT_CENTER, [os!("This PC", "This Mac"), "Google Drive", "OneDrive", "Dropbox"].get(src as usize).copied().unwrap_or(""), f(14.0), txt());
                            }
                        }
                    }
                    if resp.clicked() {
                        let m = ctx.input(|i| i.modifiers);
                        if m.shift {
                            let (a, b) = (self.anchor.min(row), self.anchor.max(row));
                            self.sel = (a..=b).collect();
                        } else if m.command {
                            if !self.sel.remove(&row) {
                                self.sel.insert(row);
                            }
                            self.anchor = row;
                        } else {
                            self.sel = [row].into_iter().collect();
                            self.anchor = row;
                        }
                    }
                    if resp.secondary_clicked() && !self.sel.contains(&row) {
                        self.sel = [row].into_iter().collect();
                        self.anchor = row;
                    }
                    if resp.double_clicked() {
                        self.sel = [row].into_iter().collect();
                        acts.push(Act::Open(false));
                    }
                    resp.context_menu(|ui| {
                        ui.set_min_width(220.0);
                        if mi(ui, "Open", "", true) {
                            acts.push(Act::Open(false));
                        }
                        if mi(ui, "Open Path", "", true) {
                            acts.push(Act::Open(true));
                        }
                        ui.separator();
                        if mi(ui, "Copy Full Path and Name", "", true) {
                            acts.push(Act::CopyFull);
                        }
                        if mi(ui, "Copy Path", "", true) {
                            acts.push(Act::CopyPath);
                        }
                        if mi(ui, "Copy Name", "", true) {
                            acts.push(Act::CopyName);
                        }
                        if src != 0 && mi(ui, "Open in Browser", "", true) {
                            acts.push(Act::OpenWeb);
                        }
                        if src != 0 && mi(ui, "Copy Web Link", "", true) {
                            acts.push(Act::CopyLink);
                        }
                        ui.separator();
                        if mi(ui, "Properties", os!("Alt+Enter", "Option+Enter"), true) {
                            acts.push(Act::Props);
                        }
                    });
                }
            });
            self.scroll_off = out.state.offset().y;
            self.view_h = out.inner_rect.height();
        });

        self.dialogs(ctx, &mut acts);
        for a in acts {
            self.act(ctx, a);
        }
    }
}

impl App {
    fn dialogs(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        self.new_dialogs(ctx, acts);
        self.compare_dialog(ctx);
        self.ai_prompt(ctx);
        self.draw_toasts(ctx);
        if let Some(tab) = self.options {
            let mut open = true;
            let mut tab = tab;
            let closed = modal_window(ctx, "Options", 800.0, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(140.0);
                        for (t, n) in [(Tab::General, "General"), (Tab::Search, "Search"), (Tab::View, "View"), (Tab::Indexes, "Indexes"), (Tab::Cloud, "Cloud drives"), (Tab::Ai, "AI search")] {
                            if n == "AI search" && !AI { continue; }
                            if ui.add_sized([136.0, 30.0], egui::Button::selectable(tab == t, n)).clicked() {
                                tab = t;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_min_width(560.0);
                        ui.set_min_height(430.0);
                        self.options_page(ctx, ui, tab, acts);
                    });
                });
            });
            open = !closed;
            self.options = if open {
                Some(tab)
            } else {
                self.settings.save();
                None
            };
        }
    }

    fn options_page(&mut self, ctx: &egui::Context, ui: &mut Ui, tab: Tab, acts: &mut Vec<Act>) {
        let mut changed = false;
        match tab {
            Tab::General => {
                ui.label(egui::RichText::new("General").strong());
                changed |= ui.checkbox(&mut self.settings.show_tray, os!("Show tray icon", "Show menu bar icon")).changed();
                changed |= ui.checkbox(&mut self.settings.close_to_tray, os!("Keep running in the tray when the window is closed", "Keep running in the menu bar when the window is closed")).changed();
                changed |= ui.checkbox(&mut self.settings.minimize_to_tray, os!("Minimize to the tray", "Minimize to the menu bar")).changed();
                let mut hk = self.settings.hotkey;
                if ui.checkbox(&mut hk, &format!("Global hotkey {} shows / hides this window", crate::plat::HOTKEY_LABEL)).changed() {
                    self.settings.hotkey = hk;
                    tray::set_hotkey(hk);
                    changed = true;
                }
                let mut su = self.settings.startup;
                if ui.checkbox(&mut su, os!("Start Search Everything (hidden in the tray) when I sign in to Windows", "Start with the computer (hidden in the menu bar, when I log in)")).changed() {
                    self.settings.startup = su;
                    changed = true;
                    set_startup(su);
                }
                #[cfg(target_os = "macos")]
                ui.label(egui::RichText::new("macOS may ask you once to allow the login item in System Settings > General > Login Items & Extensions.").color(mut_()).size(12.0));
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Updates").strong());
                changed |= ui.checkbox(&mut self.settings.update_check, "Look for a new version once a day (asks GitHub, sends nothing about you or your files)").changed();
                ui.horizontal(|ui| {
                    if secondary(ui, "Check now") { let c = ui.ctx().clone(); self.up_asked = true; self.settings.update_skip.clear(); crate::update::start_check(&self.up, move || c.request_repaint()); }
                    ui.label(egui::RichText::new(self.update_text()).color(mut_()));
                });
            }
            Tab::Search => {
                ui.label(egui::RichText::new("Search").strong());
                changed |= ui.checkbox(&mut self.settings.case, "Match case").changed();
                changed |= ui.checkbox(&mut self.settings.word, "Match whole word").changed();
                changed |= ui.checkbox(&mut self.settings.path, "Match path (search in the full path, not only the name)").changed();
                changed |= ui.checkbox(&mut self.settings.regex, "Enable regular expressions").changed();
            }
            Tab::View => {
                ui.label(egui::RichText::new("View").strong());
                changed |= ui.checkbox(&mut self.settings.show_status, "Show status bar").changed();
                changed |= ui.checkbox(&mut self.settings.show_filter, "Show filter chips").changed();
                changed |= ui.checkbox(&mut self.settings.details, os!("Show details pane (Alt+P)", "Show details pane (Option+P)")).changed();
                ui.add_space(6.0);
                ui.label("Text size (list, headers, details, menus):");
                ui.horizontal(|ui| {
                    if ui.button("  A-  ").clicked() { acts.push(Act::Font(-10)); }
                    ui.label(format!("{}%", self.settings.font_pct));
                    if ui.button("  A+  ").clicked() { acts.push(Act::Font(10)); }
                    if ui.button("Reset").clicked() { acts.push(Act::Font(0)); }
                });
                ui.add_space(6.0);
                ui.label("Theme:");
                ui.horizontal(|ui| {
                    if ui.selectable_label(self.settings.theme == ThemeMode::System, "  Follow System  ").clicked() {
                        acts.push(Act::Theme(ThemeMode::System));
                    }
                    if ui.selectable_label(self.settings.theme == ThemeMode::Light, "  Light  ").clicked() {
                        acts.push(Act::Theme(ThemeMode::Light));
                    }
                    if ui.selectable_label(self.settings.theme == ThemeMode::Dark, "  Dark  ").clicked() {
                        acts.push(Act::Theme(ThemeMode::Dark));
                    }
                });
                ui.add_space(6.0);
                ui.label("Columns:");
                for i in 1..5 {
                    changed |= ui.checkbox(&mut self.settings.col_vis[i], COLS[i]).changed();
                }
            }
            Tab::Indexes => {
                ui.label(egui::RichText::new("Indexes").strong());
                ui.label(format!(os!("NTFS drives: {} items   |   Other drives (e.g. Google Drive G:): {} items   |   Cloud accounts: {} items", "This Mac: {} items   |   External drives and cloud folders: {} items   |   Cloud accounts: {} items"),
                    thousands(self.srcs[0].ix.entries.len()), thousands(self.srcs[1].ix.entries.len()), thousands(self.srcs[2].ix.entries.len())));
                ui.label(egui::RichText::new(os!("NTFS drives are indexed live when the background indexer runs as administrator. Drives without an NTFS file table (Google Drive for desktop, USB sticks, FAT) are re-scanned on a timer.", "Your home folder, Applications and other system folders are indexed live (file system events). External drives and cloud folders (Google Drive, OneDrive, Dropbox, iCloud Drive) are re-scanned on a timer. Folders macOS protects (Mail, Safari...) need Full Disk Access.")).color(mut_()));
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Automatic re-scan").strong());
                changed |= ui.checkbox(&mut self.settings.rescan_enabled, os!("Re-scan non-NTFS drives automatically", "Re-scan external drives and cloud folders automatically")).changed();
                ui.horizontal(|ui| {
                    ui.label("Every");
                    changed |= ui.add_enabled(self.settings.rescan_enabled, egui::DragValue::new(&mut self.settings.rescan_minutes).range(1..=1440).suffix(" min")).changed();
                    ui.label(egui::RichText::new("(applies at the next cycle)").color(mut_()));
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new(os!("Keep the PC fast", "Keep the Mac fast")).strong());
                changed |= ui.checkbox(&mut self.settings.pause_busy, os!("Pause background re-scans while the PC is busy (low battery, low memory)", "Pause background re-scans while the Mac is busy (low battery, low memory)")).changed();
                ui.horizontal(|ui| {
                    ui.label("Free the index from memory after the window was hidden for");
                    changed |= ui.add(egui::DragValue::new(&mut self.settings.free_min).range(0..=1440).suffix(" min")).changed();
                    ui.label(egui::RichText::new("(0 = keep it; reloading takes a second or two)").color(mut_()));
                });
                ui.horizontal(|ui| {
                    ui.label("Busy means CPU above");
                    changed |= ui.add_enabled(self.settings.pause_busy, egui::DragValue::new(&mut self.settings.busy_cpu).range(20..=95).suffix(" %")).changed();
                    ui.label(egui::RichText::new("Re-scans run at low priority. \"Re-scan now\" always runs.").color(mut_()));
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Re-scan now").clicked() { acts.push(Act::Rescan); }
                    if ui.button("Force full rebuild").clicked() { acts.push(Act::Rebuild); }
                    if self.scan.scanning { ui.label(egui::RichText::new("Scanning...").color(acc())); }
                });
                ui.label(egui::RichText::new(format!("Data folder: {}", ev_cloud::data_dir().display())).color(mut_()));
            }
            Tab::Cloud => {
                self.cloud_page(ctx, ui, acts);
            }
            Tab::Ai => self.ai_page(ui),
        }
        if changed {
            self.settings.save();
            acts.push(Act::Toggled);
        }
        for l in self.log.iter().rev().take(4) {
            ui.label(egui::RichText::new(l).color(mut_()).size(12.0));
        }
    }

    fn cloud_page(&mut self, ctx: &egui::Context, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.label(egui::RichText::new("Cloud drives").strong());
        ui.label(egui::RichText::new(os!("Search files in Google Drive, OneDrive and Dropbox together with your PC. Only names, sizes and dates are read (read-only); nothing is downloaded. Each service needs a free \"client ID\" that you create once (steps below).", "Search files in Google Drive, OneDrive and Dropbox together with your Mac. Only names, sizes and dates are read (read-only); nothing is downloaded. Each service needs a free \"client ID\" that you create once (steps below).")).color(mut_()));
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
            for (i, (key, label, _)) in ev_cloud::PROVIDERS.iter().enumerate() {
                egui::Frame::new().stroke(Stroke::new(1.0, lin())).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let si = ev_cloud::signed_in(key);
                    let cf = ev_cloud::configured(key);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(*label).strong());
                        let (t, c) = if si { ("  - signed in", Color32::from_rgb(16, 124, 16)) } else if cf { ("  - ready to sign in", mut_()) } else { ("  - not set up", mut_()) };
                        ui.label(egui::RichText::new(t).color(c));
                    });
                    ui.horizontal(|ui| {
                        ui.label(if *key == "dropbox" { "App key:" } else { "Client ID:" });
                        ui.add(egui::TextEdit::singleline(&mut self.cloud_edit[i].0).desired_width(380.0));
                    });
                    if *key == "google" {
                        ui.horizontal(|ui| {
                            ui.label("Client secret:");
                            ui.add(egui::TextEdit::singleline(&mut self.cloud_edit[i].1).desired_width(340.0));
                        });
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            ev_cloud::set_client(key, &self.cloud_edit[i].0, &self.cloud_edit[i].1);
                            self.log.push(format!("{label}: saved"));
                        }
                        if ui.add_enabled(!self.cloud_edit[i].0.trim().is_empty(), egui::Button::new("Sign in...")).clicked() {
                            ev_cloud::set_client(key, &self.cloud_edit[i].0, &self.cloud_edit[i].1);
                            let tx = self.tx.clone();
                            let k = key.to_string();
                            let c = ctx.clone();
                            std::thread::spawn(move || {
                                let r = ev_cloud::login(&k);
                                let _ = tx.send(Msg::Log(match r {
                                    Ok(_) => format!("{k}: signed in - now use Sync Cloud Drives Now"),
                                    Err(e) => format!("{k}: {e}"),
                                }));
                                c.request_repaint();
                            });
                        }
                        if ui.add_enabled(si, egui::Button::new("Sign out")).clicked() {
                            ev_cloud::sign_out(key);
                        }
                        if ui.add_enabled(si, egui::Button::new("Sync now")).clicked() {
                            acts.push(Act::SyncCloud);
                        }
                    });
                    egui::CollapsingHeader::new("How to get it (step by step)").id_salt(("guide", i)).show(ui, |ui| {
                        let (steps, link): (&[&str], (&str, &str)) = match *key {
                            "google" => (
                                &[
                                    "1. Open the Google Cloud Console and create a project (any name).",
                                    "2. APIs & Services > Library > search \"Google Drive API\" > Enable.",
                                    "3. APIs & Services > OAuth consent screen: choose External, fill the app name and your e-mail, add yourself under \"Test users\".",
                                    "    Add the scope  .../auth/drive.metadata.readonly  (read-only file names). Tip: later click \"Publish app\", otherwise Google signs you out every 7 days.",
                                    "4. Credentials > Create credentials > OAuth client ID > Application type: Desktop app.",
                                    "5. Copy the Client ID and Client secret into the boxes above, press Save, then Sign in and pick your Google account in the browser.",
                                ],
                                ("Open Google Cloud Console", "https://console.cloud.google.com/apis/credentials"),
                            ),
                            "onedrive" => (
                                &[
                                    "1. Open the Azure portal > Microsoft Entra ID > App registrations > New registration.",
                                    "2. Supported account types: \"Accounts in any organizational directory and personal Microsoft accounts\".",
                                    "3. Redirect URI: platform \"Mobile and desktop applications\" (public client), value  http://localhost",
                                    "4. Authentication > Allow public client flows = Yes.   API permissions > Add > Microsoft Graph > Delegated > Files.Read.All.",
                                    "5. Copy the \"Application (client) ID\" into the box above, press Save, then Sign in.",
                                    "Note: university / work accounts may need your IT admin to approve the permission. One account per service for now.",
                                ],
                                ("Open Azure App registrations", "https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade"),
                            ),
                            _ => (
                                &[
                                    "1. Open the Dropbox App Console > Create app > Scoped access > Full Dropbox > give it any name.",
                                    "2. Permissions tab: tick  files.metadata.read  and press Submit.",
                                    "3. Settings tab > OAuth 2 > Redirect URIs: add  http://localhost:53682  and press Add.",
                                    "4. Copy the \"App key\" into the box above, press Save, then Sign in.",
                                ],
                                ("Open Dropbox App Console", "https://www.dropbox.com/developers/apps"),
                            ),
                        };
                        for s in steps {
                            ui.label(*s);
                        }
                        if ui.link(link.0).clicked() {
                            open_url(link.1);
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
    }
}

pub fn run(shot: Option<String>, background: bool) {
    let icon = egui::IconData { rgba: include_bytes!("icon.rgba").to_vec(), width: 64, height: 64 };
    let s = Settings::load();
    let mut vb = egui::ViewportBuilder::default().with_title("Search Everything").with_inner_size([1000.0, 650.0]).with_min_inner_size([480.0, 300.0]).with_icon(icon);
    if let Some((w, h)) = std::env::var("EV_TEST_SIZE").ok().and_then(|x| x.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))) { vb = vb.with_inner_size([w, h]); }
    if background && s.show_tray {
        vb = vb.with_visible(false);
    }
    if s.always_on_top {
        vb = vb.with_always_on_top();
    }
    #[cfg(target_os = "macos")]
    spawn_indexer();
    let opts = eframe::NativeOptions { viewport: vb, centered: true, ..Default::default() };
    let _ = eframe::run_native("Search Everything", opts, Box::new(move |cc| {
        if !std::env::args().any(|a| a == "--new") { tray::init(&cc.egui_ctx, s.show_tray, s.hotkey); }
        let mut a = App::new(cc);
        a.shot = shot;
        Ok(Box::new(a))
    }));
}

/// Start the background indexer (`--daemon`) as its own low-priority process; it exits by itself when this app quits.
#[cfg(target_os = "macos")]
fn spawn_indexer() {
    if let Ok(e) = std::env::current_exe() {
        let _ = std::process::Command::new(e).arg("--daemon").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    }
}
