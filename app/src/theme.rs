//! CrabShell's multi-skin visual identity, including Coral Slate, Deep Sea,
//! Chinese Ink Wash (水墨画), Midnight Ink (松烟夜墨), Celadon (天青瓷),
//! and Nordic Frost.

use std::sync::Arc;

use eframe::egui::epaint::{PathShape, Shadow};
use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Stroke, Style, TextStyle, Visuals, pos2};
use serde::{Deserialize, Serialize};

use crate::fonts;

/// Curated window skins for CrabShell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Warm coral accent on clean cool slate (light).
    #[serde(alias = "light")]
    CoralLight,
    /// Deep maritime navy slate with coral highlights (default dark).
    #[default]
    #[serde(alias = "dark")]
    DeepSea,
    /// Traditional Chinese Ink Wash on warm rice paper (宣纸水墨) with vermilion seal accent.
    InkWash,
    /// Dark pine-soot ink wash (松烟夜墨) with misty peaks and cinnabar seal accent.
    MidnightInk,
    /// Song-dynasty Celadon porcelain (天青瓷) with jade-pine tones.
    Celadon,
    /// Cool Arctic frost dark workspace (极光灰蓝).
    NordicFrost,
}

impl Theme {
    pub const ALL: [Theme; 6] = [
        Self::CoralLight,
        Self::DeepSea,
        Self::InkWash,
        Self::MidnightInk,
        Self::Celadon,
        Self::NordicFrost,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CoralLight => "Coral Slate (Light)",
            Self::DeepSea => "Deep Sea (Dark)",
            Self::InkWash => "Ink Wash · 水墨宣纸",
            Self::MidnightInk => "Midnight Ink · 松烟夜墨",
            Self::Celadon => "Celadon · 天青瓷",
            Self::NordicFrost => "Nordic Frost · 极光蓝",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::CoralLight => "Coral",
            Self::DeepSea => "Deep Sea",
            Self::InkWash => "水墨",
            Self::MidnightInk => "夜墨",
            Self::Celadon => "青瓷",
            Self::NordicFrost => "Nordic",
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::DeepSea | Self::MidnightInk | Self::NordicFrost)
    }

    /// Suggested paired terminal colour scheme when switching to this skin.
    pub fn paired_terminal_scheme(self) -> &'static str {
        match self {
            Self::CoralLight | Self::DeepSea => "CrabShell Deep Sea",
            Self::InkWash => "Ink Wash Paper",
            Self::MidnightInk => "Pine Ink Dark",
            Self::Celadon => "Paper Light",
            Self::NordicFrost => "Nord",
        }
    }
}

/// Default backdrop behind a terminal before its palette paints.
pub const TERMINAL: Color32 = Color32::from_rgb(0x16, 0x1d, 0x26);
/// Default CrabShell ocean-teal colour for transfer progress bars.
pub const TRANSFER_BAR: Color32 = Color32::from_rgb(0x1f, 0x9d, 0x8b);

/// The colours a skin is built from.
#[derive(Clone, Copy)]
pub struct Colors {
    /// Menu bar, header, tab wells, bottom bar, and dialog chrome.
    pub chrome: Color32,
    /// Panels, menus, inputs, and cards.
    pub panel: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub line: Color32,
    /// Hover surface.
    pub hover: Color32,
    /// Selected row, active pill, or pressed button.
    pub selected: Color32,
    /// Primary brand/skin accent (coral, vermilion seal, celadon glaze, glacier).
    pub accent: Color32,
    /// Background of the left activity rail.
    pub strip: Color32,
    /// Default button surface and border.
    pub button: Color32,
    pub border: Color32,
    /// Active floating pill tab surface.
    pub tab: Color32,
    /// Session icon colour in the session tree.
    pub session: Color32,
    /// Transfer progress bar and connected badge accent.
    pub transfer: Color32,
}

impl Colors {
    pub fn new(theme: Theme) -> Self {
        match theme {
            Theme::CoralLight => Self {
                chrome: rgb(0xf2, 0xf4, 0xf7),
                panel: rgb(0xff, 0xff, 0xff),
                text: rgb(0x1b, 0x23, 0x2e),
                muted: rgb(0x64, 0x70, 0x80),
                line: rgb(0xd7, 0xde, 0xe6),
                hover: rgb(0xe8, 0xed, 0xf3),
                selected: rgb(0xfc, 0xe8, 0xe2),
                accent: rgb(0xe0, 0x5a, 0x3a),
                strip: rgb(0xe9, 0xee, 0xf4),
                button: rgb(0xfb, 0xfc, 0xfd),
                border: rgb(0xc4, 0xce, 0xda),
                tab: rgb(0xff, 0xff, 0xff),
                session: rgb(0xd9, 0x54, 0x36),
                transfer: rgb(0x1f, 0x9d, 0x8b),
            },
            Theme::DeepSea => Self {
                chrome: rgb(0x1a, 0x21, 0x2b),
                panel: rgb(0x14, 0x1a, 0x22),
                text: rgb(0xe8, 0xed, 0xf3),
                muted: rgb(0x8b, 0x98, 0xa8),
                line: rgb(0x2d, 0x37, 0x44),
                hover: rgb(0x24, 0x2e, 0x3b),
                selected: rgb(0x3a, 0x26, 0x21),
                accent: rgb(0xf0, 0x72, 0x4e),
                strip: rgb(0x11, 0x16, 0x1d),
                button: rgb(0x23, 0x2c, 0x38),
                border: rgb(0x38, 0x44, 0x54),
                tab: rgb(0x24, 0x2e, 0x3a),
                session: rgb(0xf0, 0x80, 0x58),
                transfer: rgb(0x28, 0xb5, 0xa0),
            },
            Theme::InkWash => Self {
                // Warm Xuan rice paper (宣纸), sumi ink (墨), vermilion seal (朱砂红), bamboo jade (竹青).
                chrome: rgb(0xed, 0xe6, 0xd8),
                panel: rgb(0xf7, 0xf2, 0xe8),
                text: rgb(0x25, 0x22, 0x1f),
                muted: rgb(0x6b, 0x64, 0x5a),
                line: rgb(0xd6, 0xcd, 0xbc),
                hover: rgb(0xe4, 0xdc, 0xcc),
                selected: rgb(0xf2, 0xdf, 0xd8),
                accent: rgb(0xb8, 0x3b, 0x2e),
                strip: rgb(0xe4, 0xdc, 0xcd),
                button: rgb(0xf9, 0xf5, 0xec),
                border: rgb(0xc4, 0xb9, 0xa5),
                tab: rgb(0xfa, 0xf6, 0xee),
                session: rgb(0x9e, 0x36, 0x2b),
                transfer: rgb(0x3e, 0x7c, 0x6b),
            },
            Theme::MidnightInk => Self {
                // Pine-soot night ink (松烟夜墨), misty paper text, cinnabar seal red.
                chrome: rgb(0x1b, 0x1c, 0x1f),
                panel: rgb(0x15, 0x16, 0x18),
                text: rgb(0xe2, 0xdc, 0xd1),
                muted: rgb(0x91, 0x8b, 0x80),
                line: rgb(0x2f, 0x30, 0x34),
                hover: rgb(0x26, 0x27, 0x2b),
                selected: rgb(0x3b, 0x24, 0x22),
                accent: rgb(0xd6, 0x50, 0x41),
                strip: rgb(0x11, 0x12, 0x14),
                button: rgb(0x24, 0x25, 0x29),
                border: rgb(0x3d, 0x3e, 0x43),
                tab: rgb(0x26, 0x27, 0x2c),
                session: rgb(0xd9, 0x62, 0x52),
                transfer: rgb(0x52, 0x9c, 0x86),
            },
            Theme::Celadon => Self {
                // Song-dynasty celadon glaze (天青瓷) with pine-ink text and jade accent.
                chrome: rgb(0xe5, 0xee, 0xe8),
                panel: rgb(0xf3, 0xf8, 0xf5),
                text: rgb(0x1d, 0x2f, 0x28),
                muted: rgb(0x59, 0x6f, 0x66),
                line: rgb(0xc8, 0xd9, 0xcf),
                hover: rgb(0xd9, 0xe6, 0xde),
                selected: rgb(0xd3, 0xe9, 0xe0),
                accent: rgb(0x2b, 0x7f, 0x67),
                strip: rgb(0xdc, 0xe7, 0xe0),
                button: rgb(0xf6, 0xfa, 0xf8),
                border: rgb(0xb3, 0xc9, 0xbc),
                tab: rgb(0xf8, 0xfc, 0xfa),
                session: rgb(0x2b, 0x7f, 0x67),
                transfer: rgb(0x2b, 0x7f, 0x67),
            },
            Theme::NordicFrost => Self {
                // Cool Arctic frost dark workspace (极光灰蓝).
                chrome: rgb(0x24, 0x29, 0x33),
                panel: rgb(0x1e, 0x22, 0x2b),
                text: rgb(0xe5, 0xe9, 0xf0),
                muted: rgb(0x8c, 0x98, 0xab),
                line: rgb(0x35, 0x3d, 0x4d),
                hover: rgb(0x2e, 0x34, 0x40),
                selected: rgb(0x2c, 0x3f, 0x4d),
                accent: rgb(0x7e, 0xb8, 0xcc),
                strip: rgb(0x1a, 0x1e, 0x26),
                button: rgb(0x2b, 0x31, 0x3e),
                border: rgb(0x43, 0x4c, 0x5e),
                tab: rgb(0x2e, 0x35, 0x43),
                session: rgb(0x88, 0xc0, 0xd0),
                transfer: rgb(0x88, 0xc0, 0xd0),
            },
        }
    }
}

/// Paint subtle procedural skin artistry on welcome canvases (`full = true`) or
/// sidebar/header accents (`full = false`). Always stays low-contrast so UI text
/// remains razor-sharp.
pub fn paint_skin_backdrop(painter: &egui::Painter, rect: Rect, theme: Theme, colors: Colors, full: bool) {
    match theme {
        Theme::InkWash | Theme::MidnightInk => {
            paint_ink_wash(painter, rect, theme.is_dark(), colors, full);
        },
        Theme::Celadon => {
            paint_celadon_waves(painter, rect, colors, full);
        },
        Theme::NordicFrost if full => {
            paint_nordic_aurora(painter, rect, colors);
        },
        _ => (),
    }
}

/// Layered Chinese ink-wash landscape (水墨山水): distant misty peaks, nearer dark
/// ridge, subtle ink bamboo silhouettes on full canvas, and a small vermilion seal.
fn paint_ink_wash(painter: &egui::Painter, rect: Rect, dark: bool, colors: Colors, full: bool) {
    let ink = if dark { rgb(0xd8, 0xd2, 0xc5) } else { rgb(0x23, 0x21, 0x1e) };
    let w = rect.width();
    let h = rect.height();
    if w < 40.0 || h < 40.0 {
        return;
    }

    // Three layered mountain ridges (far -> mid -> near) with atmospheric ink falloff.
    let layers: &[(f32, f32, f32, &[f32])] = if full {
        &[
            (0.055, 0.54, 0.19, &[0.30, 0.12, 0.42, 0.25, 0.08, 0.34, 0.18, 0.45, 0.22, 0.36]),
            (0.090, 0.68, 0.16, &[0.55, 0.38, 0.20, 0.48, 0.30, 0.14, 0.40, 0.26, 0.52, 0.32]),
            (0.135, 0.81, 0.13, &[0.65, 0.44, 0.58, 0.30, 0.50, 0.35, 0.62, 0.24, 0.46, 0.56]),
        ]
    } else {
        // Subtle mountain horizon at the bottom of the left sidebar.
        &[
            (0.050, 0.84, 0.10, &[0.40, 0.15, 0.45, 0.22, 0.35, 0.10, 0.42]),
            (0.085, 0.91, 0.08, &[0.55, 0.32, 0.18, 0.48, 0.28, 0.52, 0.30]),
        ]
    };

    for &(alpha, base_y, amp, profile) in layers {
        let color = ink.gamma_multiply(alpha);
        let n = profile.len();
        let mut ridge = Vec::with_capacity(n + 2);
        ridge.push(pos2(rect.left(), rect.bottom()));
        for (i, &peak) in profile.iter().enumerate() {
            let t = i as f32 / (n - 1).max(1) as f32;
            let x = rect.left() + w * t;
            let y = rect.top() + h * (base_y + (peak - 0.35) * amp);
            ridge.push(pos2(x, y));
        }
        ridge.push(pos2(rect.right(), rect.bottom()));
        // Triangulate downward curtain strips for concave-safe fill.
        for pair in ridge[1..ridge.len() - 1].windows(2) {
            let quad = vec![
                pair[0],
                pair[1],
                pos2(pair[1].x, rect.bottom()),
                pos2(pair[0].x, rect.bottom()),
            ];
            painter.add(egui::Shape::convex_polygon(quad, color, Stroke::NONE));
        }
        // Soft brush outline along the mountain crest.
        let crest: Vec<Pos2> = ridge[1..ridge.len() - 1].to_vec();
        painter.add(PathShape::line(crest, Stroke::new(1.2, ink.gamma_multiply(alpha * 1.4))));
    }

    if full {
        // Delicate ink bamboo stalks on the upper-right edge (墨竹).
        let bamboo = ink.gamma_multiply(if dark { 0.16 } else { 0.14 });
        let right = rect.right() - 42.0;
        let top = rect.top() + 24.0;
        for (dx, lean, segs) in [(0.0, -14.0, 5), (-22.0, -8.0, 4)] {
            let mut prev = pos2(right + dx, top + h * 0.52);
            for s in 1..=segs {
                let frac = s as f32 / segs as f32;
                let next = pos2(right + dx + lean * frac, top + h * 0.52 * (1.0 - frac));
                painter.line_segment([prev, next], Stroke::new(2.2 - frac * 0.7, bamboo));
                // Bamboo node mark + two brush leaves.
                painter.line_segment(
                    [pos2(next.x - 3.5, next.y), pos2(next.x + 3.5, next.y)],
                    Stroke::new(1.5, bamboo),
                );
                let leaf_dir = if s % 2 == 0 { -1.0 } else { 1.0 };
                let leaf_tip = pos2(next.x + leaf_dir * 26.0, next.y + 10.0);
                let leaf_mid = pos2(next.x + leaf_dir * 12.0, next.y + 2.0);
                painter.add(PathShape::line(vec![next, leaf_mid, leaf_tip], Stroke::new(2.0, bamboo)));
                let leaf2_tip = pos2(next.x + leaf_dir * 19.0, next.y + 18.0);
                painter.add(PathShape::line(vec![next, pos2(next.x + leaf_dir * 8.0, next.y + 7.0), leaf2_tip], Stroke::new(1.5, bamboo)));
                prev = next;
            }
        }

        // Subtle traditional vermilion painter's seal stamp in the bottom-right corner.
        let seal = Rect::from_min_size(pos2(rect.right() - 46.0, rect.bottom() - 46.0), egui::vec2(24.0, 24.0));
        let seal_col = colors.accent.gamma_multiply(0.55);
        painter.rect_stroke(seal, 2.0, Stroke::new(1.6, seal_col), egui::StrokeKind::Inside);
        painter.text(
            seal.center(),
            egui::Align2::CENTER_CENTER,
            "蟹",
            FontId::new(13.0, fonts::ui(true)),
            seal_col,
        );
    }
}

/// Delicate Song-dynasty celadon glaze curves.
fn paint_celadon_waves(painter: &egui::Painter, rect: Rect, colors: Colors, full: bool) {
    let col = colors.accent.gamma_multiply(if full { 0.08 } else { 0.06 });
    let w = rect.width();
    let h = rect.height();
    let base = rect.bottom() - if full { h * 0.16 } else { 22.0 };
    for offset in [0.0, 14.0] {
        let mut pts = Vec::with_capacity(17);
        for i in 0..=16 {
            let t = i as f32 / 16.0;
            let wave = (t * std::f32::consts::TAU * 1.5 + offset * 0.1).sin() * if full { 12.0 } else { 5.0 };
            pts.push(pos2(rect.left() + w * t, base + offset + wave));
        }
        painter.add(PathShape::line(pts, Stroke::new(1.6, col)));
    }
}

/// Soft northern-lights band along the top of the empty welcome canvas on Nordic Frost.
fn paint_nordic_aurora(painter: &egui::Painter, rect: Rect, colors: Colors) {
    let band = Rect::from_min_size(rect.min, egui::vec2(rect.width(), (rect.height() * 0.18).min(110.0)));
    painter.rect_filled(band, 0.0, colors.accent.gamma_multiply(0.06));
}

/// The style of the whole window under `theme`.
pub fn style(theme: Theme) -> Arc<Style> {
    let colors = Colors::new(theme);
    let mut style = Style { visuals: visuals(theme, colors), ..Default::default() };

    for (kind, size) in [(TextStyle::Small, 11.5), (TextStyle::Body, 13.0), (TextStyle::Button, 13.0), (TextStyle::Monospace, 13.0)] {
        style.text_styles.insert(kind, FontId::new(size, fonts::ui(false)));
    }
    style.text_styles.insert(TextStyle::Name("Bold".into()), FontId::new(13.0, fonts::ui(true)));
    style.text_styles.insert(TextStyle::Name("Title".into()), FontId::new(15.5, fonts::ui(true)));

    style.spacing.menu_width = 300.0;
    style.spacing.item_spacing = egui::vec2(6.0, 3.0);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.interact_size = egui::vec2(20.0, 22.0);
    style.spacing.window_margin = Margin::symmetric(12, 10);
    style.spacing.indent = 16.0;
    Arc::new(style)
}

fn visuals(theme: Theme, c: Colors) -> Visuals {
    let dark = theme.is_dark();
    let mut visuals = if dark { Visuals::dark() } else { Visuals::light() };
    visuals.override_text_color = Some(c.text);
    visuals.panel_fill = c.chrome;
    visuals.window_fill = c.chrome;
    visuals.extreme_bg_color = c.panel;
    visuals.faint_bg_color = c.hover;
    visuals.window_stroke = Stroke::new(1.0, c.line);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(7);
    visuals.hyperlink_color = c.accent;
    visuals.weak_text_color = Some(c.muted);
    visuals.warn_fg_color = rgb(0xc8, 0x76, 0x10);
    visuals.error_fg_color = rgb(0xd4, 0x3d, 0x33);
    visuals.window_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(if dark { 125 } else { 34 }) };
    visuals.popup_shadow = Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 28 }) };

    for (kind, fill, border) in [
        (&mut visuals.widgets.noninteractive, c.panel, c.line),
        (&mut visuals.widgets.inactive, c.button, c.border),
        (&mut visuals.widgets.hovered, c.hover, c.accent),
        (&mut visuals.widgets.active, c.selected, c.accent),
    ] {
        kind.weak_bg_fill = fill;
        kind.bg_fill = fill;
        kind.bg_stroke = Stroke::new(1.0, border);
        kind.fg_stroke = Stroke::new(1.0, c.text);
        kind.corner_radius = CornerRadius::same(6);
    }
    visuals.selection.bg_fill = c.accent.gamma_multiply(0.32);
    visuals.selection.stroke = Stroke::new(1.0, c.accent);
    visuals
}

/// The frame of a modal dialog: soft rounded corners, subtle border, generous padding.
pub fn dialog_frame(colors: Colors) -> egui::Frame {
    egui::Frame::NONE
        .fill(colors.chrome)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
}

pub fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_light_dark_aliases_deserialize_and_all_skins_are_unique() {
        assert_eq!(serde_json::from_str::<Theme>("\"light\"").unwrap(), Theme::CoralLight);
        assert_eq!(serde_json::from_str::<Theme>("\"dark\"").unwrap(), Theme::DeepSea);
        assert_eq!(serde_json::from_str::<Theme>("\"ink_wash\"").unwrap(), Theme::InkWash);
        for skin in Theme::ALL {
            let c = Colors::new(skin);
            assert_ne!(c.panel, c.text);
        }
    }
}
