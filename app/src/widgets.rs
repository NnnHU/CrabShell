//! Pieces that more than one part of the window is made of: menu items, buttons
//! with an icon, and text that reads downward.

use eframe::egui::containers::menu::SubMenu;
use eframe::egui::{
    self, Align2, Color32, FontId, Response, RichText, Sense, Shape, Stroke, TextStyle, Ui, pos2, vec2,
};

use crate::icons::{self, Icon};

/// The height of a menu item.
const ROW: f32 = 22.0;

/// Text in the bold weight of the interface.
pub fn bold(text: impl Into<String>) -> RichText {
    RichText::new(text).text_style(TextStyle::Name("Bold".into()))
}

/// A mark in front of a menu item.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    None,
    Check(bool),
    Radio(bool),
}

/// One line of a menu, or a line across it.
pub enum Entry<T> {
    Separator,
    Item {
        label: String,
        /// The keys that choose the item, as in `Ctrl+Insert`.
        keys: String,
        mark: Mark,
        /// What the item does; `None` when it cannot be chosen.
        action: Option<T>,
    },
    /// An item that opens a menu of its own when it is pointed at.
    Menu { label: String, entries: Vec<Entry<T>> },
}

impl<T: Clone> Entry<T> {
    pub fn item(label: impl Into<String>, keys: &str, action: T) -> Self {
        Self::Item { label: label.into(), keys: keys.to_owned(), mark: Mark::None, action: Some(action) }
    }

    /// An item that is listed, and cannot be chosen.
    pub fn off(label: impl Into<String>, keys: &str) -> Self {
        Self::Item { label: label.into(), keys: keys.to_owned(), mark: Mark::None, action: None }
    }

    pub fn check(label: impl Into<String>, keys: &str, checked: bool, action: T) -> Self {
        Self::marked(label, keys, Mark::Check(checked), action)
    }

    pub fn radio(label: impl Into<String>, keys: &str, chosen: bool, action: T) -> Self {
        Self::marked(label, keys, Mark::Radio(chosen), action)
    }

    fn marked(label: impl Into<String>, keys: &str, mark: Mark, action: T) -> Self {
        Self::Item { label: label.into(), keys: keys.to_owned(), mark, action: Some(action) }
    }

    pub fn menu(label: impl Into<String>, entries: Vec<Self>) -> Self {
        Self::Menu { label: label.into(), entries }
    }

    fn keys(&self) -> &str {
        match self {
            Self::Item { keys, .. } => keys,
            _ => "",
        }
    }

    fn label(&self) -> &str {
        match self {
            Self::Item { label, .. } | Self::Menu { label, .. } => label,
            Self::Separator => "",
        }
    }
}

/// Draw a menu of `entries` and return what was chosen in it, if anything.
pub fn menu<T: Clone>(ui: &mut Ui, entries: &[Entry<T>]) -> Option<T> {
    let body = TextStyle::Body.resolve(ui.style());
    let small = TextStyle::Small.resolve(ui.style());
    // Every line is as wide as the widest, so that the keys line up on the right.
    let width = entries
        .iter()
        .filter(|entry| !matches!(entry, Entry::Separator))
        .map(|entry| {
            32.0 + text_width(ui, entry.label(), &body)
                + if entry.keys().is_empty() { 0.0 } else { 22.0 + text_width(ui, entry.keys(), &small) }
                + if matches!(entry, Entry::Menu { .. }) { 20.0 } else { 0.0 }
        })
        .fold(150.0, f32::max);
    ui.set_min_width(width);
    ui.set_max_width(width);

    let mut chosen = None;
    for entry in entries {
        if matches!(entry, Entry::Separator) {
            ui.separator();
            continue;
        }
        let submenu = SubMenu::id_from_widget_id(ui.next_auto_id());
        let response = draw(ui, entry.label(), entry.keys(), entry, egui::Popup::is_id_open(ui.ctx(), submenu));
        match entry {
            Entry::Menu { entries, .. } => {
                if let Some(inner) = SubMenu::new().show(ui, &response, |ui| menu(ui, entries))
                    && let Some(action) = inner.inner
                {
                    // A submenu closes with the menu it is part of.
                    ui.close();
                    chosen = Some(action);
                }
            },
            Entry::Item { action: Some(action), .. } if response.clicked() => {
                ui.close();
                chosen = Some(action.clone());
            },
            _ => (),
        }
    }
    chosen
}

fn draw<T>(ui: &mut Ui, label: &str, keys: &str, entry: &Entry<T>, open: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let enabled = match entry {
        Entry::Item { action, .. } => action.is_some(),
        _ => true,
    };
    if enabled && (open || response.hovered() || response.has_focus()) {
        ui.painter().rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let text = if enabled { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
    let middle = rect.center().y;
    let painter = ui.painter();
    let mark = pos2(rect.left() + 14.0, middle);
    match entry {
        Entry::Menu { .. } => {
            let points = vec![pos2(mark.x - 2.5, middle - 4.0), pos2(mark.x + 1.5, middle), pos2(mark.x - 2.5, middle + 4.0)];
            painter.add(Shape::closed_line(points, Stroke::new(1.3, text)));
        },
        Entry::Item { mark: Mark::Radio(on), .. } => {
            painter.add(Shape::circle_stroke(mark, 4.5, Stroke::new(1.0, text)));
            if *on {
                painter.add(Shape::circle_filled(mark, 2.3, text));
            }
        },
        Entry::Item { mark: Mark::Check(true), .. } => {
            let points = vec![pos2(mark.x - 4.0, middle), pos2(mark.x - 1.2, middle + 2.8), pos2(mark.x + 4.2, middle - 3.4)];
            painter.add(Shape::line(points, Stroke::new(1.5, text)));
        },
        _ => (),
    }
    painter.text(pos2(rect.left() + 30.0, middle), Align2::LEFT_CENTER, label, TextStyle::Body.resolve(ui.style()), text);
    if !keys.is_empty() {
        painter.text(pos2(rect.right() - 10.0, middle), Align2::RIGHT_CENTER, keys, TextStyle::Small.resolve(ui.style()), ui.visuals().weak_text_color());
    }
    response
}

pub fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x
}

/// A button with an icon that opens a menu of `entries` when it is clicked.
pub fn icon_menu<T: Clone>(ui: &mut Ui, icon: Option<Icon>, text: &str, tip: &str, entries: &[Entry<T>]) -> Option<T> {
    let response = icon_button(ui, icon, text, tip, true);
    egui::Popup::menu(&response).show(|ui| menu(ui, entries)).and_then(|inner| inner.inner)
}

/// A flat button with an icon, or a short text such as `Aa`, which stands out when
/// the pointer is over it.
pub fn icon_button(ui: &mut Ui, icon: Option<Icon>, text: &str, tip: &str, arrow: bool) -> Response {
    let width = if text.is_empty() { 28.0 } else { 32.0 } + if arrow { 8.0 } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
    let pressed = response.is_pointer_button_down_on();
    if response.hovered() || pressed {
        ui.painter().rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let color = if pressed { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
    let center = pos2(rect.center().x - if arrow { 3.5 } else { 0.0 }, rect.center().y);
    match icon {
        Some(icon) => icons::paint(ui.painter(), icon, center, 16.0, color),
        None => {
            ui.painter().text(center, Align2::CENTER_CENTER, text, TextStyle::Body.resolve(ui.style()), color);
        },
    }
    if arrow {
        icons::paint(ui.painter(), Icon::Chevron, pos2(rect.right() - 7.0, rect.center().y), 10.0, color);
    }
    response.on_hover_text(tip)
}

/// A widget that reads the keys itself keeps the keyboard: left alone, Tab and the
/// arrows would hand it to the next button, which Enter then presses.
pub const KEEPS_KEYS: egui::EventFilter = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };

/// Where the keyboard is when it is in neither a terminal nor a text field, so that
/// a terminal leaves it there. The holder tells so each frame it has it.
pub fn keyboard_holder(ctx: &egui::Context) -> Option<egui::Id> {
    ctx.data(|data| data.get_temp(egui::Id::unique("keyboard")))
}

pub fn hold_keyboard(ctx: &egui::Context, id: Option<egui::Id>) {
    ctx.data_mut(|data| match id {
        Some(id) => {
            data.insert_temp(egui::Id::unique("keyboard"), id);
        },
        None => {
            data.remove::<egui::Id>(egui::Id::unique("keyboard"));
        },
    });
}

pub fn row(ui: &mut Ui, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let widgets = &ui.visuals().widgets;
    let fill = if selected { Some(widgets.active.weak_bg_fill) } else if response.hovered() { Some(widgets.hovered.weak_bg_fill) } else { None };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect.shrink2(vec2(4.0, 1.0)), 4.0, fill);
    }
    response
}

/// Modern disclosure chevron (`>` closed, `v` open) for tree branches.
pub fn twisty(painter: &egui::Painter, center: egui::Pos2, open: bool, colors: crate::theme::Colors) {
    let stroke = Stroke::new(1.4, colors.muted);
    let points = if open {
        vec![pos2(center.x - 3.5, center.y - 1.8), pos2(center.x, center.y + 2.2), pos2(center.x + 3.5, center.y - 1.8)]
    } else {
        vec![pos2(center.x - 1.8, center.y - 3.5), pos2(center.x + 2.2, center.y), pos2(center.x - 1.8, center.y + 3.5)]
    };
    painter.add(Shape::line(points, stroke));
}

/// A line across what is left of the width, under what was drawn last.
pub fn rule(ui: &mut Ui) {
    let y = ui.cursor().top() + 0.5;
    ui.painter().hline(ui.available_rect_before_wrap().x_range(), y, ui.visuals().widgets.noninteractive.bg_stroke);
    ui.add_space(1.0);
}
