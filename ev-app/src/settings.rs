use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Zh,
    En,
}

static ZH: AtomicBool = AtomicBool::new(true);
pub fn is_zh() -> bool { ZH.load(Ordering::Relaxed) }
pub fn set_zh(zh: bool) { ZH.store(zh, Ordering::Relaxed); }
pub fn tr<'a>(zh: &'a str, en: &'a str) -> &'a str { if is_zh() { zh } else { en } }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}
impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "system" => Some(ThemeMode::System),
            "light" => Some(ThemeMode::Light),
            "dark" => Some(ThemeMode::Dark),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct Settings {
    pub lang: Lang,
    pub case: bool, pub word: bool, pub path: bool, pub regex: bool,
    pub show_filter: bool, pub show_status: bool,
    pub close_to_tray: bool, pub minimize_to_tray: bool, pub show_tray: bool,
    pub always_on_top: bool, pub hotkey: bool, pub startup: bool,
    pub cols: [f32; 5], pub col_vis: [bool; 5],
    pub bookmarks: Vec<(String, String)>,
    pub zoom: f32,
    pub font_pct: u32,
    pub rescan_enabled: bool, pub rescan_minutes: u32, pub pause_busy: bool, pub busy_cpu: u32, pub free_min: u32,
    pub theme: ThemeMode, pub details: bool, pub banner_dismissed: bool, pub welcomed: bool, pub ai_prompted: bool, pub update_check: bool, pub update_last: i64, pub update_skip: String, pub history: Vec<String>,
    pub tabs: Vec<String>, pub tab_cur: usize,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { lang: Lang::Zh, case: false, word: false, path: false, regex: false, show_filter: false, show_status: true,
            close_to_tray: true, minimize_to_tray: false, show_tray: true, always_on_top: false, hotkey: true, startup: true,
            cols: [300.0, 520.0, 90.0, 150.0, 110.0], col_vis: [true, true, true, true, false],
            bookmarks: vec![("今天修改".into(), "dm:today file:".into()), ("大文件 (大于 1 GB)".into(), "size:>1gb file:".into()), ("仅云端文件".into(), "cloud: file:".into())],
            zoom: 1.0, font_pct: 100, rescan_enabled: true, rescan_minutes: 10, pause_busy: true, busy_cpu: 50, free_min: 5,
            theme: ThemeMode::System, details: true, banner_dismissed: false, welcomed: false, ai_prompted: false, update_check: true, update_last: 0, update_skip: String::new(), history: vec![], tabs: vec![], tab_cur: 0 }
    }
}
fn path() -> std::path::PathBuf { ev_cloud::data_dir().join("settings.json") }
impl Settings {
    pub fn load() -> Settings {
        let mut s = Settings::default();
        let Some(v) = std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { set_zh(s.lang == Lang::Zh); return s };
        s.lang = match v["lang"].as_str() { Some("en") => Lang::En, _ => Lang::Zh };
        set_zh(s.lang == Lang::Zh);
        let b = |k: &str, d: bool| v[k].as_bool().unwrap_or(d);
        s.case = b("case", s.case); s.word = b("word", s.word); s.path = b("path", s.path); s.regex = b("regex", s.regex);
        s.show_filter = b("show_filter", s.show_filter); s.show_status = b("show_status", s.show_status);
        s.close_to_tray = b("close_to_tray", s.close_to_tray); s.minimize_to_tray = b("minimize_to_tray", s.minimize_to_tray);
        s.show_tray = b("show_tray", s.show_tray); s.always_on_top = b("always_on_top", s.always_on_top);
        s.hotkey = b("hotkey", s.hotkey); s.startup = b("startup", s.startup);
        if let Some(a) = v["cols"].as_array() { for (i, x) in a.iter().take(5).enumerate() { if let Some(f) = x.as_f64() { s.cols[i] = (f as f32).max(40.0); } } }
        if let Some(a) = v["col_vis"].as_array() { for (i, x) in a.iter().take(5).enumerate() { if let Some(f) = x.as_bool() { s.col_vis[i] = f; } } }
        if let Some(a) = v["bookmarks"].as_array() {
            s.bookmarks = a.iter().filter_map(|x| Some((x["name"].as_str()?.to_string(), x["query"].as_str()?.to_string()))).collect();
        }
        if let Some(t) = v["theme"].as_str().and_then(ThemeMode::parse) {
            s.theme = t;
        } else if let Some(d) = v["dark"].as_bool() {
            s.theme = if d { ThemeMode::Dark } else { ThemeMode::Light };
        }
        s.details = b("details", s.details); s.banner_dismissed = b("banner_dismissed", s.banner_dismissed); s.welcomed = b("welcomed", s.welcomed); s.ai_prompted = b("ai_prompted", s.ai_prompted);
        s.update_check = b("update_check", s.update_check); s.update_last = v["update_last"].as_i64().unwrap_or(0); s.update_skip = v["update_skip"].as_str().unwrap_or("").into();
        if let Some(a) = v["history"].as_array() { s.history = a.iter().filter_map(|x| x.as_str().map(String::from)).take(30).collect(); }
        if let Some(a) = v["tabs"].as_array() { s.tabs = a.iter().filter_map(|x| x.as_str().map(String::from)).take(20).collect(); }
        if let Some(n) = v["tab_cur"].as_u64() { s.tab_cur = n as usize; }
        s.rescan_enabled = b("rescan_enabled", s.rescan_enabled);
        s.pause_busy = b("pause_busy", s.pause_busy);
        if let Some(m) = v["free_min"].as_u64() { s.free_min = (m as u32).min(1440); }
        if let Some(m) = v["busy_cpu"].as_u64() { s.busy_cpu = (m as u32).clamp(20, 95); }
        if let Some(m) = v["rescan_minutes"].as_u64() { s.rescan_minutes = (m as u32).clamp(1, 1440); }
        if let Some(p) = v["font_pct"].as_u64() { s.font_pct = (p as u32).clamp(60, 220); }
        if let Some(z) = v["zoom"].as_f64() { s.zoom = (z as f32).clamp(0.6, 2.5); }
        s
    }
    pub fn save(&self) {
        let v = json!({"lang": match self.lang { Lang::Zh => "zh", Lang::En => "en" }, "case": self.case, "word": self.word, "path": self.path, "regex": self.regex, "show_filter": self.show_filter,
            "show_status": self.show_status, "close_to_tray": self.close_to_tray, "minimize_to_tray": self.minimize_to_tray,
            "show_tray": self.show_tray, "always_on_top": self.always_on_top, "hotkey": self.hotkey, "startup": self.startup,
            "cols": self.cols, "col_vis": self.col_vis, "zoom": self.zoom, "font_pct": self.font_pct, "rescan_enabled": self.rescan_enabled, "rescan_minutes": self.rescan_minutes, "pause_busy": self.pause_busy, "free_min": self.free_min, "busy_cpu": self.busy_cpu, "theme": self.theme.as_str(), "details": self.details, "banner_dismissed": self.banner_dismissed, "welcomed": self.welcomed, "ai_prompted": self.ai_prompted, "update_check": self.update_check, "update_last": self.update_last, "update_skip": self.update_skip, "history": self.history, "tabs": self.tabs, "tab_cur": self.tab_cur,
            "bookmarks": self.bookmarks.iter().map(|(n, q)| json!({"name": n, "query": q})).collect::<Vec<_>>()});
        std::fs::write(path(), serde_json::to_string_pretty(&v).unwrap()).ok();
    }
}
