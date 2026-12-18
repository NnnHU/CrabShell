//! Built-in terminal colour schemes: ANSI 16-colour palettes plus foreground,
//! background and cursor colours.

use alacritty_terminal::vte::ansi::NamedColor;

use crate::terminal::Rgb;

/// The colors a terminal starts with, before any program changes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub fg: Rgb,
    pub bg: Rgb,
    pub cursor: Rgb,
    /// Colors 0 (black) to 15 (bright white).
    pub ansi: [Rgb; 16],
}

/// Names of the built-in colour schemes offered in Options.
pub const SCHEMES: &[&str] = &[
    "CrabShell Deep Sea",
    "Ink Wash Paper",
    "Pine Ink Dark",
    "One Dark",
    "Dracula",
    "Nord",
    "Solarized Dark",
    "Paper Light",
];

impl Default for Palette {
    /// CrabShell's signature deep-sea slate with coral cursor.
    fn default() -> Self {
        Self::scheme("CrabShell Deep Sea")
    }
}

impl Palette {
    /// Look up one of the built-in schemes by name, defaulting to `CrabShell Deep Sea`.
    #[must_use]
    pub fn scheme(name: &str) -> Self {
        match name {
            "Ink Wash Paper" => Self {
                // Warm rice paper (宣纸) + sumi charcoal ink + vermilion seal cursor + mineral pigments.
                fg: Rgb::new(0x26, 0x23, 0x20),
                bg: Rgb::new(0xf5, 0xf0, 0xe6),
                cursor: Rgb::new(0xb8, 0x3b, 0x2e),
                ansi: [
                    Rgb::new(0x26, 0x23, 0x20), Rgb::new(0xb8, 0x3b, 0x2e), Rgb::new(0x2f, 0x6f, 0x57), Rgb::new(0x9a, 0x6b, 0x24),
                    Rgb::new(0x2c, 0x55, 0x7a), Rgb::new(0x7a, 0x45, 0x6c), Rgb::new(0x2d, 0x73, 0x78), Rgb::new(0x7c, 0x74, 0x69),
                    Rgb::new(0x5c, 0x56, 0x4e), Rgb::new(0xcf, 0x49, 0x3a), Rgb::new(0x3e, 0x85, 0x6a), Rgb::new(0xb2, 0x7e, 0x2b),
                    Rgb::new(0x3b, 0x6d, 0x99), Rgb::new(0x91, 0x55, 0x82), Rgb::new(0x3b, 0x8a, 0x90), Rgb::new(0x9a, 0x91, 0x84),
                ],
            },
            "Pine Ink Dark" => Self {
                // Deep pine-soot ink (松烟夜墨) + parchment mist text + cinnabar cursor.
                fg: Rgb::new(0xde, 0xd8, 0xcc),
                bg: Rgb::new(0x18, 0x19, 0x1c),
                cursor: Rgb::new(0xd9, 0x53, 0x44),
                ansi: [
                    Rgb::new(0x23, 0x25, 0x29), Rgb::new(0xd9, 0x58, 0x4a), Rgb::new(0x6d, 0xb0, 0x8e), Rgb::new(0xd9, 0xad, 0x5b),
                    Rgb::new(0x6c, 0x9a, 0xc2), Rgb::new(0xb8, 0x82, 0xab), Rgb::new(0x62, 0xb0, 0xb3), Rgb::new(0xde, 0xd8, 0xcc),
                    Rgb::new(0x66, 0x64, 0x5f), Rgb::new(0xeb, 0x70, 0x62), Rgb::new(0x86, 0xc9, 0xa7), Rgb::new(0xeb, 0xc4, 0x75),
                    Rgb::new(0x87, 0xb4, 0xd9), Rgb::new(0xcf, 0x9c, 0xc2), Rgb::new(0x7c, 0xc9, 0xcc), Rgb::new(0xf2, 0xed, 0xe4),
                ],
            },
            "One Dark" => Self {
                fg: Rgb::new(0xab, 0xb2, 0xbf),
                bg: Rgb::new(0x28, 0x2c, 0x34),
                cursor: Rgb::new(0x52, 0x8b, 0xff),
                ansi: [
                    Rgb::new(0x28, 0x2c, 0x34), Rgb::new(0xe0, 0x6c, 0x75), Rgb::new(0x98, 0xc3, 0x79), Rgb::new(0xe5, 0xc0, 0x7b),
                    Rgb::new(0x61, 0xaf, 0xef), Rgb::new(0xc6, 0x78, 0xdd), Rgb::new(0x56, 0xb6, 0xc2), Rgb::new(0xdc, 0xdf, 0xe4),
                    Rgb::new(0x5c, 0x63, 0x70), Rgb::new(0xe0, 0x6c, 0x75), Rgb::new(0x98, 0xc3, 0x79), Rgb::new(0xe5, 0xc0, 0x7b),
                    Rgb::new(0x61, 0xaf, 0xef), Rgb::new(0xc6, 0x78, 0xdd), Rgb::new(0x56, 0xb6, 0xc2), Rgb::new(0xff, 0xff, 0xff),
                ],
            },
            "Dracula" => Self {
                fg: Rgb::new(0xf8, 0xf8, 0xf2),
                bg: Rgb::new(0x28, 0x2a, 0x36),
                cursor: Rgb::new(0xf8, 0xf8, 0xf2),
                ansi: [
                    Rgb::new(0x21, 0x22, 0x2c), Rgb::new(0xff, 0x55, 0x55), Rgb::new(0x50, 0xfa, 0x7b), Rgb::new(0xf1, 0xfa, 0x8c),
                    Rgb::new(0xbd, 0x93, 0xf9), Rgb::new(0xff, 0x79, 0xc6), Rgb::new(0x8b, 0xe9, 0xfd), Rgb::new(0xf8, 0xf8, 0xf2),
                    Rgb::new(0x62, 0x72, 0xa4), Rgb::new(0xff, 0x6e, 0x6e), Rgb::new(0x69, 0xff, 0x94), Rgb::new(0xff, 0xff, 0xa5),
                    Rgb::new(0xd6, 0xac, 0xff), Rgb::new(0xff, 0x92, 0xdf), Rgb::new(0xa4, 0xff, 0xff), Rgb::new(0xff, 0xff, 0xff),
                ],
            },
            "Nord" => Self {
                fg: Rgb::new(0xd8, 0xde, 0xe9),
                bg: Rgb::new(0x2e, 0x34, 0x40),
                cursor: Rgb::new(0x88, 0xc0, 0xd0),
                ansi: [
                    Rgb::new(0x3b, 0x42, 0x52), Rgb::new(0xbf, 0x61, 0x6a), Rgb::new(0xa3, 0xbe, 0x8c), Rgb::new(0xeb, 0xcb, 0x8b),
                    Rgb::new(0x81, 0xa1, 0xc1), Rgb::new(0xb4, 0x8e, 0xad), Rgb::new(0x88, 0xc0, 0xd0), Rgb::new(0xe5, 0xe9, 0xf0),
                    Rgb::new(0x4c, 0x56, 0x6a), Rgb::new(0xbf, 0x61, 0x6a), Rgb::new(0xa3, 0xbe, 0x8c), Rgb::new(0xeb, 0xcb, 0x8b),
                    Rgb::new(0x81, 0xa1, 0xc1), Rgb::new(0xb4, 0x8e, 0xad), Rgb::new(0x8f, 0xbc, 0xbb), Rgb::new(0xec, 0xef, 0xf4),
                ],
            },
            "Solarized Dark" => Self {
                fg: Rgb::new(0x83, 0x94, 0x96),
                bg: Rgb::new(0x00, 0x2b, 0x36),
                cursor: Rgb::new(0x93, 0xa1, 0xa1),
                ansi: [
                    Rgb::new(0x07, 0x36, 0x42), Rgb::new(0xdc, 0x32, 0x2f), Rgb::new(0x85, 0x99, 0x00), Rgb::new(0xb5, 0x89, 0x00),
                    Rgb::new(0x26, 0x8b, 0xd2), Rgb::new(0xd3, 0x36, 0x82), Rgb::new(0x2a, 0xa1, 0x98), Rgb::new(0xee, 0xe8, 0xd5),
                    Rgb::new(0x00, 0x2b, 0x36), Rgb::new(0xcb, 0x4b, 0x16), Rgb::new(0x58, 0x6e, 0x75), Rgb::new(0x65, 0x7b, 0x83),
                    Rgb::new(0x83, 0x94, 0x96), Rgb::new(0x6c, 0x71, 0xc4), Rgb::new(0x93, 0xa1, 0xa1), Rgb::new(0xfd, 0xf6, 0xe3),
                ],
            },
            "Paper Light" => Self {
                fg: Rgb::new(0x24, 0x29, 0x2f),
                bg: Rgb::new(0xfa, 0xfb, 0xfc),
                cursor: Rgb::new(0xe0, 0x5a, 0x3a),
                ansi: [
                    Rgb::new(0x24, 0x29, 0x2f), Rgb::new(0xcf, 0x22, 0x2e), Rgb::new(0x11, 0x63, 0x29), Rgb::new(0x9a, 0x67, 0x00),
                    Rgb::new(0x09, 0x69, 0xda), Rgb::new(0x82, 0x50, 0xdf), Rgb::new(0x1b, 0x7c, 0x83), Rgb::new(0x6e, 0x77, 0x81),
                    Rgb::new(0x57, 0x60, 0x6a), Rgb::new(0xa4, 0x0e, 0x26), Rgb::new(0x1a, 0x7f, 0x37), Rgb::new(0xbf, 0x87, 0x00),
                    Rgb::new(0x21, 0x8b, 0xff), Rgb::new(0xa4, 0x75, 0xf9), Rgb::new(0x31, 0x92, 0xaa), Rgb::new(0x8c, 0x95, 0x9f),
                ],
            },
            _ => Self {
                fg: Rgb::new(0xd6, 0xde, 0xe8),
                bg: Rgb::new(0x16, 0x1d, 0x26),
                cursor: Rgb::new(0xf0, 0x72, 0x4e),
                ansi: [
                    Rgb::new(0x1d, 0x26, 0x33), Rgb::new(0xf0, 0x60, 0x58), Rgb::new(0x58, 0xc7, 0x8c), Rgb::new(0xec, 0xb9, 0x62),
                    Rgb::new(0x5a, 0xa9, 0xfa), Rgb::new(0xc7, 0x80, 0xe8), Rgb::new(0x46, 0xc4, 0xc8), Rgb::new(0xd6, 0xde, 0xe8),
                    Rgb::new(0x56, 0x66, 0x7a), Rgb::new(0xff, 0x7b, 0x72), Rgb::new(0x74, 0xda, 0xa2), Rgb::new(0xf5, 0xcf, 0x7a),
                    Rgb::new(0x79, 0xc0, 0xff), Rgb::new(0xd8, 0x9c, 0xf2), Rgb::new(0x68, 0xd8, 0xdc), Rgb::new(0xf4, 0xf7, 0xfa),
                ],
            },
        }
    }

    /// The color of an indexed slot: 16 named colors, a 6x6x6 color cube,
    /// then a gray ramp.
    #[must_use]
    pub fn indexed(&self, index: usize) -> Option<Rgb> {
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

        Some(match index {
            0..16 => self.ansi[index],
            16..232 => {
                let i = index - 16;
                Rgb::new(LEVELS[i / 36], LEVELS[i / 6 % 6], LEVELS[i % 6])
            },
            232..256 => {
                let level = 8 + 10 * (index - 232) as u8;
                Rgb::new(level, level, level)
            },
            _ => return None,
        })
    }

    /// The color a named slot falls back to when the program has not changed it.
    pub(super) fn named(&self, named: NamedColor) -> Rgb {
        match named {
            NamedColor::Foreground | NamedColor::BrightForeground => self.fg,
            NamedColor::Background => self.bg,
            NamedColor::Cursor => self.cursor,
            NamedColor::DimForeground => dim(self.fg),
            named => {
                let index = named as usize;
                match self.indexed(index) {
                    Some(color) => color,
                    None if index >= NamedColor::DimBlack as usize => {
                        dim(self.ansi[index - NamedColor::DimBlack as usize])
                    },
                    None => self.fg,
                }
            },
        }
    }
}

fn dim(color: Rgb) -> Rgb {
    Rgb::new(color.0 / 2, color.1 / 2, color.2 / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_named_schemes_are_distinct_and_valid() {
        let palettes: Vec<Palette> = SCHEMES.iter().map(|name| Palette::scheme(name)).collect();
        assert_eq!(palettes.len(), 8);
        assert_eq!(Palette::default(), Palette::scheme("CrabShell Deep Sea"));
        assert_eq!(Palette::scheme("Unknown Scheme"), Palette::default());
        for i in 0..palettes.len() {
            for j in (i + 1)..palettes.len() {
                assert_ne!(palettes[i], palettes[j], "schemes {} and {} collide", SCHEMES[i], SCHEMES[j]);
            }
        }
    }
}
