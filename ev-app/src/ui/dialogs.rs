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
                    if ui.add(egui::Button::new(egui::RichText::new("\u{2715}").color(mut_())).frame(false)).on_hover_text(tr("关闭 (Esc)", "Close (Esc)")).clicked() {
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
            let closed = modal_window(ctx, tr("欢迎使用 Search Everything", "Welcome to Search Everything"), 520.0, |ui| {
                ui.horizontal(|ui| {
                    if let Some(t) = &logo {
                        ui.image((t.id(), vec2(56.0, 56.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(tr("瞬时查找任何文件", "Find any file in an instant")).size(17.0).strong());
                        ui.label(egui::RichText::new(tr("Search Everything  \u{2022}  由 Rust 驱动", "Search Everything  \u{2022}  powered by Rust")).color(acc()).size(12.5));
                        ui.label(egui::RichText::new(tr(os!("本地电脑与云端文件，一个搜索框全部搞定。", "这台 Mac 与云端文件，一个搜索框全部搞定。"), os!("On your PC and in the cloud, with one search box.", "On your Mac and in the cloud, with one search box."))).color(mut_()));
                    });
                });
                ui.add_space(10.0);
                for (n, t, d) in [
                    ("1", tr("直接开始输入", "Just start typing"), tr("输入时即刻显示结果。支持 * 和 ? 通配符，按 F1 查看完整搜索语法。", "Results appear as you type. Use * and ? as wildcards, or press F1 for the full syntax.")),
                    ("2", tr(os!("本地磁盘已自动覆盖", "您的 Mac 已自动覆盖"), os!("Your drives are already covered", "Your Mac is already covered")), tr(os!("本地磁盘以及已同步到此电脑的 Google Drive、OneDrive 或 Dropbox 文件夹会自动建立索引。", "主文件夹、应用程序、外接磁盘以及已同步到此 Mac 的 Google Drive、OneDrive、Dropbox 或 iCloud 文件夹会自动建立索引。如需搜索邮件、Safari 等受保护文件夹，请在“系统设置 > 隐私与安全性 > 完全磁盘访问权限”中添加 Search Everything。"), os!("Local drives and Google Drive, OneDrive or Dropbox folders synced to this PC are indexed automatically.", "Your home folder, Applications, external drives and Google Drive, OneDrive, Dropbox or iCloud folders on this Mac are indexed automatically. For Mail, Safari and other protected folders, add Search Everything under System Settings > Privacy & Security > Full Disk Access."))),
                    ("3", tr("连接云盘账号（可选）", "Connect your accounts (optional)"), tr("支持搜索仅在线文件、共享文件及其他账号。需要免费申请 Client ID，内置分步引导。", "Adds online-only and shared files, web links, and other accounts. It needs a free client ID, with step-by-step help.")),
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
                    if primary(ui, tr("开始使用", "Get started")) {
                        done = true;
                    }
                    if secondary(ui, tr("连接云盘", "Connect cloud")) {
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
                Help::Syntax => tr("搜索语法", "Search syntax"),
                Help::Regex => tr("正则表达式", "Regular expressions"),
                Help::About => tr("关于 Search Everything", "About Search Everything"),
            };
            let counts = [self.srcs[0].ix.entries.len(), self.srcs[1].ix.entries.len(), self.srcs[2].ix.entries.len()];
            let closed = modal_window(ctx, title, 600.0, |ui| match h {
                Help::Syntax => {
                    ui.label(egui::RichText::new(tr("点击右侧示例即可在搜索框中试用。", "Click an example to try it in the search box.")).color(mut_()));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                        egui::Grid::new("syn").num_columns(3).spacing([14.0, 8.0]).show(ui, |ui| {
                            for (k, v, ex) in [
                                (tr("空格", "space"), tr("与 (AND)：必须同时包含所有词", "AND: every word must match"), "report 2024"),
                                ("a|b", tr("或 (OR)：包含任意一个词", "OR: either word"), "jpg|png"),
                                ("-x", tr("非 (NOT)：排除某个词", "NOT: exclude a word"), "report -draft"),
                                ("\"a b\"", tr("精确短语匹配", "exact phrase"), "\"annual report\""),
                                ("* ?", tr("通配符", "wildcards"), "*.docx"),
                                ("ext:", tr("按扩展名筛选", "extensions"), "ext:jpg;png;gif"),
                                ("size:", tr("按文件大小筛选", "file size"), "size:>10mb"),
                                ("dm:", tr("按修改日期筛选", "date modified"), "dm:thisweek"),
                                ("path:", tr("匹配完整路径", "match the full path"), "path:thesis"),
                                ("dir: file:", tr("仅文件夹 / 仅文件", "folders only / files only"), "dir: backup"),
                                ("cloud: local:", tr(os!("仅云盘 / 仅本机", "仅云盘 / 仅此 Mac"), os!("cloud drives only / this PC only", "cloud drives only / this Mac only")), "cloud: pptx"),
                                ("src:", tr("指定云盘服务", "one cloud service"), "src:google budget"),
                                ("regex:", tr("正则表达式", "regular expression"), "regex:^IMG_\\d+"),
                                ("content:", tr("搜索文件内容 (txt, 代码, docx, xlsx, pptx)", "search inside files (txt, code, docx, xlsx, pptx)"), "content:invoice ext:docx"),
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
                    ui.label(tr(os!("点击搜索框旁的 .* 按钮（Ctrl+R），或在词前加上 regex:", "点击搜索框旁的 .* 按钮（Cmd+R），或在词前加上 regex:"), os!("Turn on the .* button next to the search box (Ctrl+R), or start a term with regex:", "Turn on the .* button next to the search box (Cmd+R), or start a term with regex:")));
                    ui.add_space(6.0);
                    egui::Grid::new("rx").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                        for (k, v) in [(".", tr("任意单个字符", "any character")), ("^  $", tr("文件名开头 / 结尾", "start / end of the name")), ("* + ?", tr("0 次或多次 / 1 次或多次 / 0 或 1 次", "zero or more / one or more / optional")), ("[abc]  [a-z]", tr("字符集 / 字符范围", "one of / a range")), ("\\d  \\w", tr("数字 / 单词字符", "a digit / a word character")), ("(a|b)", tr("多选分支", "alternatives"))] {
                            ui.label(egui::RichText::new(k).strong().color(acc()));
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(tr("示例（点击试用）", "Examples (click to try)")).strong());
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
                            ui.label(egui::RichText::new(tr("由 Rust 驱动", "powered by Rust")).color(acc()).size(14.0));
                            ui.label(egui::RichText::new(format!("{} {}", tr("版本", "Version"), crate::update::version())).color(mut_()));
                            ui.add(egui::Label::new(tr(os!("适用于 Windows 的瞬时文件搜索工具，同时支持搜索 Google Drive、OneDrive 和 Dropbox。", "适用于 macOS 的瞬时文件搜索工具，同时支持搜索 Google Drive、OneDrive 和 Dropbox。"), os!("Instant file search for Windows that also searches Google Drive, OneDrive and Dropbox.", "Instant file search for macOS that also searches Google Drive, OneDrive and Dropbox."))).wrap());
                        });
                    });
                    ui.add_space(10.0);
                    egui::Grid::new("ab").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                        kv_row(ui, tr("作者", "Publisher"), "Dr. Ahmed Mortuza Saleque");
                        let indexed = if is_zh() {
                            format!(os!("本机 {} 项，其他磁盘 {} 项，云盘账号 {} 项", "此 Mac {} 项，其他磁盘 {} 项，云盘账号 {} 项"), thousands(counts[0]), thousands(counts[1]), thousands(counts[2]))
                        } else {
                            format!(os!("{} on this PC, {} on other drives, {} in cloud accounts", "{} on this Mac, {} on other drives, {} in cloud accounts"), thousands(counts[0]), thousands(counts[1]), thousands(counts[2]))
                        };
                        kv_row(ui, tr("已索引", "Indexed"), &indexed);
                        kv_row(ui, tr("数据目录", "Data folder"), &ev_cloud::data_dir().display().to_string());
                    });
                    ui.add_space(6.0);
                    #[cfg(windows)]
                    ui.add(egui::Label::new(egui::RichText::new(tr("可选 AI 搜索：基于 llama.cpp (MIT) 运行 EmbeddingGemma 2 (Google, Apache 2.0)；方法基于 Abdur Rahim 的 DigUp (MIT)。", "Optional AI search: EmbeddingGemma 2 (Google, Apache 2.0) on llama.cpp (MIT); method based on DigUp by Abdur Rahim (MIT).")).color(mut_()).size(12.5)).wrap());
                    ui.label(egui::RichText::new(tr("独立开发的 Rust 程序，与 voidtools 的 Everything 无关。", "An independent Rust program, not affiliated with voidtools' Everything.")).color(mut_()).size(12.5));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if secondary(ui, tr("复制信息", "Copy info")) {
                            copy = Some(if is_zh() {
                                format!("Search Everything (powered by Rust) {} - 本机 {} 项, 其他磁盘 {} 项, 云盘 {} 项", crate::update::version(), counts[0], counts[1], counts[2])
                            } else {
                                format!("Search Everything (powered by Rust) {} - {} local, {} other drives, {} cloud items", crate::update::version(), counts[0], counts[1], counts[2])
                            });
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary(ui, tr("关闭", "Close")) {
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
                self.toast(tr("已复制版本信息", "Copied version info"));
            }
            if closed || done {
                self.help = None;
            }
        }

        // ---------------------------------------------------------- shortcuts
        if self.shortcuts {
            let closed = modal_window(ctx, tr("快捷键", "Keyboard shortcuts"), 520.0, |ui| {
                egui::ScrollArea::vertical().max_height(430.0).show(ui, |ui| {
                    for (grp, items) in [
                        (tr("搜索", "Search"), vec![(os!("Ctrl+F", "Cmd+F"), tr("聚焦搜索框", "Focus the search box")), ("Esc", tr("清空搜索（再次按则隐藏窗口）", "Clear search (then hide)")), (os!("Ctrl+I / B / U / R", "Cmd+I / B / U / R"), tr("区分大小写 / 全词匹配 / 匹配路径 / 正则表达式", "Case / whole word / path / regex")), ("F5", tr("刷新结果", "Refresh results")), (os!("Ctrl+F5", "Cmd+F5"), tr("立即重新扫描磁盘", "Re-scan drives now"))]),
                        (tr("结果列表", "Results"), vec![(tr("上 / 下方向键", "Up / Down"), tr("移动选中项", "Move selection")), ("Enter", tr("打开", "Open")), (os!("Alt+Enter", "Option+Enter"), tr("属性", "Properties")), (os!("Ctrl+A", "Cmd+A"), tr("全选", "Select all")), (os!("Ctrl+C", "Cmd+C"), tr("复制完整路径", "Copy full path"))]),
                        (tr("窗口", "Window"), vec![(os!("Alt+P", "Option+P"), tr("详情面板", "Details pane")), (os!("Ctrl+J", "Cmd+D"), tr(os!("开启或关闭 AI 搜索", "概览仪表盘"), os!("AI search on or off", "Dashboard"))), (os!("Ctrl+D", "Cmd+,"), tr(os!("概览仪表盘", "选项"), os!("Dashboard", "Options"))), (os!("Ctrl+P", "Cmd+P"), tr("选项", "Options")), (os!("Ctrl+E", "Cmd+E"), tr("导出结果", "Export results")), ("F11", tr("全屏", "Full screen")),
                            (os!("Ctrl+W", "Cmd+W"), tr(os!("关闭到托盘", "关闭窗口（在菜单栏保持运行）"), os!("Close to tray", "Close window (keeps running in the menu bar)"))), (os!("Ctrl+Q", "Cmd+Q"), tr("退出", os!("Exit", "Quit"))), ("F1", tr("显示此快捷键列表", "This list"))]),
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
                Confirm::Rebuild => (tr("重建索引？", "Rebuild the index?"), tr("Search Everything 将丢弃当前索引并重新扫描所有磁盘。扫描完成前仍可继续使用旧数据搜索，重建可能需要一两分钟。", "Search Everything will throw away its current index and scan all drives again. Search keeps working with the old data until the new scan finishes. This can take a minute or two."), tr("重建", "Rebuild")),
                Confirm::Exit => (tr("退出 Search Everything？", "Exit Search Everything?"), tr("退出后将停止搜索和实时更新，直到下次启动程序。", "Searching and live updates stop until you start the program again."), tr("退出", "Exit")),
            };
            let closed = modal_window(ctx, title, 440.0, |ui| {
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, btn) {
                        ok = true;
                    }
                    if secondary(ui, tr("取消", "Cancel")) {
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
            let closed = modal_window(ctx, tr("属性", "Properties"), 540.0, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&name).size(17.0).strong()).wrap());
                ui.add_space(8.0);
                egui::Grid::new("pr").num_columns(2).spacing([18.0, 7.0]).show(ui, |ui| {
                    let ext = name.rsplit_once('.').map(|x| x.1.to_uppercase()).unwrap_or_default();
                    let kind = if is_dir { tr("文件夹", "Folder").to_string() } else if ext.is_empty() { tr("文件", "File").to_string() } else if is_zh() { format!("{ext} 文件") } else { format!("{ext} file") };
                    kv_row(ui, tr("类型", "Type"), &kind);
                    if !is_dir {
                        kv_row(ui, tr("大小", "Size"), &format!("{}  ({} {})", human(size), thousands(size as usize), tr("字节", "bytes")));
                    }
                    kv_row(ui, tr("修改日期", "Date modified"), &fmt_local(mt, tz));
                    kv_row(ui, tr("位置", "Location"), &parent);
                    kv_row(ui, tr("来源", "Source"), [tr(os!("本机", "此 Mac"), os!("This PC", "This Mac")), "Google Drive", "OneDrive", "Dropbox"].get(src as usize).copied().unwrap_or(""));
                    if let Some(l) = &link {
                        kv_row(ui, tr("网页链接", "Web link"), l);
                    }
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary(ui, tr("复制路径", "Copy path")) {
                        copy = Some(full.clone());
                    }
                    if secondary(ui, tr("打开所在文件夹", "Show in folder")) {
                        folder = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary(ui, tr("关闭", "Close")) {
                            done = true;
                        }
                    });
                });
            });
            if let Some(t) = copy {
                ctx.copy_text(t);
                self.toast(tr("已复制完整路径", "Copied full path"));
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
            let closed = modal_window(ctx, tr("添加到书签", "Add to bookmarks"), 460.0, |ui| {
                ui.label(egui::RichText::new(tr("搜索条件", "Search")).color(mut_()).size(12.0));
                ui.label(egui::RichText::new(if q.is_empty() { tr("（空搜索）", "(empty search)") } else { &q }).strong());
                ui.add_space(8.0);
                ui.label(egui::RichText::new(tr("名称", "Name")).color(mut_()).size(12.0));
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY).hint_text(tr("为此搜索命名", "Give this search a name")));
                if focus {
                    r.request_focus();
                }
                if enter && !name.trim().is_empty() {
                    add = true;
                }
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, tr("添加", "Add")) && !name.trim().is_empty() {
                        add = true;
                    }
                    if secondary(ui, tr("取消", "Cancel")) {
                        cancel = true;
                    }
                });
            });
            self.bm_focus = false;
            if add {
                self.settings.bookmarks.push((name.trim().to_string(), q));
                self.settings.save();
                self.bm_add = None;
                self.toast(tr("已添加书签", "Bookmark added"));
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
            let closed = modal_window(ctx, tr("管理书签", "Organize bookmarks"), 600.0, |ui| {
                if bms.is_empty() {
                    ui.label(egui::RichText::new(tr("暂无书签。可通过“书签 > 添加到书签”保存常用搜索。", "No bookmarks yet. Use Bookmarks > Add to Bookmarks to save a search.")).color(mut_()));
                }
                egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                    for (i, (n, q)) in bms.iter_mut().enumerate() {
                        egui::Frame::new().stroke(Stroke::new(1.0, lin())).corner_radius(8).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(n).desired_width(150.0));
                                ui.add(egui::TextEdit::singleline(q).desired_width((ui.available_width() - 110.0).max(80.0)).text_color(mut_()));
                                if ui.small_button("\u{25B2}").on_hover_text(tr("上移", "Move up")).clicked() {
                                    mv = Some((i, -1));
                                }
                                if ui.small_button("\u{25BC}").on_hover_text(tr("下移", "Move down")).clicked() {
                                    mv = Some((i, 1));
                                }
                                if ui.small_button("\u{2715}").on_hover_text(tr("删除", "Delete")).clicked() {
                                    del = Some(i);
                                }
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary(ui, tr("完成", "Done")) {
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
