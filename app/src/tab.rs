//! One terminal in a tab: a shell on this computer, or one on another.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, Event, FontId, Key, Modifiers, OutputCommand, UserAttentionType, ViewportCommand};
use regex::{Regex, RegexBuilder};
use crabcore::Shell;
use crabcore::net::{SerialShell, TelnetShell};
use crabcore::pty::{ExitStatus, LocalShell, Size as PtySize, Waker};
use crabcore::ssh::{self, ActiveForward, Answer, Client, Connecting, ConnectError, ForwardKind, ForwardSpec, Request, Secret};
use crabcore::terminal::{Clipboard, CursorShape, Palette, Size, TermEvent, Terminal};

use crate::files::FilesPanel;
use crate::sessions::{Protocol, Session, Sessions, TunnelKind};
use crate::term_view::{Highlight, SearchOverlay, TermView};

/// How long a frame may take to digest the shell's output.
const DIGEST_SLICE: usize = 128 * 1024;
pub(crate) const DEFAULT_FONT: f32 = 13.0;
const DEFAULT_SCROLLBACK: usize = crate::sessions::SCROLLBACK;

/// What is erased when the screen is cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clear {
    Screen,
    Scrollback,
    Both,
}

/// How a tab's shell is doing.
pub enum State {
    Connecting,
    Running,
    Exited(ExitStatus),
    Failed(String),
}

/// What drawing a tab found out.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Shown {
    /// The tab should close.
    pub close: bool,
    /// The user asked to reconnect / restart the shell.
    pub reconnect: bool,
    /// The user worked the terminal, so its group is the one the keyboard goes to.
    pub touched: bool,
    /// The user asked for the files of the session.
    pub files: bool,
}

/// Active in-terminal search state (`Ctrl+F`).
struct SearchState {
    query: String,
    case_sensitive: bool,
    use_regex: bool,
    matches: Vec<(i32, usize, usize)>,
    current: usize,
    focus: bool,
    dirty: bool,
    error: Option<String>,
}

/// Active session output logger.
struct Logger {
    path: PathBuf,
    file: std::fs::File,
}

/// A terminal, with what it takes to keep it running.
pub struct Tab {
    title: String,
    term: Terminal,
    palette: Palette,
    shell: Option<Arc<dyn Shell>>,
    view: TermView,
    /// Output of the shell that is not digested yet.
    pending: Vec<u8>,
    state: State,
    /// The connection, while it is being made.
    connecting: Option<Connecting>,
    /// What the connection waits to hear from the user.
    prompt: Option<Request>,
    /// The answer being typed, and whether to keep it in the keychain.
    input: String,
    remember: bool,
    /// A secret entered during login, written to the keychain only once login succeeds.
    pending_secret: Option<String>,
    /// The session this tab reaches, if it is not a local one.
    session: Option<Session>,
    /// How the session is addressed, for the status bar.
    target: Option<String>,
    /// The title the program asked for, through the terminal.
    window_title: Option<String>,
    /// The connection the shell runs on, for the files.
    client: Option<Arc<Client>>,
    /// Active SSH port forwards bound to this tab.
    forwards: Vec<Arc<ActiveForward>>,
    /// The files of the session, when they are shown.
    files: Option<FilesPanel>,
    /// Whether they are shown in a panel of this window rather than in a window.
    files_docked: bool,
    /// Active in-terminal search bar (`Ctrl+F`).
    search: Option<SearchState>,
    /// Active session output log file, when recording.
    logger: Option<Logger>,
    /// Whether the dialog that is up should take the keyboard first.
    prompt_focus: bool,
    /// Whether the ending of the shell was already drawn once, so that the click that
    /// caused it does not also close the tab.
    ending_shown: bool,
}

impl Tab {
    /// A tab with a shell on this computer.
    pub fn local(waker: Waker, font: f32, palette: Palette) -> Self {
        let mut tab = Self::new("Local Shell".to_owned(), None, font, palette);
        tab.attach_local(waker);
        tab
    }

    /// A tab that is being connected to `session` (SSH, SFTP, Telnet, or Serial).
    pub fn remote(session: Session, secret: Option<String>, jump: Option<crabcore::ssh::Session>, default_font: f32, palette: Palette, waker: Waker) -> Self {
        let name = if session.name.trim().is_empty() { session.address() } else { session.name.clone() };
        let font = session.font.unwrap_or(default_font);
        let scrollback = session.scrollback;
        let mut tab = Self::new(name, Some(session.clone()), font, palette);
        if scrollback != DEFAULT_SCROLLBACK {
            tab.term.set_history(scrollback);
        }
        tab.reconnect(secret, jump, waker);
        tab
    }

    /// Connect the tab's session again, from an empty screen.
    pub fn reconnect(&mut self, secret: Option<String>, jump: Option<crabcore::ssh::Session>, waker: Waker) {
        let Some(session) = self.session.clone() else { return };
        for forward in self.forwards.drain(..) {
            forward.stop();
        }
        if let Some(shell) = self.shell.take() {
            let _ = shell.kill();
        }
        self.client = None;
        self.files = None;
        self.prompt = None;
        self.pending_secret = None;
        self.ending_shown = false;
        let size = self.term.size();
        self.term = Terminal::new(size, self.palette);
        if session.scrollback != DEFAULT_SCROLLBACK {
            self.term.set_history(session.scrollback);
        }
        self.pending.clear();
        self.window_title = None;
        let pty_size = PtySize { cols: size.cols as u16, rows: size.rows as u16, cell_width: 0, cell_height: 0 };
        match session.protocol {
            Protocol::Ssh | Protocol::Sftp => {
                let connection = ssh::connect(session.connection(secret, jump), pty_size, waker);
                self.connecting = Some(connection);
                self.state = State::Connecting;
            },
            Protocol::Telnet => match TelnetShell::connect(&session.host, session.port, pty_size, waker) {
                Ok(shell) => {
                    self.attach(Arc::new(shell));
                    self.state = State::Running;
                },
                Err(error) => self.fail(format!("Telnet connection failed: {error}")),
            },
            Protocol::Serial => match SerialShell::open(&session.host, session.baud, waker) {
                Ok(shell) => {
                    self.attach(Arc::new(shell));
                    self.state = State::Running;
                },
                Err(error) => self.fail(format!("Could not open {}: {error}", session.host)),
            },
        }
    }

    pub fn forwards(&self) -> &[Arc<ActiveForward>] {
        &self.forwards
    }

    pub fn add_forward(&mut self, spec: ForwardSpec) -> bool {
        let Some(client) = &self.client else { return false };
        self.forwards.push(client.start_forward(spec));
        true
    }

    pub fn stop_forward(&mut self, index: usize) {
        if index < self.forwards.len() {
            let forward = self.forwards.remove(index);
            forward.stop();
        }
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
        self.term.set_palette(palette);
    }

    pub fn open_search(&mut self) {
        match &mut self.search {
            Some(state) => {
                state.focus = true;
                state.dirty = true;
            },
            None => {
                self.search = Some(SearchState {
                    query: String::new(),
                    case_sensitive: false,
                    use_regex: false,
                    matches: Vec::new(),
                    current: 0,
                    focus: true,
                    dirty: false,
                    error: None,
                });
            },
        }
    }

    pub fn is_logging(&self) -> bool {
        self.logger.is_some()
    }

    pub fn log_name(&self) -> Option<&str> {
        self.logger.as_ref().and_then(|l| l.path.file_name()).and_then(|n| n.to_str())
    }

    /// Start or stop recording this tab's terminal output to a log file.
    pub fn toggle_logging(&mut self) -> Result<Option<PathBuf>, String> {
        if self.logger.is_some() {
            self.logger = None;
            return Ok(None);
        }
        let dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("crabshell")
            .join("logs");
        std::fs::create_dir_all(&dir).map_err(|error| format!("Could not create log directory: {error}"))?;
        let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let safe: String = self
            .title
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let path = dir.join(format!("{}-{ts}.log", if safe.is_empty() { "session" } else { &safe }));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| format!("Could not open log file: {error}"))?;
        self.logger = Some(Logger { path: path.clone(), file });
        Ok(Some(path))
    }

    /// Update the stored session configuration (used on future reconnects).
    pub fn update_session(&mut self, session: Session) {
        self.target = Some(session.address());
        self.session = Some(session);
    }

    /// Start the shell of this computer again, from an empty screen.
    pub fn restart_local(&mut self, waker: Waker) {
        if self.session.is_some() {
            return;
        }
        if let Some(shell) = self.shell.take() {
            let _ = shell.kill();
        }
        self.ending_shown = false;
        let size = self.term.size();
        self.term = Terminal::new(size, self.palette);
        self.pending.clear();
        self.window_title = None;
        self.attach_local(waker);
    }

    /// The saved session the tab reaches, if it is not a local one.
    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    /// How the session is addressed; `None` for a shell of this computer.
    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    /// The size the terminal's text is drawn at, and a new size for it.
    pub fn font_size(&self) -> f32 {
        self.view.font_size()
    }

    pub fn set_font_size(&mut self, size: f32) {
        self.view.set_font_size(size);
    }

    /// End the shell, keeping what it printed.
    pub fn disconnect(&mut self) {
        for forward in self.forwards.drain(..) {
            forward.stop();
        }
        if let Some(shell) = &self.shell {
            let _ = shell.kill();
        }
    }

    /// Whether a session on another computer is running in the tab.
    pub fn connected(&self) -> bool {
        self.client.is_some() && matches!(self.state, State::Running)
    }

    /// Put the selection on the clipboard.
    pub fn copy(&self, ctx: &egui::Context) {
        if let Some(text) = self.term.selection_text() {
            ctx.output_mut(|output| output.commands.push(OutputCommand::CopyText(text)));
        }
    }

    pub fn clear(&mut self, what: Clear) {
        match what {
            Clear::Screen => self.term.clear_screen(),
            Clear::Scrollback => self.term.clear_scrollback(),
            Clear::Both => {
                self.term.clear_screen();
                self.term.clear_scrollback();
            },
        }
    }

    /// Copy files of this computer to the folder at the far end. The files are
    /// shown in a window of their own, where the transfer can be followed.
    pub fn receive_files(&mut self, paths: Vec<std::path::PathBuf>) {
        if self.client.is_none() {
            return;
        }
        if self.files.is_none() {
            self.files_docked = false;
            self.files = self.client.as_ref().map(|client| FilesPanel::open(Arc::clone(client)));
        }
        if let Some(files) = &mut self.files {
            for path in paths {
                if path.is_file() {
                    files.upload(&path);
                }
            }
        }
    }

    /// Type `text` into the shell, as the compose bar and the quick commands do.
    pub fn send(&mut self, text: &str) {
        if self.shell.is_some() {
            self.term.type_text(text);
        }
    }

    fn new(title: String, session: Option<Session>, font: f32, palette: Palette) -> Self {
        let target = session.as_ref().map(Session::address);
        let mut view = TermView::new();
        view.set_default_font(font);
        Self {
            title,
            target,
            term: Terminal::new(Size { cols: 80, rows: 24 }, palette),
            palette,
            shell: None,
            view,
            pending: Vec::new(),
            state: State::Connecting,
            connecting: None,
            prompt: None,
            input: String::new(),
            remember: true,
            pending_secret: None,
            session,
            window_title: None,
            client: None,
            forwards: Vec::new(),
            files: None,
            files_docked: false,
            search: None,
            logger: None,
            prompt_focus: false,
            ending_shown: false,
        }
    }

    fn attach_local(&mut self, waker: Waker) {
        let size = self.term.size();
        match LocalShell::spawn(PtySize { rows: size.rows as u16, cols: size.cols as u16, cell_width: 0, cell_height: 0 }, waker) {
            Ok(shell) => {
                self.attach(Arc::new(shell));
                self.state = State::Running;
            },
            Err(error) => self.fail(format!("Could not start the shell: {error}")),
        }
    }

    fn attach(&mut self, shell: Arc<dyn Shell>) {
        let writer = Arc::clone(&shell);
        self.term.set_writer(Arc::new(move |bytes| writer.write(bytes)));
        self.shell = Some(shell);
    }

    fn fail(&mut self, why: String) {
        self.state = State::Failed(why);
        self.connecting = None;
        self.prompt = None;
        self.pending_secret = None;
        self.ending_shown = false;
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn rename(&mut self, title: String) {
        if !title.trim().is_empty() {
            self.title = title.trim().to_owned();
        }
    }

    /// The title the tab asks the window to show.
    pub fn window_title(&self) -> &str {
        self.window_title.as_deref().unwrap_or(self.title.as_str())
    }

    pub fn prompt(&self) -> Option<&Request> {
        self.prompt.as_ref()
    }

    /// Whether the tab can show the files of its session.
    pub fn can_share_files(&self) -> bool {
        self.client.is_some()
    }

    /// Show or hide the session's files. `docked` keeps them in a panel of this
    /// window rather than a window of their own.
    pub fn toggle_files(&mut self, docked: bool) {
        self.files_docked = docked;
        self.files = match self.files {
            Some(_) => None,
            None => self.client.as_ref().map(|client| FilesPanel::open(Arc::clone(client))),
        };
    }

    pub fn files_docked(&self) -> bool {
        self.files.is_some() && self.files_docked
    }

    /// Whether `pos` lies inside a floating files window belonging to this tab.
    pub fn floating_files_contains(&self, pos: egui::Pos2) -> bool {
        !self.files_docked && self.files.as_ref().is_some_and(|files| files.contains(pos))
    }

    /// Whether a floating files window of this tab currently holds keyboard focus.
    pub fn files_focused(&self) -> bool {
        !self.files_docked && self.files.as_ref().is_some_and(FilesPanel::is_focused)
    }

    pub fn unfocus_files(&mut self) {
        if let Some(files) = &mut self.files {
            files.set_focused(false);
        }
    }

    /// Draw the files where the tab keeps them. Returns whether they are still open.
    pub fn show_files(&mut self, ui: &mut egui::Ui) -> bool {
        let title = self.title().to_owned();
        match (&mut self.files, self.files_docked) {
            (Some(files), true) => {
                files.show_docked(ui);
                true
            },
            (Some(files), false) => {
                let open = files.show(ui, &title);
                if !open {
                    self.files = None;
                }
                false
            },
            (None, _) => false,
        }
    }

    /// One line on what the tab is doing, for the status bar.
    pub fn status(&self) -> String {
        match &self.state {
            State::Connecting => format!("Connecting to {}…", self.where_()),
            State::Running => match &self.target {
                Some(target) => format!("Connected to {target}"),
                None => "Local shell".to_owned(),
            },
            State::Exited(status) => format!("{} {status}", self.where_()),
            State::Failed(why) => why.clone(),
        }
    }

    fn where_(&self) -> &str {
        self.target.as_deref().unwrap_or(&self.title)
    }

    /// The colour of the dot before the tab's name.
    pub fn state_color(&self) -> Color32 {
        match &self.state {
            State::Connecting => Color32::from_rgb(230, 180, 80),
            State::Running => Color32::from_rgb(120, 200, 120),
            State::Exited(_) => Color32::GRAY,
            State::Failed(_) => Color32::from_rgb(255, 120, 120),
        }
    }

    /// Answer what the connection asked. A secret is deferred to the keychain until
    /// login succeeds, so wrong passwords or OTP codes never overwrite a saved one.
    pub fn answer(&mut self, answer: Answer, remember: bool) {
        let saveable = matches!(self.prompt, Some(Request::Secret { kind: Secret::Password | Secret::Passphrase, .. }));
        if let Answer::Text(secret) = &answer
            && remember
            && saveable
        {
            self.pending_secret = Some(secret.clone());
        }
        if let Some(connecting) = &self.connecting {
            connecting.answer(answer);
        }
        self.prompt = None;
        self.input.clear();
    }

    pub fn remember(&mut self) -> &mut bool {
        &mut self.remember
    }

    pub fn input(&mut self) -> &mut String {
        &mut self.input
    }

    /// Run what does not need drawing: the connection, and the shell's output.
    /// Returns how long digesting took, and how much it was.
    pub fn advance(&mut self, ctx: &egui::Context, active: bool, budget: Duration, sessions: &Sessions) -> (Duration, usize) {
        let mut fed = (Duration::ZERO, 0);
        if let Some(connecting) = &self.connecting {
            while let Ok(request) = connecting.requests.try_recv() {
                self.remember = !matches!(request, Request::Secret { kind: Secret::Challenge, .. });
                self.prompt = Some(request);
                self.input.clear();
                self.prompt_focus = true;
            }
            match connecting.ready.try_recv() {
                Ok(Ok(shell)) => {
                    if let (Some(secret), Some(session)) = (self.pending_secret.take(), &self.session) {
                        sessions.keep_password(session, &secret);
                    }
                    let client = shell.client();
                    self.client = Some(Arc::clone(&client));
                    self.attach(Arc::new(shell));
                    self.state = State::Running;
                    self.connecting = None;
                    if let Some(session) = &self.session {
                        for rule in &session.tunnels {
                            let kind = match rule.kind {
                                TunnelKind::Local => ForwardKind::Local,
                                TunnelKind::Remote => ForwardKind::Remote,
                                TunnelKind::Dynamic => ForwardKind::Dynamic,
                            };
                            self.forwards.push(client.start_forward(ForwardSpec {
                                kind,
                                bind_host: if rule.bind_host.is_empty() { "127.0.0.1".to_owned() } else { rule.bind_host.clone() },
                                bind_port: rule.bind_port,
                                target_host: rule.target_host.clone(),
                                target_port: rule.target_port,
                            }));
                        }
                        if session.protocol == Protocol::Sftp {
                            self.files_docked = false;
                            self.files = Some(FilesPanel::open(client));
                        } else if let Some(cmd) = &session.startup_command
                            && !cmd.trim().is_empty()
                        {
                            self.term.type_text(&format!("{}\r", cmd.trim()));
                        }
                    }
                    ctx.request_repaint();
                },
                Ok(Err(error)) => {
                    let why = match error {
                        ConnectError::Cancelled => "The connection was cancelled.".to_owned(),
                        ConnectError::Failed(why) => why,
                    };
                    self.fail(why);
                },
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.fail("The connection closed.".into()),
                Err(std::sync::mpsc::TryRecvError::Empty) => (),
            }
            if matches!(self.state, State::Connecting) {
                ctx.request_repaint_after(Duration::from_millis(20));
            }
        }

        if let Some(shell) = self.shell.as_ref().map(Arc::clone) {
            shell.collect_output(&mut self.pending);
            if !self.pending.is_empty() {
                fed = self.digest(ctx, budget);
            }
            if !matches!(self.state, State::Exited(_))
                && let Ok(Some(status)) = shell.exit_status()
            {
                self.state = State::Exited(status);
                self.ending_shown = false;
                if active {
                    ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational));
                }
            }
        }

        for event in self.term.poll() {
            match event {
                TermEvent::Title(title) => self.window_title = title,
                TermEvent::Bell => {
                    if active {
                        ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational));
                    }
                },
                // A program may put text on the clipboard, as in most terminals; that can
                // replace what is there, never read it.
                TermEvent::Copy(Clipboard::System, text) => {
                    ctx.output_mut(|output| output.commands.push(OutputCommand::CopyText(text)));
                },
                // Handing the clipboard to whoever is on the other end needs the user's
                // consent, so reading it is not supported yet.
                TermEvent::Copy(..) | TermEvent::Paste(..) => (),
            }
        }
        fed
    }

    /// Digest the shell's output for at most `budget`. The rest waits for the next frame.
    fn digest(&mut self, ctx: &egui::Context, budget: Duration) -> (Duration, usize) {
        let began = Instant::now();
        let mut fed = 0;
        // One slice at least, so that the output always moves.
        while fed < self.pending.len() && (fed < DIGEST_SLICE || began.elapsed() < budget) {
            let end = (fed + DIGEST_SLICE).min(self.pending.len());
            let slice = &self.pending[fed..end];
            if let Some(logger) = &mut self.logger {
                let clean = strip_ansi(slice);
                let _ = logger.file.write_all(&clean);
            }
            self.term.feed(slice);
            fed = end;
        }
        if fed > 0
            && let Some(search) = &mut self.search
        {
            search.dirty = true;
        }

        let took = began.elapsed();
        if fed == self.pending.len() {
            // Not to keep what a flood needed around for the rest of the session.
            if self.pending.capacity() > DIGEST_SLICE {
                self.pending = Vec::new();
            } else {
                self.pending.clear();
            }
        } else {
            self.pending.copy_within(fed.., 0);
            self.pending.truncate(self.pending.len() - fed);
            ctx.request_repaint();
        }
        (took, fed)
    }

    /// Whether the dialog of this tab should take the keyboard first.
    pub fn take_prompt_focus(&mut self) -> bool {
        std::mem::take(&mut self.prompt_focus)
    }

    /// Draw the tab.
    pub fn show(&mut self, ui: &mut egui::Ui, keyboard: bool, cursor_style: CursorShape, highlights: &[Highlight]) -> Shown {
        let mut shown = Shown::default();
        if let Some(search) = &mut self.search
            && search.dirty
        {
            recompute_search(&self.term, search);
        }
        let search_open = self.search.is_some();
        if let Some(shell) = &self.shell {
            let overlay = self.search.as_ref().map(|s| SearchOverlay {
                matches: &s.matches,
                current: (!s.matches.is_empty()).then_some(s.current.min(s.matches.len().saturating_sub(1))),
            });
            shown.touched = self.view.show(ui, &mut self.term, shell.as_ref(), keyboard && !search_open, cursor_style, highlights, overlay);
            if self.view.take_files_request() {
                shown.files = true;
            }
        } else if !matches!(self.state, State::Failed(_)) {
            ui.centered_and_justified(|ui| {
                ui.label(match &self.state {
                    State::Connecting => "Connecting…",
                    _ => "This terminal has no shell.",
                });
            });
        }
        self.draw_search_bar(ui);

        let message = match &self.state {
            State::Exited(status) => Some(format!("Process exited {status}.")),
            State::Failed(why) => Some(why.clone()),
            _ => None,
        };
        if let Some(text) = message {
            let again = if self.session.is_some() { "Reconnect" } else { "Restart" };
            let rect = ui.max_rect();
            let card_w = rect.width().min(440.0).max(240.0);
            let box_rect = egui::Rect::from_center_size(rect.center(), egui::vec2(card_w, 84.0));
            ui.painter().rect_filled(box_rect, 4.0, Color32::from_black_alpha(215));
            ui.painter().rect_stroke(box_rect, 4.0, egui::Stroke::new(1.0, Color32::from_gray(95)), egui::StrokeKind::Inside);
            let inner = box_rect.shrink2(egui::vec2(14.0, 10.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new(text).color(Color32::WHITE).font(FontId::proportional(13.5)));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let buttons_w = 186.0;
                        ui.add_space(((ui.available_width() - buttons_w) / 2.0).max(0.0));
                        if ui.add_sized([88.0, 24.0], egui::Button::new(again)).clicked() {
                            shown.reconnect = true;
                        }
                        ui.add_space(10.0);
                        if ui.add_sized([88.0, 24.0], egui::Button::new("Close Tab")).clicked() {
                            shown.close = true;
                        }
                    });
                });
            });
            // Plain Enter closes once the banner has been seen; other keys (e.g. Ctrl+Shift+R
            // to reconnect or Ctrl+Shift+C to copy) and clicks outside are left alone.
            let enter = keyboard && ui.input(|input| {
                input.events.iter().any(|event| {
                    matches!(event, Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if *modifiers == Modifiers::NONE)
                })
            });
            if self.ending_shown {
                shown.close |= enter;
            } else {
                self.ending_shown = true;
            }
        }
        shown
    }

    fn draw_search_bar(&mut self, ui: &mut egui::Ui) {
        let Some(search) = &mut self.search else { return };
        let rect = ui.max_rect();
        let bar_w = rect.width().min(390.0).max(240.0);
        let bar_rect = egui::Rect::from_min_size(egui::pos2(rect.right() - bar_w - 14.0, rect.top() + 8.0), egui::vec2(bar_w, 34.0));
        ui.painter().rect_filled(bar_rect, 6.0, ui.visuals().window_fill);
        ui.painter().rect_stroke(bar_rect, 6.0, ui.visuals().window_stroke, egui::StrokeKind::Inside);

        let mut close = ui.input(|input| input.key_pressed(Key::Escape));
        let mut jump: Option<isize> = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar_rect.shrink2(egui::vec2(8.0, 4.0))), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut search.query)
                        .hint_text("Find in terminal…")
                        .desired_width(155.0),
                );
                if std::mem::take(&mut search.focus) {
                    resp.request_focus();
                }
                if resp.changed() {
                    search.dirty = true;
                }
                if resp.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                    let shift = ui.input(|input| input.modifiers.shift);
                    jump = Some(if shift { -1 } else { 1 });
                    resp.request_focus();
                }
                if ui.selectable_label(search.case_sensitive, "Aa").on_hover_text("Case sensitive").clicked() {
                    search.case_sensitive = !search.case_sensitive;
                    search.dirty = true;
                }
                if ui.selectable_label(search.use_regex, ".*").on_hover_text("Regular expression").clicked() {
                    search.use_regex = !search.use_regex;
                    search.dirty = true;
                }
                let counter = if search.error.is_some() {
                    "err".to_owned()
                } else if search.matches.is_empty() {
                    "0/0".to_owned()
                } else {
                    format!("{}/{}", search.current + 1, search.matches.len())
                };
                ui.label(egui::RichText::new(counter).small().weak());
                if ui.small_button("▲").on_hover_text("Previous match").clicked() {
                    jump = Some(-1);
                }
                if ui.small_button("▼").on_hover_text("Next match").clicked() {
                    jump = Some(1);
                }
                if ui.small_button("×").on_hover_text("Close (Esc)").clicked() {
                    close = true;
                }
            });
        });
        if search.dirty {
            recompute_search(&self.term, search);
            if let Some(&(line, _, _)) = search.matches.get(search.current) {
                self.term.scroll_to_grid_line(line);
            }
        }
        if let Some(step) = jump
            && !search.matches.is_empty()
        {
            let n = search.matches.len() as isize;
            search.current = (search.current as isize + step).rem_euclid(n) as usize;
            if let Some(&(line, _, _)) = search.matches.get(search.current) {
                self.term.scroll_to_grid_line(line);
            }
        }
        if close {
            self.search = None;
            ui.ctx().memory_mut(|memory| memory.stop_text_input());
        }
    }
}

fn recompute_search(term: &Terminal, search: &mut SearchState) {
    search.dirty = false;
    search.matches.clear();
    search.error = None;
    if search.query.is_empty() {
        search.current = 0;
        return;
    }
    let pattern = if search.use_regex { search.query.clone() } else { regex::escape(&search.query) };
    let re: Regex = match RegexBuilder::new(&pattern).case_insensitive(!search.case_sensitive).build() {
        Ok(re) => re,
        Err(err) => {
            search.error = Some(err.to_string());
            return;
        },
    };
    for (line, text) in term.all_lines() {
        for m in re.find_iter(&text) {
            if m.start() == m.end() {
                continue;
            }
            let start = text[..m.start()].chars().count();
            let end = start + m.as_str().chars().count();
            search.matches.push((line, start, end));
        }
    }
    if !search.matches.is_empty() {
        search.current = search.current.min(search.matches.len() - 1);
    } else {
        search.current = 0;
    }
}

/// Strip ANSI CSI/OSC escape sequences before writing terminal output to a log file.
fn strip_ansi(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == 0x1b && i + 1 < input.len() {
            match input[i + 1] {
                b'[' => {
                    i += 2;
                    while i < input.len() && !(0x40..=0x7e).contains(&input[i]) {
                        i += 1;
                    }
                    if i < input.len() {
                        i += 1;
                    }
                },
                b']' => {
                    i += 2;
                    while i < input.len() && input[i] != 0x07 && !(input[i] == 0x1b && i + 1 < input.len() && input[i + 1] == b'\\') {
                        i += 1;
                    }
                    if i < input.len() {
                        i += if input[i] == 0x07 { 1 } else { 2 };
                    }
                },
                _ => i += 2,
            }
        } else if input[i] != b'\r' {
            out.push(input[i]);
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_ansi_removes_csi_osc_and_cr() {
        let raw = b"\x1b]0;title\x07\x1b[32mhello\x1b[0m\r\nworld\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\\n";
        assert_eq!(String::from_utf8(strip_ansi(raw)).unwrap(), "hello\nworldlink\n");
    }
}
