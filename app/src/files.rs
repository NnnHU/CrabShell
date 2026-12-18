//! Dual-pane SFTP file manager for CrabShell: local and remote browsing, recursive
//! directory transfers, multi-select, resume, chmod, sorting, and remote editing.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Align2, Color32, Key, Pos2, Rect, RichText, Sense, TextStyle, Ui, pos2, vec2};
use crabcore::ssh::{Client, Entry, Progress};

use crate::i18n::t;
use crate::icons::{self, Icon};
use crate::widgets;

/// How long to wait before polling remote answers or active transfers.
const POLL: Duration = Duration::from_millis(80);
/// CrabShell ocean-teal colour for transfer progress bars.
const BAR: Color32 = crate::theme::TRANSFER_BAR;
/// How many transfers stay in the list, of which the last four are shown.
const KEPT: usize = 50;
const SHOWN: usize = 4;
/// Default floating window size.
const DEFAULT: egui::Vec2 = egui::vec2(980.0, 660.0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Name,
    Size,
    Modified,
}

/// A remote file opened locally for editing; saving locally uploads it back automatically.
struct WatchedEdit {
    remote: String,
    local: PathBuf,
    download: Option<Arc<Progress>>,
    launched: bool,
    last_mtime: Option<SystemTime>,
    checked: Instant,
}

/// The files of a session.
pub struct FilesPanel {
    client: Arc<Client>,
    remote: Side,
    local: Side,
    /// The home directory of the far end, on its way.
    home: Option<Receiver<Result<String, String>>>,
    /// Pending remote file operations (mkdir, rename, delete, chmod).
    ops: Vec<Receiver<Result<(), String>>>,
    /// An inline prompt for creating, renaming, deleting, chmod, or overwrite/resume.
    prompt: Option<FilePrompt>,
    transfers: Vec<Transfer>,
    edits: Vec<WatchedEdit>,
    show_hidden: bool,
    status: String,
    /// Where the files were drawn last, to know where something was dropped.
    area: Option<Rect>,
    /// The window keeps its place while its title changes.
    id: egui::Id,
    /// Measured chrome height around the directory panes.
    below: f32,
    open: bool,
    /// Whether this floating window currently owns keyboard focus over the terminal behind it.
    focused: bool,
}

enum FilePrompt {
    NewFolder { which: Which, name: String, focus: bool },
    Rename { which: Which, old: String, name: String, focus: bool },
    Delete { which: Which, items: Vec<(String, bool)> },
    Chmod { name: String, octal: String, focus: bool },
    Overwrite { which: Which, name: String, local_override: Option<PathBuf>, resume_offset: Option<u64> },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    Remote,
    Local,
}

impl Which {
    fn verb(self) -> &'static str {
        match self {
            Self::Remote => "Download",
            Self::Local => "Upload",
        }
    }
}

/// One end of the window: a directory and what is in it.
struct Side {
    path: String,
    /// The path as it is being typed.
    typed: String,
    entries: Vec<Entry>,
    selected: BTreeSet<usize>,
    anchor: Option<usize>,
    sort_by: SortBy,
    ascending: bool,
    /// The listing that is on its way, for the far end.
    listing: Option<Receiver<Result<Vec<Entry>, String>>>,
}

/// One file/folder on its way, and whether its end was already taken into account.
struct Transfer {
    progress: Arc<Progress>,
    reported: bool,
}

impl Side {
    fn new(path: String) -> Self {
        Self {
            typed: path.clone(),
            path,
            entries: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            sort_by: SortBy::Name,
            ascending: true,
            listing: None,
        }
    }

    fn count(&self, dirs: bool, show_hidden: bool) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.dir == dirs && (show_hidden || !entry.name.starts_with('.')))
            .count()
    }

    fn toggle_sort(&mut self, column: SortBy) {
        if self.sort_by == column {
            self.ascending = !self.ascending;
        } else {
            self.sort_by = column;
            self.ascending = true;
        }
        self.apply_sort();
    }

    fn apply_sort(&mut self) {
        let asc = self.ascending;
        let by = self.sort_by;
        self.entries.sort_by(|a, b| {
            // Directories always remain grouped above files.
            b.dir.cmp(&a.dir).then_with(|| {
                let ord = match by {
                    SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    SortBy::Size => a.size.cmp(&b.size).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
                    SortBy::Modified => a.modified.cmp(&b.modified).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
                };
                if asc { ord } else { ord.reverse() }
            })
        });
        self.selected.clear();
        self.anchor = None;
    }

    fn select_click(&mut self, index: usize, ctrl: bool, shift: bool, visible: &[usize]) {
        if shift && let Some(anchor) = self.anchor {
            if let (Some(a), Some(b)) = (visible.iter().position(|&v| v == anchor), visible.iter().position(|&v| v == index)) {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                if !ctrl {
                    self.selected.clear();
                }
                for &v in &visible[lo..=hi] {
                    self.selected.insert(v);
                }
                return;
            }
        }
        if ctrl {
            if !self.selected.remove(&index) {
                self.selected.insert(index);
            }
            self.anchor = Some(index);
        } else {
            self.selected.clear();
            self.selected.insert(index);
            self.anchor = Some(index);
        }
    }
}

impl FilesPanel {
    pub fn open(client: Arc<Client>) -> Self {
        let home = client.home_async();
        let here = dirs::home_dir().map(|path| path.display().to_string()).unwrap_or_else(|| ".".to_owned());
        let mut panel = Self {
            client,
            remote: Side::new(String::new()),
            local: Side::new(here),
            home: Some(home),
            ops: Vec::new(),
            prompt: None,
            transfers: Vec::new(),
            edits: Vec::new(),
            show_hidden: true,
            status: String::new(),
            area: None,
            id: egui::Id::unique("files"),
            below: 230.0,
            open: true,
            focused: true,
        };
        panel.read_local();
        panel
    }

    /// Draw the floating window of the files. Returns whether it is still open.
    pub fn show(&mut self, ui: &Ui, title: &str) -> bool {
        let mut open = self.open;
        let shown = egui::Window::new(format!("{title} — Files"))
            .id(self.id)
            .open(&mut open)
            .default_size(DEFAULT)
            .min_size([680.0, 380.0])
            .show(ui.ctx(), |ui| self.body(ui, false));
        if let Some(inner) = shown {
            let rect = inner.response.rect;
            self.area = Some(rect);
            if ui.input(|input| input.pointer.any_pressed())
                && ui.input(|input| input.pointer.latest_pos()).is_some_and(|pos| rect.contains(pos))
            {
                self.focused = true;
            }
        }
        self.open = open;
        if !self.open {
            self.focused = false;
        }
        self.open
    }

    pub fn is_focused(&self) -> bool {
        self.open && self.focused
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Draw the files where they are docked: the far end alone.
    pub fn show_docked(&mut self, ui: &mut Ui) {
        self.body(ui, true);
    }

    /// Whether `pos` lies inside the last drawn area of this files panel.
    pub fn contains(&self, pos: Pos2) -> bool {
        self.area.is_some_and(|area| area.contains(pos))
    }

    /// Copy a local file or directory to the remote folder.
    pub fn upload(&mut self, path: &Path) {
        if self.remote.path.is_empty() {
            self.status = "Remote directory is still loading…".to_owned();
            return;
        }
        let Some(name) = path.file_name() else { return };
        let name = name.to_string_lossy().into_owned();
        if path.is_dir() {
            let progress = self.client.upload_dir(path.to_path_buf(), join(&self.remote.path, &name));
            self.status = format!("Uploading folder {name}…");
            self.transfers.push(Transfer { progress, reported: false });
            return;
        }
        let local_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if let Some(existing) = self.remote.entries.iter().find(|entry| !entry.dir && entry.name == name) {
            let resume_offset = (existing.size > 0 && existing.size < local_size).then_some(existing.size);
            self.prompt = Some(FilePrompt::Overwrite { which: Which::Local, name, local_override: Some(path.to_path_buf()), resume_offset });
            return;
        }
        self.start_upload(path.to_path_buf(), &name, 0);
    }

    fn start_upload(&mut self, local: PathBuf, name: &str, offset: u64) {
        let progress = self.client.upload_at(local, join(&self.remote.path, name), offset);
        self.status = if offset > 0 { format!("Resuming upload of {name}…") } else { format!("Uploading {name}…") };
        self.transfers.push(Transfer { progress, reported: false });
    }

    fn start_download(&mut self, name: &str, offset: u64) {
        let remote = join(&self.remote.path, name);
        let local = PathBuf::from(&self.local.path).join(name);
        self.status = if offset > 0 { format!("Resuming download of {name}…") } else { format!("Downloading {name}…") };
        let progress = self.client.download_at(remote, local, offset);
        self.transfers.push(Transfer { progress, reported: false });
    }

    fn start_remote_edit(&mut self, name: &str) {
        if self.remote.path.is_empty() {
            return;
        }
        let remote = join(&self.remote.path, name);
        let dir = std::env::temp_dir().join(format!("crabshell-edit-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let local = dir.join(name);
        let download = self.client.download(remote.clone(), local.clone());
        self.status = format!("Opening {name} for editing…");
        self.edits.push(WatchedEdit {
            remote,
            local,
            download: Some(download),
            launched: false,
            last_mtime: None,
            checked: Instant::now(),
        });
    }

    fn side(&mut self, which: Which) -> &mut Side {
        match which {
            Which::Remote => &mut self.remote,
            Which::Local => &mut self.local,
        }
    }

    fn body(&mut self, ui: &mut Ui, docked: bool) {
        self.poll(ui);
        let dropped = self.dropped(ui);

        ui.horizontal(|ui| {
            if (!docked).then(|| ui.button(t("Upload →")).on_hover_text("Copy selected local file(s) or folder(s) to remote").clicked()).unwrap_or(false) {
                self.transfer(Which::Local);
            }
            if ui.button(t("← Download")).on_hover_text("Copy selected remote file(s) or folder(s) to local").clicked() {
                self.transfer(Which::Remote);
            }
            if ui.button(t("+ Folder")).on_hover_text("Create a folder in the remote directory").clicked() {
                self.prompt = Some(FilePrompt::NewFolder { which: Which::Remote, name: String::new(), focus: true });
            }
            if ui.button(t("Refresh")).clicked() {
                self.refresh(Which::Remote);
                self.refresh(Which::Local);
            }
            let hidden_label = if self.show_hidden { t("Hide .*") } else { t("Show .*") };
            if ui.button(hidden_label).on_hover_text("Toggle hidden dotfiles").clicked() {
                self.show_hidden = !self.show_hidden;
            }
            if !self.status.is_empty() {
                ui.label(RichText::new(&self.status).weak());
            }
        });
        self.prompt_bar(ui);

        let area = ui.available_rect_before_wrap();
        let room = if area.height().is_finite() { area.height() } else { DEFAULT.y - 42.0 };
        let height = (room - self.below).max(80.0);
        let gap = 12.0;
        let width = if docked { area.width() } else { (area.width() - gap) / 2.0 };
        if !docked {
            let left = Rect::from_min_size(area.min, vec2(width, height));
            ui.scope_builder(egui::UiBuilder::new().id_salt("local").max_rect(left), |ui| self.pane(ui, Which::Local, docked));
            ui.painter().vline(left.right() + gap / 2.0, left.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
        }
        let right = Rect::from_min_size(pos2(area.left() + if docked { 0.0 } else { width + gap }, area.top()), vec2(width, height));
        ui.scope_builder(egui::UiBuilder::new().id_salt("remote").max_rect(right), |ui| self.pane(ui, Which::Remote, docked));
        if docked {
            ui.horizontal(|ui| {
                ui.label("Downloads go to");
                let field = ui.add(egui::TextEdit::singleline(&mut self.local.typed).desired_width(ui.available_width() - 8.0));
                if field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    self.local.path = self.local.typed.clone();
                    self.read_local();
                }
            });
        }
        self.transfer_list(ui, area.width());
        ui.separator();
        ui.horizontal(|ui| {
            let session = &self.client.session;
            ui.label(format!("Connected to {}@{}:{}", session.user, session.host, session.port));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let sel = self.remote.selected.len();
                let sel_text = if sel > 1 { format!("  Selected: {sel}") } else { String::new() };
                ui.label(format!(
                    "File: {}  Folder: {}{sel_text}",
                    self.remote.count(false, self.show_hidden),
                    self.remote.count(true, self.show_hidden),
                ));
            });
        });
        if docked {
            self.area = Some(ui.min_rect());
        }
        self.below = ui.cursor().top() - area.top() - height;

        if self.area.is_some_and(|area| ui.input(|input| input.pointer.latest_pos()).is_some_and(|pos| area.contains(pos))) {
            for path in dropped {
                if path.is_file() || path.is_dir() {
                    self.upload(&path);
                }
            }
        }
    }

    /// Take what the far end answered since the last frame, and watch local edits.
    fn poll(&mut self, ui: &Ui) {
        let mut waiting = false;
        if let Some(home) = &self.home {
            match home.try_recv() {
                Ok(Ok(path)) => {
                    self.home = None;
                    self.go_to(path);
                },
                Ok(Err(error)) => {
                    self.status = error;
                    self.home = None;
                },
                Err(TryRecvError::Empty) => waiting = true,
                Err(TryRecvError::Disconnected) => self.home = None,
            }
        }
        if let Some(listing) = &self.remote.listing {
            match listing.try_recv() {
                Ok(Ok(entries)) => {
                    self.remote.entries = entries;
                    self.remote.apply_sort();
                    self.remote.listing = None;
                },
                Ok(Err(error)) => {
                    self.status = error;
                    self.remote.listing = None;
                },
                Err(TryRecvError::Empty) => waiting = true,
                Err(TryRecvError::Disconnected) => self.remote.listing = None,
            }
        }
        let mut any_op_done = false;
        self.ops.retain(|op| match op.try_recv() {
            Ok(Ok(())) => {
                any_op_done = true;
                false
            },
            Ok(Err(error)) => {
                self.status = error;
                false
            },
            Err(TryRecvError::Empty) => {
                waiting = true;
                true
            },
            Err(TryRecvError::Disconnected) => false,
        });
        if any_op_done {
            self.status.clear();
            self.refresh(Which::Remote);
        }

        // Poll watched remote files opened in an external editor; auto-upload when modified.
        let mut synced = Vec::new();
        for edit in &mut self.edits {
            if let Some(dl) = &edit.download {
                match dl.result() {
                    Some(Ok(())) => {
                        edit.download = None;
                        edit.last_mtime = std::fs::metadata(&edit.local).and_then(|m| m.modified()).ok();
                        open_in_editor(&edit.local);
                        edit.launched = true;
                        self.status = format!("Editing {} (saving syncs to remote)", edit.local.file_name().and_then(|n| n.to_str()).unwrap_or("file"));
                    },
                    Some(Err(why)) => {
                        edit.download = None;
                        self.status = why;
                    },
                    None => waiting = true,
                }
            } else if edit.launched && edit.checked.elapsed() >= Duration::from_millis(600) {
                edit.checked = Instant::now();
                if let Ok(mtime) = std::fs::metadata(&edit.local).and_then(|m| m.modified())
                    && edit.last_mtime != Some(mtime)
                {
                    edit.last_mtime = Some(mtime);
                    synced.push((edit.local.clone(), edit.remote.clone()));
                }
            }
            if edit.launched {
                waiting = true;
            }
        }
        for (local, remote) in synced {
            let name = local.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_owned();
            let progress = self.client.upload(local, remote);
            self.status = format!("Synced {name} to remote");
            self.transfers.push(Transfer { progress, reported: false });
        }

        waiting |= self.transfers.iter().any(|transfer| transfer.progress.result().is_none());
        if waiting {
            ui.ctx().request_repaint_after(POLL);
        }
    }

    fn prompt_bar(&mut self, ui: &mut Ui) {
        let Some(prompt) = &mut self.prompt else { return };
        let mut submit = false;
        let mut resume = false;
        let mut cancel = ui.input(|input| input.key_pressed(Key::Escape));
        ui.horizontal(|ui| {
            match prompt {
                FilePrompt::NewFolder { which, name, focus } => {
                    let where_ = if *which == Which::Remote { "Remote" } else { "Local" };
                    ui.label(format!("{where_} folder:"));
                    let response = ui.add(egui::TextEdit::singleline(name).desired_width(180.0));
                    if std::mem::take(focus) {
                        response.request_focus();
                    }
                    submit |= response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                    submit |= ui.button("Create").clicked();
                    cancel |= ui.button("Cancel").clicked();
                },
                FilePrompt::Rename { old, name, focus, .. } => {
                    ui.label(format!("Rename “{old}” to:"));
                    let response = ui.add(egui::TextEdit::singleline(name).desired_width(180.0));
                    if std::mem::take(focus) {
                        response.request_focus();
                    }
                    submit |= response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                    submit |= ui.button("Rename").clicked();
                    cancel |= ui.button("Cancel").clicked();
                },
                FilePrompt::Chmod { name, octal, focus } => {
                    ui.label(format!("Permissions for “{name}” (octal, e.g. 755):"));
                    let response = ui.add(egui::TextEdit::singleline(octal).desired_width(64.0));
                    if std::mem::take(focus) {
                        response.request_focus();
                    }
                    submit |= response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                    submit |= ui.button("Apply").clicked();
                    cancel |= ui.button("Cancel").clicked();
                },
                FilePrompt::Delete { items, .. } => {
                    let msg = if items.len() == 1 {
                        format!("Delete “{}”?", items[0].0)
                    } else {
                        format!("Delete {} selected items (folders deleted recursively)?", items.len())
                    };
                    ui.colored_label(ui.visuals().warn_fg_color, msg);
                    submit |= ui.button("Delete").clicked();
                    cancel |= ui.button("Cancel").clicked();
                },
                FilePrompt::Overwrite { name, resume_offset, .. } => {
                    ui.colored_label(ui.visuals().warn_fg_color, format!("“{name}” already exists."));
                    if resume_offset.is_some() {
                        resume |= ui.button("Resume").clicked();
                    }
                    submit |= ui.button("Overwrite").clicked();
                    cancel |= ui.button("Cancel").clicked();
                },
            }
        });
        if cancel {
            self.prompt = None;
            return;
        }
        if !(submit || resume) {
            return;
        }
        let Some(prompt) = self.prompt.take() else { return };
        match prompt {
            FilePrompt::NewFolder { which, name, .. } => {
                let name = name.trim();
                if name.is_empty() {
                    return;
                }
                match which {
                    Which::Remote => {
                        if self.remote.path.is_empty() {
                            self.status = "Remote directory is still loading…".to_owned();
                            return;
                        }
                        self.ops.push(self.client.create_dir_async(join(&self.remote.path, name)));
                    },
                    Which::Local => {
                        let target = PathBuf::from(&self.local.path).join(name);
                        match std::fs::create_dir(&target) {
                            Ok(()) => {
                                self.status.clear();
                                self.refresh(Which::Local);
                            },
                            Err(error) => self.status = format!("{} could not be created: {error}", target.display()),
                        }
                    },
                }
            },
            FilePrompt::Rename { which, old, name, .. } => {
                let name = name.trim();
                if name.is_empty() || name == old {
                    return;
                }
                match which {
                    Which::Remote => {
                        let from = join(&self.remote.path, &old);
                        let to = join(&self.remote.path, name);
                        self.ops.push(self.client.rename_async(from, to));
                    },
                    Which::Local => {
                        let from = PathBuf::from(&self.local.path).join(&old);
                        let to = PathBuf::from(&self.local.path).join(name);
                        match std::fs::rename(&from, &to) {
                            Ok(()) => {
                                self.status.clear();
                                self.refresh(Which::Local);
                            },
                            Err(error) => self.status = format!("{} could not be renamed: {error}", from.display()),
                        }
                    },
                }
            },
            FilePrompt::Chmod { name, octal, .. } => {
                let trimmed = octal.trim();
                match u32::from_str_radix(trimmed, 8).ok().filter(|mode| *mode <= 0o7777) {
                    Some(mode) => {
                        let target = join(&self.remote.path, &name);
                        self.ops.push(self.client.chmod_async(target, mode));
                    },
                    None => self.status = format!("Invalid octal mode “{trimmed}” (use e.g. 644 or 755)."),
                }
            },
            FilePrompt::Delete { which, items } => match which {
                Which::Remote => {
                    for (name, dir) in items {
                        let target = join(&self.remote.path, &name);
                        self.ops.push(self.client.remove_async(target, dir));
                    }
                },
                Which::Local => {
                    for (name, dir) in items {
                        let target = PathBuf::from(&self.local.path).join(&name);
                        let result = if dir { std::fs::remove_dir_all(&target) } else { std::fs::remove_file(&target) };
                        if let Err(error) = result {
                            self.status = format!("{} could not be removed: {error}", target.display());
                        }
                    }
                    self.refresh(Which::Local);
                },
            },
            FilePrompt::Overwrite { which, name, local_override, resume_offset } => {
                let offset = if resume { resume_offset.unwrap_or(0) } else { 0 };
                match which {
                    Which::Remote => self.start_download(&name, offset),
                    Which::Local => {
                        let local = local_override.unwrap_or_else(|| PathBuf::from(&self.local.path).join(&name));
                        self.start_upload(local, &name, offset);
                    },
                }
            },
        }
    }

    /// The files that were dropped on the files window since the last frame.
    fn dropped(&self, ui: &Ui) -> Vec<PathBuf> {
        let area = self.area;
        ui.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .filter(|_| area.is_none_or(|area| input.pointer.latest_pos().is_some_and(|pos| area.contains(pos))))
                .collect()
        })
    }

    fn pane(&mut self, ui: &mut Ui, which: Which, docked: bool) {
        let mut go = None;
        let mut moved = false;
        let mut refreshed = false;
        let mut prompt = None;
        let mut edit_name = None;

        if !docked {
            ui.horizontal(|ui| {
                let (badge, bg, fg) = if which == Which::Remote {
                    let accent = ui.visuals().hyperlink_color;
                    (format!("REMOTE · {}", self.client.session.host), accent.gamma_multiply(0.16), accent)
                } else {
                    (t("LOCAL · This Computer").to_owned(), ui.visuals().faint_bg_color, ui.visuals().text_color())
                };
                egui::Frame::NONE
                    .fill(bg)
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.label(RichText::new(badge).small().strong().color(fg));
                    });
            });
            ui.add_space(3.0);
        }
        ui.horizontal(|ui| {
            if widgets::icon_button(ui, Some(Icon::Up), "", "The folder above", false).clicked() {
                let current = &self.side(which).path;
                go = Some(if which == Which::Remote { parent(current) } else { local_parent(current) });
            }
            icons::paint(ui.painter(), Icon::Folder, pos2(ui.cursor().left() + 8.0, ui.cursor().center().y), 14.0, ui.visuals().text_color());
            ui.add_space(16.0);
            let field = ui.add(egui::TextEdit::singleline(&mut self.side(which).typed).desired_width(ui.available_width()));
            if field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                go = Some(self.side(which).typed.clone());
            }
        });

        let width = ui.available_width();
        let show_extra = !docked && width > 360.0;
        let (size_w, mod_w, perm_w) = if show_extra { (68.0, 108.0, 74.0) } else { (72.0, 0.0, 0.0) };
        let name_width = (width - size_w - mod_w - perm_w - 14.0).max(80.0);

        let (sort_by, asc) = {
            let side = self.side(which);
            (side.sort_by, side.ascending)
        };
        let header = |label: &str, col: SortBy| {
            if sort_by == col {
                format!("{label} {}", if asc { "▲" } else { "▼" })
            } else {
                label.to_owned()
            }
        };
        let mut click_sort = None;
        ui.horizontal(|ui| {
            if ui.add_sized([name_width, 20.0], egui::Button::new(RichText::new(header(t("Name"), SortBy::Name)).strong()).frame(false)).clicked() {
                click_sort = Some(SortBy::Name);
            }
            if ui.add_sized([size_w, 20.0], egui::Button::new(RichText::new(header(t("Size"), SortBy::Size)).strong()).frame(false)).clicked() {
                click_sort = Some(SortBy::Size);
            }
            if show_extra {
                if ui.add_sized([mod_w, 20.0], egui::Button::new(RichText::new(header(t("Modified"), SortBy::Modified)).strong()).frame(false)).clicked() {
                    click_sort = Some(SortBy::Modified);
                }
                ui.add_sized([perm_w, 20.0], egui::Label::new(RichText::new(t("Perms")).strong()).selectable(false));
            }
        });
        if let Some(col) = click_sort {
            self.side(which).toggle_sort(col);
        }
        ui.separator();

        let font = TextStyle::Body.resolve(ui.style());
        let small = TextStyle::Small.resolve(ui.style());
        let faint = ui.visuals().weak_text_color();
        let show_hidden = self.show_hidden;
        let modifiers = ui.input(|input| input.modifiers);
        let side = self.side(which);
        let directory = side.path.clone();
        let visible: Vec<usize> = side
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| show_hidden || !entry.name.starts_with('.'))
            .map(|(index, _)| index)
            .collect();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for &index in &visible {
                let entry = &side.entries[index];
                let response = widgets::row(ui, side.selected.contains(&index));
                let text = ui.visuals().text_color();
                let middle = response.rect.center().y;
                let left = response.rect.left() + 8.0;
                let painter = ui.painter();
                icons::paint(painter, if entry.dir { Icon::Folder } else { Icon::File }, pos2(left + 7.0, middle), 14.0, text);
                let clip = Rect::from_min_max(pos2(left + 20.0, response.rect.top()), pos2(left + 20.0 + name_width - 22.0, response.rect.bottom()));
                let galley = painter.layout_no_wrap(entry.name.clone(), font.clone(), text);
                let cut = galley.size().x > clip.width();
                painter.with_clip_rect(clip).galley(pos2(left + 20.0, middle - galley.size().y / 2.0), galley, text);

                let mut x = left + name_width + size_w;
                if !entry.dir {
                    painter.text(pos2(x - 6.0, middle), Align2::RIGHT_CENTER, size(entry.size), small.clone(), faint);
                }
                if show_extra {
                    x += mod_w;
                    if let Some(ts) = entry.modified {
                        painter.text(pos2(x - 6.0, middle), Align2::RIGHT_CENTER, format_time(ts), small.clone(), faint);
                    }
                    x += perm_w;
                    if let Some(mode) = entry.permissions {
                        painter.text(pos2(x - 6.0, middle), Align2::RIGHT_CENTER, format_perms(mode), small.clone(), faint);
                    }
                }
                let entry_name = entry.name.clone();
                let entry_dir = entry.dir;
                let entry_perm = entry.permissions;
                let response = if cut { response.on_hover_text(&entry_name) } else { response };
                if response.clicked() {
                    side.select_click(index, modifiers.ctrl || modifiers.command, modifiers.shift, &visible);
                }
                if response.double_clicked() {
                    if entry_dir {
                        go = Some(if which == Which::Remote {
                            join(&directory, &entry_name)
                        } else {
                            PathBuf::from(&directory).join(&entry_name).display().to_string()
                        });
                    } else {
                        side.selected.clear();
                        side.selected.insert(index);
                        moved = true;
                    }
                }
                response.context_menu(|ui| {
                    if !side.selected.contains(&index) {
                        side.selected.clear();
                        side.selected.insert(index);
                    }
                    let count = side.selected.len();
                    let transfer_label = if count > 1 { format!("{} ({count} items)", which.verb()) } else { which.verb().to_owned() };
                    if ui.button(transfer_label).clicked() {
                        moved = true;
                        ui.close();
                    }
                    if which == Which::Remote && !entry_dir && count == 1 && ui.button("Edit").clicked() {
                        edit_name = Some(entry_name.clone());
                        ui.close();
                    }
                    if ui.button("New Folder…").clicked() {
                        prompt = Some(FilePrompt::NewFolder { which, name: String::new(), focus: true });
                        ui.close();
                    }
                    if count == 1 && ui.button("Rename…").clicked() {
                        prompt = Some(FilePrompt::Rename { which, old: entry_name.clone(), name: entry_name.clone(), focus: true });
                        ui.close();
                    }
                    if which == Which::Remote && count == 1 && ui.button("Permissions (chmod)…").clicked() {
                        let octal = entry_perm.map(|m| format!("{:03o}", m & 0o777)).unwrap_or_else(|| "644".to_owned());
                        prompt = Some(FilePrompt::Chmod { name: entry_name.clone(), octal, focus: true });
                        ui.close();
                    }
                    let del_label = if count > 1 { format!("Delete ({count} items)") } else { "Delete".to_owned() };
                    if ui.button(del_label).clicked() {
                        let items = side
                            .selected
                            .iter()
                            .filter_map(|&idx| side.entries.get(idx).map(|e| (e.name.clone(), e.dir)))
                            .collect();
                        prompt = Some(FilePrompt::Delete { which, items });
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Refresh").clicked() {
                        refreshed = true;
                        ui.close();
                    }
                });
            }
        });
        if let Some(prompt) = prompt {
            self.prompt = Some(prompt);
        }
        if let Some(name) = edit_name {
            self.start_remote_edit(&name);
        }
        if let Some(path) = go {
            if which == Which::Remote {
                self.go_to(path);
            } else {
                self.local.path = path;
                self.read_local();
            }
        }
        if refreshed {
            self.refresh(which);
        }
        if moved {
            self.transfer(which);
        }
    }

    /// The list of transfers, with what each is doing.
    fn transfer_list(&mut self, ui: &mut Ui, width: f32) {
        ui.separator();
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(t("Transfers")).strong());
        });
        let (status, bar, bytes, speed) = if width > 640.0 { (78.0, 150.0, 120.0, 96.0) } else { (0.0, 110.0, 0.0, 0.0) };
        let font = TextStyle::Body.resolve(ui.style());
        let columns = |ui: &mut Ui, cells: [String; 5], color: Color32| {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
            let middle = rect.center().y;
            let right = rect.right() - 10.0;
            let painter = ui.painter();
            painter.text(pos2(rect.left() + 8.0, middle), Align2::LEFT_CENTER, cells[0].clone(), font.clone(), color);
            let mut x = right - speed;
            painter.text(pos2(x, middle), Align2::LEFT_CENTER, cells[4].clone(), font.clone(), color);
            x -= bytes;
            painter.text(pos2(x, middle), Align2::LEFT_CENTER, cells[3].clone(), font.clone(), color);
            x -= bar;
            painter.text(pos2(x + bar / 2.0, middle), Align2::CENTER_CENTER, cells[2].clone(), font.clone(), color);
            if status > 0.0 {
                x -= status;
                painter.text(pos2(x, middle), Align2::LEFT_CENTER, cells[1].clone(), font.clone(), color);
            }
            rect
        };
        let text = ui.visuals().text_color();
        columns(ui, [t("Name").into(), t("Status").into(), t("Progress").into(), t("Size").into(), t("Speed").into()], text);

        let mut finished = false;
        let mut last_error = None;
        let count = self.transfers.len();
        for index in count.saturating_sub(SHOWN)..count {
            let transfer = &self.transfers[index];
            let (done, total) = (transfer.progress.done(), transfer.progress.total());
            let part = if total > 0 { done as f32 / total as f32 } else { 0.0 };
            let result = transfer.progress.result();
            let cancelled = transfer.progress.is_cancelled();
            let cells = [
                transfer.progress.name.clone(),
                match (&result, part) {
                    (Some(Ok(())), _) => "Finished".to_owned(),
                    (Some(Err(_)), _) if cancelled => "Cancelled".to_owned(),
                    (Some(Err(_)), _) => "Failed".to_owned(),
                    _ if part >= 0.999 => "Finishing".to_owned(),
                    _ => "Transferring".to_owned(),
                },
                String::new(),
                format!("{}/{}", size(done), size(total)),
                if result.is_some() { String::new() } else { format!("{:.2} MB/s", transfer.progress.speed() / 1e6) },
            ];
            let color = match &result {
                Some(Err(_)) => ui.visuals().error_fg_color,
                _ => text,
            };
            let rect = columns(ui, cells, color);
            if result.is_none() {
                let close = Rect::from_min_size(pos2(rect.right() - 22.0, rect.top() + 2.0), vec2(18.0, 18.0));
                let resp = ui.interact(close, ui.scope_id().with(("cancel-xfer", index)), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(close, 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                icons::paint(ui.painter(), Icon::Close, close.center(), 9.0, ui.visuals().text_color());
                if resp.on_hover_text("Cancel transfer").clicked() {
                    transfer.progress.cancel();
                }
            } else if let Some(Err(why)) = &result {
                ui.interact(rect, ui.scope_id().with(("xfer-err", index)), Sense::hover()).on_hover_text(why);
            }
            let x = rect.right() - 10.0 - speed - bytes - bar;
            let middle = rect.center().y;
            let track = Rect::from_min_size(pos2(x + 2.0, middle - 8.0), vec2(bar - 4.0, 16.0));
            let painter = ui.painter();
            painter.rect_filled(track, 4.0, ui.visuals().extreme_bg_color);
            painter.rect_filled(Rect::from_min_size(track.min, vec2(track.width() * part.max(0.02), track.height())), 4.0, BAR);
            let label = format!("{}%", (part * 100.0).min(100.0) as u32);
            let galley = painter.layout_no_wrap(label, font.clone(), Color32::WHITE);
            painter.galley(pos2(track.center().x - galley.size().x / 2.0, middle - galley.size().y / 2.0), galley, Color32::WHITE);
            if result.is_some() && !transfer.reported {
                if let Some(Err(why)) = &result {
                    last_error = Some(why.clone());
                }
                self.transfers[index].reported = true;
                finished = true;
            }
        }
        if finished {
            self.status = last_error.unwrap_or_default();
            self.refresh(Which::Remote);
            self.refresh(Which::Local);
        }
        while self.transfers.len() > KEPT {
            let gone = self.transfers.iter().position(|transfer| transfer.reported).unwrap_or(0);
            self.transfers.remove(gone);
        }
    }

    fn go_to(&mut self, path: String) {
        self.remote.typed = path.clone();
        self.remote.path = path;
        self.list_remote();
    }

    fn refresh(&mut self, which: Which) {
        if which == Which::Remote {
            self.list_remote();
        } else {
            self.read_local();
        }
    }

    fn list_remote(&mut self) {
        self.remote.selected.clear();
        self.remote.anchor = None;
        self.remote.listing = Some(self.client.list_async(self.remote.path.clone()));
    }

    fn read_local(&mut self) {
        self.local.typed = self.local.path.clone();
        self.local.selected.clear();
        self.local.anchor = None;
        let mut entries = Vec::new();
        if let Ok(listing) = std::fs::read_dir(&self.local.path) {
            for entry in listing.flatten() {
                let Ok(kind) = entry.file_type() else { continue };
                let meta = if kind.is_symlink() { std::fs::metadata(entry.path()).ok() } else { entry.metadata().ok() };
                let dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(kind.is_dir());
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let modified = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs());
                #[cfg(unix)]
                let permissions = {
                    use std::os::unix::fs::PermissionsExt;
                    meta.as_ref().map(|m| m.permissions().mode() & 0o7777)
                };
                #[cfg(not(unix))]
                let permissions = None;
                entries.push(Entry { name: entry.file_name().to_string_lossy().into_owned(), dir, size, modified, permissions });
            }
        } else {
            self.status = format!("{} could not be read.", self.local.path);
        }
        self.local.entries = entries;
        self.local.apply_sort();
    }

    /// Copy all selected files and directories from one side to the other.
    fn transfer(&mut self, which: Which) {
        if self.remote.path.is_empty() {
            self.status = "Remote directory is still loading…".to_owned();
            return;
        }
        let chosen: Vec<(String, bool, u64)> = {
            let side = self.side(which);
            side.selected
                .iter()
                .filter_map(|&idx| side.entries.get(idx).map(|e| (e.name.clone(), e.dir, e.size)))
                .collect()
        };
        if chosen.is_empty() {
            self.status = format!("Choose file(s) or folder(s) to {} first.", which.verb().to_lowercase());
            return;
        }
        let single_file = chosen.len() == 1 && !chosen[0].1;
        for (name, dir, src_size) in chosen {
            match (which, dir) {
                (Which::Remote, true) => {
                    let remote = join(&self.remote.path, &name);
                    let local = PathBuf::from(&self.local.path).join(&name);
                    let progress = self.client.download_dir(remote, local);
                    self.status = format!("Downloading folder {name}…");
                    self.transfers.push(Transfer { progress, reported: false });
                },
                (Which::Local, true) => {
                    let local = PathBuf::from(&self.local.path).join(&name);
                    let remote = join(&self.remote.path, &name);
                    let progress = self.client.upload_dir(local, remote);
                    self.status = format!("Uploading folder {name}…");
                    self.transfers.push(Transfer { progress, reported: false });
                },
                (Which::Remote, false) => {
                    let target = PathBuf::from(&self.local.path).join(&name);
                    if single_file && target.exists() {
                        let existing_size = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
                        let resume_offset = (existing_size > 0 && existing_size < src_size).then_some(existing_size);
                        self.prompt = Some(FilePrompt::Overwrite { which, name, local_override: None, resume_offset });
                        return;
                    }
                    self.start_download(&name, 0);
                },
                (Which::Local, false) => {
                    if single_file
                        && let Some(existing) = self.remote.entries.iter().find(|e| !e.dir && e.name == name)
                    {
                        let resume_offset = (existing.size > 0 && existing.size < src_size).then_some(existing.size);
                        self.prompt = Some(FilePrompt::Overwrite { which, name, local_override: None, resume_offset });
                        return;
                    }
                    let local = PathBuf::from(&self.local.path).join(&name);
                    self.start_upload(local, &name, 0);
                },
            }
        }
    }
}

fn open_in_editor(path: &Path) {
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/C", "start", ""]).arg(path).spawn();
}

fn join(directory: &str, name: &str) -> String {
    if directory.ends_with('/') {
        format!("{directory}{name}")
    } else {
        format!("{directory}/{name}")
    }
}

fn parent(path: &str) -> String {
    match path.trim_end_matches('/').rfind('/') {
        Some(0) | None => "/".to_owned(),
        Some(index) => path[..index].to_owned(),
    }
}

fn local_parent(path: &str) -> String {
    Path::new(path).parent().map(|parent| parent.display().to_string()).filter(|parent| !parent.is_empty()).unwrap_or_else(|| path.to_owned())
}

fn format_perms(mode: u32) -> String {
    let mut out = String::with_capacity(9);
    for shift in [6, 3, 0] {
        let bits = (mode >> shift) & 7;
        out.push(if bits & 4 != 0 { 'r' } else { '-' });
        out.push(if bits & 2 != 0 { 'w' } else { '-' });
        out.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    out
}

/// Format a Unix UTC timestamp cleanly as `YYYY-MM-DD HH:MM` (Howard Hinnant's civil algorithm).
fn format_time(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{minute:02}")
}

/// Compact human-readable file size (`258KB`, `14.27MB`).
fn size(bytes: u64) -> String {
    let kilobytes = bytes / 1024;
    if bytes < 1024 {
        format!("{bytes}B")
    } else if kilobytes < 1024 {
        format!("{kilobytes}KB")
    } else if kilobytes < 1024 * 1024 {
        format!("{:.2}MB", kilobytes as f64 / 1024.0)
    } else {
        format!("{:.2}GB", kilobytes as f64 / (1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_paths_join_and_ascend() {
        assert_eq!(join("/", "etc"), "/etc");
        assert_eq!(join("/home/alice", "notes.txt"), "/home/alice/notes.txt");
        assert_eq!(parent("/home/alice"), "/home");
        assert_eq!(parent("/home"), "/");
        assert_eq!(parent("/"), "/");
    }

    #[test]
    fn sizes_perms_and_time_format_cleanly() {
        assert_eq!(size(512), "512B");
        assert_eq!(size(258 * 1024), "258KB");
        assert_eq!(size(2 * 1024 * 1024), "2.00MB");
        assert_eq!(format_perms(0o755), "rwxr-xr-x");
        assert_eq!(format_perms(0o644), "rw-r--r--");
        assert_eq!(format_time(0), "1970-01-01 00:00");
        assert_eq!(format_time(1_700_000_000), "2023-11-14 22:13");
    }
}
