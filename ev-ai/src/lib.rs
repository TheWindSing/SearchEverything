//! Optional AI search: find files by what they show or say, fully on this PC.
//!
//! The approach (EmbeddingGemma 2 on llama.cpp in a helper process, prompts, image sizing and the ranking formula) follows
//! DigUp by Abdur Rahim, https://github.com/ARahim3/DigUp, MIT licence (see THIRD-PARTY-NOTICES.md). Nothing here is loaded, downloaded or started
//! unless the user turns the feature on.
#![cfg(windows)]
pub mod engine;
pub mod files;
pub mod index;
pub mod read;
pub mod search;
pub mod store;
pub use engine::Server;
pub use index::{read_status, run, Status};
pub use search::{Hit, Searcher};

use serde_json::{json, Value};
use std::path::PathBuf;

/// Model, engine and index live in the local (not roaming) profile: they are large and belong to this PC.
pub fn root() -> PathBuf {
    if let Some(p) = std::env::var_os("EV_AI_DIR") { return p.into(); }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(ev_cloud::data_dir).join("SearchEverything").join("ai")
}

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub enabled: bool,
    pub folders: Vec<String>,
    /// pictures, documents (PDF, Office, text), audio, video
    pub kinds: [bool; 4],
    pub pause_busy: bool,
    pub busy_cpu: u32,
}
impl Default for Config {
    fn default() -> Self { Config { enabled: false, folders: vec![], kinds: [true, true, false, false], pause_busy: true, busy_cpu: 50 } }
}
impl Config {
    pub fn load() -> Config {
        let mut c = Config::default();
        let Some(v) = std::fs::read(root().join("ai.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return c };
        c.enabled = v["enabled"].as_bool().unwrap_or(false);
        if let Some(a) = v["folders"].as_array() { c.folders = a.iter().filter_map(|x| x.as_str().map(String::from)).collect(); }
        if let Some(a) = v["kinds"].as_array() { for (i, x) in a.iter().take(4).enumerate() { c.kinds[i] = x.as_bool().unwrap_or(c.kinds[i]); } }
        c.pause_busy = v["pause_busy"].as_bool().unwrap_or(true);
        c.busy_cpu = v["busy_cpu"].as_u64().unwrap_or(50) as u32;
        c
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(root());
        let v = json!({"enabled": self.enabled, "folders": self.folders, "kinds": self.kinds, "pause_busy": self.pause_busy, "busy_cpu": self.busy_cpu});
        let _ = std::fs::write(root().join("ai.json"), v.to_string());
    }
}

pub(crate) fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
