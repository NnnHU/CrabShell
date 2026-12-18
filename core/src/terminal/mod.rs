//! Terminal emulation without any UI: bytes in, cells and events out.

mod input;
mod palette;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;

use alacritty_terminal::event::{Event as AlacEvent, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, GridIterator};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::cell::{Cell, Flags as AlacFlags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{ClipboardType, Config as TermConfig, TermMode, viewport_to_point};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb as AlacRgb};
use alacritty_terminal::Term;
use bitflags::bitflags;

pub use self::input::{Key, KeyEvent, Mods, NamedKey};

/// What the text cursor looks like.
pub use alacritty_terminal::grid::Scroll;
pub use alacritty_terminal::vte::ansi::CursorShape;
pub use self::palette::{Palette, SCHEMES};

/// An sRGB color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self(r, g, b)
    }
}

/// A terminal's size in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

bitflags! {
    /// Cell attributes that matter when drawing.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct CellFlags: u16 {
        /// The cell starts a character two columns wide.
        const WIDE = 1;
        /// The cell continues the wide character before it, so it has no character of its own.
        const SPACER = 1 << 1;
        const BOLD = 1 << 2;
        const ITALIC = 1 << 3;
        const STRIKEOUT = 1 << 4;
        /// The line goes on in the next row instead of ending with a newline.
        const WRAPLINE = 1 << 5;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Underline {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// One visible cell, with its colors already resolved.
#[derive(Clone, Copy, Debug)]
pub struct CellView<'a> {
    /// The row, counted from the top of the viewport.
    pub line: usize,
    pub column: usize,
    /// A spacer reports a space.
    pub c: char,
    /// Zero-width characters (accents and the like) that belong to `c`.
    pub zerowidth: &'a [char],
    pub fg: Rgb,
    pub bg: Rgb,
    pub flags: CellFlags,
    pub underline: Option<Underline>,
    pub underline_color: Option<Rgb>,
    pub selected: bool,
}

/// Iterator over the visible cells, row by row from the top. Create it with
/// [`Terminal::cells`].
pub struct Cells<'a> {
    grid: GridIterator<'a, Cell>,
    offset: usize,
    selection: Option<SelectionRange>,
    cursor_shape: CursorShape,
    palette: Palette,
    overrides: &'a Colors,
}

impl<'a> Iterator for Cells<'a> {
    type Item = CellView<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let indexed = self.grid.next()?;
        let cell = indexed.cell;
        let flags = cell.flags;

        let mut view = CellFlags::empty();
        view.set(CellFlags::WIDE, flags.contains(AlacFlags::WIDE_CHAR));
        view.set(
            CellFlags::SPACER,
            flags.intersects(AlacFlags::WIDE_CHAR_SPACER | AlacFlags::LEADING_WIDE_CHAR_SPACER),
        );
        view.set(CellFlags::BOLD, flags.contains(AlacFlags::BOLD));
        view.set(CellFlags::ITALIC, flags.contains(AlacFlags::ITALIC));
        view.set(CellFlags::STRIKEOUT, flags.contains(AlacFlags::STRIKEOUT));
        view.set(CellFlags::WRAPLINE, flags.contains(AlacFlags::WRAPLINE));

        let underline = if flags.contains(AlacFlags::UNDERLINE) {
            Some(Underline::Single)
        } else if flags.contains(AlacFlags::DOUBLE_UNDERLINE) {
            Some(Underline::Double)
        } else if flags.contains(AlacFlags::UNDERCURL) {
            Some(Underline::Curly)
        } else if flags.contains(AlacFlags::DOTTED_UNDERLINE) {
            Some(Underline::Dotted)
        } else if flags.contains(AlacFlags::DASHED_UNDERLINE) {
            Some(Underline::Dashed)
        } else {
            None
        };

        let dim = flags.contains(AlacFlags::DIM);
        let mut fg = self.resolve(cell.fg, dim);
        let mut bg = self.resolve(cell.bg, false);
        if flags.contains(AlacFlags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        // Hidden text is there for copying, not for reading.
        if flags.contains(AlacFlags::HIDDEN) {
            fg = bg;
        }

        Some(CellView {
            line: (indexed.point.line.0 + self.offset as i32) as usize,
            column: indexed.point.column.0,
            c: cell.c,
            zerowidth: cell.zerowidth().unwrap_or(&[]),
            fg,
            bg,
            flags: view,
            underline,
            underline_color: cell.underline_color().map(|color| self.resolve(color, false)),
            selected: self
                .selection
                .as_ref()
                .is_some_and(|selection| selection.contains_cell(&indexed, indexed.point, self.cursor_shape)),
        })
    }
}

/// The named colors behind the indexed colors 0 to 15.
const NAMED: [NamedColor; 16] = [
    NamedColor::Black,
    NamedColor::Red,
    NamedColor::Green,
    NamedColor::Yellow,
    NamedColor::Blue,
    NamedColor::Magenta,
    NamedColor::Cyan,
    NamedColor::White,
    NamedColor::BrightBlack,
    NamedColor::BrightRed,
    NamedColor::BrightGreen,
    NamedColor::BrightYellow,
    NamedColor::BrightBlue,
    NamedColor::BrightMagenta,
    NamedColor::BrightCyan,
    NamedColor::BrightWhite,
];

impl Cells<'_> {
    /// The color a cell is shown in: the palette, unless the program replaced
    /// the slot, and at half brightness when `dim` is set.
    fn resolve(&self, color: Color, dim: bool) -> Rgb {
        let color = match color {
            Color::Indexed(index @ 0..16) => Color::Named(NAMED[usize::from(index)]),
            Color::Named(named) if dim => Color::Named(named.to_dim()),
            Color::Spec(rgb) if dim => Color::Spec(AlacRgb { r: rgb.r / 2, g: rgb.g / 2, b: rgb.b / 2 }),
            color => color,
        };
        let overridden = match color {
            Color::Spec(rgb) => return Rgb(rgb.r, rgb.g, rgb.b),
            Color::Indexed(index) => self.overrides[usize::from(index)],
            Color::Named(named) => self.overrides[named],
        };
        match (overridden, color) {
            (Some(rgb), _) => Rgb(rgb.r, rgb.g, rgb.b),
            (None, Color::Indexed(index)) => self.palette.indexed(usize::from(index)).unwrap_or(self.palette.fg),
            (None, Color::Named(named)) => self.palette.named(named),
            (None, Color::Spec(_)) => unreachable!("handled above"),
        }
    }
}

/// The text cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub line: usize,
    pub column: usize,
    pub shape: CursorShape,
}

/// A clipboard, from the program's point of view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clipboard {
    System,
    Selection,
}

/// An event the terminal passes on to its host.
pub enum TermEvent {
    /// The program set (`Some`) or reset (`None`) the window title.
    Title(Option<String>),
    Bell,
    /// The program asked to copy `text` to a clipboard (OSC 52).
    Copy(Clipboard, String),
    /// The program asked for the content of a clipboard (OSC 52). The formatter
    /// turns the text into the reply the program expects.
    ///
    /// Answering hands the clipboard to whoever is on the other end, so hosts
    /// should ask the user first.
    Paste(Clipboard, Arc<dyn Fn(&str) -> String + Send + Sync>),
}

/// Where the terminal sends bytes: everything from keystrokes to its replies
/// to escape sequences.
pub type Writer = Arc<dyn Fn(&[u8])>;

enum Event {
    Out(TermEvent),
    Write(Vec<u8>),
    Color(usize, Arc<dyn Fn(AlacRgb) -> String + Send + Sync>),
    TextAreaSize(Arc<dyn Fn(WindowSize) -> String + Send + Sync>),
}

#[derive(Clone)]
struct Listener {
    tx: Sender<Event>,
}

impl EventListener for Listener {
    fn send_event(&self, event: AlacEvent) {
        let event = match event {
            AlacEvent::Title(title) => TermEvent::Title(Some(title)).into(),
            AlacEvent::ResetTitle => TermEvent::Title(None).into(),
            AlacEvent::Bell => TermEvent::Bell.into(),
            AlacEvent::ClipboardStore(clipboard, text) => TermEvent::Copy(our_clipboard(clipboard), text).into(),
            AlacEvent::ClipboardLoad(clipboard, format) => TermEvent::Paste(our_clipboard(clipboard), format).into(),
            AlacEvent::ColorRequest(index, format) => Event::Color(index, format),
            AlacEvent::TextAreaSizeRequest(format) => Event::TextAreaSize(format),
            AlacEvent::PtyWrite(text) => Event::Write(text.into_bytes()),
            // The host repaints on every feed and tracks focus itself.
            AlacEvent::Wakeup
            | AlacEvent::MouseCursorDirty
            | AlacEvent::CursorBlinkingChange
            | AlacEvent::Exit
            | AlacEvent::ChildExit(_) => return,
        };
        // Without a host polling the events, dropping them is all that is left to do.
        let _ = self.tx.send(event);
    }
}

impl From<TermEvent> for Event {
    fn from(event: TermEvent) -> Self {
        Self::Out(event)
    }
}

fn our_clipboard(clipboard: ClipboardType) -> Clipboard {
    match clipboard {
        ClipboardType::Clipboard => Clipboard::System,
        ClipboardType::Selection => Clipboard::Selection,
    }
}

/// A terminal: an emulator, the bytes it receives and the ones it sends back.
pub struct Terminal {
    term: Term<Listener>,
    parser: alacritty_terminal::vte::ansi::Processor,
    events: Receiver<Event>,
    writer: Option<Writer>,
    palette: Palette,
    /// The size of one cell in pixels, reported to programs that ask for it.
    cell_px: (u16, u16),
    selection_text: Option<String>,
}

impl Terminal {
    #[must_use]
    pub fn new(size: Size, palette: Palette) -> Self {
        let (tx, events) = channel();
        let config = TermConfig { scrolling_history: 10_000, ..TermConfig::default() };
        let term = Term::new(config, &size, Listener { tx });
        Self {
            term,
            parser: alacritty_terminal::vte::ansi::Processor::new(),
            events,
            writer: None,
            palette,
            cell_px: (0, 0),
            selection_text: None,
        }
    }

    #[must_use]
    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
    }

    /// Extract all lines (scrollback + viewport) as `(grid_line, text)` for search.
    #[must_use]
    pub fn all_lines(&self) -> Vec<(i32, String)> {
        let grid = self.term.grid();
        let top = -(grid.history_size() as i32);
        let bottom = grid.screen_lines() as i32;
        let cols = grid.columns();
        let mut out = Vec::with_capacity((bottom - top) as usize);
        for line in top..bottom {
            let row = &grid[Line(line)];
            let mut text = String::with_capacity(cols);
            for col in 0..cols {
                let cell = &row[Column(col)];
                if !cell.flags.intersects(AlacFlags::WIDE_CHAR_SPACER | AlacFlags::LEADING_WIDE_CHAR_SPACER) {
                    text.push(cell.c);
                }
            }
            out.push((line, text.trim_end().to_owned()));
        }
        out
    }

    /// Extract the visible viewport rows as strings (indexed `0..rows`).
    #[must_use]
    pub fn visible_rows(&self) -> Vec<String> {
        let grid = self.term.grid();
        let offset = grid.display_offset() as i32;
        let rows = grid.screen_lines();
        let cols = grid.columns();
        let mut out = Vec::with_capacity(rows);
        for r in 0..rows {
            let row = &grid[Line(r as i32 - offset)];
            let mut text = String::with_capacity(cols);
            for col in 0..cols {
                let cell = &row[Column(col)];
                if !cell.flags.intersects(AlacFlags::WIDE_CHAR_SPACER | AlacFlags::LEADING_WIDE_CHAR_SPACER) {
                    text.push(cell.c);
                }
            }
            out.push(text);
        }
        out
    }

    /// Scroll the viewport so `grid_line` is centered (or as close as history allows).
    pub fn scroll_to_grid_line(&mut self, grid_line: i32) {
        let rows = self.term.screen_lines() as i32;
        let history = self.term.history_size() as i32;
        let target = ((rows / 2) - grid_line).clamp(0, history);
        let delta = target - self.term.grid().display_offset() as i32;
        if delta != 0 {
            self.term.scroll_display(Scroll::Delta(delta));
        }
    }

    #[must_use]
    pub fn size(&self) -> Size {
        Size { cols: self.term.columns(), rows: self.term.screen_lines() }
    }

    pub fn set_writer(&mut self, writer: Writer) {
        self.writer = Some(writer);
    }

    fn write(&self, bytes: &[u8]) {
        if let Some(writer) = &self.writer {
            writer(bytes);
        }
    }

    /// Feed the program's output to the emulator.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    /// Resize to `size` cells of `cell_px` pixels.
    pub fn resize(&mut self, size: Size, cell_px: (u16, u16)) {
        self.cell_px = cell_px;
        self.term.resize(size);
    }

    #[must_use]
    pub fn cells(&self) -> Cells<'_> {
        let content = self.term.renderable_content();
        Cells {
            grid: content.display_iter,
            offset: content.display_offset,
            selection: content.selection,
            cursor_shape: content.cursor.shape,
            palette: self.palette,
            overrides: content.colors,
        }
    }

    /// The cursor, or `None` while the program hides it.
    #[must_use]
    pub fn cursor(&self) -> Option<Cursor> {
        let content = self.term.renderable_content();
        (content.cursor.shape != CursorShape::Hidden).then(|| Cursor {
            line: (content.cursor.point.line.0 + content.display_offset as i32) as usize,
            column: content.cursor.point.column.0,
            shape: content.cursor.shape,
        })
    }

    #[must_use]
    pub fn is_alt_screen(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    #[must_use]
    pub fn display_offset(&self) -> usize {
        self.term.grid().display_offset()
    }

    /// The number of lines that have scrolled out of view.
    #[must_use]
    pub fn history_size(&self) -> usize {
        self.term.history_size()
    }

    /// How many lines may scroll out of view before the oldest are dropped.
    pub fn set_history(&mut self, lines: usize) {
        self.term.set_options(TermConfig { scrolling_history: lines, ..TermConfig::default() });
    }

    /// Erase the screen. What scrolled away stays in the scrollback.
    pub fn clear_screen(&mut self) {
        self.feed(b"\x1b[2J\x1b[H");
    }

    /// Forget everything that scrolled out of view.
    pub fn clear_scrollback(&mut self) {
        self.feed(b"\x1b[3J");
    }

    /// Whether a program took the mouse for itself, as vim and less do. Such a
    /// program gets the clicks; otherwise the window does something with them.
    #[must_use]
    pub fn wants_mouse(&self) -> bool {
        self.term.mode().intersects(TermMode::MOUSE_MODE)
    }

    pub fn scroll(&mut self, scroll: Scroll) {
        self.term.scroll_display(scroll);
    }

    /// The selected text.
    #[must_use]
    pub fn selection_text(&self) -> Option<String> {
        if self.term.selection.as_ref().is_some_and(Selection::is_empty) {
            return None;
        }
        self.term.selection_to_string()
    }

    /// The selected text, when it changed since the last call.
    pub fn take_selection_text(&mut self) -> Option<String> {
        if self.term.selection.as_ref().is_some_and(Selection::is_empty) {
            return None;
        }
        let text = self.term.selection_to_string()?;
        (self.selection_text.as_ref() != Some(&text)).then(|| {
            self.selection_text = Some(text.clone());
            text
        })
    }

    pub fn clear_selection(&mut self) {
        self.term.selection = None;
    }

    /// Send a key press to the program.
    pub fn key(&mut self, event: &KeyEvent) {
        // Whatever the user types goes to the bottom of the scrollback, where
        // the program's cursor is.
        self.scroll_to_bottom();
        if let Some(bytes) = input::encode(*self.term.mode(), event) {
            self.write(&bytes);
        }
    }

    /// Send text exactly as typed, the way input methods deliver it.
    pub fn type_text(&mut self, text: &str) {
        self.scroll_to_bottom();
        self.write(text.as_bytes());
    }

    /// Send pasted text: bracketed when the program asked for bracketed paste.
    pub fn paste(&mut self, text: &str) {
        self.scroll_to_bottom();
        let bytes = input::paste(*self.term.mode(), text);
        self.write(&bytes);
    }

    fn scroll_to_bottom(&mut self) {
        self.term.selection = None;
        self.term.scroll_display(Scroll::Bottom);
    }

    /// Tell the program whether it has the window's focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.term.is_focused = focused;
        if self.term.mode().contains(TermMode::FOCUS_IN_OUT) {
            self.write(if focused { b"\x1b[I" } else { b"\x1b[O" });
        }
    }

    /// Send a mouse event: to the program when it asked for the mouse, to the
    /// selection otherwise.
    pub fn mouse(&mut self, event: MouseEvent) {
        let mode = *self.term.mode();
        // Shift always selects, so there is a way out of mouse reporting.
        let forced = event.mods.contains(Mods::SHIFT) && !mode.contains(TermMode::UTF8_MOUSE);
        if mode.intersects(TermMode::MOUSE_MODE) && !forced {
            let (code, released) = match (event.button, event.action) {
                (button, MouseAction::Release) => (if mode.contains(TermMode::SGR_MOUSE) { button as u8 } else { 3 }, true),
                (button, MouseAction::Drag) => (32 + button as u8, false),
                (button, MouseAction::Press(_)) => (button as u8, false),
            };
            self.mouse_report(mode, code, released, event.line, event.column, event.mods);
            return;
        }

        let offset = self.term.grid().display_offset();
        let last_column = self.term.last_column().0;
        let column = Column(event.column.min(last_column));
        let point = viewport_to_point(offset, Point::new(event.line, column));
        let side = if event.right_half { Side::Right } else { Side::Left };

        match (event.button, event.action) {
            (Button::Left | Button::Right, MouseAction::Press(click)) => {
                let ty = match (click, event.mods.contains(Mods::CTRL)) {
                    (_, true) => SelectionType::Block,
                    (Click::Double, _) => SelectionType::Semantic,
                    (Click::Triple, _) => SelectionType::Lines,
                    _ => SelectionType::Simple,
                };
                let mut selection = Selection::new(ty, point, side);
                selection.update(point, side);
                self.term.selection = Some(selection);
            },
            (_, MouseAction::Drag) => {
                if let Some(selection) = &mut self.term.selection {
                    selection.update(point, side);
                }
            },
            // A click that selected nothing leaves nothing behind.
            (_, MouseAction::Release) => {
                if self.term.selection.as_ref().is_some_and(Selection::is_empty) {
                    self.term.selection = None;
                }
            },
            _ => (),
        }
    }

    /// Tell the program about a mouse event. `code` is 0 to 2 for a press, 32
    /// for motion with the left button held and 64 or 65 for the wheel.
    fn mouse_report(
        &self,
        mode: TermMode,
        code: u8,
        released: bool,
        line: usize,
        column: usize,
        mods: Mods,
    ) {
        let code = code + 4 * mods.contains(Mods::SHIFT) as u8;
        let code = code + 8 * mods.contains(Mods::ALT) as u8;
        let code = code + 16 * mods.contains(Mods::CTRL) as u8;

        // Coordinates are 1-based, and the older encodings add 32 to every value.
        let (column, line) = (column as u16 + 1, line as u16 + 1);
        let wide = |value: u16| value > 223;
        let bytes = if mode.contains(TermMode::SGR_MOUSE) || wide(column) || wide(line) {
            let end = if released { 'm' } else { 'M' };
            format!("\x1b[<{code};{column};{line}{end}").into_bytes()
        } else if mode.contains(TermMode::UTF8_MOUSE) && code < 96 {
            let point = |value: u16| char::from_u32(u32::from(value) + 32).unwrap_or(' ');
            format!("\x1b[M{}{}{}", point(u16::from(code)), point(column), point(line)).into_bytes()
        } else {
            let value = |value: u16| (value + 32) as u8;
            vec![0x1b, b'[', b'M', value(u16::from(code)), value(column), value(line)]
        };
        self.write(&bytes);
    }

    /// Scroll by `event.lines` lines (positive is up). Programs that asked for
    /// the mouse, or that scroll with arrow keys, get the event instead.
    pub fn wheel(&mut self, event: WheelEvent) {
        if event.lines == 0 {
            return;
        }
        let mode = *self.term.mode();
        let forced = event.mods.contains(Mods::SHIFT) && !mode.contains(TermMode::UTF8_MOUSE);
        if mode.intersects(TermMode::MOUSE_MODE) && !forced {
            // The wheel is buttons 64 (up) and 65 (down) to such programs.
            let button = if event.lines > 0 { 64 } else { 65 };
            for _ in 0..event.lines.unsigned_abs() {
                self.mouse_report(mode, button, false, event.line, event.column, event.mods);
            }
        } else if self.is_alt_screen() && mode.contains(TermMode::ALTERNATE_SCROLL) {
            // Pagers on the alternate screen only understand arrow keys.
            let arrow = if event.lines > 0 { b'A' } else { b'B' };
            let key = if mode.contains(TermMode::APP_CURSOR) {
                [0x1b, b'O', arrow]
            } else {
                [0x1b, b'[', arrow]
            };
            for _ in 0..event.lines.unsigned_abs() {
                self.write(&key);
            }
        } else {
            self.term.scroll_display(Scroll::Delta(event.lines));
        }
    }

    /// Take the events raised since the last call.
    pub fn poll(&self) -> impl Iterator<Item = TermEvent> + '_ {
        self.events.try_iter().filter_map(|event| match event {
            Event::Out(event) => Some(event),
            // These need the palette or the cell size, so the terminal answers them itself.
            Event::Color(index, format) => {
                let color = match self.term.colors()[index] {
                    Some(rgb) => rgb,
                    None => {
                        let rgb = self.palette.indexed(index).unwrap_or(self.palette.fg);
                        AlacRgb { r: rgb.0, g: rgb.1, b: rgb.2 }
                    },
                };
                self.write(format(color).as_bytes());
                None
            },
            Event::TextAreaSize(format) => {
                let window = WindowSize {
                    num_lines: self.term.screen_lines() as u16,
                    num_cols: self.term.columns() as u16,
                    cell_width: self.cell_px.0,
                    cell_height: self.cell_px.1,
                };
                self.write(format(window).as_bytes());
                None
            },
            Event::Write(bytes) => {
                self.write(&bytes);
                None
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Single,
    Double,
    Triple,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press(Click),
    Drag,
    Release,
}

/// A mouse event over the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseEvent {
    pub button: Button,
    pub action: MouseAction,
    /// The row and column of the cell under the pointer.
    pub line: usize,
    pub column: usize,
    /// Whether the pointer is in the right half of that cell.
    pub right_half: bool,
    pub mods: Mods,
}

/// A step of the scroll wheel over the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WheelEvent {
    /// Lines to scroll; positive is up.
    pub lines: i32,
    pub line: usize,
    pub column: usize,
    pub mods: Mods,
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    const HOME: Mods = Mods::empty();

    /// A 5 by 24 terminal that records what it sends.
    fn terminal() -> (Terminal, Rc<RefCell<Vec<u8>>>) {
        let mut terminal = Terminal::new(Size { cols: 24, rows: 5 }, Palette::default());
        let sent = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&sent);
        terminal.set_writer(Arc::new(move |bytes| sink.borrow_mut().extend_from_slice(bytes)));
        (terminal, sent)
    }

    /// The first character of every cell in the viewport, row by row.
    fn screen(terminal: &Terminal) -> Vec<String> {
        let mut rows = vec![String::new(); terminal.size().rows];
        for cell in terminal.cells() {
            rows[cell.line].push(if cell.flags.contains(CellFlags::SPACER) { '\u{0}' } else { cell.c });
        }
        rows.iter_mut().for_each(|row| *row = row.trim_end().to_owned());
        rows
    }

    fn press(line: usize, column: usize) -> MouseEvent {
        MouseEvent {
            button: Button::Left,
            action: MouseAction::Press(Click::Single),
            line,
            column,
            right_half: false,
            mods: HOME,
        }
    }

    fn drag(line: usize, column: usize) -> MouseEvent {
        MouseEvent { action: MouseAction::Drag, ..press(line, column) }
    }

    #[test]
    fn output_becomes_cells() {
        let (mut terminal, _) = terminal();
        terminal.feed(b"AB\x1b[31mC");
        assert_eq!(screen(&terminal)[0], "ABC");

        let cells: Vec<_> = terminal.cells().take(3).collect();
        assert_eq!(cells[0].fg, Palette::default().fg);
        assert_eq!(cells[2].fg, Palette::default().ansi[1]);
        assert_eq!((cells[2].line, cells[2].column), (0, 2));
    }

    #[test]
    fn wide_characters_take_two_cells() {
        let (mut terminal, _) = terminal();
        terminal.feed("a蟹b".as_bytes());
        assert_eq!(screen(&terminal)[0], "a蟹\u{0}b");
        let cells: Vec<_> = terminal.cells().take(4).collect();
        assert!(cells[1].flags.contains(CellFlags::WIDE));
        assert!(cells[2].flags.contains(CellFlags::SPACER));
        assert_eq!(cells[2].c, ' ');
    }

    #[test]
    fn resize_keeps_the_text() {
        let (mut terminal, _) = terminal();
        terminal.feed(b"hello");
        terminal.resize(Size { cols: 10, rows: 3 }, (8, 16));
        assert_eq!(terminal.size(), Size { cols: 10, rows: 3 });
        assert_eq!(screen(&terminal)[0], "hello");
    }

    #[test]
    fn keys_are_written_to_the_program() {
        let (mut terminal, sent) = terminal();
        let key = |key: Key, mods| KeyEvent { key, mods, text: None };
        terminal.key(&key(Key::Char('c'), Mods::CTRL));
        terminal.key(&key(Key::Named(NamedKey::Up), HOME));
        assert_eq!(*sent.borrow(), b"\x03\x1b[A");
    }

    #[test]
    fn typing_jumps_back_to_the_bottom() {
        let (mut terminal, _) = terminal();
        for _ in 0..10 {
            terminal.feed(b"line\r\n");
        }
        assert_eq!(terminal.history_size(), 6);
        terminal.scroll(Scroll::Top);
        assert!(terminal.display_offset() > 0);
        terminal.type_text("x");
        assert_eq!(terminal.display_offset(), 0);
    }

    #[test]
    fn paste_follows_the_programs_wishes() {
        let (mut terminal, sent) = terminal();
        terminal.paste("a\nb");
        assert_eq!(*sent.borrow(), b"a\rb");
        sent.borrow_mut().clear();

        terminal.feed(b"\x1b[?2004h");
        terminal.paste("a\nb");
        assert_eq!(*sent.borrow(), b"\x1b[200~a\rb\x1b[201~");
    }

    #[test]
    fn dragging_selects_text() {
        let (mut terminal, _) = terminal();
        terminal.feed(b"hello world");
        terminal.mouse(press(0, 0));
        // The right half of a cell ends the selection after that cell.
        terminal.mouse(MouseEvent { action: MouseAction::Drag, right_half: true, ..press(0, 4) });
        assert_eq!(terminal.take_selection_text().as_deref(), Some("hello"));

        // A double click selects the word under the pointer.
        terminal.mouse(MouseEvent { action: MouseAction::Press(Click::Double), ..press(0, 7) });
        assert_eq!(terminal.take_selection_text().as_deref(), Some("world"));
    }

    #[test]
    fn selection_can_be_read_until_it_changes() {
        let (mut terminal, _) = terminal();
        terminal.feed(b"hello world");
        terminal.mouse(press(0, 0));
        terminal.mouse(drag(0, 4));
        assert_eq!(terminal.take_selection_text().as_deref(), Some("hell"));
        assert_eq!(terminal.take_selection_text(), None, "the same selection is not reported twice");
    }

    #[test]
    fn keys_clear_the_selection() {
        let (mut terminal, _) = terminal();
        terminal.feed(b"hello world");
        terminal.mouse(press(0, 0));
        terminal.mouse(drag(0, 4));
        assert!(terminal.selection_text().is_some());
        terminal.type_text("x");
        assert!(terminal.selection_text().is_none());
    }

    #[test]
    fn wheel_scrolls_history_and_reports_to_mouse_programs() {
        let (mut terminal, sent) = terminal();
        for _ in 0..10 {
            terminal.feed(b"line\r\n");
        }
        let wheel = WheelEvent { lines: 3, line: 2, column: 4, mods: HOME };
        terminal.wheel(wheel);
        assert_eq!(terminal.display_offset(), 3);
        assert!(sent.borrow().is_empty(), "nothing is sent while only scrolling");

        // With mouse reporting on, the program gets the wheel instead.
        terminal.feed(b"\x1b[?1000h\x1b[?1006h");
        terminal.wheel(wheel);
        assert_eq!(*sent.borrow(), b"\x1b[<64;5;3M".repeat(3));
    }

    #[test]
    fn wheel_becomes_arrow_keys_on_the_alternate_screen() {
        let (mut terminal, sent) = terminal();
        terminal.feed(b"\x1b[?1049h");
        let wheel = WheelEvent { lines: 2, line: 0, column: 0, mods: HOME };
        terminal.wheel(wheel);
        assert_eq!(&*sent.borrow(), b"\x1b[A\x1b[A");
    }

    #[test]
    fn wheel_stops_at_the_top_of_the_history() {
        let (mut terminal, _) = terminal();
        for _ in 0..10 {
            terminal.feed(b"line\r\n");
        }
        terminal.wheel(WheelEvent { lines: 100, line: 0, column: 0, mods: HOME });
        assert_eq!(terminal.display_offset(), 6);
    }

    #[test]
    fn colors_follow_the_palette_and_the_program() {
        let (mut terminal, _) = terminal();
        // A 256-color index, a truecolor value, then inverse video over a named color.
        terminal.feed(b"\x1b[38;5;196mA\x1b[0m\x1b[48;2;1;2;3mB\x1b[0m\x1b[7;31mC\x1b[0m\x1b[31mD");
        let cells: Vec<_> = terminal.cells().take(4).collect();
        assert_eq!(cells[0].fg, Rgb::new(255, 0, 0));
        assert_eq!(cells[1].bg, Rgb::new(1, 2, 3));
        // Inverse video swaps the two.
        assert_eq!(cells[2].fg, Palette::default().bg);
        assert_eq!(cells[2].bg, Palette::default().ansi[1]);
        assert_eq!(cells[3].fg, Palette::default().ansi[1]);

        // A program may replace a palette color (OSC 4), which shows in every cell using it.
        terminal.feed(b"\x1b]4;1;#123456\x1b\\");
        let cells: Vec<_> = terminal.cells().take(4).collect();
        assert_eq!(cells[3].fg, Rgb::new(0x12, 0x34, 0x56));
    }

    #[test]
    fn focus_reports_follow_the_programs_wishes() {
        let (mut terminal, sent) = terminal();
        terminal.set_focused(false);
        assert!(sent.borrow().is_empty(), "only programs that asked for it get focus reports");

        terminal.feed(b"\x1b[?1004h");
        terminal.set_focused(true);
        terminal.set_focused(false);
        assert_eq!(&*sent.borrow(), b"\x1b[I\x1b[O");
    }

    #[test]
    fn sgr_mouse_release_reports_the_released_button() {
        let (mut terminal, sent) = terminal();
        terminal.feed(b"\x1b[?1000h\x1b[?1006h");
        terminal.mouse(MouseEvent { button: Button::Left, action: MouseAction::Release, line: 1, column: 2, right_half: false, mods: HOME });
        terminal.mouse(MouseEvent { button: Button::Right, action: MouseAction::Release, line: 1, column: 2, right_half: false, mods: HOME });
        assert_eq!(&*sent.borrow(), b"\x1b[<0;3;2m\x1b[<2;3;2m");
    }
}

