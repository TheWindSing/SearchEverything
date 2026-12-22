//! Dialogs, popups, toasts and small widgets for the main window.
use super::*;

pub(super) fn chip(ui: &mut Ui, text: &str, on: bool, dot: Option<Color32>) -> bool {
    let galley = ui.painter().layout_no_wrap(text.to_string(), f(13.0), txt());
    let pad = if dot.is_some() { 12.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 24.0 + pad, 26.0), egui::Sense::click());
    let fill = if on { acc() } else if resp.hovered() { hovbg() } else { chipbg() };
    ui.painter().rect_filled(r, 13.0, fill);
    if let Some(c) = dot {
        if on { ui.painter().circle_filled(pos2(r.left() + 14.0, r.center().y), 5.5, on_acc()); }
        ui.painter().circle_filled(pos2(r.left() + 14.0, r.center().y), 4.0, c);
    }
    ui.painter().text(pos2(r.center().x + pad / 2.0, r.center().y), Align2::CENTER_CENTER, text, f(13.0), if on { on_acc() } else { txt() });
    resp.clicked()
}

pub(super) fn tbtn(ui: &mut Ui, text: &str, on: &mut bool, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(30.0, 26.0), egui::Sense::click());
    let fill = if *on { selbg() } else if resp.hovered() { hovbg() } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(r, 6.0, fill);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, text, f(13.5), if *on { acc() } else { mut_() });
    let resp = resp.on_hover_text(tip);
    if resp.clicked() {
        *on = !*on;
        true
    } else {
        false
    }
}

/// File name with the matched query terms highlighted.
pub(super) fn name_job(name: &str, terms: &[String], color: Color32) -> egui::text::LayoutJob {
    let lname = name.to_lowercase();
    let mut mask = vec![false; name.len()];
    if lname.len() == name.len() {
        for t in terms {
            let mut st = 0;
            while st < lname.len() {
                let Some(p) = lname[st..].find(t.as_str()) else { break };
                let a = st + p;
                for m in &mut mask[a..a + t.len()] {
                    *m = true;
                }
                st = a + t.len().max(1);
            }
        }
    }
    let mut job = egui::text::LayoutJob::default();
    let mk = |hl: bool| egui::text::TextFormat { font_id: f(14.0), color, background: if hl { markbg() } else { Color32::TRANSPARENT }, ..Default::default() };
    let idx: Vec<(usize, char)> = name.char_indices().collect();
    let mut i = 0;
    while i < idx.len() {
        let hl = mask[idx[i].0];
        let mut j = i;
        while j < idx.len() && mask[idx[j].0] == hl {
            j += 1;
        }
        let end = if j < idx.len() { idx[j].0 } else { name.len() };
        job.append(&name[idx[i].0..end], 0.0, mk(hl));
        i = j;
    }
    job
}

/// A modal dialog: dimmed backdrop, rounded card, header with close button. Returns true when the user closed it.
pub(super) fn modal_window(ctx: &egui::Context, title: &str, width: f32, body: impl FnOnce(&mut Ui)) -> bool {
    let r = ctx.content_rect();
    egui::Area::new(egui::Id::new(("dim", title))).order(egui::Order::Middle).fixed_pos(r.min).show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(r.size(), egui::Sense::click_and_drag());
        ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(if dk() { 150 } else { 80 }));
    });
    let mut close = false;
    egui::Window::new(title)
        .id(egui::Id::new(("dlg", title)))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .frame(egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(22)))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).size(19.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("\u{2715}").color(mut_())).frame(false)).on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(8.0);
            body(ui);
        });
    close
}

pub(super) fn primary(ui: &mut Ui, text: &str) -> bool {
    ui.add_sized([110.0, 32.0], egui::Button::new(egui::RichText::new(text).color(on_acc())).fill(acc())).clicked()
}
pub(super) fn secondary(ui: &mut Ui, text: &str) -> bool {
    ui.add_sized([100.0, 32.0], egui::Button::new(text)).clicked()
}
fn kv_row(ui: &mut Ui, k: &str, v: &str) {
    ui.label(egui::RichText::new(k).color(mut_()));
    ui.add(egui::Label::new(v).wrap());
    ui.end_row();
}

impl App {
    pub(super) fn logo_tex(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if self.logo.is_none() {
            let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], include_bytes!("../icon.rgba"));
            self.logo = Some(ctx.load_texture("logo", img, egui::TextureOptions::LINEAR));
        }
        self.logo.clone()
    }

    pub(super) fn draw_toasts(&mut self, ctx: &egui::Context) {
        self.toasts.retain(|t| t.1.elapsed().as_secs_f32() < 2.6);
        if let Some(t) = self.toasts.last() {
            let msg = t.0.clone();
            egui::Area::new(egui::Id::new("toast")).order(egui::Order::Tooltip).anchor(Align2::CENTER_BOTTOM, [0.0, -44.0]).show(ctx, |ui| {
                egui::Frame::new().fill(Color32::from_rgb(33, 37, 43)).corner_radius(10).inner_margin(egui::Margin::symmetric(16, 9)).show(ui, |ui| {
                    ui.label(egui::RichText::new(format!("\u{2713}  {msg}")).color(Color32::WHITE).size(13.5));
                });
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    pub(super) fn new_dialogs(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        // ---------------------------------------------------------- welcome
        if self.welcome {
            let logo = self.logo_tex(ctx);
            let mut done = false;
            let mut cloud = false;
            let closed = modal_window(ctx, "Welcome to Search Everything", 520.0, |ui| {
                ui.horizontal(|ui| {
                    if let Some(t) = &logo {
                        ui.image((t.id(), vec2(56.0, 56.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("Find any file in an instant").size(17.0).strong());
                        ui.label(egui::RichText::new("Search Everything  \u{2022}  powered by Rust").color(acc()).size(12.5));
                        ui.label(egui::RichText::new(os!("On your PC and in the cloud, with one search box.", "On your Mac and in the cloud, with one search box.")).color(mut_()));
                    });
                });
                ui.add_space(10.0);
                for (n, t, d) in [
                    ("1", "Just start typing", "Results appear as you type. Use * and ? as wildcards, or press F1 for the full syntax."),
                    ("2", os!("Your drives are already covered", "Your Mac is already covered"), os!("Local drives and Google Drive, OneDrive or Dropbox folders synced to this PC are indexed automatically.", "Your home folder, Applications, external drives and Google Drive, OneDrive, Dropbox or iCloud folders on this Mac are indexed automatically. For Mail, Safari and other protected folders, add Search Everything under System Settings > Privacy & Security > Full Disk Access.")),
                    ("3", "Connect your accounts (optional)", "Adds online-only and shared files, web links, and other accounts. It needs a free client ID, with step-by-step help."),
                ] {
                    ui.horizontal_top(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 14.0, selbg());
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, n, f(14.0), acc());
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(t).strong());
                            ui.add(egui::Label::new(egui::RichText::new(d).color(mut_()).size(13.0)).wrap());
                        });
                    });
                    ui.add_space(6.0);
                }
                ui.add_space(6.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, "Get started") {
                        done = true;
                    }
                    if secondary(ui, "Connect cloud") {
                        cloud = true;
                        done = true;
                    }
                });
            });
            if closed || done {
                self.welcome = false;
                self.settings.welcomed = true;
                self.settings.save();
                if cloud {
                    acts.push(Act::Options(Tab::Cloud));
                }
            }
        }

        // ---------------------------------------------------------- help windows
        if let Some(h) = self.help {
            let logo = self.logo_tex(ctx);
            let mut set_q: Option<String> = None;
            let mut copy: Option<String> = None;
            let mut done = false;
            let title = match h {
                Help::Syntax => "Search syntax",
                Help::Regex => "Regular expressions",
                Help::About => "About Search Everything",
            };
            let counts = [self.srcs[0].ix.entries.len(), self.srcs[1].ix.entries.len(), self.srcs[2].ix.entries.len()];
            let closed = modal_window(ctx, title, 600.0, |ui| match h {
                Help::Syntax => {
                    ui.label(egui::RichText::new("Click an example to try it in the search box.").color(mut_()));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                        egui::Grid::new("syn").num_columns(3).spacing([14.0, 8.0]).show(ui, |ui| {
                            for (k, v, ex) in [
                                ("space", "AND: every word must match", "report 2024"),
                                ("a|b", "OR: either word", "jpg|png"),
                                ("-x", "NOT: exclude a word", "report -draft"),
                                ("\"a b\"", "exact phrase", "\"annual report\""),
                                ("* ?", "wildcards", "*.docx"),
                                ("ext:", "extensions", "ext:jpg;png;gif"),
                                ("size:", "file size", "size:>10mb"),
                                ("dm:", "date modified", "dm:thisweek"),
                                ("path:", "match the full path", "path:thesis"),
                                ("dir: file:", "folders only / files only", "dir: backup"),
                                ("cloud: local:", os!("cloud drives only / this PC only", "cloud drives only / this Mac only"), "cloud: pptx"),
                                ("src:", "one cloud service", "src:google budget"),
                                ("regex:", "regular expression", "regex:^IMG_\\d+"),
                                ("content:", "search inside files (txt, code, docx, xlsx, pptx)", "content:invoice ext:docx"),
                            ] {
                                ui.label(egui::RichText::new(k).strong().color(acc()));
                                ui.label(v);
                                if ui.link(ex).clicked() {
                                    set_q = Some(ex.to_string());
                                }
                                ui.end_row();
                            }
                        });
                    });
                }
                Help::Regex => {
                    ui.label(os!("Turn on the .* button next to the search box (Ctrl+R), or start a term with regex:", "Turn on the .* button next to the search box (Cmd+R), or start a term with regex:"));
                    ui.add_space(6.0);
                    egui::Grid::new("rx").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                        for (k, v) in [(".", "any character"), ("^  $", "start / end of the name"), ("* + ?", "zero or more / one or more / optional"), ("[abc]  [a-z]", "one of / a range"), ("\\d  \\w", "a digit / a word character"), ("(a|b)", "alternatives")] {
                            ui.label(egui::RichText::new(k).strong().color(acc()));
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("Examples (click to try)").strong());
                    for ex in ["regex:^IMG_\\d{4}\\.jpg$", "regex:\\.(docx|pdf)$"] {
                        if ui.link(ex).clicked() {
                            set_q = Some(ex.to_string());
                        }
                    }
                }
                Help::About => {
                    ui.horizontal(|ui| {
                        if let Some(t) = &logo {
                            ui.image((t.id(), vec2(72.0, 72.0)));
                        }
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new("Search Everything").size(24.0).strong());
                            ui.label(egui::RichText::new("powered by Rust").color(acc()).size(14.0));
                            ui.label(egui::RichText::new(format!("Version {}", crate::update::version())).color(mut_()));
                            ui.add(egui::Label::new(os!("Instant file search for Windows that also searches Google Drive, OneDrive and Dropbox.", "Instant file search for macOS that also searches Google Drive, OneDrive and Dropbox.")).wrap());
                        });
                    });
                    ui.add_space(10.0);
                    egui::Grid::new("ab").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                        kv_row(ui, "Publisher", "Dr. Ahmed Mortuza Saleque");
                        kv_row(ui, "Indexed", &format!(os!("{} on this PC, {} on other drives, {} in cloud accounts", "{} on this Mac, {} on other drives, {} in cloud accounts"), thousands(counts[0]), thousands(counts[1]), thousands(counts[2])));
                        kv_row(ui, "Data folder", &ev_cloud::data_dir().display().to_string());
                    });
                    ui.add_space(6.0);
                    #[cfg(windows)]
                    ui.add(egui::Label::new(egui::RichText::new("Optional AI search: EmbeddingGemma 2 (Google, Apache 2.0) on llama.cpp (MIT); method based on DigUp by Abdur Rahim (MIT).").color(mut_()).size(12.5)).wrap());
                    ui.label(egui::RichText::new("An independent Rust program, not affiliated with voidtools' Everything.").color(mut_()).size(12.5));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if secondary(ui, "Copy info") {
                            copy = Some(format!("Search Everything (powered by Rust) {} - {} local, {} other drives, {} cloud items", crate::update::version(), counts[0], counts[1], counts[2]));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary(ui, "Close") {
                                done = true;
                            }
                        });
                    });
                }
            });
            if let Some(q) = set_q {
                self.query = q;
                self.help = None;
            }
            if let Some(t) = copy {
                ctx.copy_text(t);
                self.toast("Copied version info");
            }
            if closed || done {
                self.help = None;
            }
        }

        // ---------------------------------------------------------- shortcuts
        if self.shortcuts {
            let closed = modal_window(ctx, "Keyboard shortcuts", 520.0, |ui| {
                egui::ScrollArea::vertical().max_height(430.0).show(ui, |ui| {
                    for (grp, items) in [
                        ("Search", vec![(os!("Ctrl+F", "Cmd+F"), "Focus the search box"), ("Esc", "Clear search (then hide)"), (os!("Ctrl+I / B / U / R", "Cmd+I / B / U / R"), "Case / whole word / path / regex"), ("F5", "Refresh results"), (os!("Ctrl+F5", "Cmd+F5"), "Re-scan drives now")]),
                        ("Results", vec![("Up / Down", "Move selection"), ("Enter", "Open"), (os!("Alt+Enter", "Option+Enter"), "Properties"), (os!("Ctrl+A", "Cmd+A"), "Select all"), (os!("Ctrl+C", "Cmd+C"), "Copy full path")]),
                        ("Window", vec![(os!("Alt+P", "Option+P"), "Details pane"), (os!("Ctrl+J", "Cmd+D"), os!("AI search on or off", "Dashboard")), (os!("Ctrl+D", "Cmd+,"), os!("Dashboard", "Options")), (os!("Ctrl+P", "Cmd+P"), "Options"), (os!("Ctrl+E", "Cmd+E"), "Export results"), ("F11", "Full screen"),
                            (os!("Ctrl+W", "Cmd+W"), os!("Close to tray", "Close window (keeps running in the menu bar)")), (os!("Ctrl+Q", "Cmd+Q"), os!("Exit", "Quit")), ("F1", "This list")]),
                    ] {
                        ui.label(egui::RichText::new(grp).strong().color(acc()));
                        egui::Grid::new(grp).num_columns(2).spacing([20.0, 5.0]).show(ui, |ui| {
                            for (k, d) in items {
                                ui.label(egui::RichText::new(k).strong());
                                ui.label(d);
                                ui.end_row();
                            }
                        });
                        ui.add_space(8.0);
                    }
                });
            });
            if closed {
                self.shortcuts = false;
            }
        }

        // ---------------------------------------------------------- confirm
        if let Some(c) = self.confirm {
            let mut ok = false;
            let mut no = false;
            let (title, text, btn) = match c {
                Confirm::Rebuild => ("Rebuild the index?", "Search Everything will throw away its current index and scan all drives again. Search keeps working with the old data until the new scan finishes. This can take a minute or two.", "Rebuild"),
                Confirm::Exit => ("Exit Search Everything?", "Searching and live updates stop until you start the program again.", "Exit"),
            };
            let closed = modal_window(ctx, title, 440.0, |ui| {
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, btn) {
                        ok = true;
                    }
                    if secondary(ui, "Cancel") {
                        no = true;
                    }
                });
            });
            if ok {
                self.confirm = None;
                acts.push(if c == Confirm::Rebuild { Act::Rebuild } else { Act::Exit });
            } else if closed || no {
                self.confirm = None;
            }
        }

        // ---------------------------------------------------------- properties
        if let Some(h) = self.props {
            let (name, parent, size, mt, is_dir, src) = self.info(h);
            let link = self.srcs[h.0 as usize].ix.links.get(&h.1).cloned();
            let tz = self.tz;
            let mut copy: Option<String> = None;
            let mut folder = false;
            let mut done = false;
            let full = self.full_path(h);
            let closed = modal_window(ctx, "Properties", 540.0, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&name).size(17.0).strong()).wrap());
                ui.add_space(8.0);
                egui::Grid::new("pr").num_columns(2).spacing([18.0, 7.0]).show(ui, |ui| {
                    let ext = name.rsplit_once('.').map(|x| x.1.to_uppercase()).unwrap_or_default();
                    kv_row(ui, "Type", &if is_dir { "Folder".to_string() } else if ext.is_empty() { "File".to_string() } else { format!("{ext} file") });
                    if !is_dir {
                        kv_row(ui, "Size", &format!("{}  ({} bytes)", human(size), thousands(size as usize)));
                    }
                    kv_row(ui, "Date modified", &fmt_local(mt, tz));
                    kv_row(ui, "Location", &parent);
                    kv_row(ui, "Source", [os!("This PC", "This Mac"), "Google Drive", "OneDrive", "Dropbox"].get(src as usize).copied().unwrap_or(""));
                    if let Some(l) = &link {
                        kv_row(ui, "Web link", l);
                    }
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, "Copy path") {
                        copy = Some(full.clone());
                    }
                    if secondary(ui, "Show in folder") {
                        folder = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary(ui, "Close") {
                            done = true;
                        }
                    });
                });
            });
            if let Some(t) = copy {
                ctx.copy_text(t);
                self.toast("Copied full path");
            }
            if folder {
                self.open_row(h, true);
            }
            if closed || done {
                self.props = None;
            }
        }

        // ---------------------------------------------------------- add bookmark
        if let Some(name) = self.bm_add.clone() {
            let mut name = name;
            let q = self.query.clone();
            let mut add = false;
            let mut cancel = false;
            let focus = self.bm_focus;
            let enter = self.enter;
            let closed = modal_window(ctx, "Add to bookmarks", 460.0, |ui| {
                ui.label(egui::RichText::new("Search").color(mut_()).size(12.0));
                ui.label(egui::RichText::new(if q.is_empty() { "(empty search)" } else { &q }).strong());
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Name").color(mut_()).size(12.0));
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY).hint_text("Give this search a name"));
                if focus {
                    r.request_focus();
                }
                if enter && !name.trim().is_empty() {
                    add = true;
                }
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, "Add") && !name.trim().is_empty() {
                        add = true;
                    }
                    if secondary(ui, "Cancel") {
                        cancel = true;
                    }
                });
            });
            self.bm_focus = false;
            if add {
                self.settings.bookmarks.push((name.trim().to_string(), q));
                self.settings.save();
                self.bm_add = None;
                self.toast("Bookmark added");
            } else if closed || cancel {
                self.bm_add = None;
            } else {
                self.bm_add = Some(name);
            }
        }

        // ---------------------------------------------------------- organize bookmarks
        if self.bm_org {
            let mut bms = self.settings.bookmarks.clone();
            let mut del: Option<usize> = None;
            let mut mv: Option<(usize, i32)> = None;
            let mut done = false;
            let closed = modal_window(ctx, "Organize bookmarks", 600.0, |ui| {
                if bms.is_empty() {
                    ui.label(egui::RichText::new("No bookmarks yet. Use Bookmarks > Add to Bookmarks to save a search.").color(mut_()));
                }
                egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                    for (i, (n, q)) in bms.iter_mut().enumerate() {
                        egui::Frame::new().stroke(Stroke::new(1.0, lin())).corner_radius(8).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(n).desired_width(150.0));
                                ui.add(egui::TextEdit::singleline(q).desired_width((ui.available_width() - 110.0).max(80.0)).text_color(mut_()));
                                if ui.small_button("\u{25B2}").on_hover_text("Move up").clicked() {
                                    mv = Some((i, -1));
                                }
                                if ui.small_button("\u{25BC}").on_hover_text("Move down").clicked() {
                                    mv = Some((i, 1));
                                }
                                if ui.small_button("\u{2715}").on_hover_text("Delete").clicked() {
                                    del = Some(i);
                                }
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, "Done") {
                        done = true;
                    }
                });
            });
            if let Some(i) = del {
                bms.remove(i);
            }
            if let Some((i, d)) = mv {
                let j = i as i32 + d;
                if j >= 0 && (j as usize) < bms.len() {
                    bms.swap(i, j as usize);
                }
            }
            if bms != self.settings.bookmarks {
                self.settings.bookmarks = bms;
                self.settings.save();
            }
            if closed || done {
                self.bm_org = false;
            }
        }
    }
}
