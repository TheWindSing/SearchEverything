//! AI search exists only on Windows so far; these empty parts keep the rest of the window the same on every system.
use super::*;
#[derive(Default)]
pub(super) struct AiStatus { pub state: String }
#[derive(Default)]
pub(super) struct Ai { pub on: bool, pub prompt: bool, pub hits: Vec<()>, pub st: AiStatus }
pub(super) fn keep_fresh() {}
impl App {
    pub(super) fn ai_poll(&mut self, _: &egui::Context) {}
    pub(super) fn ai_toggle(&mut self) {}
    pub(super) fn ai_download(&mut self, _: bool) {}
    pub(super) fn ai_status_text(&self) -> String { String::new() }
    pub(super) fn ai_results(&mut self, _: &egui::Context, _: &mut Ui) {}
    pub(super) fn ai_prompt(&mut self, _: &egui::Context) {}
    pub(super) fn ai_page(&mut self, _: &mut Ui) {}
}
