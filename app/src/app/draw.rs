//! Drawing the window: its bars, the panels on the left, and the tab groups.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Align2, Color32, Frame, Layout, Margin, Panel, PointerButton, Rect, RichText, Sense,
    TextStyle, Ui, UiBuilder, pos2, vec2,
};

use super::*;
use crate::icons::{self, Icon};
use crate::tab::Tab;
use crate::theme::TERMINAL;
use crate::settings::Command;
use crate::widgets::{self, Entry};

/// What drawing a tab group found.
#[derive(Default)]
struct Found {
    /// What was asked of each tab: the tab, and what to do.
    asks: Vec<(usize, Do)>,
    /// The group should be the one the keyboard goes to.
    touched: bool,
    /// Files dropped on the terminal of a tab.
    dropped: Vec<(usize, Vec<PathBuf>)>,
}

/// A bar of the window's own: flat, in one colour, with `margin` above and below
/// what it holds.
fn band(color: Color32, margin: i8) -> Frame {
    Frame::NONE.fill(color).inner_margin(Margin::symmetric(0, margin))
}

/// The rectangle of group `index` given proportional `weights` over `area`.
fn share_weighted(area: Rect, weights: &[f32], index: usize, arrangement: Arrangement) -> Rect {
    let gap = 5.0;
    let count = weights.len().max(1);
    let total_w: f32 = weights.iter().copied().sum::<f32>().max(0.01);
    let before: f32 = weights[..index].iter().copied().sum();
    let frac = weights[index] / total_w;
    match arrangement {
        Arrangement::Row => {
            let avail = (area.width() - gap * (count - 1) as f32).max(1.0);
            let x = area.left() + avail * (before / total_w) + gap * index as f32;
            Rect::from_min_size(pos2(x, area.top()), vec2(avail * frac, area.height()))
        },
        Arrangement::Column => {
            let avail = (area.height() - gap * (count - 1) as f32).max(1.0);
            let y = area.top() + avail * (before / total_w) + gap * index as f32;
            Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), avail * frac))
        },
    }
}

/// A button with an icon that stands for one thing.
fn press(ui: &mut Ui, icon: Icon, tip: &str, action: Do) -> Option<Do> {
    widgets::icon_button(ui, Some(icon), "", tip, false).clicked().then_some(action)
}

/// One of the two buttons that page through the tabs; `on` says whether it can.
fn step(ui: &mut Ui, icon: Icon, tip: &str, colors: Colors, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    if on && response.hovered() {
        ui.painter().rect_filled(rect, 2.0, colors.hover);
    }
    let color = if on { colors.text } else { colors.muted.gamma_multiply(0.5) };
    icons::paint(ui.painter(), icon, rect.center(), 10.0, color);
    response.on_hover_text(tip).clicked() && on
}

/// The last folder of a path.
fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl App {
    pub(super) fn draw(&mut self, ui: &mut Ui) {
        self.workbench_header(ui);
        if self.bars.address {
            self.quick_ribbon(ui);
        }
        if self.bars.status {
            self.status_bar(ui);
        }
        self.dock(ui);
        self.workspace(ui);
        // The files that are in a window of their own.
        for group in &mut self.groups {
            for tab in &mut group.tabs {
                tab.show_files(ui);
            }
        }
        self.prompts(ui);
        self.properties(ui);
        self.ask_dialog(ui);
        self.options_dialog(ui);
        self.transfer_dialog(ui);
        self.keygen_dialog(ui);
        self.host_keys_dialog(ui);
        self.about_dialog(ui);
        self.retitle(ui.ctx());
    }

    /// Unified modern Workbench Header: Crab emblem + Menus | Centered Quick-Connect Omnibox | Skin Switcher + Actions.
    fn workbench_header(&mut self, ui: &mut Ui) {
        let mut action = None;
        let colors = self.colors;
        let skin = self.settings.theme;
        Panel::top("header").exact_size(HEADER).frame(band(colors.chrome, 4)).show_separator_line(false).show(ui, |ui| {
            let bar_rect = ui.max_rect();
            ui.painter().hline(bar_rect.x_range(), bar_rect.bottom() - 0.5, egui::Stroke::new(1.0, colors.line));
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                if let Some(logo) = &self.logo {
                    let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                    ui.painter().image(logo.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    if resp.on_hover_text(t("About CrabShell")).clicked() {
                        action = Some(Do::About);
                    }
                    ui.add_space(4.0);
                }
                let mut bar = |name: &str, entries: Vec<Entry<Do>>| {
                    let resp = ui.add(egui::Button::new(name).frame(false));
                    if let Some(Some(found)) = egui::Popup::menu(&resp).show(|ui| widgets::menu(ui, &entries)).map(|inner| inner.inner) {
                        action = Some(found);
                    }
                };
                bar(t("File"), self.file_menu());
                bar(t("Edit"), edit_menu());
                bar(t("View"), self.view_menu());
                bar(t("Tools"), vec![
                    Entry::item(t("Import from ~/.ssh/config"), "", Do::ImportSshConfig),
                    Entry::item(t("SSH Key Generator…"), "", Do::Keygen),
                    Entry::item(t("Host Key Manager…"), "", Do::HostKeys),
                    Entry::Separator,
                    Entry::item(t("Options…"), "", Do::Options),
                ]);
                bar(t("Window"), self.window_menu());
                bar(t("Help"), vec![Entry::item(t("About CrabShell"), "", Do::About)]);

                // Integrated centered Quick-Connect Omnibox (Alt+D).
                let right_reserve = 220.0;
                let avail = (ui.available_width() - right_reserve).max(160.0);
                let omni_w = (avail - 36.0).clamp(160.0, 380.0);
                let pad_left = ((avail - omni_w - 28.0) * 0.45).max(8.0);
                ui.add_space(pad_left);
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.address)
                        .hint_text(t("Quick connect: user@host:port or session (Alt+D)"))
                        .desired_width(omni_w),
                );
                if std::mem::take(&mut self.address_focus) {
                    field.request_focus();
                }
                if field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                    action = Some(Do::Address);
                }
                let history: Vec<Entry<Do>> = self.sessions.recent.iter().enumerate().map(|(index, address)| Entry::item(address, "", Do::Recent(index))).collect();
                let history = if history.is_empty() { vec![Entry::off(t("No recent addresses"), "")] } else { history };
                action = widgets::icon_menu(ui, Some(Icon::Chevron), "", "Recent connections", &history).or(action);

                // Right-aligned Skin Switcher pill + SFTP + Options + Fullscreen.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(8.0);
                    action = press(ui, Icon::FullScreen, t("Full Screen"), Do::FullScreen).or(action);
                    action = press(ui, Icon::Options, t("Appearance & Options"), Do::Options).or(action);
                    action = press(ui, Icon::Transfer, t("Open File Transfer"), Do::Transfer).or(action);
                    let skins: Vec<Entry<Do>> = Theme::ALL
                        .iter()
                        .map(|&s| Entry::radio(s.label(), "", s == skin, Do::Skin(s)))
                        .collect();
                    let skin_btn = widgets::icon_menu(ui, None, skin.short_label(), t("Skin"), &skins);
                    action = skin_btn.or(action);
                });
            });
        });
        if let Some(action) = action {
            let tab = self.current().unwrap_or(0);
            self.act(ui.ctx(), self.focused, tab, action);
        }
    }

    fn file_menu(&self) -> Vec<Entry<Do>> {
        let recent: Vec<Entry<Do>> = self.sessions.recent.iter().enumerate().map(|(index, address)| Entry::item(address, "", Do::Recent(index))).collect();
        let recent = if recent.is_empty() { vec![Entry::off(t("No sessions yet"), "")] } else { recent };
        let log_label = if self.current_tab().is_some_and(Tab::is_logging) { t("Stop Logging") } else { t("Start Logging") };
        vec![
            Entry::menu(t("New"), vec![Entry::item(t("Session…"), "Alt+N", Do::NewSession), Entry::item(t("Folder…"), "", Do::NewFolder)]),
            Entry::item(t("Open"), "Alt+O", Do::OpenManager),
            Entry::menu(t("Recent Sessions"), recent),
            Entry::Separator,
            Entry::item(t("Disconnect"), "Alt+C", Do::Disconnect),
            Entry::item(t("Reconnect"), "Ctrl+Shift+R", Do::Reconnect),
            Entry::item(log_label, "", Do::ToggleLog),
            Entry::Separator,
            Entry::item(t("Import…"), "", Do::Import),
            Entry::item(t("Export…"), "", Do::Export),
            Entry::Separator,
            Entry::item(t("Properties…"), "Alt+P", Do::Properties),
            Entry::Separator,
            Entry::item(t("Exit"), "", Do::Exit),
        ]
    }

    fn view_menu(&self) -> Vec<Entry<Do>> {
        let shown = |panel| self.dock.open == panel && self.dock.expanded;
        let skins: Vec<Entry<Do>> = Theme::ALL
            .iter()
            .map(|&s| Entry::radio(s.label(), "", s == self.settings.theme, Do::Skin(s)))
            .collect();
        let langs: Vec<Entry<Do>> = Lang::ALL
            .iter()
            .map(|&l| Entry::radio(l.label(), "", l == self.settings.language, Do::Language(l)))
            .collect();
        vec![
            Entry::menu(t("Skin"), skins),
            Entry::menu(t("Language"), langs),
            Entry::Separator,
            Entry::check(t("Session Manager"), "Alt+M", shown(Pane::Sessions), Do::Pane(Pane::Sessions)),
            Entry::check(t("Tab Manager"), "", shown(Pane::Tabs), Do::Pane(Pane::Tabs)),
            Entry::check(t("File Manager"), "", shown(Pane::Files), Do::Pane(Pane::Files)),
            Entry::check(t("Quick Commands"), "", shown(Pane::Commands), Do::Pane(Pane::Commands)),
            Entry::check(t("SSH Tunnels"), "", shown(Pane::Tunnels), Do::Pane(Pane::Tunnels)),
            Entry::Separator,
            Entry::check(t("Command Bar"), "", self.bars.compose, Do::Bar(Bar::Compose)),
            Entry::check(t("Quick Ribbon"), "", self.bars.address, Do::Bar(Bar::Address)),
            Entry::check(t("Status Bar"), "", self.bars.status, Do::Bar(Bar::Status)),
            Entry::Separator,
            Entry::check(t("Always on Top"), "Alt+A", self.on_top, Do::OnTop),
            Entry::item(t("Full Screen"), "Alt+Enter", Do::FullScreen),
        ]
    }

    fn window_menu(&self) -> Vec<Entry<Do>> {
        let mut entries = vec![
            Entry::item(t("New Local Tab"), "Shift+Alt+N", Do::NewTab),
            Entry::item(t("Duplicate Terminal"), "Ctrl+Alt+T", Do::NewTerminal),
            Entry::item(t("New Window"), "Ctrl+Alt+N", Do::NewWindow),
            Entry::item(t("Open File Transfer"), "Ctrl+Alt+F", Do::Transfer),
            Entry::Separator,
            Entry::menu(t("Split Workspace"), vec![
                Entry::item(t("Split Right"), "", Do::NewGroup(Arrangement::Row)),
                Entry::item(t("Split Down"), "", Do::NewGroup(Arrangement::Column)),
                Entry::Separator,
                Entry::radio(t("Side by Side"), "", self.arrangement == Arrangement::Row, Do::Arrange(Arrangement::Row)),
                Entry::radio(t("Stacked"), "", self.arrangement == Arrangement::Column, Do::Arrange(Arrangement::Column)),
                if self.groups.len() > 1 { Entry::item(t("Merge All Panes"), "", Do::Merge) } else { Entry::off(t("Merge All Panes"), "") },
            ]),
            Entry::Separator,
            Entry::item(t("Next Tab"), "Ctrl+Tab", Do::NextTab),
            Entry::item(t("Previous Tab"), "Ctrl+Shift+Tab", Do::PreviousTab),
            Entry::item(t("Next Pane"), "Alt+Right", Do::NextGroup),
            Entry::item(t("Previous Pane"), "Alt+Left", Do::PreviousGroup),
            Entry::item(t("Rename Tab…"), "", Do::RenameTab),
            Entry::Separator,
            Entry::item(t("Close Tab"), "Ctrl+Shift+F4", Do::CloseTab),
            Entry::item(t("Close Other Tabs"), "", Do::CloseOthers),
            Entry::item(t("Close All Tabs"), "", Do::CloseAll),
        ];
        let others: Vec<Entry<Do>> = (0..self.groups.len()).filter(|group| *group != self.focused).map(|group| Entry::item(format!("Pane {}", group + 1), "", Do::MoveTo(group))).collect();
        if !others.is_empty() {
            entries.insert(6, Entry::menu("Move Tab to Pane", others));
        }
        entries
    }

    /// Compact second-tier Action & Pinned Favorites Ribbon.
    fn quick_ribbon(&mut self, ui: &mut Ui) {
        let mut action = None;
        let colors = self.colors;
        Panel::top("ribbon").exact_size(RIBBON).frame(band(colors.strip, 3)).show_separator_line(false).show(ui, |ui| {
            let bar_rect = ui.max_rect();
            ui.painter().hline(bar_rect.x_range(), bar_rect.bottom() - 0.5, egui::Stroke::new(1.0, colors.line));
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing.x = 4.0;
                action = press(ui, Icon::New, t("New Session…"), Do::NewSession).or(action);
                action = press(ui, Icon::Terminal, t("Duplicate Terminal"), Do::NewTerminal).or(action);
                action = press(ui, Icon::Reconnect, t("Reconnect"), Do::Reconnect).or(action);
                action = press(ui, Icon::Disconnect, t("Disconnect"), Do::Disconnect).or(action);
                ui.separator();
                action = widgets::icon_menu(ui, Some(Icon::TabGroup), "", t("Split Workspace"), &[
                    Entry::item(t("Split Right"), "", Do::NewGroup(Arrangement::Row)),
                    Entry::item(t("Split Down"), "", Do::NewGroup(Arrangement::Column)),
                    Entry::Separator,
                    Entry::item(t("Merge All Panes"), "", Do::Merge),
                ]).or(action);
                let font = self.current_tab().map(Tab::font_size).unwrap_or(self.settings.font);
                let sizes = [10.0, 11.0, 12.0, 13.0, 14.0, 16.0, 18.0, 20.0, 24.0];
                let sizes: Vec<Entry<Do>> = sizes.iter().map(|size| Entry::radio(format!("{size:.0} pt"), "", (font - size).abs() < 0.05, Do::Font(*size))).collect();
                action = widgets::icon_menu(ui, None, "Aa", t("Font Size:"), &sizes).or(action);
                ui.separator();

                // Pinned favorite sessions as sleek pills.
                let pin_btn = ui.small_button(t("+ Pin")).on_hover_text(t("Pin frequent sessions here"));
                if pin_btn.clicked() {
                    action = action.or(Some(Do::Remember));
                }
                if self.sessions.links.is_empty() {
                    ui.label(RichText::new(t("Pin frequent sessions here")).small().weak());
                } else {
                    for (index, label) in self.sessions.links.iter().enumerate() {
                        let btn = ui.small_button(label).on_hover_text(t("Connect"));
                        if btn.clicked() {
                            action = action.or(Some(Do::Link(index)));
                        }
                        btn.context_menu(|ui| {
                            if ui.button(t("Unpin")).clicked() {
                                action = Some(Do::Unlink(index));
                                ui.close();
                            }
                        });
                    }
                }
            });
        });
        if let Some(action) = action {
            let tab = self.current().unwrap_or(0);
            self.act(ui.ctx(), self.focused, tab, action);
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let mut pick_skin = None;
        let mut open_tunnels = false;
        let skin = self.settings.theme;
        Panel::bottom("status").exact_size(STATUS).frame(band(self.colors.chrome, 2)).show_separator_line(false).show(ui, |ui| {
            let bar_rect = ui.max_rect();
            ui.painter().hline(bar_rect.x_range(), bar_rect.top() + 0.5, egui::Stroke::new(1.0, self.colors.line));
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let mode = if self.to_all { t("Target: All Tabs") } else { t("Target: Active Tab") };
                let response = ui.add(egui::Button::new(RichText::new(mode).small()).frame(false));
                let ways = [
                    Entry::radio(t("Send command to active tab"), "", !self.to_all, false),
                    Entry::radio(t("Broadcast to all tabs in pane"), "", self.to_all, true),
                ];
                if let Some(all) = egui::Popup::menu(&response).show(|ui| widgets::menu(ui, &ways)).and_then(|inner| inner.inner) {
                    self.to_all = all;
                }
                ui.separator();
                let skin_resp = ui.add(egui::Button::new(RichText::new(format!("{}: {}", t("Skin"), skin.short_label())).small().color(self.colors.accent)).frame(false));
                let skins: Vec<Entry<Theme>> = Theme::ALL.iter().map(|&s| Entry::radio(s.label(), "", s == skin, s)).collect();
                if let Some(chosen) = egui::Popup::menu(&skin_resp).show(|ui| widgets::menu(ui, &skins)).and_then(|inner| inner.inner) {
                    pick_skin = Some(chosen);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(8.0);
                    if let Some((msg, at)) = &self.notice {
                        if at.elapsed() < Duration::from_secs(6) {
                            ui.label(RichText::new(msg).small().color(self.colors.accent));
                            ui.separator();
                        }
                    }
                    if let Some(tab) = self.groups.get(self.focused).and_then(|group| group.tabs.get(group.active)) {
                        ui.label(RichText::new(tab.status()).small().weak());
                        let tunnel_count = tab.forwards().len();
                        if tunnel_count > 0 {
                            ui.separator();
                            let label = if tunnel_count == 1 { "1 Tunnel".to_owned() } else { format!("{tunnel_count} Tunnels") };
                            if ui.add(egui::Button::new(RichText::new(label).small().color(self.colors.transfer)).frame(false)).clicked() {
                                open_tunnels = true;
                            }
                        }
                        if let Some(log) = tab.log_name() {
                            ui.separator();
                            let (rec_rect, rec_resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
                            icons::paint(ui.painter(), Icon::Log, rec_rect.center(), 11.0, ui.visuals().error_fg_color);
                            let label = ui.add(egui::Button::new(RichText::new(format!("REC {log}")).small().color(ui.visuals().error_fg_color)).frame(false));
                            if rec_resp.clicked() || label.on_hover_text("Click to stop session logging").clicked() {
                                self.perform(ui.ctx(), Do::ToggleLog);
                            }
                        }
                    }
                });
            });
        });
        if let Some(chosen) = pick_skin {
            self.perform(ui.ctx(), Do::Skin(chosen));
        }
        if open_tunnels {
            self.show_panel(Pane::Tunnels, true);
        }
    }

    /// The strip along the left edge, with the open panel next to it.
    fn dock(&mut self, ui: &mut Ui) {
        let mut expanded = self.dock.expanded;
        let mut picked = None;
        let strip = Panel::left("strip").exact_size(STRIP).frame(Frame::NONE).show_separator_line(false).drag_to_open(false);
        let wide = Panel::left("panel").default_size(272.0).min_size(STRIP + 186.0).frame(Frame::NONE).show_separator_line(false);
        let shown = egui::Panel::show_switched(ui, &mut expanded, strip, wide, |ui, expanded| self.draw_dock(ui, expanded, &mut picked));
        let prev_dock = (self.dock.open, self.dock.expanded);
        self.dock.expanded = match picked {
            Some(panel) if expanded && self.dock.open == panel => false,
            Some(panel) => {
                self.dock.open = panel;
                true
            },
            None => expanded,
        };
        if (self.dock.open, self.dock.expanded) != prev_dock && self.dock.pinned {
            self.save_layout();
        }

        // A panel that is not pinned hides once the pointer has been away from it.
        if self.dock.expanded && !self.dock.pinned && !egui::Popup::is_any_open(ui.ctx()) {
            let inside = ui.input(|input| input.pointer.latest_pos()).is_some_and(|pos| shown.response.rect.contains(pos));
            if inside || ui.ctx().text_edit_focused() {
                self.dock.away = None;
            } else {
                let away = self.dock.away.get_or_insert_with(Instant::now);
                ui.ctx().request_repaint_after(Duration::from_millis(120));
                if away.elapsed() >= AWAY {
                    self.dock.expanded = false;
                    self.dock.away = None;
                }
            }
        } else {
            self.dock.away = None;
        }
    }

    fn draw_dock(&mut self, ui: &mut Ui, expanded: bool, picked: &mut Option<Pane>) {
        let full = ui.max_rect();
        let strip = Rect::from_min_size(full.min, vec2(STRIP, full.height()));
        *picked = ui.scope_builder(UiBuilder::new().id_salt("strip").max_rect(strip), |ui| self.draw_strip(ui)).inner;
        if expanded {
            let body = Rect::from_min_size(pos2(full.left() + STRIP, full.top()), vec2(full.width() - STRIP, full.height()));
            ui.scope_builder(UiBuilder::new().id_salt("panel").max_rect(body), |ui| self.draw_panel(ui));
        }
    }

    /// Modern icon-only Activity Rail along the left edge with a coral active pill
    /// and the CrabShell crab-shell emblem at the bottom.
    fn draw_strip(&mut self, ui: &mut Ui) -> Option<Pane> {
        let rect = ui.max_rect();
        ui.set_clip_rect(rect);
        ui.painter().rect_filled(rect, 0.0, self.colors.strip);
        ui.painter().vline(rect.right() - 0.5, rect.y_range(), egui::Stroke::new(1.0, self.colors.line));
        let mut picked = None;
        ui.vertical_centered(|ui| {
            ui.add_space(10.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            for panel in Pane::ALL {
                let open = self.dock.open == panel && self.dock.expanded;
                let (btn_rect, response) = ui.allocate_exact_size(vec2(STRIP - 8.0, 32.0), Sense::click());
                if open {
                    ui.painter().rect_filled(btn_rect, 6.0, self.colors.selected);
                    let pill = Rect::from_min_size(pos2(rect.left() + 1.0, btn_rect.top() + 5.0), vec2(3.0, btn_rect.height() - 10.0));
                    ui.painter().rect_filled(pill, 1.5, self.colors.accent);
                } else if response.hovered() {
                    ui.painter().rect_filled(btn_rect, 6.0, self.colors.hover);
                }
                let ink = if open { self.colors.accent } else if response.hovered() { self.colors.text } else { self.colors.muted };
                icons::paint(ui.painter(), panel.icon(), btn_rect.center(), 18.0, ink);
                let response = response.on_hover_text(panel.title());
                if response.clicked() || (response.hovered() && !self.dock.pinned && !open) {
                    picked = Some(panel);
                }
            }
        });
        // Crab-shell brand emblem anchored neatly at the bottom of the activity rail.
        if let Some(logo) = &self.logo {
            let emblem = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 22.0), vec2(24.0, 24.0));
            ui.painter().image(logo.id(), emblem, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        picked
    }

    fn draw_panel(&mut self, ui: &mut Ui) {
        let (mut close, mut flip) = (false, false);
        let area = ui.max_rect();
        ui.set_clip_rect(area);
        ui.painter().rect_filled(area, 0.0, self.colors.panel);
        crate::theme::paint_skin_backdrop(ui.painter(), area, self.settings.theme, self.colors, false);
        ui.painter().vline(area.right() - 0.5, area.y_range(), egui::Stroke::new(1.0, self.colors.line));
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new(self.dock.open.title()).text_style(TextStyle::Name("Title".into())));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close |= widgets::icon_button(ui, Some(Icon::Close), "", "Close", false).clicked();
                let pin = if self.dock.pinned { Icon::PinOn } else { Icon::Pin };
                let tip = if self.dock.pinned { "Pinned: the panel stays open" } else { "Not pinned: the panel hides when the pointer leaves it" };
                flip |= widgets::icon_button(ui, Some(pin), "", tip, false).clicked();
            });
        });
        if close {
            self.dock.expanded = false;
            self.save_layout();
            return;
        }
        if flip {
            self.dock.pinned = !self.dock.pinned;
            self.save_layout();
        }
        ui.separator();
        ui.add_space(4.0);
        match self.dock.open {
            Pane::Sessions => self.session_manager(ui),
            Pane::Files => self.file_manager(ui),
            Pane::Tabs => self.tab_manager(ui),
            Pane::Commands => self.quick_commands(ui),
            Pane::Tunnels => self.tunnels_panel(ui),
        }
    }

    /// The session manager: a tree of folders and sessions.
    fn session_manager(&mut self, ui: &mut Ui) {
        let colors = self.colors;
        let tree = ui.scope_id().with("session-tree");
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            icons::paint(ui.painter(), Icon::Search, pos2(ui.cursor().left() + 6.0, ui.cursor().center().y), 12.0, colors.muted);
            ui.add_space(14.0);
            if ui.add(egui::TextEdit::singleline(&mut self.tree.search).hint_text(t("Search")).desired_width(ui.available_width() - 10.0)).changed() {
                self.tree.chosen = None;
            }
        });

        let rows = self.tree_rows();
        let mut action = None;
        let area = ui.available_rect_before_wrap();
        // Keep panel backdrop (including Ink Wash mountain mist) visible behind the session tree.
        // The empty space behind the rows: it focuses the tree, and has the menu of what is new.
        let blank = ui.interact(area, tree, Sense::click());
        // The tree takes the keyboard, and says so at once: a terminal that is drawn
        // later in the frame would otherwise take it back.
        let take = |ui: &mut Ui| {
            ui.memory_mut(|memory| memory.request_focus(tree));
            widgets::hold_keyboard(ui.ctx(), Some(tree));
        };
        // Enter and Space press the widget that has the keyboard, which is not a click.
        if blank.clicked() && ui.input(|input| input.pointer.primary_released()) {
            self.tree.chosen = None;
            take(ui);
        }
        blank.context_menu(|ui| {
            let fresh = [Entry::item(t("New Session…"), "Alt+N", TreeDo::New(None, None)), Entry::item(t("New Folder…"), "", TreeDo::NewFolder(String::new()))];
            action = widgets::menu(ui, &fresh);
        });
        // The tree reads its keys itself, so Tab and the arrows have to stay in it.
        ui.memory_mut(|memory| memory.set_focus_lock_filter(tree, widgets::KEEPS_KEYS));
        let held = ui.memory(|memory| memory.has_focus(tree));
        widgets::hold_keyboard(ui.ctx(), held.then_some(tree));
        if held {
            action = action.or_else(|| self.tree_keys(ui, tree, &rows));
        }

        let font = TextStyle::Body.resolve(ui.style());
        let search = self.tree.search.trim().is_empty();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if rows.is_empty() {
                ui.add_space(8.0);
                let text = if search { t("No sessions yet.\nRight-click here to add one.") } else { t("Nothing matches.") };
                ui.label(RichText::new(text).weak());
            }
            for (row, depth) in &rows {
                let chosen = self.tree.chosen.as_ref() == Some(row);
                let response = widgets::row(ui, chosen);
                let middle = response.rect.center().y;
                let left = response.rect.left() + 8.0 + *depth as f32 * 16.0;
                let painter = ui.painter();
                let folder = match row {
                    Row::Folder(path) => Some(path.clone()),
                    Row::Session(_) => None,
                };
                let name = match row {
                    Row::Folder(path) => leaf(path).to_owned(),
                    Row::Session(index) => self.sessions.list.get(*index).map(|session| session.name.clone()).unwrap_or_default(),
                };
                if let Some(path) = &folder {
                    widgets::twisty(painter, pos2(left + 5.5, middle), !self.tree.closed.contains(path), colors);
                }
                let icon = if folder.is_some() { Icon::Folder } else { Icon::Session };
                let (icon_x, text_x) = if folder.is_some() { (22.0, 34.0) } else { (13.0, 25.0) };
                icons::paint(painter, icon, pos2(left + icon_x, middle), 14.0, colors.session);
                painter.text(pos2(left + text_x, middle), Align2::LEFT_CENTER, name, font.clone(), colors.text);
                // A folder is closed and opened by its box, and chosen by the rest of its row.
                let on_box = folder.as_deref().is_some_and(|_| {
                    ui.input(|input| input.pointer.hover_pos()).is_some_and(|pos| Rect::from_center_size(pos2(left + 5.5, middle), vec2(13.0, 13.0)).contains(pos))
                });
                let shut = |tree: &mut Tree, path: &str| {
                    if !tree.closed.remove(path) {
                        tree.closed.insert(path.to_owned());
                    }
                };
                if response.clicked() {
                    self.tree.chosen = Some(row.clone());
                    take(ui);
                    if let Some(path) = &folder
                        && on_box
                    {
                        shut(&mut self.tree, path);
                    }
                }
                if response.double_clicked() && !on_box {
                    match row {
                        Row::Session(index) => action = Some(TreeDo::Connect(*index, Place::Group)),
                        Row::Folder(path) => shut(&mut self.tree, path),
                    }
                }
                response.context_menu(|ui| {
                    let in_ = match row {
                        Row::Folder(path) => Some(path.clone()),
                        Row::Session(index) => self.sessions.list.get(*index).and_then(|session| session.folder.clone()),
                    };
                    let entries = match row {
                        Row::Session(index) => vec![
                            Entry::item(t("Connect"), "Enter", TreeDo::Connect(*index, Place::Group)),
                            Entry::menu(t("Split Workspace"), vec![
                                Entry::item(t("Split Right"), "", TreeDo::Connect(*index, Place::Right)),
                                Entry::item(t("Split Down"), "", TreeDo::Connect(*index, Place::Bottom)),
                            ]),
                            Entry::Separator,
                            Entry::item(t("New Session…"), "Alt+N", TreeDo::New(None, in_.clone())),
                            Entry::item(t("New Folder…"), "", TreeDo::NewFolder(in_.unwrap_or_default())),
                            Entry::Separator,
                            Entry::item(t("Rename…"), "F2", TreeDo::Rename(row.clone())),
                            Entry::item(t("Delete"), "Del", TreeDo::Delete(row.clone())),
                            Entry::Separator,
                            Entry::item(t("Properties…"), "Alt+P", TreeDo::Edit(*index)),
                        ],
                        Row::Folder(path) => vec![
                            Entry::item(t("New Session…"), "Alt+N", TreeDo::New(None, Some(path.clone()))),
                            Entry::item(t("New Folder…"), "", TreeDo::NewFolder(path.clone())),
                            Entry::Separator,
                            Entry::item(t("Rename…"), "F2", TreeDo::Rename(row.clone())),
                            Entry::item(t("Delete"), "Del", TreeDo::Delete(row.clone())),
                        ],
                    };
                    if let Some(found) = widgets::menu(ui, &entries) {
                        action = Some(found);
                    }
                });
            }
        });
        if let Some(action) = action {
            // A session that was opened takes the keyboard from the tree.
            let opened = matches!(action, TreeDo::Connect(..));
            self.tree_act(action);
            if opened {
                ui.memory_mut(|memory| memory.surrender_focus(tree));
            }
        }
    }

    /// The files of the tab the keyboard goes to, when it shows them here.
    fn file_manager(&mut self, ui: &mut Ui) {
        let Some(group) = self.groups.get_mut(self.focused) else { return };
        let Some(tab) = group.tabs.get_mut(group.active) else { return };
        if tab.files_docked() {
            tab.show_files(ui);
            return;
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("The files at the far end of the current tab, to copy to this computer. Drop files here to upload them.").weak());
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            let tip = if tab.can_share_files() { "" } else { " The tab has no connection to copy files over." };
            if ui.add_enabled(tab.can_share_files(), egui::Button::new("Show the files of this tab")).on_hover_text(tip).clicked() {
                tab.toggle_files(true);
            }
        });
    }

    /// Every tab of every group, to choose one from.
    fn tab_manager(&mut self, ui: &mut Ui) {
        let colors = self.colors;
        let font = TextStyle::Body.resolve(ui.style());
        let bold_font = TextStyle::Name("Bold".into()).resolve(ui.style());
        let mut action = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (group, shown) in self.groups.iter().enumerate() {
                let response = widgets::row(ui, false);
                ui.painter().text(pos2(response.rect.left() + 8.0, response.rect.center().y), Align2::LEFT_CENTER, format!("Group {}", group + 1), bold_font.clone(), colors.text);
                for (index, tab) in shown.tabs.iter().enumerate() {
                    let here = group == self.focused && index == shown.active;
                    let response = widgets::row(ui, here);
                    let middle = response.rect.center().y;
                    let left = response.rect.left() + 22.0;
                    let painter = ui.painter();
                    painter.circle_filled(pos2(left, middle), 3.5, tab.state_color());
                    painter.text(pos2(left + 10.0, middle), Align2::LEFT_CENTER, tab.title(), font.clone(), colors.text);
                    let close = Rect::from_min_size(pos2(response.rect.right() - 22.0, response.rect.top()), vec2(22.0, response.rect.height()));
                    let on_close = ui.input(|input| input.pointer.hover_pos()).is_some_and(|pos| close.contains(pos));
                    if on_close {
                        icons::paint(painter, Icon::Close, close.center(), 9.0, colors.text);
                    }
                    if response.clicked_by(PointerButton::Primary) {
                        action = Some((group, index, on_close));
                    }
                }
            }
        });
        if let Some((group, index, close)) = action {
            self.focused = group;
            if let Some(shown) = self.groups.get_mut(group) {
                shown.active = index;
            }
            if close {
                self.close_tabs(vec![(group, index)]);
            }
        }
    }

    /// The buttons that go under every terminal.
    fn quick_commands(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Each button stands under the terminals. Clicking it types its text into the tab.").weak());
        });
        ui.add_space(4.0);
        let (mut changed, mut removed) = (false, None);
        for (index, command) in self.settings.commands.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                changed |= ui.add(egui::TextEdit::singleline(&mut command.label).hint_text("Button").desired_width(78.0)).changed();
                // The cross comes first from the right, so that the field takes exactly what is left.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // The cross is not one Tab stops at: the text follows the label.
                    if ui.add(egui::Button::new("×").frame(false).small().sense(egui::Sense::CLICK)).on_hover_text("Remove the button").clicked() {
                        removed = Some(index);
                    }
                    changed |= ui.add(egui::TextEdit::singleline(&mut command.text).hint_text("Text it types").desired_width(ui.available_width())).changed();
                });
            });
        }
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            if ui.button("Add").clicked() {
                let count = self.settings.commands.len() + 1;
                self.settings.commands.push(Command { label: format!("Command {count}"), text: String::new() });
                changed = true;
            }
        });
        if let Some(index) = removed.filter(|index| *index < self.settings.commands.len()) {
            self.settings.commands.remove(index);
            changed = true;
        }
        if changed {
            self.settings.save();
        }
    }

    /// Live SSH port-forwarding controls for the active tab.
    fn tunnels_panel(&mut self, ui: &mut Ui) {
        let connected = self.current_tab().is_some_and(Tab::can_share_files);
        ui.add_space(4.0);
        if !connected {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(10.0);
                ui.label(RichText::new(t("Connect an SSH session first to start Local (-L), Remote (-R), or Dynamic SOCKS5 (-D) tunnels.")).weak());
            });
            return;
        }
        // Quick add form
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            egui::ComboBox::from_id_salt("tunnel-kind")
                .width(96.0)
                .selected_text(match self.tunnel_draft.kind {
                    TunnelKind::Local => "Local (-L)",
                    TunnelKind::Remote => "Remote (-R)",
                    TunnelKind::Dynamic => "SOCKS5 (-D)",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.tunnel_draft.kind, TunnelKind::Local, "Local (-L)");
                    ui.selectable_value(&mut self.tunnel_draft.kind, TunnelKind::Remote, "Remote (-R)");
                    ui.selectable_value(&mut self.tunnel_draft.kind, TunnelKind::Dynamic, "SOCKS5 (-D)");
                });
        });
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label("Bind:");
            ui.add(egui::TextEdit::singleline(&mut self.tunnel_draft.bind_host).desired_width(96.0));
            ui.label(":");
            ui.add(egui::TextEdit::singleline(&mut self.tunnel_draft.bind_port).desired_width(52.0));
        });
        if self.tunnel_draft.kind != TunnelKind::Dynamic {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label("Dest:");
                ui.add(egui::TextEdit::singleline(&mut self.tunnel_draft.target_host).desired_width(96.0));
                ui.label(":");
                ui.add(egui::TextEdit::singleline(&mut self.tunnel_draft.target_port).desired_width(52.0));
            });
        }
        let mut add_spec = None;
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            if ui.button(t("Start Tunnel")).clicked()
                && let Ok(bind_port) = self.tunnel_draft.bind_port.trim().parse::<u16>()
                && bind_port > 0
            {
                let target_port = self.tunnel_draft.target_port.trim().parse::<u16>().unwrap_or(0);
                let ok = self.tunnel_draft.kind == TunnelKind::Dynamic
                    || (!self.tunnel_draft.target_host.trim().is_empty() && target_port > 0);
                if ok {
                    let kind = match self.tunnel_draft.kind {
                        TunnelKind::Local => ForwardKind::Local,
                        TunnelKind::Remote => ForwardKind::Remote,
                        TunnelKind::Dynamic => ForwardKind::Dynamic,
                    };
                    add_spec = Some(ForwardSpec {
                        kind,
                        bind_host: self.tunnel_draft.bind_host.trim().to_owned(),
                        bind_port,
                        target_host: self.tunnel_draft.target_host.trim().to_owned(),
                        target_port,
                    });
                }
            }
        });
        if let Some(spec) = add_spec {
            self.with_current(|tab| {
                tab.add_forward(spec);
            });
        }
        ui.add_space(6.0);
        ui.separator();
        let mut stop_idx = None;
        let items: Vec<(String, String)> = self
            .current_tab()
            .map(|tab| tab.forwards().iter().map(|f| (f.spec.summary(), f.status())).collect())
            .unwrap_or_default();
        if items.is_empty() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label(RichText::new(t("No active tunnels on this tab.")).weak());
            });
        } else {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, (summary, status)) in items.iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.label(RichText::new(summary).strong());
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(8.0);
                                if ui.small_button(t("Stop")).clicked() {
                                    stop_idx = Some(i);
                                }
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(egui::Label::new(RichText::new(status).small().weak()).wrap());
                                });
                            });
                        });
                    });
                    ui.separator();
                }
            });
        }
        if let Some(i) = stop_idx {
            self.with_current(|tab| tab.stop_forward(i));
        }
    }

    /// The tab groups, each with its bar of tabs, a terminal, and the compose bar.
    fn workspace(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        if self.groups.is_empty() {
            let (mut open, mut fresh) = (false, false);
            let colors = self.colors;
            let theme = self.settings.theme;
            ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                ui.set_clip_rect(ui.max_rect());
                ui.painter().rect_filled(ui.max_rect(), 0.0, colors.panel);
                crate::theme::paint_skin_backdrop(ui.painter(), ui.max_rect(), theme, colors, true);
                ui.vertical_centered(|ui| {
                    ui.add_space(((area.height() - 190.0) * 0.42).max(24.0));
                    if let Some(logo) = &self.logo {
                        ui.add(egui::Image::new(logo).fit_to_exact_size(vec2(64.0, 64.0)));
                        ui.add_space(10.0);
                    }
                    ui.label(RichText::new("CrabShell · 蟹壳").text_style(TextStyle::Name("Title".into())));
                    ui.add_space(4.0);
                    ui.label(RichText::new(t("Choose a session in the Session Manager, type an address above,\nor start a local shell.")).weak());
                    ui.add_space(14.0);
                    let row_w = 196.0;
                    let pad = ((ui.available_width() - row_w) * 0.5).max(0.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        open = ui.button(t("Local Shell")).clicked();
                        fresh = ui.button(t("New Session…")).clicked();
                    });
                });
            });
            if open {
                self.open_local(Place::Group);
            }
            if fresh {
                self.edit(None, None);
            }
            return;
        }

        self.sync_split_weights();
        let (keyboard, focused, arrangement, count, colors) = (self.keyboard_free(ui.ctx()), self.focused, self.arrangement, self.groups.len(), self.colors);
        let cursor_style = self.cursor_style();
        let over_files = self.over_files_window(ui.ctx());
        let compose = self.bars.compose;
        let weights = self.split_weights.clone();
        let mut open_commands = false;
        let mut parts = Vec::new();
        for (index, group) in self.groups.iter_mut().enumerate() {
            let rect = share_weighted(area, &weights, index, arrangement);
            let part = ui
                .scope_builder(UiBuilder::new().id_salt(format!("group-{index}")).max_rect(rect), |ui| {
                    draw_group(ui, index, group, count, index == focused, keyboard, compose, over_files, colors, self.to_all, &self.settings.commands, &mut open_commands, cursor_style, &self.highlights)
                })
                .inner;
            parts.push((index, part));
        }
        // Interactive draggable splitters between adjacent tab groups.
        for index in 0..count.saturating_sub(1) {
            let first_rect = share_weighted(area, &weights, index, arrangement);
            let splitter = match arrangement {
                Arrangement::Row => Rect::from_min_size(pos2(first_rect.right(), area.top()), vec2(5.0, area.height())),
                Arrangement::Column => Rect::from_min_size(pos2(area.left(), first_rect.bottom()), vec2(area.width(), 5.0)),
            };
            let resp = ui.interact(splitter, ui.scope_id().with(("splitter", index)), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(if arrangement == Arrangement::Row {
                    egui::CursorIcon::ResizeHorizontal
                } else {
                    egui::CursorIcon::ResizeVertical
                });
                ui.painter().rect_filled(splitter.shrink(1.0), 1.0, colors.accent.gamma_multiply(0.55));
            }
            if resp.dragged() {
                let total_w: f32 = self.split_weights.iter().sum::<f32>().max(0.01);
                let span = if arrangement == Arrangement::Row { area.width() } else { area.height() }.max(1.0);
                let delta = if arrangement == Arrangement::Row { resp.drag_delta().x } else { resp.drag_delta().y };
                let dw = (delta / span) * total_w;
                let pair = self.split_weights[index] + self.split_weights[index + 1];
                let min_w = (pair * 0.15).max(0.1);
                let next_left = (self.split_weights[index] + dw).clamp(min_w, pair - min_w);
                self.split_weights[index] = next_left;
                self.split_weights[index + 1] = pair - next_left;
            }
        }
        for (index, part) in parts {
            if part.touched {
                self.focused = index;
                self.unfocus_all_files();
            }
            for (tab, action) in part.asks {
                self.act(ui.ctx(), index, tab, action);
            }
            for (tab, paths) in part.dropped {
                if let Some(tab) = self.groups.get_mut(index).and_then(|group| group.tabs.get_mut(tab)) {
                    tab.receive_files(paths);
                }
            }
        }
        if open_commands {
            self.show_panel(Pane::Commands, true);
        }
    }

    /// Set the OS window title to reflect the active terminal tab.
    fn retitle(&mut self, ctx: &egui::Context) {
        let title = match self.current_tab() {
            Some(tab) => format!("{} - CrabShell", tab.window_title()),
            None => "CrabShell".to_owned(),
        };
        if title != self.title {
            self.title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }
}

fn edit_menu() -> Vec<Entry<Do>> {
    vec![
        Entry::item(t("Copy"), "Ctrl+Insert", Do::Copy),
        Entry::item(t("Paste"), "Shift+Insert", Do::Paste),
        Entry::Separator,
        Entry::item(t("Find…"), "Ctrl+Shift+F", Do::Find),
        Entry::Separator,
        Entry::item(t("Clear Screen"), "Ctrl+Shift+L", Do::Clear(Clear::Screen)),
        Entry::item(t("Clear Scrollback Buffer"), "Ctrl+Shift+B", Do::Clear(Clear::Scrollback)),
        Entry::item(t("Clear Screen and Scrollback Buffer"), "Ctrl+Shift+A", Do::Clear(Clear::Both)),
    ]
}

/// One tab group: its bar of tabs, the terminal, and the bar to compose text in.
#[allow(clippy::too_many_arguments)]
fn draw_group(
    ui: &mut Ui,
    index: usize,
    group: &mut Group,
    groups: usize,
    focused: bool,
    keyboard: bool,
    compose: bool,
    over_files: bool,
    colors: Colors,
    to_all: bool,
    commands: &[Command],
    open_commands: &mut bool,
    cursor_style: crabcore::terminal::CursorShape,
    highlights: &[crate::term_view::Highlight],
) -> Found {
    let mut found = Found::default();
    let bar = format!("tabs-{index}");
    Panel::top(bar).exact_size(TABS).frame(band(colors.strip, 3)).show_separator_line(false).show(ui, |ui| tab_bar(ui, group, index, groups, colors, &mut found));
    if compose {
        let bar = format!("compose-{index}");
        Panel::bottom(bar).exact_size(COMPOSE).frame(band(colors.chrome, 0)).show_separator_line(false).show(ui, |ui| {
            compose_bar(ui, group, colors, to_all, commands, open_commands);
        });
    }
    egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, TERMINAL);
        let top_line = if focused { colors.accent } else { colors.line };
        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(rect.width(), 1.0)), 0.0, top_line);
        let drop_here = !over_files && ui.input(|input| input.pointer.latest_pos()).is_some_and(|pos| rect.contains(pos));
        let dropped: Vec<PathBuf> = if drop_here {
            ui.input(|input| input.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).collect())
        } else {
            Vec::new()
        };
        if let Some(tab) = group.tabs.get_mut(group.active) {
            let shown = tab.show(ui, keyboard && focused, cursor_style, highlights);
            found.touched |= shown.touched;
            if shown.files {
                found.asks.push((group.active, Do::Transfer));
            }
            if shown.reconnect {
                found.asks.push((group.active, Do::Reconnect));
            }
            if shown.close {
                found.asks.push((group.active, Do::CloseTab));
            }
            if !dropped.is_empty() {
                found.dropped.push((group.active, dropped));
            }
        }
    });
    found
}

/// The bar of tabs: a dot for the state, a number, the name, and a cross to close.
fn tab_bar(ui: &mut Ui, group: &mut Group, index: usize, groups: usize, colors: Colors, found: &mut Found) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space(4.0);
        let font = TextStyle::Body.resolve(ui.style());
        // Room for the three buttons at the end.
        let end = ui.max_rect().right() - 86.0;
        let mut clicked = None;
        let mut swap: Option<(usize, usize)> = None;
        let lists: Vec<Entry<Do>> = group
            .tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| Entry::radio(format!("{}  {}", i + 1, tab.title()), "", i == group.active, Do::SelectTab(i)))
            .collect();
        group.more = false;
        let mut tab = group.first;
        while tab < group.tabs.len() {
            let active = tab == group.active;
            let (title, state) = (group.tabs[tab].title().to_owned(), group.tabs[tab].state_color());
            let number = (tab + 1).to_string();
            let number_width = widgets::text_width(ui, &number, &font);
            let width = 48.0 + number_width + widgets::text_width(ui, &title, &font) + 18.0;
            if ui.cursor().left() + width > end && tab > group.first {
                group.more = true;
                break;
            }
            let (rect, response) = ui.allocate_exact_size(vec2(width, TABS - 6.0), Sense::click_and_drag());
            // Dragging a tab horizontally past its own edges swaps it with the neighbor.
            if response.dragged()
                && let Some(pos) = ui.input(|input| input.pointer.latest_pos())
            {
                if pos.x < rect.left() - 6.0 && tab > 0 {
                    swap = Some((tab, tab - 1));
                } else if pos.x > rect.right() + 6.0 && tab + 1 < group.tabs.len() {
                    swap = Some((tab, tab + 1));
                }
            }
            let painter = ui.painter();
            let pill = rect.shrink2(vec2(2.0, 0.0));
            if active {
                painter.rect(pill, 7.0, colors.tab, egui::Stroke::new(1.0, colors.border), egui::StrokeKind::Inside);
                painter.rect_filled(
                    Rect::from_min_max(pos2(pill.left() + 10.0, pill.bottom() - 2.5), pos2(pill.right() - 10.0, pill.bottom() - 0.5)),
                    1.0,
                    colors.accent,
                );
            } else if response.hovered() {
                painter.rect_filled(pill, 7.0, colors.hover);
            }
            let middle = rect.center().y;
            let ink = if active { colors.text } else { colors.muted };
            painter.circle_filled(pos2(rect.left() + 12.0, middle), 3.5, state);
            painter.text(pos2(rect.left() + 20.0, middle), Align2::LEFT_CENTER, &number, font.clone(), ink);
            painter.text(pos2(rect.left() + 28.0 + number_width, middle), Align2::LEFT_CENTER, &title, font.clone(), ink);
            let close = Rect::from_min_size(pos2(rect.right() - 20.0, rect.top()), vec2(20.0, rect.height()));
            let on_close = ui.input(|input| input.pointer.hover_pos()).is_some_and(|pos| close.contains(pos));
            if active || on_close {
                icons::paint(painter, Icon::Close, close.center(), 9.0, if on_close { colors.text } else { colors.muted });
            }
            if response.clicked_by(PointerButton::Primary) {
                if on_close {
                    found.asks.push((tab, Do::CloseTab));
                } else {
                    clicked = Some(tab);
                }
            }
            if response.middle_clicked() {
                found.asks.push((tab, Do::CloseTab));
            }
            found.touched |= response.clicked() || response.context_menu_opened();
            let others: Vec<Entry<Do>> = (0..groups).filter(|other| *other != index).map(|other| Entry::item(format!("Group {}", other + 1), "", Do::MoveTo(other))).collect();
            response.context_menu(|ui| {
                let mut entries = vec![
                    Entry::item("Close", "Ctrl+Shift+F4", Do::CloseTab),
                    Entry::item("Close Other Tabs", "", Do::CloseOthers),
                    Entry::item("Close All Tabs", "", Do::CloseAll),
                    Entry::Separator,
                    Entry::item("Duplicate", "Ctrl+Alt+T", Do::NewTerminal),
                    Entry::item("Rename…", "", Do::RenameTab),
                    Entry::Separator,
                    Entry::menu("Move to a New Tab Group", vec![
                        Entry::item("To the Right", "", Do::MoveToNew(Arrangement::Row)),
                        Entry::item("To the Bottom", "", Do::MoveToNew(Arrangement::Column)),
                    ]),
                ];
                if !others.is_empty() {
                    entries.push(Entry::menu("Move to Tab Group", others));
                }
                if let Some(action) = widgets::menu(ui, &entries) {
                    found.asks.push((tab, action));
                }
            });
            tab += 1;
        }
        if group.more && group.active >= tab {
            group.first = group.active;
        }
        if let Some((a, b)) = swap {
            group.tabs.swap(a, b);
            if group.active == a {
                group.active = b;
            } else if group.active == b {
                group.active = a;
            }
        }
        if let Some(tab) = clicked {
            group.active = tab;
        }

        ui.add_space(4.0);
        if widgets::icon_button(ui, Some(Icon::Plus), "", "New tab: a shell of this computer (Shift+Alt+N)", false).clicked() {
            found.asks.push((group.active, Do::NewTab));
            found.touched = true;
        }
        // The rest of the bar: a double-click on it opens a tab.
        let free = Rect::from_min_max(pos2(ui.cursor().right(), ui.max_rect().top()), pos2(end, ui.max_rect().bottom()));
        let background = ui.allocate_rect(free, Sense::click());
        if background.double_clicked() {
            found.asks.push((group.active, Do::NewTab));
        }
        found.touched |= background.clicked();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(picked) = widgets::icon_menu(ui, Some(Icon::Chevron), "", "The tabs of the group", &lists) {
                found.asks.push((group.active, picked));
            }
            if step(ui, Icon::Right, "Tabs that do not fit", colors, group.more) {
                group.first += 1;
            }
            if step(ui, Icon::Left, "Tabs before these", colors, group.first > 0) {
                group.first -= 1;
            }
        });
    });
}

/// The bar under a terminal: the buttons of the quick commands, and a field whose
/// text is typed into the tab when Enter is pressed.
fn compose_bar(ui: &mut Ui, group: &mut Group, colors: Colors, to_all: bool, commands: &[Command], open_commands: &mut bool) {
    let mut typed = None;
    let mut pressed = None;
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        icons::paint(ui.painter(), Icon::Compose, pos2(ui.cursor().left() + 7.0, ui.cursor().center().y), 13.0, colors.text);
        ui.add_space(18.0);
        if commands.is_empty() {
            if ui.small_button(t("+ Snippet")).on_hover_text(t("Quick Commands")).clicked() {
                *open_commands = true;
            }
        } else {
            // Keep room for the compose field; extra quick commands go into an overflow menu.
            let font = TextStyle::Body.resolve(ui.style());
            let reserve = 180.0;
            let mut overflow: Vec<Entry<String>> = Vec::new();
            for command in commands {
                let need = widgets::text_width(ui, &command.label, &font) + 18.0;
                if overflow.is_empty() && ui.available_width() - need > reserve {
                    if ui.add(egui::Button::new(&command.label).frame(false)).on_hover_text(&command.text).clicked() {
                        pressed = Some(command.text.clone());
                    }
                } else {
                    overflow.push(Entry::item(&command.label, "", command.text.clone()));
                }
            }
            if !overflow.is_empty()
                && let Some(text) = widgets::icon_menu(ui, Some(Icon::Chevron), "", "More quick commands", &overflow)
            {
                pressed = Some(text);
            }
        }
        ui.separator();
        let hint = if to_all { t("Broadcast command to all tabs in this pane…") } else { t("Send command to current tab…") };
        let field = ui.add(egui::TextEdit::singleline(&mut group.compose).hint_text(hint).desired_width((ui.available_width() - 16.0).max(40.0)).frame(Frame::NONE));
        if field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
            typed = Some(std::mem::take(&mut group.compose));
        }
    });
    let Some(line) = typed.or(pressed).filter(|line| !line.is_empty()).map(|line| format!("{line}\r")) else { return };
    if to_all {
        for tab in &mut group.tabs {
            tab.send(&line);
        }
    } else if let Some(tab) = group.tabs.get_mut(group.active) {
        tab.send(&line);
    }
}
