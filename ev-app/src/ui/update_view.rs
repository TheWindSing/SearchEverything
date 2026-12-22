//! The "new version" bar and the text in Options and About.
use super::*;
use crate::update::{self, State};

impl App {
    /// Once a day while the window or the tray icon is there; nothing is downloaded until the user presses Update.
    pub(super) fn update_poll(&mut self, ctx: &egui::Context) {
        if matches!(self.up.lock().unwrap().state, State::Quit) { self.act(ctx, Act::Exit); }
        if self.up_timer.elapsed().as_secs() < 20 { return; }
        self.up_timer = Instant::now();
        let testing = self.shot.is_some() || std::env::var_os("EV_TEST").is_some();
        if testing || !self.settings.update_check || now_secs() - self.settings.update_last < 86_400 { return; }
        self.settings.update_last = now_secs();
        self.settings.save();
        let c = ctx.clone();
        update::start_check(&self.up, move || c.request_repaint());
    }
    pub(super) fn update_now(&mut self, ctx: &egui::Context) {
        if !update::can_install() { open_url(&update::releases_page()); return; }
        self.sync_tabs(true);
        self.settings.save();
        let c = ctx.clone();
        update::start_install(&self.up, self.settings.startup, move || c.request_repaint());
    }
    pub(super) fn update_text(&self) -> String {
        let s = self.up.lock().unwrap();
        match &s.state {
            State::Idle => format!("Version {}", update::version()),
            State::Checking => "Looking for a new version...".into(),
            State::Newest => format!("Version {} is the newest version", update::version()),
            State::Available => format!("Version {} is available", s.release.as_ref().map(|r| r.version.as_str()).unwrap_or("")),
            State::Downloading(p) => format!("Downloading the update: {:.0}%", p * 100.0),
            State::Installing => os!("Installing. Windows may ask for permission...", "Installing...").into(),
            State::Quit => "Restarting...".into(),
            State::Failed(e) => e.clone(),
        }
    }
    /// A slim bar under the menu: shown for a new version, and for the answer to "Check for Updates".
    pub(super) fn update_bar(&mut self, root: &mut Ui, acts: &mut Vec<Act>) {
        let (state, rel) = { let s = self.up.lock().unwrap(); (s.state.clone(), s.release.clone()) };
        let show = match &state {
            State::Available => rel.as_ref().is_some_and(|r| r.version != self.settings.update_skip),
            State::Downloading(_) | State::Installing => true,
            State::Checking | State::Newest => self.up_asked,
            State::Failed(_) => self.up_asked || rel.is_some(),
            _ => false,
        };
        if !show { return; }
        let text = self.update_text();
        egui::Panel::top("update").frame(egui::Frame::new().fill(selbg()).inner_margin(egui::Margin::symmetric(14, 7))).show(root, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(text).size(13.5).color(txt()));
                if let State::Downloading(p) = &state {
                    let (r, _) = ui.allocate_exact_size(vec2(180.0, 8.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 4.0, chipbg());
                    ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2(r.width() * p.clamp(0.0, 1.0), r.height())), 4.0, acc());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match &state {
                    State::Available => {
                        if primary(ui, if update::can_install() { "Update now" } else { "Open download page" }) { acts.push(Act::Update); }
                        if secondary(ui, "Skip this version") { self.settings.update_skip = rel.as_ref().map(|r| r.version.clone()).unwrap_or_default(); self.settings.save(); }
                        if ui.link("What is new").clicked() { open_url(&update::releases_page()); }
                    }
                    State::Failed(_) => {
                        if secondary(ui, "Close") { self.up_asked = false; let mut s = self.up.lock().unwrap(); s.state = State::Idle; s.release = None; }
                        if ui.link("Open download page").clicked() { open_url(&update::releases_page()); }
                    }
                    State::Newest => { if secondary(ui, "Close") { self.up_asked = false; } }
                    _ => {}
                });
            });
        });
    }
}
