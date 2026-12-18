//! The main CrabShell workbench window: unified command header, activity rail,
//! session manager, split terminal panes, SFTP transfers, and SSH tunnels.

mod dialogs;
mod draw;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::epaint::text::FontProvider;
use eframe::egui::{self, Event, Key, Modifiers, ViewportCommand, WindowLevel};
use crabcore::pty::Waker;

use crate::i18n::{self, Lang, t};
use crate::sessions::{Protocol, Session, Sessions, TunnelKind, TunnelRule, parent};
use crate::settings::Settings;
use crate::ssh_tools::KnownHostEntry;
use crate::tab::{Clear, Tab};
use crate::term_view::Highlight;
use crate::theme::{Colors, Theme};
use crabcore::ssh::{ForwardKind, ForwardSpec};
use crabcore::terminal::{CursorShape, Palette};

/// How long the active tab may spend digesting output in one frame, when the user
/// is doing nothing, and when they are typing or clicking.
const CALM: Duration = Duration::from_millis(30);
const BUSY: Duration = Duration::from_millis(10);
/// How long a tab that is not shown may spend, so that it keeps up in the background.
const HIDDEN: Duration = Duration::from_millis(10);

/// The width of the activity rail along the left edge.
const STRIP: f32 = 38.0;
/// How high each bar along the top and the bottom is.
const HEADER: f32 = 34.0;
const RIBBON: f32 = 28.0;
const TABS: f32 = 30.0;
const COMPOSE: f32 = 26.0;
const STATUS: f32 = 24.0;
/// How long the pointer may be away from a panel that is not pinned before it hides.
const AWAY: Duration = Duration::from_millis(900);

/// The panels along the left edge, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pane {
    Tabs,
    Files,
    Sessions,
    Commands,
    Tunnels,
}

impl Pane {
    const ALL: [Self; 5] = [Self::Tabs, Self::Files, Self::Sessions, Self::Commands, Self::Tunnels];

    fn title(self) -> &'static str {
        match self {
            Self::Tabs => t("Tab Manager"),
            Self::Files => t("File Manager"),
            Self::Sessions => t("Session Manager"),
            Self::Commands => t("Quick Commands"),
            Self::Tunnels => t("SSH Tunnels"),
        }
    }

    fn icon(self) -> crate::icons::Icon {
        use crate::icons::Icon;
        match self {
            Self::Tabs => Icon::TabManager,
            Self::Files => Icon::Folder,
            Self::Sessions => Icon::SessionManager,
            Self::Commands => Icon::QuickCommands,
            Self::Tunnels => Icon::Tunnel,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Tabs => "tabs",
            Self::Files => "files",
            Self::Sessions => "sessions",
            Self::Commands => "commands",
            Self::Tunnels => "tunnels",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "tabs" => Self::Tabs,
            "files" => Self::Files,
            "commands" => Self::Commands,
            "tunnels" => Self::Tunnels,
            _ => Self::Sessions,
        }
    }
}

/// How the tab groups share the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arrangement {
    /// Side by side.
    Row,
    /// One above the other.
    Column,
}

/// Where a new tab goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Group,
    Right,
    Bottom,
}

impl Place {
    fn from(how: Arrangement) -> Self {
        match how {
            Arrangement::Row => Self::Right,
            Arrangement::Column => Self::Bottom,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bar {
    Compose,
    Address,
    Status,
}

/// The bars that can be hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bars {
    compose: bool,
    address: bool,
    status: bool,
}

impl Bars {
    fn toggle(&mut self, bar: Bar) {
        *match bar {
            Bar::Compose => &mut self.compose,
            Bar::Address => &mut self.address,
            Bar::Status => &mut self.status,
        } ^= true;
    }

}

/// A row of the session manager.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    Folder(String),
    Session(usize),
}

/// What the session manager shows.
#[derive(Default)]
struct Tree {
    chosen: Option<Row>,
    /// The folders that are closed.
    closed: BTreeSet<String>,
    search: String,
}

struct Dock {
    open: Pane,
    expanded: bool,
    /// Whether it stays open when the pointer leaves it.
    pinned: bool,
    /// When the pointer left it, if it is not pinned.
    away: Option<Instant>,
}

/// One row or column of tabs, with a terminal under them.
struct Group {
    tabs: Vec<Tab>,
    /// The tab whose terminal is shown.
    active: usize,
    /// The first tab whose label is in the bar; the ones before it do not fit.
    first: usize,
    /// Whether labels are left out at the end of the bar.
    more: bool,
    /// What is typed in this group's compose bar.
    compose: String,
}

impl Group {
    fn new(tab: Tab) -> Self {
        Self { tabs: vec![tab], active: 0, first: 0, more: false, compose: String::new() }
    }

    fn empty() -> Self {
        Self { tabs: Vec::new(), active: 0, first: 0, more: false, compose: String::new() }
    }

    fn fix(&mut self) {
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        self.first = self.first.min(self.active);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Connection,
    Authentication,
    Tunneling,
    Terminal,
    Appearance,
}

struct Editor {
    session: Session,
    /// The session it replaces, when it is not new.
    existing: Option<usize>,
    page: Page,
    /// A password to put in the keychain when the dialog is accepted.
    password: String,
    /// Whether this session currently has a password stored in the keychain.
    has_saved_password: bool,
    /// Whether the user asked to clear the saved password on OK.
    clear_password: bool,
    /// Draft inputs when adding a new tunnel rule on the Tunneling page.
    tunnel_draft: TunnelDraft,
    /// Whether the first field should take the keyboard.
    focus: bool,
    /// Why the session could not be saved, when it could not.
    problem: Option<&'static str>,
}

#[derive(Clone)]
struct TunnelDraft {
    kind: TunnelKind,
    bind_host: String,
    bind_port: String,
    target_host: String,
    target_port: String,
}

impl Default for TunnelDraft {
    fn default() -> Self {
        Self {
            kind: TunnelKind::Local,
            bind_host: "127.0.0.1".to_owned(),
            bind_port: "8080".to_owned(),
            target_host: "127.0.0.1".to_owned(),
            target_port: "80".to_owned(),
        }
    }
}

struct KeygenDialog {
    algo: String,
    path: String,
    comment: String,
    passphrase: String,
    result: Option<Result<String, String>>,
}

struct HostKeysDialog {
    entries: Vec<KnownHostEntry>,
    message: Option<String>,
}

/// A dialog that asks for a name, or a yes.
struct Ask {
    title: String,
    text: String,
    /// What is being named, when something is.
    value: Option<String>,
    focus: bool,
    done: Done,
}

/// What happens once it is agreed to.
#[derive(Clone)]
enum Done {
    NewFolder(String),
    RenameTab,
    RenameSession(usize),
    RenameFolder(String),
    Delete(Row),
    /// The tabs to close, as group and tab.
    Close(Vec<(usize, usize)>),
    Exit,
}

/// Unsaved edits while the Options dialog is open.
struct OptionsDraft {
    theme: Theme,
    language: Lang,
    font: f32,
    confirm_close: bool,
    color_scheme: String,
    cursor_shape: String,
    highlights_enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransferMode {
    Import,
    Export,
}

/// Modal dialog for importing or exporting sessions (Xshell .xts/.xsh or JSON).
struct TransferDialog {
    mode: TransferMode,
    path: String,
    folder: String,
    focus: bool,
    picker: Option<std::sync::mpsc::Receiver<Option<std::path::PathBuf>>>,
    message: Option<Result<String, String>>,
}

/// Everything a menu, a button or a key can ask for. It acts on the tab shown in
/// the group the keyboard goes to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Do {
    NewSession,
    NewFolder,
    OpenManager,
    Recent(usize),
    Disconnect,
    Reconnect,
    ToggleLog,
    Import,
    Export,
    Properties,
    Exit,
    Copy,
    Paste,
    Find,
    Clear(Clear),
    Pane(Pane),
    Bar(Bar),
    OnTop,
    FullScreen,
    Options,
    ImportSshConfig,
    Keygen,
    HostKeys,
    /// Switch the current group to tab `usize`.
    SelectTab(usize),
    NewTab,
    CloseTab,
    CloseOthers,
    CloseAll,
    NewGroup(Arrangement),
    MoveToNew(Arrangement),
    MoveTo(usize),
    Arrange(Arrangement),
    Merge,
    NextTab,
    PreviousTab,
    NextGroup,
    PreviousGroup,
    RenameTab,
    NewTerminal,
    NewWindow,
    Transfer,
    About,
    /// Connect to what the address bar says.
    Address,
    /// Pin the current session to the links bar.
    Remember,
    /// Open a pinned entry from the links bar.
    Link(usize),
    /// Remove a pinned entry from the links bar.
    Unlink(usize),
    /// Switch window skin (and pair its terminal palette).
    Skin(Theme),
    /// Switch UI language immediately.
    Language(Lang),
    Font(f32),
}

/// What the session manager asks for.
#[derive(Clone, Debug)]
enum TreeDo {
    Connect(usize, Place),
    Edit(usize),
    /// The properties of session `index`, or of a new one in the folder.
    New(Option<usize>, Option<String>),
    NewFolder(String),
    Rename(Row),
    Delete(Row),
}

pub struct App {
    sessions: Sessions,
    settings: Settings,
    colors: Colors,
    groups: Vec<Group>,
    /// Proportional weights of split tab groups (kept in sync with `groups.len()`).
    split_weights: Vec<f32>,
    /// The tab group the keyboard goes to.
    focused: usize,
    arrangement: Arrangement,
    dock: Dock,
    tree: Tree,
    /// What is typed in the address bar, and whether it should take the keyboard.
    address: String,
    address_focus: bool,
    editor: Option<Editor>,
    ask: Option<Ask>,
    /// Whether the compose bar sends to every tab of the group.
    to_all: bool,
    bars: Bars,
    options: Option<OptionsDraft>,
    transfer: Option<TransferDialog>,
    keygen: Option<KeygenDialog>,
    host_keys: Option<HostKeysDialog>,
    tunnel_draft: TunnelDraft,
    about: bool,
    on_top: bool,
    fullscreen: bool,
    /// Set once closing the window has been confirmed.
    closing: bool,
    waker: Waker,
    /// Reports speed and memory while `CRABSHELL_METRICS` is set.
    meter: Option<Meter>,
    /// The title the window was last given.
    title: String,
    /// Embedded Crab-Shell brand logo texture for rail, About dialog, and welcome view.
    logo: Option<egui::TextureHandle>,
    /// Compiled keyword highlight rules from `settings`.
    highlights: Vec<Highlight>,
    /// Brief status-bar notification message.
    notice: Option<(String, Instant)>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext,
        started: Instant,
        fonts: Vec<Arc<dyn FontProvider>>,
        icon_rgba: Option<(Vec<u8>, u32, u32)>,
    ) -> Self {
        let ctx = cc.egui_ctx.clone();
        let settings = Settings::load();
        i18n::set(settings.language);
        install_style(&ctx, settings.theme);
        ctx.set_fonts(crate::fonts::definitions());
        ctx.set_font_providers(fonts);

        let logo = icon_rgba.map(|(rgba, width, height)| {
            let image = egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
            ctx.load_texture("crabshell-logo", image, egui::TextureOptions::LINEAR)
        });

        let waker: Waker = Arc::new(move || ctx.request_repaint());
        let palette = Palette::scheme(&settings.color_scheme);
        let highlights = compile_highlights(&settings);
        let groups = vec![Group::new(Tab::local(Arc::clone(&waker), settings.font, palette))];
        let colors = Colors::new(settings.theme);
        let dock = Dock {
            open: Pane::from_key(&settings.dock_open),
            expanded: settings.dock_expanded,
            pinned: settings.dock_pinned,
            away: None,
        };
        let bars = Bars {
            compose: settings.show_compose,
            address: settings.show_address,
            status: settings.show_status,
        };
        Self {
            sessions: Sessions::load(),
            settings,
            colors,
            groups,
            split_weights: vec![1.0],
            focused: 0,
            arrangement: Arrangement::Row,
            dock,
            tree: Tree::default(),
            address: String::new(),
            address_focus: false,
            editor: None,
            ask: None,
            to_all: false,
            bars,
            options: None,
            transfer: None,
            keygen: None,
            host_keys: None,
            tunnel_draft: TunnelDraft::default(),
            about: false,
            on_top: false,
            fullscreen: false,
            closing: false,
            waker,
            meter: std::env::var_os("CRABSHELL_METRICS").is_some().then(|| Meter::new(started)),
            title: String::new(),
            logo,
            highlights,
            notice: None,
        }
    }

    pub(super) fn cursor_style(&self) -> CursorShape {
        match self.settings.cursor_shape.as_str() {
            "beam" => CursorShape::Beam,
            "underline" => CursorShape::Underline,
            _ => CursorShape::Block,
        }
    }

    pub(super) fn apply_terminal_prefs(&mut self) {
        let palette = Palette::scheme(&self.settings.color_scheme);
        self.highlights = compile_highlights(&self.settings);
        for group in &mut self.groups {
            for tab in &mut group.tabs {
                tab.set_palette(palette);
            }
        }
    }

    pub(super) fn sync_split_weights(&mut self) {
        if self.split_weights.len() != self.groups.len() {
            self.split_weights = vec![1.0; self.groups.len().max(1)];
            self.split_weights.truncate(self.groups.len());
        }
    }

    pub(super) fn set_notice(&mut self, text: String) {
        self.notice = Some((text, Instant::now()));
    }

    /// Persist current dock/bar layout preferences into `settings.json`.
    pub(super) fn save_layout(&mut self) {
        self.settings.dock_open = self.dock.open.key().to_owned();
        self.settings.dock_expanded = self.dock.expanded;
        self.settings.dock_pinned = self.dock.pinned;
        self.settings.show_compose = self.bars.compose;
        self.settings.show_address = self.bars.address;
        self.settings.show_status = self.bars.status;
        self.settings.save();
    }

    /// Run what does not need drawing in every tab, the shown ones first.
    fn advance(&mut self, ctx: &egui::Context) -> (Duration, usize) {
        let busy = ctx.input(|input| !input.events.is_empty());
        let (mut spent, mut fed) = (Duration::ZERO, 0);
        for step in 0..self.groups.len() {
            let index = (self.focused + step) % self.groups.len();
            for tab in 0..self.groups[index].tabs.len() {
                let shown = index == self.focused && tab == self.groups[index].active;
                let budget = match (shown, busy) {
                    (true, true) => BUSY,
                    (true, false) => CALM,
                    (false, _) => HIDDEN,
                };
                let took = self.groups[index].tabs[tab].advance(ctx, shown, budget, &self.sessions);
                spent += took.0;
                fed += took.1;
            }
        }
        (spent, fed)
    }

    /// Whether the terminals may have the keyboard: no dialog, menu or other
    /// window of this one is in front of them.
    fn keyboard_free(&self, ctx: &egui::Context) -> bool {
        self.editor.is_none()
            && self.ask.is_none()
            && self.options.is_none()
            && self.transfer.is_none()
            && self.keygen.is_none()
            && self.host_keys.is_none()
            && !self.about
            && !self.groups.iter().any(|group| group.tabs.iter().any(|tab| tab.prompt().is_some() || tab.files_focused()))
            && !egui::Popup::is_any_open(ctx)
    }

    fn unfocus_all_files(&mut self) {
        for group in &mut self.groups {
            for tab in &mut group.tabs {
                tab.unfocus_files();
            }
        }
    }

    /// Whether the pointer currently lies over a floating files window.
    fn over_files_window(&self, ctx: &egui::Context) -> bool {
        let Some(pos) = ctx.input(|input| input.pointer.latest_pos()) else { return false };
        self.groups.iter().any(|group| group.tabs.iter().any(|tab| tab.floating_files_contains(pos)))
    }

    /// The tab shown in the group the keyboard goes to.
    fn current(&self) -> Option<usize> {
        self.groups.get(self.focused).map(|group| group.active)
    }

    /// The tab shown in the group the keyboard goes to.
    fn current_tab(&self) -> Option<&Tab> {
        self.groups.get(self.focused).and_then(|group| group.tabs.get(group.active))
    }

    /// Do something to the tab shown in the group the keyboard goes to.
    fn with_current(&mut self, work: impl FnOnce(&mut Tab)) {
        if let Some(group) = self.groups.get_mut(self.focused)
            && let Some(tab) = group.tabs.get_mut(group.active)
        {
            work(tab);
        }
    }

    fn add(&mut self, tab: Tab, place: Place) {
        if place != Place::Group || self.groups.is_empty() {
            if place != Place::Group {
                self.arrangement = match place {
                    Place::Right => Arrangement::Row,
                    Place::Bottom => Arrangement::Column,
                    Place::Group => unreachable!("a tab in a group needs no arrangement"),
                };
            }
            self.groups.insert((self.focused + 1).min(self.groups.len()), Group::empty());
            self.focused = (self.focused + 1).min(self.groups.len() - 1);
        }
        let group = &mut self.groups[self.focused];
        group.tabs.push(tab);
        group.active = group.tabs.len() - 1;
        group.more = false;
    }

    fn open_local(&mut self, place: Place) {
        let palette = Palette::scheme(&self.settings.color_scheme);
        let tab = Tab::local(Arc::clone(&self.waker), self.settings.font, palette);
        self.add(tab, place);
    }

    /// Resolve an optional jump host by saved session name or address (up to 4 hops).
    fn resolve_jump(&self, session: &Session, depth: usize) -> Option<crabcore::ssh::Session> {
        if depth >= 4 {
            return None;
        }
        let jump_name = session.jump_host.as_deref()?.trim();
        if jump_name.is_empty() {
            return None;
        }
        let jump_session = self
            .sessions
            .list
            .iter()
            .find(|s| s.name == jump_name || s.address() == jump_name)
            .cloned()
            .or_else(|| quick_session(jump_name))?;
        let secret = self.secret(&jump_session);
        let nested = self.resolve_jump(&jump_session, depth + 1);
        Some(jump_session.connection(secret, nested))
    }

    /// Connect the saved session number `index` of the session manager.
    fn connect(&mut self, index: usize, place: Place) {
        let Some(session) = self.sessions.list.get(index).cloned() else { return };
        let secret = self.secret(&session);
        let jump = self.resolve_jump(&session, 0);
        let palette = Palette::scheme(&self.settings.color_scheme);
        let tab = Tab::remote(session, secret, jump, self.settings.font, palette, Arc::clone(&self.waker));
        if let Some(address) = tab.target() {
            let address = address.to_owned();
            self.sessions.visited(&address);
        }
        self.add(tab, place);
    }

    /// The password the keychain keeps for a session. One that logs in without a
    /// password never asks for it.
    fn secret(&self, session: &Session) -> Option<String> {
        session.methods.password.then(|| self.sessions.password(session)).flatten()
    }

    /// Connect to what the address bar says: the name or address of a saved session,
    /// or a fresh address.
    fn connect_address(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if let Some(index) = self.sessions.list.iter().position(|session| {
            session.name == text
                || session.address() == text
                || (session.port == 22 && format!("{}@{}", session.user, session.host) == text)
        }) {
            self.connect(index, Place::Group);
            return;
        }
        if let Some(session) = quick_session(text) {
            let secret = self.secret(&session);
            let palette = Palette::scheme(&self.settings.color_scheme);
            let tab = Tab::remote(session, secret, None, self.settings.font, palette, Arc::clone(&self.waker));
            if let Some(address) = tab.target() {
                let address = address.to_owned();
                self.sessions.visited(&address);
            }
            self.add(tab, Place::Group);
        }
    }

    /// The folder new sessions go in: the one chosen in the session manager, or
    /// the one the chosen session is in. Empty for the top of the tree.
    fn chosen_folder(&self) -> String {
        match &self.tree.chosen {
            Some(Row::Folder(path)) => path.clone(),
            Some(Row::Session(index)) => self.sessions.list.get(*index).and_then(|session| session.folder.clone()).unwrap_or_default(),
            None => String::new(),
        }
    }

    /// Open the properties of a session: number `index`, or a new one in `folder`.
    fn edit(&mut self, index: Option<usize>, folder: Option<String>) {
        let (session, existing) = match index.and_then(|index| self.sessions.list.get(index)) {
            Some(session) => (session.clone(), index),
            None => (Session::in_folder(folder), None),
        };
        let has_saved_password = existing.is_some() && self.sessions.password(&session).is_some();
        self.editor = Some(Editor {
            session,
            existing,
            page: Page::Connection,
            password: String::new(),
            has_saved_password,
            clear_password: false,
            tunnel_draft: TunnelDraft::default(),
            focus: true,
            problem: None,
        });
    }

    /// Open the properties of the session chosen in the session manager, or else
    /// of the one the current tab reaches.
    fn edit_current(&mut self) {
        if let Some(Row::Session(index)) = self.tree.chosen
            && index < self.sessions.list.len()
        {
            self.edit(Some(index), None);
            return;
        }
        let index = self
            .current_tab()
            .and_then(Tab::target)
            .and_then(|target| self.sessions.list.iter().position(|session| session.address() == target));
        self.edit(index, None);
    }

    /// Forget the groups that have no tab, and keep the focused one in range.
    fn tidy(&mut self) {
        self.groups.retain(|group| !group.tabs.is_empty());
        self.focused = self.focused.min(self.groups.len().saturating_sub(1));
    }

    fn close(&mut self, group: usize, tab: usize) {
        if let Some(shown) = self.groups.get_mut(group)
            && tab < shown.tabs.len()
        {
            shown.tabs.remove(tab);
            shown.fix();
        }
        self.tidy();
    }

    /// Close tabs, the last ones first so that the numbers stay right.
    fn close_now(&mut self, mut tabs: Vec<(usize, usize)>) {
        tabs.sort_unstable();
        tabs.dedup();
        for (group, tab) in tabs.into_iter().rev() {
            self.close(group, tab);
        }
    }

    /// Every tab: all of them, or all but the one shown in group `except`.
    fn every_tab(&self, except: Option<usize>) -> Vec<(usize, usize)> {
        self.groups
            .iter()
            .enumerate()
            .flat_map(|(group, shown)| {
                shown.tabs.iter().enumerate().filter(move |(tab, _)| except != Some(group) || *tab != shown.active).map(move |(tab, _)| (group, tab))
            })
            .collect()
    }

    /// Close tabs, asking first while one of them is a session that runs.
    fn close_tabs(&mut self, tabs: Vec<(usize, usize)>) {
        let running = tabs.iter().any(|(group, tab)| self.groups.get(*group).and_then(|group| group.tabs.get(*tab)).is_some_and(Tab::connected));
        if running && self.settings.confirm_close {
            self.ask_yes("Close", "Sessions that are connected are closed with their tabs.\nClose them?".to_owned(), Done::Close(tabs));
        } else {
            self.close_now(tabs);
        }
    }

    fn reconnect(&mut self) {
        let session = self.current_tab().and_then(Tab::session).cloned();
        let secret = session.as_ref().and_then(|s| self.secret(s));
        let jump = session.as_ref().and_then(|s| self.resolve_jump(s, 0));
        let waker = Arc::clone(&self.waker);
        self.with_current(|tab| {
            if tab.session().is_some() {
                tab.reconnect(secret, jump, waker);
            } else {
                tab.restart_local(waker);
            }
        });
    }

    /// Show the tab number `tab` of the group `group`, then do `action`.
    fn act(&mut self, ctx: &egui::Context, group: usize, tab: usize, action: Do) {
        if let Some(shown) = self.groups.get_mut(group) {
            shown.active = tab.min(shown.tabs.len().saturating_sub(1));
        }
        self.focused = group.min(self.groups.len().saturating_sub(1));
        self.perform(ctx, action);
    }

    /// Take the tab shown in the focused group out, and put it in a new group
    /// beside it, or in the first group when there is no `place`.
    fn move_current(&mut self, place: Option<Place>) {
        let moving = self.groups.get_mut(self.focused).and_then(|group| (!group.tabs.is_empty()).then(|| group.tabs.remove(group.active)));
        if let Some(moving) = moving {
            if let Some(shown) = self.groups.get_mut(self.focused) {
                shown.fix();
            }
            self.tidy();
            match place {
                Some(place) => self.add(moving, place),
                None => {
                    if self.groups.is_empty() {
                        self.groups.push(Group::empty());
                    }
                    let first = &mut self.groups[0];
                    first.tabs.push(moving);
                    first.active = first.tabs.len() - 1;
                    self.focused = 0;
                },
            }
        }
    }

    fn show_panel(&mut self, panel: Pane, on: bool) {
        self.dock.open = panel;
        self.dock.expanded = on;
        self.dock.away = None;
        self.save_layout();
    }

    fn set_theme(&mut self, ctx: &egui::Context, theme: Theme) {
        self.settings.theme = theme;
        self.settings.save();
        install_style(ctx, theme);
        self.colors = Colors::new(theme);
    }

    /// Ask for a name for something.
    fn ask_name(&mut self, title: &str, text: &str, value: &str, done: Done) {
        self.ask = Some(Ask { title: title.to_owned(), text: text.to_owned(), value: Some(value.to_owned()), focus: true, done });
    }

    /// Ask whether something may be done.
    fn ask_yes(&mut self, title: &str, text: String, done: Done) {
        self.ask = Some(Ask { title: title.to_owned(), text, value: None, focus: false, done });
    }

    fn perform(&mut self, ctx: &egui::Context, action: Do) {
        match action {
            Do::SelectTab(target) => {
                if let Some(group) = self.groups.get_mut(self.focused)
                    && !group.tabs.is_empty()
                {
                    group.active = target.min(group.tabs.len() - 1);
                    if group.active < group.first {
                        group.first = group.active;
                    }
                }
            },
            Do::NewSession => {
                let folder = self.chosen_folder();
                self.edit(None, (!folder.is_empty()).then_some(folder));
            },
            Do::NewFolder => {
                let parent = self.chosen_folder();
                self.ask_name("New Folder", "Folder name:", "", Done::NewFolder(parent));
            },
            Do::OpenManager => self.show_panel(Pane::Sessions, true),
            Do::Recent(index) => {
                if let Some(address) = self.sessions.recent.get(index).cloned() {
                    self.connect_address(&address);
                }
            },
            Do::Disconnect => self.with_current(|tab| tab.disconnect()),
            Do::Reconnect => self.reconnect(),
            Do::ToggleLog => {
                let outcome = self.groups.get_mut(self.focused).and_then(|g| g.tabs.get_mut(g.active)).map(Tab::toggle_logging);
                match outcome {
                    Some(Ok(Some(path))) => self.set_notice(format!("Logging to {}", path.display())),
                    Some(Ok(None)) => self.set_notice("Session logging stopped.".to_owned()),
                    Some(Err(err)) => self.set_notice(err),
                    None => (),
                }
            },
            Do::Import => {
                self.transfer = Some(TransferDialog {
                    mode: TransferMode::Import,
                    path: String::new(),
                    folder: self.chosen_folder(),
                    focus: true,
                    picker: None,
                    message: None,
                });
            },
            Do::Export => {
                let default_path = dirs::home_dir()
                    .map(|home| home.join("crabshell-sessions.xts").display().to_string())
                    .unwrap_or_else(|| "crabshell-sessions.xts".to_owned());
                self.transfer = Some(TransferDialog {
                    mode: TransferMode::Export,
                    path: default_path,
                    folder: String::new(),
                    focus: true,
                    picker: None,
                    message: None,
                });
            },
            Do::Properties => self.edit_current(),
            Do::Exit => {
                let running = self.groups.iter().any(|group| group.tabs.iter().any(Tab::connected));
                if running && self.settings.confirm_close {
                    self.ask_yes("Exit", "Sessions are still connected.\nClose them and exit?".to_owned(), Done::Exit);
                } else {
                    self.closing = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            },
            Do::Copy => self.with_current(|tab| tab.copy(ctx)),
            Do::Paste => ctx.send_viewport_cmd(ViewportCommand::RequestPaste),
            Do::Find => self.with_current(|tab| tab.open_search()),
            Do::Clear(what) => self.with_current(|tab| tab.clear(what)),
            Do::Pane(panel) => {
                let on = !(self.dock.open == panel && self.dock.expanded);
                self.show_panel(panel, on);
            },
            Do::Bar(bar) => {
                self.bars.toggle(bar);
                self.save_layout();
            },
            Do::OnTop => {
                self.on_top = !self.on_top;
                let level = if self.on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
            },
            Do::FullScreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
            },
            Do::Skin(skin) => {
                self.settings.color_scheme = skin.paired_terminal_scheme().to_owned();
                self.apply_terminal_prefs();
                self.set_theme(ctx, skin);
                self.set_notice(format!("{}: {}", t("Skin"), skin.label()));
            },
            Do::Language(lang) => {
                self.settings.language = lang;
                self.settings.save();
                i18n::set(lang);
                self.set_notice(format!("{}: {}", t("Language"), lang.label()));
            },
            Do::Options => {
                self.options = Some(OptionsDraft {
                    theme: self.settings.theme,
                    language: self.settings.language,
                    font: self.settings.font,
                    confirm_close: self.settings.confirm_close,
                    color_scheme: self.settings.color_scheme.clone(),
                    cursor_shape: self.settings.cursor_shape.clone(),
                    highlights_enabled: self.settings.highlights_enabled,
                });
            },
            Do::ImportSshConfig => match crate::ssh_tools::import_ssh_config(&mut self.sessions) {
                Ok((added, updated)) => {
                    self.show_panel(Pane::Sessions, true);
                    self.set_notice(format!("~/.ssh/config: {added} added, {updated} updated."));
                },
                Err(err) => self.set_notice(err),
            },
            Do::Keygen => {
                let default_path = dirs::home_dir()
                    .map(|h| h.join(".ssh").join("id_ed25519_crabshell").display().to_string())
                    .unwrap_or_else(|| "id_ed25519_crabshell".to_owned());
                let user = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "user".to_owned());
                self.keygen = Some(KeygenDialog {
                    algo: "ed25519".to_owned(),
                    path: default_path,
                    comment: format!("{user}@crabshell"),
                    passphrase: String::new(),
                    result: None,
                });
            },
            Do::HostKeys => {
                self.host_keys = Some(HostKeysDialog {
                    entries: crate::ssh_tools::list_known_hosts(),
                    message: None,
                });
            },
            Do::NewTab => self.open_local(Place::Group),
            Do::CloseTab => {
                let open = self.current().map(|tab| vec![(self.focused, tab)]).unwrap_or_default();
                self.close_tabs(open);
            },
            Do::CloseOthers => {
                let open = self.every_tab(Some(self.focused));
                self.close_tabs(open);
            },
            Do::CloseAll => {
                let open = self.every_tab(None);
                self.close_tabs(open);
            },
            Do::NewGroup(how) => self.open_local(Place::from(how)),
            Do::MoveToNew(how) => self.move_current(Some(Place::from(how))),
            Do::MoveTo(to) => {
                let was = self.focused;
                let count = self.groups.len();
                let moving = self.groups.get_mut(was).filter(|group| !group.tabs.is_empty()).map(|group| group.tabs.remove(group.active));
                if let Some(shown) = self.groups.get_mut(was) {
                    shown.fix();
                }
                self.tidy();
                if let Some(moving) = moving {
                    // The group that was left may be gone, which moves the others up.
                    let to = (to - usize::from(self.groups.len() < count && to > was)).min(self.groups.len().saturating_sub(1));
                    if let Some(shown) = self.groups.get_mut(to) {
                        shown.tabs.push(moving);
                        shown.active = shown.tabs.len() - 1;
                        self.focused = to;
                    }
                }
            },
            Do::Arrange(how) => self.arrangement = how,
            Do::Merge => {
                let tabs: Vec<Tab> = self.groups.iter_mut().skip(1).flat_map(|group| std::mem::take(&mut group.tabs)).collect();
                self.groups.truncate(1);
                if self.groups.is_empty() {
                    return;
                }
                let first = &mut self.groups[0];
                let shown = first.tabs.len();
                first.tabs.extend(tabs);
                first.active = shown;
                self.focused = 0;
            },
            Do::NextTab | Do::PreviousTab => {
                if let Some(group) = self.groups.get_mut(self.focused)
                    && !group.tabs.is_empty()
                {
                    let count = group.tabs.len();
                    group.active = (group.active + if action == Do::NextTab { 1 } else { count - 1 }) % count;
                }
            },
            Do::NextGroup | Do::PreviousGroup => {
                if !self.groups.is_empty() {
                    let count = self.groups.len();
                    self.focused = (self.focused + if action == Do::NextGroup { 1 } else { count - 1 }) % count;
                }
            },
            Do::RenameTab => {
                let name = self.current_tab().map(|tab| tab.title().to_owned()).unwrap_or_default();
                self.ask_name("Rename Tab", "Tab name:", &name, Done::RenameTab);
            },
            Do::NewTerminal => match self.current_tab().and_then(Tab::session).cloned() {
                Some(session) => {
                    let secret = self.secret(&session);
                    let jump = self.resolve_jump(&session, 0);
                    let palette = Palette::scheme(&self.settings.color_scheme);
                    let tab = Tab::remote(session, secret, jump, self.settings.font, palette, Arc::clone(&self.waker));
                    self.add(tab, Place::Group);
                },
                None => self.open_local(Place::Group),
            },
            Do::NewWindow => new_window(),
            Do::Transfer => self.with_current(|tab| tab.toggle_files(false)),
            Do::About => self.about = true,
            Do::Address => {
                let text = std::mem::take(&mut self.address);
                self.connect_address(&text);
                self.address = text;
            },
            Do::Remember => {
                let label = self.current_tab().and_then(|tab| {
                    tab.session()
                        .map(|session| if session.name.trim().is_empty() { session.address() } else { session.name.clone() })
                        .or_else(|| tab.target().map(str::to_owned))
                });
                if let Some(label) = label {
                    self.sessions.add_link(&label);
                }
            },
            Do::Link(index) => {
                if let Some(target) = self.sessions.links.get(index).cloned() {
                    self.connect_address(&target);
                }
            },
            Do::Unlink(index) => self.sessions.remove_link(index),
            Do::Font(size) => self.with_current(|tab| tab.set_font_size(size)),
        }
    }

    /// What the session manager asked for.
    fn tree_act(&mut self, action: TreeDo) {
        match action {
            TreeDo::Connect(index, place) => self.connect(index, place),
            TreeDo::Edit(index) => self.edit(Some(index), None),
            TreeDo::New(index, folder) => self.edit(index, folder),
            TreeDo::NewFolder(parent) => {
                self.ask_name("New Folder", "Folder name:", "", Done::NewFolder(parent));
            },
            TreeDo::Rename(Row::Session(index)) => {
                let name = self.sessions.list.get(index).map(|session| session.name.clone()).unwrap_or_default();
                self.ask_name("Rename Session", "Session name:", &name, Done::RenameSession(index));
            },
            TreeDo::Rename(Row::Folder(path)) => {
                let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                self.ask_name("Rename Folder", "Folder name:", &name, Done::RenameFolder(path));
            },
            TreeDo::Delete(row @ Row::Session(index)) => {
                let Some(name) = self.sessions.list.get(index).map(|session| session.name.clone()) else { return };
                self.ask_yes("Delete", format!("Delete the session “{name}”?\nIts password is removed from the keychain as well."), Done::Delete(row));
            },
            TreeDo::Delete(row @ Row::Folder(..)) => {
                let Row::Folder(ref path) = row else { unreachable!("a folder") };
                let inside = |folder: &str| folder == path || folder.starts_with(&format!("{path}/"));
                let count = self.sessions.list.iter().filter(|session| inside(session.path())).count();
                let name = path.rsplit('/').next().unwrap_or(&path);
                let sessions = if count == 0 { String::new() } else { format!(" and the {count} sessions in it") };
                self.ask_yes("Delete", format!("Delete the folder “{name}”{sessions}?"), Done::Delete(row));
            },
        }
    }

    /// Carry out what was agreed to, with the name that was typed, if one was.
    fn agree(&mut self, ctx: &egui::Context, done: Done, name: String) {
        let naming = matches!(done, Done::NewFolder(_) | Done::RenameTab | Done::RenameSession(_) | Done::RenameFolder(_));
        let name = name.trim().to_owned();
        if naming && name.is_empty() {
            return;
        }
        match done {
            Done::NewFolder(parent) => self.sessions.new_folder(if parent.is_empty() { name } else { format!("{parent}/{name}") }),
            Done::RenameTab => self.with_current(|tab| tab.rename(name)),
            Done::RenameSession(index) => {
                if let Some(mut session) = self.sessions.list.get(index).cloned() {
                    session.name = name;
                    let moved = self.sessions.replace(Some(index), session);
                    if self.tree.chosen == Some(Row::Session(index)) {
                        self.tree.chosen = Some(Row::Session(moved));
                    }
                }
            },
            Done::RenameFolder(path) => {
                let to = match parent(&path) {
                    "" => name,
                    above => format!("{above}/{name}"),
                };
                self.sessions.rename_folder(&path, &to);
                if self.tree.chosen == Some(Row::Folder(path)) {
                    self.tree.chosen = Some(Row::Folder(to));
                }
            },
            Done::Delete(row) => {
                let forgotten = match row {
                    Row::Session(index) => self.sessions.remove(index).into_iter().collect(),
                    Row::Folder(path) => self.sessions.remove_folder(&path),
                };
                for session in forgotten {
                    self.sessions.forget_password(&session);
                }
                self.tree.chosen = None;
            },
            Done::Close(tabs) => self.close_now(tabs),
            Done::Exit => {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            },
        }
    }

    /// The rows of the session manager in the order they are drawn, with how deep
    /// each one is. A search lists what it finds, flat.
    fn tree_rows(&self) -> Vec<(Row, usize)> {
        fn walk(prefix: &str, depth: usize, sessions: &Sessions, closed: &BTreeSet<String>, rows: &mut Vec<(Row, usize)>) {
            let folders: Vec<String> = sessions.folders().into_iter().filter(|folder| parent(folder) == prefix).collect();
            for folder in &folders {
                rows.push((Row::Folder(folder.clone()), depth));
                if !closed.contains(folder) {
                    walk(folder, depth + 1, sessions, closed, rows);
                }
            }
            rows.extend(sessions.list.iter().enumerate().filter(|(_, session)| session.path() == prefix).map(|(index, _)| (Row::Session(index), depth)));
        }
        let needle = self.tree.search.trim().to_lowercase();
        let mut rows = Vec::new();
        if needle.is_empty() {
            walk("", 0, &self.sessions, &self.tree.closed, &mut rows);
        } else {
            rows.extend(
                self.sessions
                    .list
                    .iter()
                    .enumerate()
                    .filter(|(_, session)| session.name.to_lowercase().contains(&needle) || session.address().to_lowercase().contains(&needle))
                    .map(|(index, _)| (Row::Session(index), 0)),
            );
        }
        rows
    }

    /// The keys the session manager answers while it has the keyboard. Returns
    /// what it asks for, and takes the keys so that they reach no terminal.
    fn tree_keys(&mut self, ui: &egui::Ui, tree: egui::Id, rows: &[(Row, usize)]) -> Option<TreeDo> {
        let key = ui.input(|input| {
            input.events.iter().find_map(|event| match event {
                Event::Key { key, pressed: true, modifiers, .. } if *modifiers == Modifiers::NONE => Some(*key),
                _ => None,
            })
        });
        let key = match key {
            Some(key @ (Key::ArrowDown | Key::ArrowUp | Key::ArrowRight | Key::ArrowLeft | Key::Enter | Key::F2 | Key::Delete)) => key,
            // Another key is meant for the terminal, which takes the keyboard back.
            _ => {
                if key.is_some() {
                    ui.memory_mut(|memory| memory.surrender_focus(tree));
                }
                return None;
            },
        };
        // Whatever it was, the key is the tree's now.
        ui.input_mut(|input| input.events.retain(|event| !matches!(event, Event::Key { .. } | Event::Text(_))));
        if rows.is_empty() {
            return None;
        }
        let at = rows.iter().position(|(row, _)| Some(row) == self.tree.chosen.as_ref());
        let mut go = None;
        let mut action = None;
        let shut = |path: &str, tree: &mut Tree| {
            if !tree.closed.remove(path) {
                tree.closed.insert(path.to_owned());
            }
        };
        match key {
            Key::ArrowDown | Key::ArrowUp => {
                let step = if key == Key::ArrowDown { 1 } else { -1 };
                go = Some(match at {
                    None if step > 0 => 0,
                    None => rows.len() - 1,
                    Some(at) => (at as isize + step).clamp(0, rows.len() as isize - 1) as usize,
                });
            },
            Key::ArrowRight => match at.map(|at| &rows[at]) {
                Some((Row::Folder(path), _)) if self.tree.closed.contains(path) => {
                    self.tree.closed.remove(path);
                },
                Some(_) => go = Some((at.unwrap_or(0) + 1).min(rows.len() - 1)),
                None => go = Some(0),
            },
            Key::ArrowLeft => match at.map(|at| &rows[at]) {
                Some((Row::Folder(path), _)) if !self.tree.closed.contains(path) => shut(path, &mut self.tree),
                Some((_, depth)) => go = rows[..at.unwrap_or(0)].iter().rposition(|(_, other)| other < depth),
                None => (),
            },
            // Enter connects the chosen session from the session tree.
            Key::Enter => match at.map(|at| &rows[at]) {
                Some((Row::Session(index), _)) => action = Some(TreeDo::Connect(*index, Place::Group)),
                Some((Row::Folder(path), _)) => shut(path, &mut self.tree),
                None => (),
            },
            Key::F2 => action = at.map(|at| TreeDo::Rename(rows[at].0.clone())),
            Key::Delete => action = at.map(|at| TreeDo::Delete(rows[at].0.clone())),
            _ => (),
        }
        if let Some(go) = go {
            self.tree.chosen = rows.get(go).map(|(row, _)| row.clone());
        }
        action
    }

    /// Window-level keyboard shortcuts handled before forwarding input to the terminal.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if !self.keyboard_free(ctx) {
            return;
        }
        let mut action = None;
        let mut tab = None;
        ctx.input_mut(|input| {
            let (alt, ctrl, shift) = (Modifiers::ALT, Modifiers::CTRL, Modifiers::SHIFT);
            for (index, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() {
                if take_key(input, alt, key) {
                    tab = Some(index);
                }
            }
            for (modifiers, key, do_) in [
                (ctrl, Key::Tab, Do::NextTab),
                (ctrl | shift, Key::Tab, Do::PreviousTab),
                (shift | alt, Key::N, Do::NewTab),
                (ctrl | shift, Key::F4, Do::CloseTab),
                (ctrl | alt, Key::T, Do::NewTerminal),
                (ctrl | alt, Key::F, Do::Transfer),
                (ctrl | alt, Key::N, Do::NewWindow),
                (ctrl | shift, Key::R, Do::Reconnect),
                (ctrl | shift, Key::F, Do::Find),
                (alt, Key::D, Do::Address),
                (alt, Key::N, Do::NewSession),
                (alt, Key::O, Do::OpenManager),
                (alt, Key::P, Do::Properties),
                (alt, Key::C, Do::Disconnect),
                (alt, Key::A, Do::OnTop),
                (alt, Key::M, Do::Pane(Pane::Sessions)),
                (alt, Key::Enter, Do::FullScreen),
                (alt, Key::ArrowRight, Do::NextGroup),
                (alt, Key::ArrowLeft, Do::PreviousGroup),
            ] {
                if take_key(input, modifiers, key) {
                    action = Some(do_);
                }
            }
        });
        if let Some(tab) = tab
            && let Some(group) = self.groups.get_mut(self.focused)
            && tab < group.tabs.len()
        {
            group.active = tab;
        }
        match action {
            Some(Do::Address) => {
                self.bars.address = true;
                self.address_focus = true;
            },
            Some(action) => self.perform(ctx, action),
            None => (),
        }
    }
}

/// Whether `key` was pressed with `modifiers`, as [`egui::InputState::consume_key`] finds
/// it. The character it would have typed is taken with it, so that it lands in no terminal.
fn take_key(input: &mut egui::InputState, modifiers: egui::Modifiers, key: egui::Key) -> bool {
    let mut found = false;
    let mut text = false;
    input.events.retain(|event| {
        let pressed = matches!(event, egui::Event::Key { key: pressed, modifiers: held, pressed: true, .. } if *pressed == key && held.matches_logically(modifiers));
        found |= pressed;
        // Its text follows it; anything else in between means there is none.
        let gone = pressed || (std::mem::take(&mut text) && matches!(event, egui::Event::Text(_)));
        text = pressed;
        !gone
    });
    found
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.closing && ctx.input(|input| input.viewport().close_requested()) {
            let running = self.groups.iter().any(|group| group.tabs.iter().any(Tab::connected));
            if running && self.settings.confirm_close {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                if self.ask.is_none() {
                    self.ask_yes("Exit", "Sessions are still connected.\nClose them and exit?".to_owned(), Done::Exit);
                }
            } else {
                // Persist current window dimensions on clean close.
                if let Some(rect) = ctx.input(|input| input.viewport().inner_rect) {
                    self.settings.window_size = [rect.width(), rect.height()];
                    self.save_layout();
                }
            }
        }
        let (spent, fed) = self.advance(ctx);
        if let Some(meter) = &mut self.meter {
            meter.fed(spent, fed);
        }
        self.shortcuts(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let began = Instant::now();
        self.draw(ui);
        if let Some(meter) = &mut self.meter {
            meter.frame(began.elapsed());
        }
    }
}

/// Compile enabled keyword highlight rules from settings into regex matchers.
fn compile_highlights(settings: &Settings) -> Vec<Highlight> {
    if !settings.highlights_enabled {
        return Vec::new();
    }
    settings
        .highlights
        .iter()
        .filter(|rule| rule.enabled && !rule.pattern.trim().is_empty())
        .filter_map(|rule| {
            let regex = regex::RegexBuilder::new(&rule.pattern).case_insensitive(true).build().ok()?;
            let color = parse_hex_color(&rule.color)?;
            Some(Highlight { regex, color })
        })
        .collect()
}

fn parse_hex_color(hex: &str) -> Option<egui::Color32> {
    let hex = hex.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(egui::Color32::from_rgb(r, g, b))
}

/// Install CrabShell's chosen skin on the matching Light or Dark egui theme slot.
fn install_style(ctx: &egui::Context, theme: Theme) {
    let egui_theme = if theme.is_dark() { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_style_of(egui_theme, crate::theme::style(theme));
    ctx.set_theme(egui_theme);
}

/// Open another window: the program again, on its own.
fn new_window() {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut command = std::process::Command::new(exe);
    // It should not die with this one.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let _ = command.spawn();
}

/// A session made from an address such as `k@example.com:2222`, `example.com` or
/// `[::1]:2222`.
fn quick_session(text: &str) -> Option<Session> {
    let (user, host_port) = match text.rsplit_once('@') {
        Some((user, rest)) => (Some(user.to_owned()), rest),
        None => (None, text),
    };
    let (host, port) = if let Some(rest) = host_port.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        (host.to_owned(), after.strip_prefix(':').and_then(|port| port.parse().ok()).unwrap_or(22))
    } else if let Some((host, port)) = host_port.rsplit_once(':')
        && !host.contains(':')
        && let Ok(port) = port.parse()
    {
        (host.to_owned(), port)
    } else {
        (host_port.to_owned(), 22)
    };
    if host.is_empty() {
        return None;
    }
    let user = user
        .filter(|user| !user.is_empty())
        .or_else(|| std::env::var("USER").ok().or_else(|| std::env::var("USERNAME").ok()))
        .unwrap_or_default();
    if user.is_empty() {
        return None;
    }
    Some(Session { name: format!("{user}@{host}"), host, port, user, ..Session::new() })
}

/// Reports the first frames, then a line per second on what they did.
struct Meter {
    started: Instant,
    /// Frames since the start.
    total: u64,
    /// Frames of the current second.
    frames: u64,
    /// Start of the second that is being summed up.
    second: Instant,
    longest: Duration,
    busy: Duration,
    fed: Duration,
    bytes: usize,
    /// The time the logic of the current frame took so far.
    part: Duration,
}

impl Meter {
    fn new(started: Instant) -> Self {
        Self {
            started,
            total: 0,
            frames: 0,
            second: Instant::now(),
            longest: Duration::ZERO,
            busy: Duration::ZERO,
            fed: Duration::ZERO,
            bytes: 0,
            part: Duration::ZERO,
        }
    }

    fn fed(&mut self, spent: Duration, bytes: usize) {
        self.fed += spent;
        self.bytes += bytes;
        self.part += spent;
    }

    fn frame(&mut self, drawn: Duration) {
        self.total += 1;
        self.frames += 1;
        if [1, 2, 5, 30].contains(&self.total) {
            eprintln!(
                "CrabShell: frame {} {:.1} ms after start, resident memory {:.1} MB",
                self.total,
                self.started.elapsed().as_secs_f64() * 1000.0,
                resident_mb(),
            );
        }

        let took = std::mem::take(&mut self.part) + drawn;
        self.longest = self.longest.max(took);
        self.busy += took;
        if self.second.elapsed() >= Duration::from_secs(1) {
            eprintln!(
                "CrabShell: {} frames in {:.2} s, busy {:.0} ms, the longest frame {:.1} ms, fed {:.1} MB in {:.0} ms, resident memory {:.1} MB",
                self.frames,
                self.second.elapsed().as_secs_f64(),
                self.busy.as_secs_f64() * 1000.0,
                self.longest.as_secs_f64() * 1000.0,
                self.bytes as f64 / 1e6,
                self.fed.as_secs_f64() * 1000.0,
                resident_mb(),
            );
            self.second = Instant::now();
            self.frames = 0;
            self.longest = Duration::ZERO;
            self.busy = Duration::ZERO;
            self.fed = Duration::ZERO;
            self.bytes = 0;
        }
    }
}

/// Resident memory of this process, from `/proc` on Linux.
fn resident_mb() -> f64 {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return 0.0;
    };
    let Some(kib) = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:").and_then(|rest| rest.trim().split(' ').next()))
        .and_then(|kib| kib.parse::<f64>().ok())
    else {
        return 0.0;
    };
    kib / 1024.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_session_parses_addresses() {
        let s = quick_session("alice@example.com").unwrap();
        assert_eq!((s.user.as_str(), s.host.as_str(), s.port), ("alice", "example.com", 22));

        let s = quick_session("bob@10.0.0.5:2222").unwrap();
        assert_eq!((s.user.as_str(), s.host.as_str(), s.port), ("bob", "10.0.0.5", 2222));

        let s = quick_session("root@[::1]:2200").unwrap();
        assert_eq!((s.user.as_str(), s.host.as_str(), s.port), ("root", "::1", 2200));

        assert!(quick_session("").is_none());
        assert!(quick_session("alice@").is_none());
    }
}
