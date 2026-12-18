//! Draws a [`Terminal`] and forwards egui's input to it.

use std::sync::OnceLock;

use eframe::egui::text::{Galley, LayoutJob, TextFormat};
use eframe::egui::{
    self, Color32, Event, FontId, IMEPurpose, ImeEvent, Modifiers, MouseWheelUnit, OutputCommand,
    Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, ViewportCommand, output::IMEOutput,
    pos2, vec2, epaint::{Mesh, Vertex},
};
use regex::Regex;
use crate::fonts::Style;
use crabcore::Shell;
use crabcore::pty::Size as PtySize;
use crabcore::terminal::{
    Button, CellFlags, Click, CursorShape, Key, KeyEvent, Mods, MouseAction, MouseEvent, NamedKey,
    Scroll, Terminal, WheelEvent,
};

/// A compiled keyword highlight rule for terminal output.
pub struct Highlight {
    pub regex: Regex,
    pub color: Color32,
}

/// Active search matches to highlight over the terminal viewport.
pub struct SearchOverlay<'a> {
    pub matches: &'a [(i32, usize, usize)],
    pub current: Option<usize>,
}

/// Font size in points.
const DEFAULT_FONT_SIZE: f32 = 13.0;
const MIN_FONT_SIZE: f32 = 7.0;
const MAX_FONT_SIZE: f32 = 40.0;
/// Width of the hit target along the right edge for dragging the scrollbar.
const SCROLLBAR_HIT: f32 = 12.0;
/// How much one zoom step changes the font size, as a fraction.
const ZOOM_STEP: f32 = 0.1;
/// Clicks this close together in time and place count as double and triple clicks.
const CLICK_INTERVAL: f64 = 0.4;

/// What the menu of a terminal can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Copy,
    Paste,
    ClearScreen,
    ClearScrollback,
    ClearBoth,
}

/// Ask for the clipboard; it arrives later as a paste event.
fn paste(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
}

/// The terminal view: its input mapping and its drawing.
pub struct TermView {
    font_size: f32,
    default_font: f32,
    clicks: Clicks,
    dragging: bool,
    scrollbar_drag: bool,
    preedit: String,
    reported_font: bool,
    /// Set when the user asked for the session's files.
    files_requested: bool,
}

impl TermView {
    pub fn new() -> Self {
        Self {
            font_size: DEFAULT_FONT_SIZE,
            default_font: DEFAULT_FONT_SIZE,
            clicks: Clicks::default(),
            dragging: false,
            scrollbar_drag: false,
            preedit: String::new(),
            reported_font: false,
            files_requested: false,
        }
    }

    /// The size the terminal's text is drawn at, in points.
    pub fn font_size(&self) -> f32 {
        self.font_size
    }

    pub fn set_font_size(&mut self, size: f32) {
        self.font_size = size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
    }

    pub fn set_default_font(&mut self, size: f32) {
        let size = size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        self.default_font = size;
        self.font_size = size;
    }

    /// Draw the terminal of `term`. `keyboard` says whether the terminal may have the
    /// keyboard: it may not while a dialog wants it. Returns whether the user worked
    /// the terminal, which is what makes its tab group the one the keyboard goes to.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        term: &mut Terminal,
        shell: &dyn Shell,
        keyboard: bool,
        cursor_style: CursorShape,
        highlights: &[Highlight],
        search: Option<SearchOverlay<'_>>,
    ) -> bool {
        let rect = ui.max_rect();
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        let id = response.id;
        // The keyboard belongs to the terminal unless a text field is being edited, wherever
        // focus was left: after a dialog closes, the widget it was on is gone.
        let typing = ui.ctx().text_edit_focused();
        let active = keyboard && !typing && ui.input(|input| input.focused);
        // Enter and Space press a widget that has the keyboard, which is not the pointer.
        let pressed = response.clicked() && ui.input(|input| input.pointer.primary_released());
        let touched = pressed || response.dragged();
        // A terminal that has the keyboard keeps it: left alone, an arrow or Tab hands it to
        // whatever button lies that way, and the next Enter presses that button.
        let held = ui.memory(|memory| memory.focused());
        let elsewhere = held != Some(id) && held != crate::widgets::keyboard_holder(ui.ctx());
        if touched || (active && elsewhere) {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, crate::widgets::KEEPS_KEYS));

        let metrics = Metrics::measure(ui, self.font_size);
        if !self.reported_font && std::env::var_os("CRABSHELL_METRICS").is_some() {
            eprintln!(
                "CrabShell: scale {}, font {:.2} pt, cell {:.2} x {:.2} pt, wide characters {:.2} pt",
                metrics.ppp, metrics.size, metrics.cell_w, metrics.row_h, metrics.wide,
            );
            self.reported_font = true;
        }
        let size = crabcore::terminal::Size {
            cols: ((rect.width() / metrics.cell_w).floor() as usize).max(2),
            rows: ((rect.height() / metrics.row_h).floor() as usize).max(1),
        };
        if size != term.size() {
            let cell = (metrics.cell_w * metrics.ppp) as u16;
            let row = (metrics.row_h * metrics.ppp) as u16;
            term.resize(size, (cell, row));
            // A program that uses the pixel size must hear about both at once.
            let _ = shell.resize(PtySize { rows: size.rows as u16, cols: size.cols as u16, cell_width: cell, cell_height: row });
        }

        // A program that uses the mouse gets the right button too. For any other, the
        // right button opens the menu of the terminal.
        let mut chosen = None;
        if !term.wants_mouse() {
            response.context_menu(|ui| {
                chosen = crate::widgets::menu(
                    ui,
                    &[
                        crate::widgets::Entry::item("Copy", "Ctrl+Insert", Menu::Copy),
                        crate::widgets::Entry::item("Paste", "Shift+Insert", Menu::Paste),
                        crate::widgets::Entry::Separator,
                        crate::widgets::Entry::item("Clear Screen", "Ctrl+Shift+L", Menu::ClearScreen),
                        crate::widgets::Entry::item("Clear Scrollback Buffer", "Ctrl+Shift+B", Menu::ClearScrollback),
                        crate::widgets::Entry::item("Clear Screen and Scrollback Buffer", "Ctrl+Shift+A", Menu::ClearBoth),
                    ],
                );
            });
        }
        match chosen {
            Some(Menu::Copy) => self.copy(ui.ctx(), term),
            Some(Menu::Paste) => paste(ui.ctx()),
            Some(Menu::ClearScreen) => term.clear_screen(),
            Some(Menu::ClearScrollback) => term.clear_scrollback(),
            Some(Menu::ClearBoth) => {
                term.clear_screen();
                term.clear_scrollback();
            },
            None => (),
        }

        if active {
            self.handle_input(ui, term, rect, &metrics);
        }
        self.paint(ui, rect, term, &metrics, active, cursor_style, highlights, search);

        // Input methods show their candidates next to the text cursor, whenever the
        // terminal is what the keyboard goes to.
        let cursor_rect = match term.cursor().filter(|cursor| cursor.line < term.size().rows) {
            Some(cursor) => cell_rect(rect, cursor.line, cursor.column, &metrics),
            None => rect,
        };
        if !active {
            return touched;
        }
        ui.ctx().output_mut(|output| {
            output.ime = Some(IMEOutput {
                purpose: IMEPurpose::Terminal,
                rect,
                cursor_rect,
                should_interrupt_composition: false,
            });
        });
        touched
    }

    fn handle_input(&mut self, ui: &Ui, term: &mut Terminal, rect: Rect, metrics: &Metrics) {
        let now = ui.input(|input| input.time);
        let events = ui.input(|input| input.events.clone());
        // A key press and the text it produces arrive as two events; this pairs them.
        // The inner `None` is a text that belongs to a key which is not about it.
        let mut keys: Vec<KeyEvent> = Vec::new();
        let mut pending_text: Option<Option<usize>> = None;

        for event in &events {
            pending_text = match event {
                Event::Key { key, pressed: true, modifiers, .. } => {
                    let index = map_key(*key).map(|key| {
                        keys.push(KeyEvent { key, mods: map_mods(*modifiers), text: None });
                        keys.len() - 1
                    });
                    // With Ctrl or Alt the character is not what gets sent, so suppress any
                    // trailing Event::Text; otherwise let an unmapped key's text pass through.
                    let own = !modifiers.ctrl && !modifiers.alt;
                    if !own { Some(None) } else { index.map(Some) }
                },
                Event::Text(text) => {
                    match pending_text.take() {
                        Some(Some(index)) => {
                            let key = &mut keys[index];
                            // A named key, as Tab, goes by its own name, not by its character.
                            if matches!(key.key, Key::Char(_)) {
                                key.text = Some(text.clone());
                            }
                        },
                        // A key that is a shortcut of the window is taken away, and leaves its
                        // text alone: Ctrl or Alt being held says that is what this is.
                        None if ui.input(|input| input.modifiers.ctrl || input.modifiers.alt) => (),
                        // Text that comes without a key of its own is typed as it is.
                        None => {
                            if let Some(c) = text.chars().next() {
                                keys.push(KeyEvent { key: Key::Char(c), mods: Mods::empty(), text: Some(text.clone()) });
                            }
                        },
                        Some(None) => (),
                    }
                    None
                },
                Event::Paste(text) => {
                    term.paste(text);
                    None
                },
                // The middle button on Linux.
                Event::MiddleClickPaste { text, .. } => {
                    term.paste(text);
                    None
                },
                Event::Ime(ImeEvent::Commit(text)) => {
                    self.preedit.clear();
                    term.type_text(text);
                    None
                },
                Event::Ime(ImeEvent::Preedit { text, .. }) => {
                    self.preedit = text.clone();
                    None
                },
                Event::Zoom(factor) => {
                    self.font_size = (self.font_size * factor).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
                    None
                },
                Event::MouseWheel { unit, delta, modifiers, .. } => {
                    self.wheel(ui, term, rect, metrics, *unit, *delta, *modifiers);
                    None
                },
                Event::PointerButton { pos, button, pressed, modifiers } => {
                    if *button == egui::PointerButton::Primary && *pressed && scrollbar_hit(rect, term, *pos) {
                        self.scrollbar_drag = true;
                        self.dragging = false;
                        scroll_to_pos(rect, term, pos.y);
                    } else if *button == egui::PointerButton::Primary && !*pressed && self.scrollbar_drag {
                        self.scrollbar_drag = false;
                    } else if !self.scrollbar_drag {
                        self.pointer_button(term, rect, metrics, *pos, *button, *pressed, *modifiers, now);
                    }
                    None
                },
                Event::PointerMoved(pos) if self.scrollbar_drag => {
                    scroll_to_pos(rect, term, pos.y);
                    None
                },
                Event::PointerMoved(pos) if self.dragging => {
                    let modifiers = ui.input(|input| input.modifiers);
                    self.drag(term, rect, metrics, *pos, modifiers);
                    None
                },
                _ => None,
            };
        }
        // The button can go down or come up in a frame the terminal did not have the keyboard:
        // a drag in another tab group is what gives that group the keyboard, and a dialog opens
        // on the click of its button. What the pointer does counts, not which of its events came.
        let (down, origin, pos, modifiers) = ui.input(|input| {
            (input.pointer.primary_down(), input.pointer.press_origin(), input.pointer.latest_pos(), input.modifiers)
        });
        if self.scrollbar_drag {
            if !down {
                self.scrollbar_drag = false;
            } else if let Some(pos) = pos {
                scroll_to_pos(rect, term, pos.y);
            }
        } else if self.dragging && !down {
            self.dragging = false;
            if let Some(pos) = pos {
                self.pointer_button(term, rect, metrics, pos, egui::PointerButton::Primary, false, modifiers, now);
            }
        } else if !self.dragging {
            // The press was missed, so it starts where the button went down.
            if let Some(origin) = origin.filter(|origin| down && rect.contains(*origin)) {
                if scrollbar_hit(rect, term, origin) {
                    self.scrollbar_drag = true;
                    if let Some(pos) = pos {
                        scroll_to_pos(rect, term, pos.y);
                    }
                } else {
                    self.pointer_button(term, rect, metrics, origin, egui::PointerButton::Primary, true, modifiers, now);
                    if let Some(pos) = pos {
                        self.drag(term, rect, metrics, pos, modifiers);
                    }
                }
            }
        }

        for key in &keys {
            if !self.shortcut(ui, term, key) {
                term.key(key);
            }
        }

        // Selecting text puts it on the primary selection, like every other terminal.
        if let Some(text) = term.take_selection_text() {
            ui.ctx().output_mut(|output| output.commands.push(OutputCommand::TextSelectionSettled(text)));
        }
    }

    /// Whether the user asked for the session's files since the last call.
    pub fn take_files_request(&mut self) -> bool {
        std::mem::take(&mut self.files_requested)
    }

    /// Handle the shortcuts CrabShell keeps for itself. Returns whether it did.
    fn shortcut(&mut self, ui: &Ui, term: &mut Terminal, event: &KeyEvent) -> bool {
        let mods = event.mods;
        let on_macos = cfg!(target_os = "macos");
        let copy_paste = if on_macos { mods.contains(Mods::SUPER) } else { mods == Mods::CTRL | Mods::SHIFT };
        let zoom = if on_macos { mods.contains(Mods::SUPER) && !mods.contains(Mods::ALT) } else { mods == Mods::CTRL | Mods::SHIFT };

        match event.key {
            Key::Char('c') if copy_paste => {
                self.copy(ui.ctx(), term);
                true
            },
            Key::Char('v') if copy_paste => {
                paste(ui.ctx());
                true
            },
            // Window-level shortcuts reserved by CrabShell rather than sent to the PTY.
            Key::Named(NamedKey::Insert) if mods == Mods::CTRL => {
                self.copy(ui.ctx(), term);
                true
            },
            Key::Named(NamedKey::Insert) if mods == Mods::SHIFT => {
                paste(ui.ctx());
                true
            },
            Key::Char('l') if mods == Mods::CTRL | Mods::SHIFT => {
                term.clear_screen();
                true
            },
            Key::Char('b') if mods == Mods::CTRL | Mods::SHIFT => {
                term.clear_scrollback();
                true
            },
            Key::Char('a') if mods == Mods::CTRL | Mods::SHIFT => {
                term.clear_screen();
                term.clear_scrollback();
                true
            },
            // Ctrl plus a sign is taken by shells, so zooming keeps Shift in the combination.
            Key::Char('+' | '=') if zoom => {
                self.font_size = (self.font_size * (1.0 + ZOOM_STEP)).min(MAX_FONT_SIZE);
                true
            },
            Key::Char('-') if zoom => {
                self.font_size = (self.font_size / (1.0 + ZOOM_STEP)).max(MIN_FONT_SIZE);
                true
            },
            Key::Char('0') if zoom => {
                self.font_size = self.default_font;
                true
            },
            _ => false,
        }
    }

    /// Put the selection on the clipboard.
    fn copy(&self, ctx: &egui::Context, term: &mut Terminal) {
        if let Some(text) = term.selection_text() {
            ctx.output_mut(|output| output.commands.push(OutputCommand::CopyText(text)));
            term.clear_selection();
        }
    }

    fn wheel(&mut self, ui: &Ui, term: &mut Terminal, rect: Rect, metrics: &Metrics, unit: MouseWheelUnit, delta: Vec2, modifiers: Modifiers) {
        let pos = ui.input(|input| input.pointer.latest_pos());
        // Scrolling down moves the content down, which is towards the bottom of the history.
        let rows = f32::from(term.size().rows as u16).max(1.0);
        let lines = match unit {
            MouseWheelUnit::Line => delta.y,
            MouseWheelUnit::Point => delta.y / metrics.row_h,
            MouseWheelUnit::Page => delta.y * rows,
        };
        let (line, column) = match pos.filter(|pos| rect.contains(*pos)) {
            Some(pos) => {
                let (line, column, _) = locate(pos, rect, metrics);
                (line, column)
            },
            None => (0, 0),
        };
        term.wheel(WheelEvent { lines: lines.round() as i32, line, column, mods: map_mods(modifiers) });
    }

    fn pointer_button(&mut self, term: &mut Terminal, rect: Rect, metrics: &Metrics, pos: Pos2, button: egui::PointerButton, pressed: bool, modifiers: Modifiers, now: f64) {
        let button = match button {
            egui::PointerButton::Primary => Button::Left,
            egui::PointerButton::Secondary => Button::Right,
            egui::PointerButton::Middle => Button::Middle,
            _ => return,
        };
        if button == Button::Right && !term.wants_mouse() {
            return;
        }
        // A press elsewhere is for whatever is there. A release outside the view still ends a
        // drag or a mouse report.
        if pressed && !rect.contains(pos) {
            return;
        }
        let (line, column, right_half) = locate(pos, rect, metrics);
        let (line, column) = (line.min(term.size().rows - 1), column.min(term.size().cols - 1));
        if pressed && button == Button::Left && modifiers.ctrl && !term.wants_mouse() {
            let rows = term.visible_rows();
            if let Some(row) = rows.get(line)
                && let Some(url) = url_at_column(row, column)
            {
                open_url(&url);
                self.dragging = false;
                return;
            }
        }
        let mods = map_mods(modifiers);
        let event = |action| MouseEvent { button, action, line, column, right_half, mods };
        if pressed {
            let click = self.clicks.advance(line, column, now);
            term.mouse(event(MouseAction::Press(click)));
            self.dragging = button == Button::Left;
        } else {
            term.mouse(event(MouseAction::Release));
            self.dragging = false;
        }
    }

    /// Select up to `pos`, from wherever the button went down.
    fn drag(&self, term: &mut Terminal, rect: Rect, metrics: &Metrics, pos: Pos2, modifiers: Modifiers) {
        let (line, column, right_half) = locate(pos, rect, metrics);
        let (line, column) = (line.min(term.size().rows - 1), column.min(term.size().cols - 1));
        term.mouse(MouseEvent { button: Button::Left, action: MouseAction::Drag, line, column, right_half, mods: map_mods(modifiers) });
    }

    fn paint(
        &mut self,
        ui: &Ui,
        rect: Rect,
        term: &Terminal,
        metrics: &Metrics,
        focused: bool,
        cursor_style: CursorShape,
        highlights: &[Highlight],
        search: Option<SearchOverlay<'_>>,
    ) {
        let palette = term.palette();
        let background = color(palette.bg);
        let foreground = color(palette.fg);
        let cursor_color = color(palette.cursor);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, background);

        // Without focus the cursor is an outline, so it is clear where typing goes.
        let cursor = term.cursor().map(|mut c| {
            if c.shape == CursorShape::Block && cursor_style != CursorShape::Block {
                c.shape = cursor_style;
            }
            c
        });
        let block = cursor.filter(|cursor| focused && cursor.shape == CursorShape::Block);

        // Compute per-row keyword highlight spans once per frame when enabled.
        let row_highlights: Vec<Vec<(usize, usize, Color32)>> = if !highlights.is_empty() {
            term.visible_rows()
                .iter()
                .map(|row| {
                    let mut spans = Vec::new();
                    for rule in highlights {
                        for m in rule.regex.find_iter(row) {
                            let start = row[..m.start()].chars().count();
                            let end = start + m.as_str().chars().count();
                            spans.push((start, end, rule.color));
                        }
                    }
                    spans
                })
                .collect()
        } else {
            Vec::new()
        };

        // Backgrounds go under the text, so they are drawn from their own mesh.
        let mut fills = Mesh::default();
        if let Some(overlay) = search {
            let offset = term.display_offset() as i32;
            let rows = term.size().rows as i32;
            for (idx, &(grid_line, start_col, end_col)) in overlay.matches.iter().enumerate() {
                let vline = grid_line + offset;
                if (0..rows).contains(&vline) && end_col > start_col {
                    let c = if overlay.current == Some(idx) {
                        Color32::from_rgba_unmultiplied(0xe0, 0x5a, 0x3a, 170)
                    } else {
                        Color32::from_rgba_unmultiplied(0xe8, 0xb0, 0x4b, 105)
                    };
                    let min = pos2(rect.left() + start_col as f32 * metrics.cell_w, rect.top() + vline as f32 * metrics.row_h);
                    let max = pos2(rect.left() + end_col as f32 * metrics.cell_w, rect.top() + (vline + 1) as f32 * metrics.row_h);
                    fills.add_colored_rect(Rect::from_min_max(min, max), c);
                }
            }
        }
        let mesh = ui.ctx().fonts_mut(|fonts| {
            let mut mesh = Mesh::default();
            let [width, height] = fonts.font_image_resolution();
            // The glyph meshes address the font texture in texels.
            let uv_scale = Vec2::splat(1.0) / vec2(width as f32, height as f32);
            let mut text = String::with_capacity(16);
            // The lines of the box-drawing characters reach from one edge of `│` to the other.
            // A glyph's mesh includes the empty pixel that surrounds its ink, which is not `│`.
            let font = FontId::new(metrics.size, Style::Regular.family());
            let vbar = fonts.layout_no_wrap("│".into(), font, Color32::WHITE);
            let vbar = vbar.rows[0].visuals.mesh_bounds.shrink2(Vec2::splat(metrics.thin));
            // Neighboring cells that share a background color are filled as one rectangle.
            let mut run: Option<Run> = None;
            let mut last = (0, 0);
            // The cursor on a wide character covers the spacer that follows it too.
            let mut cursor_spacer = false;

            for cell in term.cells() {
                let is_cursor = cursor_spacer
                    || block.is_some_and(|cursor| cursor.line == cell.line && cursor.column == cell.column);
                cursor_spacer = is_cursor && cell.flags.contains(CellFlags::WIDE);

                let bg = if is_cursor {
                    cursor_color
                } else {
                    let bg = color(cell.bg);
                    if cell.selected { mix(bg, SELECTION) } else { bg }
                };
                match run {
                    Some(r) if r.line == cell.line && r.color == bg => (),
                    Some(r) => {
                        fill(&mut fills, rect, r, last, metrics, background);
                        run = Some(Run { line: cell.line, column: cell.column, color: bg });
                    },
                    None => run = Some(Run { line: cell.line, column: cell.column, color: bg }),
                }
                last = (cell.line, cell.column);

                if !cell.flags.contains(CellFlags::SPACER) {
                    let width = if cell.flags.contains(CellFlags::WIDE) { 2.0 } else { 1.0 } * metrics.cell_w;
                    let x = rect.left() + cell.column as f32 * metrics.cell_w;
                    let y = rect.top() + cell.line as f32 * metrics.row_h;
                    // Text under a block cursor is shown in the screen's background color.
                    let mut tint = if is_cursor { background } else { color(cell.fg) };
                    if !is_cursor
                        && let Some(spans) = row_highlights.get(cell.line)
                        && let Some((_, _, hl)) = spans.iter().find(|(s, e, _)| cell.column >= *s && cell.column < *e)
                    {
                        tint = *hl;
                    }
                    let style = Style::new(cell.flags.contains(CellFlags::BOLD), cell.flags.contains(CellFlags::ITALIC));
                    let wide = cell.flags.contains(CellFlags::WIDE);

                    if cell.c != ' ' || !cell.zerowidth.is_empty() {
                        text.clear();
                        text.push(cell.c);
                        text.extend(cell.zerowidth.iter().copied());
                        let galley = fonts.layout_job(LayoutJob::single_section(
                            text.clone(),
                            TextFormat::simple(metrics.font(style, wide), Color32::WHITE),
                        ));
                        place_glyphs(
                            &mut mesh,
                            &galley,
                            Placement {
                                x,
                                y,
                                width,
                                tint,
                                // The system fonts come in one weight, so bold is made for them.
                                overstrike: style != Style::Regular && style != Style::Italic && wide,
                                fit: fit(cell.c, vbar),
                            },
                            metrics,
                            uv_scale,
                        );
                    }

                    let thin = metrics.thin;
                    if let Some(kind) = cell.underline {
                        let color = color(cell.underline_color.unwrap_or(cell.fg));
                        let bottom = y + metrics.row_h;
                        let mut rect = Rect::from_min_max(pos2(x, bottom - thin), pos2(x + width, bottom));
                        mesh.add_colored_rect(rect, color);
                        if kind == crabcore::terminal::Underline::Double {
                            rect = rect.translate(vec2(0.0, -2.0 * thin));
                            mesh.add_colored_rect(rect, color);
                        }
                    }
                    if cell.flags.contains(CellFlags::STRIKEOUT) {
                        let middle = y + metrics.baseline - metrics.x_height / 2.0;
                        let rect = Rect::from_min_max(pos2(x, middle - thin / 2.0), pos2(x + width, middle + thin / 2.0));
                        mesh.add_colored_rect(rect, tint);
                    }
                }
            }
            if let Some(run) = run {
                fill(&mut fills, rect, run, last, metrics, background);
            }
            mesh
        });
        painter.add(Shape::mesh(fills));
        painter.add(Shape::mesh(mesh));

        // A focused block cursor is the filled cell drawn above; the other shapes go on top of the text.
        if let Some(cursor) = cursor.filter(|cursor| cursor.line < term.size().rows) {
            let cell = cell_rect(rect, cursor.line, cursor.column, metrics);
            let thin = metrics.thin;
            match cursor.shape {
                CursorShape::Block if focused => (),
                // Without focus a block is an outline, so the text under it stays readable.
                CursorShape::Block | CursorShape::HollowBlock => {
                    painter.rect_stroke(cell.shrink(thin / 2.0), 0.0, Stroke::new(thin, cursor_color), StrokeKind::Inside);
                },
                CursorShape::Beam => {
                    let beam = Rect::from_min_max(cell.min, pos2(cell.left() + thin, cell.bottom()));
                    painter.rect_filled(beam, 0.0, cursor_color);
                },
                CursorShape::Underline => {
                    let line = Rect::from_min_max(pos2(cell.left(), cell.bottom() - thin), cell.max);
                    painter.rect_filled(line, 0.0, cursor_color);
                },
                // A hidden cursor is not reported by the terminal.
                CursorShape::Hidden => (),
            }
        }

        // A scrollback gets a scrollbar along the right edge: bottom is offset 0, top is oldest history.
        let history = term.history_size();
        if history > 0 {
            let (handle, travel) = scrollbar_geom(rect, term);
            let ratio = 1.0 - (term.display_offset() as f32 / history as f32).clamp(0.0, 1.0);
            let y = rect.top() + travel * ratio;
            let hovering = self.scrollbar_drag
                || ui.input(|input| input.pointer.hover_pos()).is_some_and(|pos| scrollbar_hit(rect, term, pos));
            let width = if hovering { 6.0 } else { 4.0 };
            let bar = Rect::from_min_size(pos2(rect.right() - width - 3.0, y), vec2(width, handle));
            let alpha = if self.scrollbar_drag { 150 } else if hovering { 115 } else { 70 };
            painter.rect_filled(bar, width / 2.0, Color32::from_white_alpha(alpha));
        }

        // Text being composed with an input method is shown where it will land.
        if !self.preedit.is_empty() {
            let font = FontId::new(metrics.size, Style::Regular.family());
            let galley = painter.layout_no_wrap(self.preedit.clone(), font, foreground);
            let origin = match term.cursor() {
                Some(cursor) => cell_rect(rect, cursor.line, cursor.column, metrics).min,
                None => rect.min,
            };
            let area = galley.rect.translate(origin.to_vec2()).expand2(vec2(3.0, 1.0));
            painter.rect_filled(area, 2.0, background);
            painter.galley(origin, galley, foreground);
        }
    }
}

/// Cells drawn side by side with one background color.
#[derive(Clone, Copy)]
struct Run {
    line: usize,
    /// The column where the run starts; it ends at the cell that was drawn last.
    column: usize,
    color: Color32,
}

/// The tint a selected cell gets on top of its background.
const SELECTION: Color32 = Color32::from_rgba_premultiplied(33, 47, 70, 70);

fn fill(mesh: &mut Mesh, view: Rect, run: Run, last: (usize, usize), metrics: &Metrics, background: Color32) {
    if run.color == background {
        return;
    }
    let (last_line, last_column) = last;
    let start = pos2(view.left() + run.column as f32 * metrics.cell_w, view.top() + run.line as f32 * metrics.row_h);
    let end = pos2(view.left() + (last_column + 1) as f32 * metrics.cell_w, view.top() + (last_line + 1) as f32 * metrics.row_h);
    mesh.add_colored_rect(Rect::from_min_max(start, end), run.color);
}

/// Where the text of a cell goes, and how it is shown.
struct Placement {
    /// Left edge of the first cell, and top edge of the row.
    x: f32,
    y: f32,
    /// Width of the cells the text takes: one, or two for a wide character.
    width: f32,
    tint: Color32,
    /// To print the glyph a second time one pixel to the right, which is what
    /// bold is without a bold font.
    overstrike: bool,
    fit: Fit,
}

/// How a glyph is made to sit in its cell.
#[derive(Clone, Copy)]
enum Fit {
    /// As the font draws it.
    Natural,
    /// Box-drawing lines have to meet the rows above and below, so the extent
    /// of `│` is stretched onto the whole row.
    Lines { top: f32, bottom: f32 },
    /// Block elements fill the whole cell.
    Block,
}

/// `vbar` is the ink of `│`.
fn fit(c: char, vbar: Rect) -> Fit {
    match c {
        '\u{2500}'..='\u{257f}' => Fit::Lines { top: vbar.top(), bottom: vbar.bottom() },
        '\u{2580}'..='\u{259f}' => Fit::Block,
        _ => Fit::Natural,
    }
}

/// Add the glyphs of a laid-out cell to `mesh`.
fn place_glyphs(mesh: &mut Mesh, galley: &Galley, place: Placement, metrics: &Metrics, uv_scale: Vec2) {
    let Some(row) = galley.rows.first() else { return };
    let Some(first) = row.glyphs.first() else { return };
    let ink = row.visuals.mesh_bounds;
    // Every script puts its baseline where the main font's is, whatever its own
    // line height, and is centered in its cells.
    let origin = vec2(place.x + (place.width - first.advance_width) / 2.0, place.y + metrics.baseline - first.pos.y)
        + row.pos.to_vec2();
    let passes = [0.0, metrics.thin];
    let passes = &passes[..if place.overstrike { 2 } else { 1 }];
    let vertices = &row.visuals.mesh.vertices;
    mesh.reserve_vertices(passes.len() * vertices.len());
    mesh.reserve_triangles(passes.len() * row.visuals.mesh.indices.len());

    for &shift in passes {
        let base = mesh.vertices.len() as u32;
        for (index, glyph) in row.glyphs.iter().enumerate() {
            let start = glyph.first_vertex as usize;
            let end = row.glyphs.get(index + 1).map_or(vertices.len(), |next| next.first_vertex as usize);
            // Color glyphs, such as emoji, keep their own colors.
            let tint = if glyph.is_color { Color32::WHITE } else { place.tint };
            for vertex in &vertices[start..end] {
                let pos = fitted(vertex.pos, &place, ink, origin, metrics) + vec2(shift, 0.0);
                mesh.vertices.push(Vertex { pos, uv: (vertex.uv.to_vec2() * uv_scale).to_pos2(), color: tint });
            }
        }
        mesh.indices.extend(row.visuals.mesh.indices.iter().map(|index| index + base));
    }
}

/// The screen position of a glyph vertex.
fn fitted(pos: Pos2, place: &Placement, ink: Rect, origin: Vec2, metrics: &Metrics) -> Pos2 {
    match place.fit {
        Fit::Natural => pos + origin,
        Fit::Lines { top, bottom } => {
            let stretch = metrics.row_h / (bottom - top);
            pos2(pos.x + origin.x, place.y + (pos.y - top) * stretch)
        },
        Fit::Block => pos2(
            place.x + (pos.x - ink.left()) * place.width / ink.width(),
            place.y + (pos.y - ink.top()) * metrics.row_h / ink.height(),
        ),
    }
}

/// Everything about the font that the drawing depends on.
struct Metrics {
    /// Font size in points, and that of characters two cells wide, which makes
    /// them exactly two cells wide.
    size: f32,
    wide: f32,
    /// Width of a cell and height of a row, in points; each a whole number of pixels.
    cell_w: f32,
    row_h: f32,
    /// Where the baseline is within a row, in points.
    baseline: f32,
    /// The height of a lowercase letter, for the strikethrough line.
    x_height: f32,
    /// One pixel, for underlines and the like.
    thin: f32,
    ppp: f32,
}

impl Metrics {
    fn measure(ui: &Ui, font_size: f32) -> Self {
        let ppp = ui.ctx().pixels_per_point();
        let (font_row_h, font, wide, cell_w, baseline, x_height) = ui.ctx().fonts_mut(|fonts| {
            // A cell a whole number of pixels wide keeps every glyph on the
            // pixel grid, so the font size is the nearest one whose cell is.
            let mut font = FontId::new(font_size, Style::Regular.family());
            let advance = (fonts.glyph_width(&font, 'M') * ppp).max(1.0);
            font.size *= advance.round() / advance;
            let cell_w = fonts.glyph_width(&font, 'M');

            // Whether a wide character fills its two cells depends on the font
            // it comes from, so its size is chosen to make it so.
            let wide = font.size * 2.0 * cell_w / fonts.glyph_width(&font, '中').max(1e-3);

            let cap = fonts.layout_no_wrap("M".into(), font.clone(), Color32::WHITE);
            let low = fonts.layout_no_wrap("x".into(), font.clone(), Color32::WHITE);
            let baseline = cap.rows[0].glyphs[0].pos.y;
            let x_height = baseline - low.rows[0].visuals.mesh_bounds.min.y;
            (fonts.row_height(&font), font.size, wide, cell_w, baseline, x_height)
        });

        // Rows only grow, so that the glyphs always fit in them.
        let row_h = (font_row_h * ppp).ceil() / ppp;
        Self {
            size: font,
            wide,
            cell_w: (cell_w * ppp).round() / ppp,
            row_h,
            baseline: baseline + (row_h - font_row_h) / 2.0,
            x_height,
            thin: 1.0 / ppp,
            ppp,
        }
    }
}

impl Metrics {
    /// The font of a cell's text: a `wide` one has the size that fills two cells.
    fn font(&self, style: Style, wide: bool) -> FontId {
        FontId::new(if wide { self.wide } else { self.size }, style.family())
    }
}

/// The rectangle of a cell, in screen points.
fn cell_rect(view: Rect, line: usize, column: usize, metrics: &Metrics) -> Rect {
    let min = pos2(view.left() + column as f32 * metrics.cell_w, view.top() + line as f32 * metrics.row_h);
    Rect::from_min_size(min, vec2(metrics.cell_w, metrics.row_h))
}

/// The cell under `pos`: its row, its column, and whether `pos` is in its right half.
fn locate(pos: Pos2, view: Rect, metrics: &Metrics) -> (usize, usize, bool) {
    let x = (pos.x - view.left()).max(0.0);
    let y = (pos.y - view.top()).max(0.0);
    let column = (x / metrics.cell_w).floor();
    (y.div_euclid(metrics.row_h) as usize, column as usize, x / metrics.cell_w - column >= 0.5)
}

fn scrollbar_geom(rect: Rect, term: &Terminal) -> (f32, f32) {
    let history = term.history_size();
    let rows = term.size().rows;
    let handle = (rect.height() * rows as f32 / (history + rows) as f32).clamp(24.0, rect.height().max(24.0));
    let travel = (rect.height() - handle).max(1.0);
    (handle, travel)
}

fn scrollbar_hit(rect: Rect, term: &Terminal, pos: Pos2) -> bool {
    term.history_size() > 0 && rect.contains(pos) && pos.x >= rect.right() - SCROLLBAR_HIT
}

fn scroll_to_pos(rect: Rect, term: &mut Terminal, y: f32) {
    let history = term.history_size();
    if history == 0 {
        return;
    }
    let (handle, travel) = scrollbar_geom(rect, term);
    let ratio = ((y - rect.top() - handle / 2.0) / travel).clamp(0.0, 1.0);
    let target = ((1.0 - ratio) * history as f32).round() as i32;
    let delta = target - term.display_offset() as i32;
    if delta != 0 {
        term.scroll(Scroll::Delta(delta));
    }
}

fn url_at_column(row: &str, col: usize) -> Option<String> {
    static URL: OnceLock<Regex> = OnceLock::new();
    let re = URL.get_or_init(|| Regex::new(r#"https?://[^\s<>"'`)\]]+"#).expect("valid url regex"));
    for m in re.find_iter(row) {
        let start = row[..m.start()].chars().count();
        let end = start + m.as_str().chars().count();
        if col >= start && col < end {
            return Some(m.as_str().trim_end_matches(['.', ',', ';']).to_owned());
        }
    }
    None
}

fn open_url(url: &str) {
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
}

fn color(rgb: crabcore::terminal::Rgb) -> Color32 {
    Color32::from_rgb(rgb.0, rgb.1, rgb.2)
}

/// Lay `over` onto `base`.
fn mix(base: Color32, over: Color32) -> Color32 {
    let rest = 1.0 - f32::from(over.a()) / 255.0;
    // Colors are premultiplied, so `over`'s channels are added as they are.
    let channel = |base: u8, over: u8| (f32::from(base) * rest + f32::from(over)).round() as u8;
    Color32::from_rgb(channel(base.r(), over.r()), channel(base.g(), over.g()), channel(base.b(), over.b()))
}

/// Tells double and triple clicks from single ones.
#[derive(Default)]
struct Clicks {
    count: u8,
    at: Option<(usize, usize, f64)>,
}

impl Clicks {
    fn advance(&mut self, line: usize, column: usize, now: f64) -> Click {
        let again = self.at.is_some_and(|(l, c, time)| l == line && c == column && now - time < CLICK_INTERVAL);
        self.count = if again { self.count % 3 + 1 } else { 1 };
        self.at = Some((line, column, now));
        match self.count {
            2 => Click::Double,
            3 => Click::Triple,
            _ => Click::Single,
        }
    }
}

fn map_mods(modifiers: Modifiers) -> Mods {
    let mut mods = Mods::empty();
    mods.set(Mods::SHIFT, modifiers.shift);
    mods.set(Mods::CTRL, modifiers.ctrl);
    mods.set(Mods::ALT, modifiers.alt);
    mods.set(Mods::SUPER, modifiers.mac_cmd);
    mods
}

/// The terminal key behind an egui key, if the terminal sends it.
fn map_key(key: egui::Key) -> Option<Key> {
    use egui::Key as EguiKey;
    let named = |named| Some(Key::Named(named));
    let char = |c: char| Some(Key::Char(c));
    match key {
        EguiKey::Enter => named(NamedKey::Enter),
        EguiKey::Tab => named(NamedKey::Tab),
        EguiKey::Backspace => named(NamedKey::Backspace),
        EguiKey::Escape => named(NamedKey::Escape),
        EguiKey::ArrowLeft => named(NamedKey::Left),
        EguiKey::ArrowRight => named(NamedKey::Right),
        EguiKey::ArrowUp => named(NamedKey::Up),
        EguiKey::ArrowDown => named(NamedKey::Down),
        EguiKey::Home => named(NamedKey::Home),
        EguiKey::End => named(NamedKey::End),
        EguiKey::PageUp => named(NamedKey::PageUp),
        EguiKey::PageDown => named(NamedKey::PageDown),
        EguiKey::Insert => named(NamedKey::Insert),
        EguiKey::Delete => named(NamedKey::Delete),
        EguiKey::Space => char(' '),
        EguiKey::Colon => char(':'),
        EguiKey::Comma => char(','),
        EguiKey::Period => char('.'),
        EguiKey::Minus => char('-'),
        EguiKey::Plus => char('+'),
        EguiKey::Equals => char('='),
        EguiKey::Semicolon => char(';'),
        EguiKey::Backslash => char('\\'),
        EguiKey::Slash => char('/'),
        EguiKey::Pipe => char('|'),
        EguiKey::Questionmark => char('?'),
        EguiKey::Exclamationmark => char('!'),
        EguiKey::OpenBracket => char('['),
        EguiKey::CloseBracket => char(']'),
        EguiKey::OpenCurlyBracket => char('{'),
        EguiKey::CloseCurlyBracket => char('}'),
        EguiKey::Backtick => char('`'),
        EguiKey::Quote => char('\''),
        EguiKey::Num0 => char('0'),
        EguiKey::Num1 => char('1'),
        EguiKey::Num2 => char('2'),
        EguiKey::Num3 => char('3'),
        EguiKey::Num4 => char('4'),
        EguiKey::Num5 => char('5'),
        EguiKey::Num6 => char('6'),
        EguiKey::Num7 => char('7'),
        EguiKey::Num8 => char('8'),
        EguiKey::Num9 => char('9'),
        // Letters and F keys are told apart by their names.
        key => {
            let name = key.name();
            if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=12).contains(n)) {
                return named(NamedKey::F(n));
            }
            if name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase() {
                char((name.as_bytes()[0] + b'a' - b'A') as char)
            } else {
                None
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_key_covers_digits_letters_and_function_keys() {
        assert_eq!(map_key(egui::Key::Num0), Some(Key::Char('0')));
        assert_eq!(map_key(egui::Key::Num1), Some(Key::Char('1')));
        assert_eq!(map_key(egui::Key::Num9), Some(Key::Char('9')));
        assert_eq!(map_key(egui::Key::A), Some(Key::Char('a')));
        assert_eq!(map_key(egui::Key::Z), Some(Key::Char('z')));
        assert_eq!(map_key(egui::Key::Space), Some(Key::Char(' ')));
        assert_eq!(map_key(egui::Key::F1), Some(Key::Named(NamedKey::F(1))));
        assert_eq!(map_key(egui::Key::F12), Some(Key::Named(NamedKey::F(12))));
    }
}
