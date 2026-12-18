//! The dialogs: what a connection asks for, the properties of a session, and the
//! small ones that ask for a name, a yes, or hold the options.

use eframe::egui::{self, Align, Align2, Color32, Layout, Rect, RichText, Sense, Stroke, TextStyle, Ui, pos2, vec2};

use super::*;
use crate::icons::Icon;
use crabcore::ssh::{Answer, Request, Secret};
use crate::theme;
use crate::widgets::{self, bold};

/// How the properties dialog was left.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// It is still open.
    Stay,
    Save,
    Connect,
    Cancel,
}

/// Show a modal dialog: a title, a rule, and what `body` draws, in a frame of the
/// window's own colour. Returns whether it was dismissed some other way, such as
/// with Escape or a click outside.
fn modal(ui: &Ui, id: &'static str, title: &str, width: f32, colors: Colors, body: impl FnOnce(&mut Ui)) -> bool {
    egui::Modal::new(egui::Id::unique(id)).frame(theme::dialog_frame(colors)).backdrop_color(Color32::from_black_alpha(56)).show(ui.ctx(), |ui| {
        ui.set_width(width);
        ui.set_max_width(width);
        ui.add_space(2.0);
        ui.label(bold(title));
        widgets::rule(ui);
        ui.add_space(6.0);
        body(ui);
    }).should_close()
}

/// A row of buttons at the right end of a dialog. Returns which was pressed.
fn buttons(ui: &mut Ui, names: &[&str]) -> usize {
    let mut pressed = usize::MAX;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        for (index, name) in names.iter().enumerate().rev() {
            if index + 1 < names.len() {
                ui.add_space(6.0);
            }
            if ui.add_sized([92.0, 24.0], egui::Button::new(*name)).clicked() {
                pressed = index;
            }
        }
    });
    pressed
}

/// A label and a field under it, as in the properties of a session.
fn field(ui: &mut Ui, label: &str, value: &mut String, focus: &mut bool) {
    ui.add_space(4.0);
    ui.add_sized([96.0, 22.0], egui::Label::new(label).selectable(false));
    let response = ui.add(egui::TextEdit::singleline(value).desired_width(258.0));
    if std::mem::take(focus) {
        response.request_focus();
    }
    ui.end_row();
}

/// What a connection is about, at the top of its dialog.
fn head(ui: &mut Ui, host: &str, algorithm: Option<&str>) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            for (what, value) in [("Remote Host:", host.to_owned()), ("Server Type:", "SSH2".to_owned()), ("Key:", algorithm.unwrap_or_default().to_owned())] {
                if value.is_empty() {
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.add_sized([96.0, 20.0], egui::Label::new(what).selectable(false));
                    ui.label(value);
                });
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
            ui.painter().rect_filled(rect, 8.0, Color32::from_rgb(0xe0, 0x5a, 0x3a));
            crate::icons::paint(ui.painter(), Icon::Key, rect.center(), 28.0, Color32::WHITE);
        });
    });
}

/// Modern horizontal segmented tab strip at the top of Session Properties.
fn section_tabs(ui: &mut Ui, editor: &mut Editor, colors: Colors) {
    let tabs = [
        (Page::Connection, t("Connection")),
        (Page::Authentication, t("Auth")),
        (Page::Tunneling, t("Tunnels")),
        (Page::Terminal, t("Terminal")),
        (Page::Appearance, t("Appearance")),
    ];
    let strip = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 32.0));
    ui.painter().rect_filled(strip, 8.0, colors.strip);
    ui.scope_builder(egui::UiBuilder::new().max_rect(strip.shrink(3.0)), |ui| {
        ui.horizontal(|ui| {
            let count = tabs.len() as f32;
            let gap = 4.0;
            let btn_w = ((ui.available_width() - gap * (count - 1.0)) / count).max(60.0);
            ui.spacing_mut().item_spacing.x = gap;
            let font = TextStyle::Body.resolve(ui.style());
            for (page, label) in tabs {
                let active = editor.page == page;
                let (rect, resp) = ui.allocate_exact_size(vec2(btn_w, 26.0), Sense::click());
                if active {
                    ui.painter().rect(rect, 6.0, colors.tab, Stroke::new(1.0, colors.border), egui::StrokeKind::Inside);
                    ui.painter().rect_filled(
                        Rect::from_min_max(pos2(rect.left() + 12.0, rect.bottom() - 2.5), pos2(rect.right() - 12.0, rect.bottom() - 0.5)),
                        1.0,
                        colors.accent,
                    );
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 6.0, colors.hover);
                }
                let ink = if active { colors.text } else { colors.muted };
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, font.clone(), ink);
                if resp.clicked() {
                    editor.page = page;
                }
            }
        });
    });
    ui.advance_cursor_after_rect(strip);
}

/// One page of the properties of a session.
fn page(ui: &mut Ui, editor: &mut Editor, colors: Colors) {
    let text = match editor.page {
        Page::Connection => "Session name, protocol (SSH / SFTP / Telnet / Serial), host, and optional jump host or proxy.",
        Page::Authentication => "Choose login methods. Passwords are stored in the system keyring, never in sessions.json.",
        Page::Tunneling => "Port-forwarding rules started automatically with this SSH session (-L, -R, or SOCKS5 -D).",
        Page::Terminal => "Terminal emulation, scrollback history, and optional startup command.",
        Page::Appearance => "Initial terminal font size for this session. Ctrl+Shift++ and Ctrl+Shift+- zoom live.",
    };
    ui.label(RichText::new(text).small().weak());
    ui.add_space(10.0);

    egui::Grid::new("session-fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        match editor.page {
            Page::Connection => {
                field(ui, t("Name:"), &mut editor.session.name, &mut editor.focus);
                ui.add_sized([96.0, 22.0], egui::Label::new(t("Protocol:")).selectable(false));
                let proto_label = |p: Protocol| match p {
                    Protocol::Ssh => "SSH",
                    Protocol::Sftp => "SFTP",
                    Protocol::Telnet => "Telnet",
                    Protocol::Serial => "Serial",
                };
                let before_proto = editor.session.protocol;
                egui::ComboBox::from_id_salt("protocol").selected_text(proto_label(editor.session.protocol)).show_ui(ui, |ui| {
                    for p in [Protocol::Ssh, Protocol::Sftp, Protocol::Telnet, Protocol::Serial] {
                        ui.selectable_value(&mut editor.session.protocol, p, proto_label(p));
                    }
                });
                if editor.session.protocol != before_proto {
                    match editor.session.protocol {
                        Protocol::Telnet if editor.session.port == 22 => editor.session.port = 23,
                        Protocol::Ssh | Protocol::Sftp if editor.session.port == 23 => editor.session.port = 22,
                        Protocol::Serial if editor.session.host.is_empty() => editor.session.host = "/dev/ttyUSB0".to_owned(),
                        _ => (),
                    }
                }
                ui.end_row();
                let host_label = if editor.session.protocol == Protocol::Serial { t("Device:") } else { t("Host:") };
                field(ui, host_label, &mut editor.session.host, &mut editor.focus);
                if editor.session.protocol == Protocol::Serial {
                    ui.add_space(4.0);
                    ui.add_sized([96.0, 22.0], egui::Label::new(t("Baud Rate:")).selectable(false));
                    egui::ComboBox::from_id_salt("baud").selected_text(editor.session.baud.to_string()).show_ui(ui, |ui| {
                        for b in [9_600u32, 19_200, 38_400, 57_600, 115_200, 230_400] {
                            ui.selectable_value(&mut editor.session.baud, b, b.to_string());
                        }
                    });
                    ui.end_row();
                } else {
                    ui.add_space(4.0);
                    ui.add_sized([96.0, 22.0], egui::Label::new(t("Port Number:")).selectable(false));
                    ui.add(egui::DragValue::new(&mut editor.session.port).range(1..=65535));
                    ui.end_row();
                }
                if matches!(editor.session.protocol, Protocol::Ssh | Protocol::Sftp) {
                    field(ui, t("User Name:"), &mut editor.session.user, &mut editor.focus);
                    let mut jump = editor.session.jump_host.clone().unwrap_or_default();
                    let before = jump.clone();
                    field(ui, t("Jump Host:"), &mut jump, &mut editor.focus);
                    if jump != before {
                        editor.session.jump_host = (!jump.trim().is_empty()).then(|| jump.trim().to_owned());
                    }
                    let mut proxy = editor.session.proxy.clone().unwrap_or_default();
                    let before = proxy.clone();
                    field(ui, t("Proxy:"), &mut proxy, &mut editor.focus);
                    if proxy != before {
                        editor.session.proxy = (!proxy.trim().is_empty()).then(|| proxy.trim().to_owned());
                    }
                }
                let mut folder = editor.session.folder.clone().unwrap_or_default();
                let before = folder.clone();
                field(ui, t("Folder:"), &mut folder, &mut editor.focus);
                if folder != before {
                    editor.session.folder = (!folder.trim().is_empty()).then(|| folder.trim().to_owned());
                }
            },
            Page::Authentication => {
                ui.add_space(4.0);
                ui.add_sized([96.0, 22.0], egui::Label::new(t("Method:")).selectable(false));
                let rect = Rect::from_min_size(ui.cursor().min, vec2(196.0, 54.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    ui.painter().rect(rect, 0.0, colors.panel, Stroke::new(1.0, colors.border), egui::StrokeKind::Inside);
                    ui.add_space(6.0);
                    ui.add_space(4.0);
                    ui.checkbox(&mut editor.session.methods.password, t("Password"));
                    ui.checkbox(&mut editor.session.methods.public_key, t("Public Key"));
                });
                ui.end_row();
                let mut key = editor.session.key.as_ref().map(|path| path.display().to_string()).unwrap_or_default();
                let before = key.clone();
                field(ui, t("Key File:"), &mut key, &mut editor.focus);
                if key != before {
                    editor.session.key = (!key.trim().is_empty()).then(|| key.trim().into());
                }
                let mut password = std::mem::take(&mut editor.password);
                ui.add_space(4.0);
                ui.add_sized([96.0, 22.0], egui::Label::new(t("Password:")).selectable(false));
                ui.horizontal(|ui| {
                    let hint = if editor.has_saved_password && !editor.clear_password {
                        "(saved in keychain)"
                    } else {
                        ""
                    };
                    let width = if editor.has_saved_password && !editor.clear_password { 174.0 } else { 258.0 };
                    let response = ui.add(egui::TextEdit::singleline(&mut password).password(true).hint_text(hint).desired_width(width));
                    if std::mem::take(&mut editor.focus) {
                        response.request_focus();
                    }
                    if editor.has_saved_password
                        && !editor.clear_password
                        && ui.button(t("Clear Saved")).on_hover_text("Remove the saved password from the keychain").clicked()
                    {
                        editor.clear_password = true;
                        password.clear();
                    }
                });
                ui.end_row();
                editor.password = password;
                ui.add_space(4.0);
                ui.add_sized([96.0, 22.0], egui::Label::new(t("Agent:")).selectable(false));
                ui.checkbox(&mut editor.session.agent_forwarding, t("Forward local SSH agent"));
                ui.end_row();
            },
            Page::Tunneling => {
                ui.add_sized([96.0, 22.0], egui::Label::new(t("Type:")).selectable(false));
                egui::ComboBox::from_id_salt("prop-tunnel-kind")
                    .selected_text(match editor.tunnel_draft.kind {
                        TunnelKind::Local => "Local (-L)",
                        TunnelKind::Remote => "Remote (-R)",
                        TunnelKind::Dynamic => "Dynamic SOCKS5 (-D)",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut editor.tunnel_draft.kind, TunnelKind::Local, "Local (-L)");
                        ui.selectable_value(&mut editor.tunnel_draft.kind, TunnelKind::Remote, "Remote (-R)");
                        ui.selectable_value(&mut editor.tunnel_draft.kind, TunnelKind::Dynamic, "Dynamic SOCKS5 (-D)");
                    });
                ui.end_row();
                ui.add_sized([96.0, 22.0], egui::Label::new(t("Listen:")).selectable(false));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut editor.tunnel_draft.bind_host).desired_width(140.0));
                    ui.label(":");
                    ui.add(egui::TextEdit::singleline(&mut editor.tunnel_draft.bind_port).desired_width(60.0));
                });
                ui.end_row();
                if editor.tunnel_draft.kind != TunnelKind::Dynamic {
                    ui.add_sized([96.0, 22.0], egui::Label::new(t("Destination:")).selectable(false));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut editor.tunnel_draft.target_host).desired_width(140.0));
                        ui.label(":");
                        ui.add(egui::TextEdit::singleline(&mut editor.tunnel_draft.target_port).desired_width(60.0));
                    });
                    ui.end_row();
                }
                ui.label("");
                if ui.button(t("Add Rule")).clicked()
                    && let Ok(bind_port) = editor.tunnel_draft.bind_port.trim().parse::<u16>()
                    && bind_port > 0
                {
                    let target_port = editor.tunnel_draft.target_port.trim().parse::<u16>().unwrap_or(0);
                    let ok = editor.tunnel_draft.kind == TunnelKind::Dynamic
                        || (!editor.tunnel_draft.target_host.trim().is_empty() && target_port > 0);
                    if ok {
                        editor.session.tunnels.push(TunnelRule {
                            kind: editor.tunnel_draft.kind,
                            bind_host: editor.tunnel_draft.bind_host.trim().to_owned(),
                            bind_port,
                            target_host: editor.tunnel_draft.target_host.trim().to_owned(),
                            target_port,
                        });
                    }
                }
                ui.end_row();
                let mut remove_idx = None;
                for (i, rule) in editor.session.tunnels.iter().enumerate() {
                    let text = match rule.kind {
                        TunnelKind::Local => format!("L {}:{} -> {}:{}", rule.bind_host, rule.bind_port, rule.target_host, rule.target_port),
                        TunnelKind::Remote => format!("R {}:{} -> {}:{}", rule.bind_host, rule.bind_port, rule.target_host, rule.target_port),
                        TunnelKind::Dynamic => format!("D {}:{} (SOCKS5)", rule.bind_host, rule.bind_port),
                    };
                    ui.label(format!("#{}", i + 1));
                    ui.horizontal(|ui| {
                        ui.label(text);
                        if ui.small_button("×").clicked() {
                            remove_idx = Some(i);
                        }
                    });
                    ui.end_row();
                }
                if let Some(i) = remove_idx {
                    editor.session.tunnels.remove(i);
                }
            },
            Page::Terminal => {
                ui.add_space(4.0);
                ui.add_sized([96.0, 22.0], egui::Label::new(t("Terminal Type:")).selectable(false));
                ui.add(egui::Label::new("xterm-256color").sense(Sense::click())).on_hover_text("The only kind CrabShell emulates");
                ui.end_row();
                ui.add_sized([96.0, 22.0], egui::Label::new(t("Scroll Buffer:")).selectable(false));
                ui.add(egui::DragValue::new(&mut editor.session.scrollback).range(0..=1_000_000).suffix(" lines"));
                ui.end_row();
                let mut cmd = editor.session.startup_command.clone().unwrap_or_default();
                let before = cmd.clone();
                field(ui, t("Startup Cmd:"), &mut cmd, &mut editor.focus);
                if cmd != before {
                    editor.session.startup_command = (!cmd.trim().is_empty()).then_some(cmd);
                }
            },
            Page::Appearance => {
                let mut font = editor.session.font.unwrap_or(crate::tab::DEFAULT_FONT);
                ui.add_space(4.0);
                ui.add_sized([96.0, 22.0], egui::Label::new(t("Font Size:")).selectable(false));
                if ui.add(egui::DragValue::new(&mut font).range(8.0..=40.0).suffix(" pt")).changed() {
                    editor.session.font = Some(font);
                }
                ui.end_row();
            },
        }
    });
    if let Some(problem) = editor.problem {
        ui.add_space(6.0);
        ui.colored_label(ui.visuals().error_fg_color, problem);
    }
}

impl App {
    /// Ask what a connection needs from the user, for the first tab that needs it.
    pub(super) fn prompts(&mut self, ui: &Ui) {
        let Some(group) = self.groups.iter().position(|group| group.tabs.iter().any(|tab| tab.prompt().is_some())) else { return };
        let Some(tab) = self.groups[group].tabs.iter().position(|tab| tab.prompt().is_some()) else { return };
        self.focused = group;
        let Some(request) = self.groups[group].tabs[tab].prompt().cloned() else { return };
        let host = self.groups[group].tabs[tab].target().map(str::to_owned).unwrap_or_default();
        let colors = self.colors;
        let title = match request {
            Request::HostKey { .. } | Request::HostKeyChanged { .. } => "SSH Security Warning",
            Request::Secret { .. } => "SSH User Authentication",
        };
        let algorithm = match &request {
            Request::HostKey { algorithm, .. } | Request::HostKeyChanged { algorithm, .. } => Some(algorithm.as_str()),
            _ => None,
        };
        let mut answer = None;
        let closed = modal(ui, "prompt", title, 500.0, colors, |ui| {
            head(ui, &host, algorithm);
            ui.separator();
            let current = &mut self.groups[group].tabs[tab];
            let mut entered = false;
            match &request {
                Request::HostKey { host, port, fingerprint, .. } => {
                    ui.label(format!("The authenticity of {host}:{port} cannot be established."));
                    ui.label("Its key has the fingerprint");
                    ui.add(egui::Label::new(RichText::new(fingerprint).monospace()).selectable(true));
                    ui.label("Accept the key and connect?");
                },
                Request::HostKeyChanged { host, port, fingerprint, .. } => {
                    ui.colored_label(ui.visuals().error_fg_color, format!("The key of {host}:{port} is not the one it had before."));
                    ui.label("Someone may be listening in, or the server was installed anew. CrabShell will not connect.");
                    ui.add(egui::Label::new(RichText::new(fingerprint).monospace()).selectable(true));
                    ui.label("If the server was installed anew, remove its line from ~/.ssh/known_hosts to connect again.");
                },
                Request::Secret { prompt, kind } => {
                    ui.label(prompt);
                    ui.horizontal(|ui| {
                        let label = match kind {
                            Secret::Password => "Password:",
                            Secret::Passphrase => "Passphrase:",
                            Secret::Challenge => "Response:",
                        };
                        ui.add_sized([80.0, 20.0], egui::Label::new(label).selectable(false));
                        let response = ui.add(egui::TextEdit::singleline(current.input()).password(true).desired_width(340.0));
                        if current.take_prompt_focus() {
                            response.request_focus();
                        }
                        entered = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                    });
                    if *kind != Secret::Challenge {
                        ui.checkbox(current.remember(), "Remember Password");
                    }
                },
            }
            ui.add_space(10.0);
            let names: &[&str] = match &request {
                Request::HostKey { .. } => &["Accept Once", "Accept and Save", "Cancel"],
                Request::HostKeyChanged { .. } => &["Close"],
                Request::Secret { .. } => &["OK", "Cancel"],
            };
            let text = current.input().clone();
            let chosen = if entered { 0 } else { buttons(ui, names) };
            answer = match (&request, chosen) {
                (Request::HostKey { .. }, 0) => Some(Answer::Once),
                (Request::HostKey { .. }, 1) => Some(Answer::Yes),
                (Request::Secret { .. }, 0) => Some(Answer::Text(text)),
                (_, index) if index < names.len() => Some(Answer::No),
                _ => None,
            };
        });
        // Escape, or a click outside, says no.
        let answer = answer.or(closed.then_some(Answer::No));
        let Some(answer) = answer else { return };
        if let Some(current) = self.groups.get_mut(group).and_then(|group| group.tabs.get_mut(tab)) {
            let remember = matches!(answer, Answer::Text(_)) && *current.remember();
            current.answer(answer, remember);
        }
        ui.ctx().memory_mut(|memory| memory.stop_text_input());
    }

    /// Session configuration dialog with horizontal segmented tabs and bottom footer bar.
    pub(super) fn properties(&mut self, ui: &Ui) {
        let Some(title) = self.editor.as_ref().map(|editor| match editor.existing {
            Some(_) if !editor.session.name.is_empty() => format!("{} · {}", t("Connection"), editor.session.name),
            _ => t("New Session").to_owned(),
        }) else { return };
        let colors = self.colors;
        let mut outcome = Outcome::Stay;
        let closed = modal(ui, "properties", &title, 540.0, colors, |ui| {
            let editor = self.editor.as_mut().expect("the dialog is open");
            section_tabs(ui, editor, colors);
            ui.add_space(10.0);
            egui::Frame::NONE
                .fill(colors.panel)
                .stroke(Stroke::new(1.0, colors.line))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.set_min_height(248.0);
                    ui.set_width(ui.available_width());
                    page(ui, editor, colors);
                });
            ui.add_space(12.0);
            match buttons(ui, &[t("Save"), t("Connect"), t("Cancel")]) {
                0 => outcome = Outcome::Save,
                1 => outcome = Outcome::Connect,
                2 => outcome = Outcome::Cancel,
                _ => (),
            }
            if matches!(outcome, Outcome::Save | Outcome::Connect) {
                let needs_user = matches!(editor.session.protocol, Protocol::Ssh | Protocol::Sftp);
                if editor.session.host.trim().is_empty() || (needs_user && editor.session.user.trim().is_empty()) {
                    editor.problem = Some(if needs_user { "A session needs a host and a user name." } else { "Enter a host or device path." });
                    editor.page = Page::Connection;
                    outcome = Outcome::Stay;
                } else if needs_user && !editor.session.methods.password && !editor.session.methods.public_key {
                    editor.problem = Some("Choose at least one authentication method.");
                    editor.page = Page::Authentication;
                    outcome = Outcome::Stay;
                } else {
                    editor.problem = None;
                }
            }
        });
        if closed && outcome == Outcome::Stay {
            outcome = Outcome::Cancel;
        }
        if outcome == Outcome::Stay {
            return;
        }
        // The fields are gone; the keyboard belongs to the terminals again.
        ui.ctx().memory_mut(|memory| memory.stop_text_input());
        let editor = self.editor.take().expect("the dialog is open");
        if outcome == Outcome::Cancel {
            return;
        }
        let mut session = editor.session;
        if session.name.trim().is_empty() {
            session.name = session.address();
        }
        if !editor.password.is_empty() {
            self.sessions.keep_password(&session, &editor.password);
        } else if editor.clear_password {
            self.sessions.forget_password(&session);
        }
        // The password belongs to the address, so a session that moves loses it.
        let old_address = editor.existing.and_then(|index| self.sessions.list.get(index)).map(Session::address);
        if let Some(index) = editor.existing
            && let Some(old) = self.sessions.list.get(index)
            && old.address() != session.address()
        {
            let old = old.clone();
            self.sessions.forget_password(&old);
        }
        let index = self.sessions.replace(editor.existing, session.clone());
        // Keep any open tab for this session up to date for future reconnects.
        let match_address = old_address.unwrap_or_else(|| session.address());
        for group in &mut self.groups {
            for tab in &mut group.tabs {
                if tab.target() == Some(match_address.as_str()) {
                    tab.update_session(session.clone());
                }
            }
        }
        self.tree.chosen = Some(Row::Session(index));
        if outcome == Outcome::Connect {
            self.connect(index, Place::Group);
        }
    }

    /// A name, or a yes.
    pub(super) fn ask_dialog(&mut self, ui: &Ui) {
        let colors = self.colors;
        let Some(title) = self.ask.as_ref().map(|ask| ask.title.clone()) else { return };
        let mut agreed = false;
        let mut answered = false;
        let closed = modal(ui, "ask", &title, 430.0, colors, |ui| {
            let ask = self.ask.as_mut().expect("the dialog is open");
            ui.label(&ask.text);
            let mut entered = false;
            if let Some(value) = &mut ask.value {
                let response = ui.add(egui::TextEdit::singleline(value).desired_width(ui.available_width()));
                if std::mem::take(&mut ask.focus) {
                    response.request_focus();
                    // What is renamed gives way to what is typed, as it does on Windows.
                    if !value.is_empty() {
                        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), response.id).unwrap_or_default();
                        state.cursor.set_char_range(Some(egui::text::CCursorRange::select_all_str(value)));
                        state.store(ui.ctx(), response.id);
                    }
                }
                entered = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            }
            ui.add_space(10.0);
            let names: &[&str] = if ask.value.is_some() { &["OK", "Cancel"] } else { &["Yes", "No"] };
            let pressed = buttons(ui, names);
            answered = entered || pressed < names.len();
            agreed = entered || pressed == 0;
        });
        if !(closed || answered) {
            return;
        }
        ui.ctx().memory_mut(|memory| memory.stop_text_input());
        let ask = self.ask.take().expect("the dialog is open");
        if agreed {
            self.agree(ui.ctx(), ask.done, ask.value.unwrap_or_default());
        }
    }

    /// What holds for the whole window.
    pub(super) fn options_dialog(&mut self, ui: &Ui) {
        if self.options.is_none() {
            return;
        }
        let colors = self.colors;
        let mut choice = usize::MAX;
        let closed = modal(ui, "options", t("Appearance & Options"), 560.0, colors, |ui| {
            let draft = self.options.as_mut().expect("the options dialog is open");
            ui.label(bold(t("Window Skin")));
            ui.add_space(4.0);
            let font = TextStyle::Small.resolve(ui.style());
            for row in Theme::ALL.chunks(3) {
                ui.horizontal(|ui| {
                    let card_w = (ui.available_width() - 12.0) / 3.0;
                    for &skin in row {
                        let sc = Colors::new(skin);
                        let chosen = draft.theme == skin;
                        let (rect, resp) = ui.allocate_exact_size(vec2(card_w, 54.0), Sense::click());
                        let stroke = if chosen {
                            Stroke::new(2.0, colors.accent)
                        } else if resp.hovered() {
                            Stroke::new(1.2, colors.accent.gamma_multiply(0.6))
                        } else {
                            Stroke::new(1.0, colors.border)
                        };
                        ui.painter().rect(rect, 7.0, sc.chrome, stroke, egui::StrokeKind::Inside);
                        // Mini palette preview strip (strip + panel + accent swatch).
                        let swatch = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 8.0), vec2(rect.width() - 16.0, 14.0));
                        ui.painter().rect_filled(swatch, 3.0, sc.panel);
                        ui.painter().rect_filled(
                            Rect::from_min_size(swatch.min, vec2(18.0, swatch.height())),
                            egui::CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 },
                            sc.strip,
                        );
                        ui.painter().circle_filled(pos2(swatch.right() - 9.0, swatch.center().y), 4.5, sc.accent);
                        ui.painter().circle_filled(pos2(swatch.right() - 22.0, swatch.center().y), 3.5, sc.transfer);
                        ui.painter().text(
                            pos2(rect.left() + 8.0, rect.bottom() - 14.0),
                            Align2::LEFT_CENTER,
                            skin.label(),
                            font.clone(),
                            sc.text,
                        );
                        if resp.clicked() {
                            draft.theme = skin;
                            draft.color_scheme = skin.paired_terminal_scheme().to_owned();
                        }
                    }
                });
                ui.add_space(6.0);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(t("Language:"));
                egui::ComboBox::from_id_salt("ui-language")
                    .selected_text(draft.language.label())
                    .show_ui(ui, |ui| {
                        for &lang in &Lang::ALL {
                            ui.selectable_value(&mut draft.language, lang, lang.label());
                        }
                    });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(t("Terminal color scheme:"));
                egui::ComboBox::from_id_salt("color-scheme")
                    .selected_text(&draft.color_scheme)
                    .show_ui(ui, |ui| {
                        for &name in crabcore::terminal::SCHEMES {
                            ui.selectable_value(&mut draft.color_scheme, name.to_owned(), name);
                        }
                    });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(t("Cursor style:"));
                ui.radio_value(&mut draft.cursor_shape, "block".to_owned(), t("Block"));
                ui.radio_value(&mut draft.cursor_shape, "beam".to_owned(), t("Beam"));
                ui.radio_value(&mut draft.cursor_shape, "underline".to_owned(), t("Underline"));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(t("Font size of new terminals:"));
                ui.add(egui::DragValue::new(&mut draft.font).range(8.0..=40.0).suffix(" pt"));
            });
            ui.add_space(6.0);
            ui.checkbox(&mut draft.highlights_enabled, t("Highlight keywords in terminal (ERROR, WARN, OK)"));
            ui.checkbox(&mut draft.confirm_close, t("Ask before closing a session that is connected"));
            ui.add_space(12.0);
            choice = buttons(ui, &[t("OK"), t("Cancel")]);
        });
        let accepted = choice == 0;
        let cancelled = closed || choice == 1;
        if !(accepted || cancelled) {
            return;
        }
        ui.ctx().memory_mut(|memory| memory.stop_text_input());
        let draft = self.options.take().expect("the options dialog is open");
        if accepted {
            self.settings.font = draft.font;
            self.settings.confirm_close = draft.confirm_close;
            self.settings.color_scheme = draft.color_scheme;
            self.settings.cursor_shape = draft.cursor_shape;
            self.settings.highlights_enabled = draft.highlights_enabled;
            self.settings.language = draft.language;
            i18n::set(draft.language);
            self.apply_terminal_prefs();
            if draft.theme != self.settings.theme {
                self.set_theme(ui.ctx(), draft.theme);
            } else {
                self.settings.save();
            }
        }
    }

    pub(super) fn about_dialog(&mut self, ui: &Ui) {
        if !self.about {
            return;
        }
        let colors = self.colors;
        let mut done = false;
        let closed = modal(ui, "about", t("About CrabShell"), 420.0, colors, |ui| {
            ui.horizontal(|ui| {
                if let Some(logo) = &self.logo {
                    ui.add(egui::Image::new(logo).fit_to_exact_size(vec2(56.0, 56.0)));
                    ui.add_space(10.0);
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new("CrabShell · 蟹壳").text_style(TextStyle::Name("Title".into())));
                    ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).weak());
                    ui.add_space(4.0);
                    ui.label(t("A fast, lightweight cross-platform SSH terminal and SFTP client."));
                });
            });
            ui.add_space(14.0);
            done = buttons(ui, &[t("OK")]) == 0;
        });
        if closed || done {
            self.about = false;
            ui.ctx().memory_mut(|memory| memory.stop_text_input());
        }
    }

    /// Import or export sessions (Xshell `.xts`/`.xsh` or CrabShell `.json`).
    pub(super) fn transfer_dialog(&mut self, ui: &Ui) {
        let Some(mode) = self.transfer.as_ref().map(|dialog| dialog.mode) else { return };
        let colors = self.colors;
        let title = match mode {
            TransferMode::Import => t("Import Sessions"),
            TransferMode::Export => t("Export Sessions"),
        };
        let session_count = self.sessions.list.len();
        let command_count = self.settings.commands.len();

        // Poll native file picker if one was opened.
        if let Some(dialog) = &mut self.transfer
            && let Some(picker) = &dialog.picker
        {
            match picker.try_recv() {
                Ok(Some(chosen)) => {
                    dialog.path = chosen.display().to_string();
                    dialog.picker = None;
                    dialog.message = None;
                },
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    dialog.picker = None;
                },
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(80));
                },
            }
        }

        let mut run = false;
        let mut close_btn = false;
        let closed = modal(ui, "transfer", title, 520.0, colors, |ui| {
            let dialog = self.transfer.as_mut().expect("the transfer dialog is open");
            let intro = match mode {
                TransferMode::Import => "Import sessions from an Xshell archive (.xts), session file (.xsh), or CrabShell JSON (.json).",
                TransferMode::Export => "Export all saved sessions and quick commands to an Xshell-compatible archive (.xts) or JSON (.json). Passwords are not exported.",
            };
            ui.label(RichText::new(intro).weak());
            ui.add_space(10.0);

            let mut entered = false;
            egui::Grid::new("transfer-fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.add_sized([72.0, 22.0], egui::Label::new("File:").selectable(false));
                ui.horizontal(|ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut dialog.path)
                            .hint_text(if mode == TransferMode::Import { "/path/to/backup.xts" } else { "/path/to/export.xts" })
                            .desired_width(310.0),
                    );
                    if std::mem::take(&mut dialog.focus) {
                        response.request_focus();
                    }
                    entered = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                    if ui.add_enabled(dialog.picker.is_none(), egui::Button::new("Browse…")).clicked() {
                        dialog.picker = crate::transfer::pick_file(mode == TransferMode::Export, "crabshell-sessions.xts");
                    }
                });
                ui.end_row();

                if mode == TransferMode::Import {
                    ui.add_sized([72.0, 22.0], egui::Label::new("Folder:").selectable(false));
                    ui.add(
                        egui::TextEdit::singleline(&mut dialog.folder)
                            .hint_text("Optional subfolder (leave blank for top level)")
                            .desired_width(310.0),
                    );
                    ui.end_row();
                }
            });

            if mode == TransferMode::Export {
                ui.add_space(6.0);
                ui.label(RichText::new(format!("Ready to export {session_count} session(s) and {command_count} quick command(s).")).weak());
            }

            if let Some(message) = &dialog.message {
                ui.add_space(8.0);
                match message {
                    Ok(info) => {
                        ui.label(info);
                    },
                    Err(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    },
                }
            }

            ui.add_space(12.0);
            let action_label = if mode == TransferMode::Import { t("Import") } else { t("Export") };
            let choice = if entered { 0 } else { buttons(ui, &[action_label, t("Close")]) };
            run = choice == 0;
            close_btn = choice == 1;
        });

        if closed || close_btn {
            self.transfer = None;
            ui.ctx().memory_mut(|memory| memory.stop_text_input());
            return;
        }
        if !run {
            return;
        }

        let Some((path_str, folder)) = self.transfer.as_ref().map(|dialog| (dialog.path.trim().to_owned(), dialog.folder.trim().to_owned())) else { return };
        if path_str.is_empty() {
            if let Some(dialog) = self.transfer.as_mut() {
                dialog.message = Some(Err("Choose a file path first.".to_owned()));
            }
            return;
        }
        let path = std::path::PathBuf::from(&path_str);
        let outcome = match mode {
            TransferMode::Import => {
                let folder_opt = (!folder.is_empty()).then_some(folder.as_str());
                match crate::transfer::import_file(&path, folder_opt, &mut self.sessions, &mut self.settings) {
                    Ok(report) => {
                        if report.commands_added > 0 {
                            self.settings.save();
                        }
                        self.show_panel(Pane::Sessions, true);
                        Ok(report.summary())
                    },
                    Err(error) => Err(error),
                }
            },
            TransferMode::Export => crate::transfer::export_file(&path, &self.sessions, &self.settings)
                .map(|count| format!("Exported {count} session(s) to {}.", path.display())),
        };
        if let Some(dialog) = self.transfer.as_mut() {
            dialog.message = Some(outcome);
        }
    }

    /// Generate a new OpenSSH keypair (`Tools -> SSH Key Generator`).
    pub(super) fn keygen_dialog(&mut self, ui: &Ui) {
        if self.keygen.is_none() {
            return;
        }
        let colors = self.colors;
        let mut generate = false;
        let mut close = false;
        let dismissed = modal(ui, "keygen", t("SSH Key Generator"), 520.0, colors, |ui| {
            let dialog = self.keygen.as_mut().expect("keygen dialog open");
            ui.label(RichText::new("Generate a new OpenSSH keypair and save it to disk.").weak());
            ui.add_space(8.0);
            egui::Grid::new("keygen-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.add_sized([90.0, 22.0], egui::Label::new("Key Type:").selectable(false));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut dialog.algo, "ed25519".to_owned(), "Ed25519 (recommended)");
                    ui.radio_value(&mut dialog.algo, "ecdsa".to_owned(), "ECDSA");
                    ui.radio_value(&mut dialog.algo, "rsa".to_owned(), "RSA 4096");
                });
                ui.end_row();
                ui.add_sized([90.0, 22.0], egui::Label::new("Save To:").selectable(false));
                ui.add(egui::TextEdit::singleline(&mut dialog.path).desired_width(360.0));
                ui.end_row();
                ui.add_sized([90.0, 22.0], egui::Label::new("Comment:").selectable(false));
                ui.add(egui::TextEdit::singleline(&mut dialog.comment).desired_width(360.0));
                ui.end_row();
                ui.add_sized([90.0, 22.0], egui::Label::new("Passphrase:").selectable(false));
                ui.add(egui::TextEdit::singleline(&mut dialog.passphrase).password(true).hint_text("Optional").desired_width(360.0));
                ui.end_row();
            });
            if let Some(res) = &dialog.result {
                ui.add_space(8.0);
                match res {
                    Ok(pubkey) => {
                        ui.label(bold("Public Key (ready to paste into authorized_keys):"));
                        let mut text = pubkey.clone();
                        ui.add(egui::TextEdit::multiline(&mut text).desired_rows(3).desired_width(470.0).font(egui::TextStyle::Monospace));
                        if ui.button("Copy Public Key").clicked() {
                            ui.ctx().output_mut(|o| o.commands.push(egui::OutputCommand::CopyText(pubkey.clone())));
                        }
                    },
                    Err(err) => {
                        ui.colored_label(ui.visuals().error_fg_color, err);
                    },
                }
            }
            ui.add_space(12.0);
            let choice = buttons(ui, &[t("Generate"), t("Close")]);
            generate = choice == 0;
            close = choice == 1;
        });
        if dismissed || close {
            self.keygen = None;
            ui.ctx().memory_mut(|memory| memory.stop_text_input());
            return;
        }
        if generate && let Some(dialog) = self.keygen.as_mut() {
            let path = std::path::PathBuf::from(dialog.path.trim());
            dialog.result = Some(crate::ssh_tools::generate_key(&dialog.algo, &path, dialog.comment.trim(), &dialog.passphrase));
        }
    }

    /// View and remove saved SSH host fingerprints (`Tools -> Host Key Manager`).
    pub(super) fn host_keys_dialog(&mut self, ui: &Ui) {
        if self.host_keys.is_none() {
            return;
        }
        let colors = self.colors;
        let mut delete_line = None;
        let mut close = false;
        let dismissed = modal(ui, "host-keys", t("Host Key Manager"), 560.0, colors, |ui| {
            let dialog = self.host_keys.as_mut().expect("host keys dialog open");
            ui.label(RichText::new("Known SSH host keys stored in ~/.ssh/known_hosts. Remove an entry if a server was reinstalled.").weak());
            ui.add_space(8.0);
            if dialog.entries.is_empty() {
                ui.label(RichText::new("No entries in known_hosts.").weak());
            } else {
                egui::ScrollArea::vertical().max_height(280.0).auto_shrink([false, false]).show(ui, |ui| {
                    for entry in &dialog.entries {
                        ui.horizontal(|ui| {
                            ui.add_sized([180.0, 20.0], egui::Label::new(&entry.host).truncate());
                            ui.add_sized([110.0, 20.0], egui::Label::new(RichText::new(&entry.key_type).weak()).truncate());
                            ui.add_sized([170.0, 20.0], egui::Label::new(RichText::new(&entry.key_preview).monospace().small()).truncate());
                            if ui.small_button(t("Delete")).clicked() {
                                delete_line = Some(entry.line_index);
                            }
                        });
                        ui.separator();
                    }
                });
            }
            if let Some(msg) = &dialog.message {
                ui.add_space(6.0);
                ui.label(RichText::new(msg).weak());
            }
            ui.add_space(10.0);
            close = buttons(ui, &[t("Close")]) == 0;
        });
        if dismissed || close {
            self.host_keys = None;
            ui.ctx().memory_mut(|memory| memory.stop_text_input());
            return;
        }
        if let Some(line) = delete_line
            && let Some(dialog) = self.host_keys.as_mut()
        {
            match crate::ssh_tools::remove_known_host(line) {
                Ok(()) => {
                    dialog.entries = crate::ssh_tools::list_known_hosts();
                    dialog.message = Some("Entry removed from known_hosts.".to_owned());
                },
                Err(err) => dialog.message = Some(err),
            }
        }
    }
}
