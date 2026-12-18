//! The fonts: a monospace family that is embedded, and system fonts for what it lacks.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use eframe::egui::epaint::text::{FallbackRequest, FontInsert, FontProvider};
use eframe::egui::{FontData, FontDefinitions, FontFamily};
use egui_system_font_provider::SystemFontProvider;
use memmap2::Mmap;

/// A font of the embedded monospace family, JetBrains Mono.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl Style {
    pub fn new(bold: bool, italic: bool) -> Self {
        match (bold, italic) {
            (false, false) => Self::Regular,
            (true, false) => Self::Bold,
            (false, true) => Self::Italic,
            (true, true) => Self::BoldItalic,
        }
    }

    /// The family that sets text in this style.
    pub fn family(self) -> FontFamily {
        FontFamily::Name(self.name().into())
    }

    fn name(self) -> &'static str {
        match self {
            Self::Regular => "JetBrains Mono",
            Self::Bold => "JetBrains Mono Bold",
            Self::Italic => "JetBrains Mono Italic",
            Self::BoldItalic => "JetBrains Mono Bold Italic",
        }
    }

    fn data(self) -> &'static [u8] {
        match self {
            Self::Regular => include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
            Self::Bold => include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"),
            Self::Italic => include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf"),
            Self::BoldItalic => include_bytes!("../assets/fonts/JetBrainsMono-BoldItalic.ttf"),
        }
    }
}

const STYLES: [Style; 4] = [Style::Regular, Style::Bold, Style::Italic, Style::BoldItalic];

/// The fonts that are always there: one family per [`Style`]. Everything else
/// comes from the system; see [`Fallbacks`].
pub fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    for style in STYLES {
        fonts.font_data.insert(style.name().to_owned(), Arc::new(FontData::from_static(style.data())));
        fonts.families.insert(style.family(), vec![style.name().to_owned()]);
    }
    // The interface is set in the system's own font, as the other windows are.
    // Where the system keeps none, the embedded one sets it.
    let mut interface = vec![Style::Regular.name().to_owned()];
    for (bold, name) in [(false, UI), (true, UI_BOLD)] {
        let family = FontFamily::Name(name.into());
        if let Some(font) = load(Kind::Ui(bold)) {
            fonts.font_data.insert(name.to_owned(), Arc::new(font.data));
            fonts.families.insert(family, vec![name.to_owned()]);
            if !bold {
                interface.insert(0, name.to_owned());
            }
        } else {
            // Without a bold file the regular one stands in for it.
            fonts.families.insert(family, if bold && fonts.font_data.contains_key(UI) { vec![UI.to_owned()] } else { interface.clone() });
        }
    }
    fonts.families.insert(FontFamily::Proportional, interface);
    fonts.families.insert(FontFamily::Monospace, vec![Style::Regular.name().to_owned()]);
    fonts
}

/// The family the interface is set in.
pub fn ui(bold: bool) -> FontFamily {
    FontFamily::Name(if bold { UI_BOLD } else { UI }.into())
}

/// The names of the system's font for the interface in egui's tables.
const UI: &str = "system ui";
const UI_BOLD: &str = "system ui bold";

/// Where a character comes from that no installed font has, asked in this order:
/// the usual places first, then the system's own search.
pub fn providers() -> Vec<Arc<dyn FontProvider>> {
    let system = Arc::new(SystemFontProvider::new());
    // The system's first search reads the tables of nearly every installed font, which
    // takes a moment. Started now, while the window is still being opened, it is over
    // before the first character of a script without a usual place would hold up a frame.
    // U+0378 is not a character, so the search has to look everywhere.
    let _ = thread::spawn({
        let system = Arc::clone(&system);
        move || system.font_for(&FallbackRequest { cluster: "\u{378}", family: &FontFamily::Monospace })
    });
    vec![Arc::new(Fallbacks::load()), system]
}

/// What a system font is needed for.
#[derive(Clone, Copy)]
enum Kind {
    /// The ideographs of Chinese, Japanese and Korean, and the kana and hangul
    /// that are set with them.
    Han,
    Emoji,
    /// The font of the interface, in its bold weight or the regular one.
    Ui(bool),
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Han => "system han",
            Self::Emoji => "system emoji",
            Self::Ui(bold) => if bold { UI_BOLD } else { UI },
        }
    }
}

/// A system font for one [`Kind`]: its file, mapped into memory rather than read.
struct Font {
    data: FontData,
}

/// System fonts for the characters the embedded family lacks, each taken from
/// where its system usually keeps it.
///
/// Having the system search its fonts is what makes an application stall the
/// first time it shows one of these characters. Looking in the usual places is
/// instant, and when that fails [`Fallbacks`] says nothing, so that whatever
/// provider comes next gets asked.
pub struct Fallbacks {
    han: Option<Font>,
    emoji: Option<Font>,
}

impl Fallbacks {
    pub fn load() -> Self {
        Self { han: load(Kind::Han), emoji: load(Kind::Emoji) }
    }
}

impl FontProvider for Fallbacks {
    fn font_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
        let kind = match request.cluster.chars().next()? {
            '\u{2600}'..='\u{27BF}' | '\u{2B00}'..='\u{2BFF}' | '\u{1F000}'..='\u{1FAFF}' => Kind::Emoji,
            '\u{2E80}'..='\u{9FFF}'
            | '\u{AC00}'..='\u{D7AF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FE30}'..='\u{FE4F}'
            | '\u{FF00}'..='\u{FFEF}'
            | '\u{20000}'..='\u{3FFFF}' => Kind::Han,
            _ => return None,
        };
        let font = match kind {
            Kind::Han => self.han.as_ref()?,
            Kind::Emoji => self.emoji.as_ref()?,
            // The interface font is in the definitions, not asked for by the fallback.
            Kind::Ui(_) => return None,
        };
        // egui takes the font only if it draws the character, and keeps it by this name.
        Some(FontInsert { name: kind.name().to_owned(), data: font.data.clone(), families: Vec::new() })
    }
}

/// A font file, and which face of it to use; files with several start counting at zero.
type Source = (PathBuf, u32);

/// The files of `kind` under `dir`, best first.
fn in_dir(dir: &str, files: &[(&str, u32)]) -> Vec<Source> {
    files.iter().map(|(file, face)| (PathBuf::from(dir).join(file), *face)).collect()
}

/// The first of the `kind`'s sources that is there, mapped into memory.
fn load(kind: Kind) -> Option<Font> {
    let (path, face) = sources(kind).into_iter().find(|(path, _)| path.is_file())?;
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: a font file is replaced when it is updated, never rewritten in place, so it
    // does not change while it is mapped.
    // A file that is there but is no font is left for egui to refuse, and the next provider.
    let map = unsafe { Mmap::map(&file) }.ok()?;
    Some(Font { data: FontData::from_blob(Arc::new(map), face) })
}

/// Where the interface font usually is on Linux: a distribution has one of these,
/// as a regular and a bold file in the same folder.
#[cfg(target_os = "linux")]
fn ui_sources() -> Vec<(PathBuf, PathBuf)> {
    const FOLDERS: [(&str, &str, &str); 7] = [
        ("/usr/share/fonts/truetype/noto", "NotoSans-Regular.ttf", "NotoSans-Bold.ttf"),
        ("/usr/share/fonts/noto", "NotoSans-Regular.ttf", "NotoSans-Bold.ttf"),
        ("/usr/share/fonts/truetype/ubuntu", "Ubuntu-R.ttf", "Ubuntu-B.ttf"),
        ("/usr/share/fonts/cantarell", "Cantarell-Regular.otf", "Cantarell-Bold.otf"),
        ("/usr/share/fonts/opentype/cantarell", "Cantarell-Regular.otf", "Cantarell-Bold.otf"),
        ("/usr/share/fonts/truetype/dejavu", "DejaVuSans.ttf", "DejaVuSans-Bold.ttf"),
        ("/usr/share/fonts/truetype/liberation", "LiberationSans-Regular.ttf", "LiberationSans-Bold.ttf"),
    ];
    FOLDERS.iter().map(|(folder, regular, bold)| (PathBuf::from(folder).join(regular), PathBuf::from(folder).join(bold))).collect()
}

/// Where each kind of font usually is, best first.
#[cfg(target_os = "linux")]
fn sources(kind: Kind) -> Vec<Source> {
    match kind {
        Kind::Ui(bold) => ui_sources().into_iter().map(|(regular, heavy)| if bold { heavy } else { regular }).map(|path| (path, 0)).collect(),
        Kind::Han => in_dir("", &[
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", noto_face()),
            ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", noto_face()),
            ("/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc", noto_face()),
            ("/usr/share/fonts/google-noto-cjk/NotoSansCJKsc-Regular.otf", 0),
            ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
            ("/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc", 0),
            ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
            ("/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf", 0),
            ("/usr/share/fonts/truetype/droid/DroidSansFallback.ttf", 0),
        ]),
        Kind::Emoji => in_dir("", &[
            ("/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf", 0),
            ("/usr/share/fonts/truetype/noto-color-emoji/NotoColorEmoji.ttf", 0),
            ("/usr/share/fonts/google-noto/NotoColorEmoji.ttf", 0),
            ("/usr/share/fonts/noto-color-emoji/NotoColorEmoji.ttf", 0),
        ]),
    }
}

/// The face of the Noto CJK font collections for the user's language.
///
/// A collection has one face per East Asian language, in a fixed order: Japanese,
/// Korean, Simplified Chinese, Traditional Chinese and Hong Kong; then the same
/// five with a monospaced Latin, which is what a terminal wants.
#[cfg(target_os = "linux")]
fn noto_face() -> u32 {
    match east_asian_language().as_deref() {
        Some("ja") => 5,
        Some("ko") => 6,
        Some("zh") if reads_traditional() => 8,
        _ => 7,
    }
}

#[cfg(windows)]
fn sources(kind: Kind) -> Vec<Source> {
    let fonts = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    if let Kind::Ui(bold) = kind {
        let name = |bold| if bold { ["segoeuib.ttf", "segoeui.ttf", "tahomabd.ttf"] } else { ["segoeui.ttf", "segoeuib.ttf", "tahoma.ttf"] };
        return name(bold).iter().map(|file| (fonts.join(file), 0)).collect();
    }
    let files: &[(&str, u32)] = match kind {
        Kind::Emoji => &[("seguiemj.ttf", 0)],
        Kind::Han => match east_asian_language().as_deref() {
            Some("ja") => &[("YuGothM.ttc", 0), ("meiryo.ttc", 0), ("msgothic.ttc", 0), ("msyh.ttc", 0)],
            Some("ko") => &[("malgun.ttf", 0), ("msyh.ttc", 0), ("simsun.ttc", 0)],
            Some("zh") if reads_traditional() => &[("msjh.ttc", 0), ("msyh.ttc", 0), ("simsun.ttc", 0)],
            _ => &[("msyh.ttc", 0), ("simsun.ttc", 0), ("msjh.ttc", 0)],
        },
        Kind::Ui(_) => unreachable!("handled above"),
    };
    in_dir(&fonts.to_string_lossy(), files)
}

#[cfg(target_os = "macos")]
fn sources(kind: Kind) -> Vec<Source> {
    if let Kind::Ui(bold) = kind {
        // The system font is one file of many faces, whose order Apple does not
        // promise; these are plain files with known names.
        return in_dir("/System/Library/Fonts/Supplemental", &[(if bold { "Arial Bold.ttf" } else { "Arial.ttf" }, 0)]);
    }
    match kind {
        Kind::Emoji => in_dir("", &[("/System/Library/Fonts/Apple Color Emoji.ttc", 0)]),
        Kind::Han => match east_asian_language().as_deref() {
            Some("ja") => in_dir("", &[
                ("/System/Library/Fonts/Hiragino Sans.ttc", 0),
                ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
            ]),
            Some("ko") => in_dir("", &[
                ("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0),
                ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
            ]),
            _ => in_dir("", &[
                ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
                ("/System/Library/Fonts/Supplemental/Songti.ttc", 0),
                ("/Library/Fonts/Arial Unicode.ttf", 0),
            ]),
        },
        Kind::Ui(_) => unreachable!("handled above"),
    }
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn sources(kind: Kind) -> Vec<Source> {
    let _ = kind;
    Vec::new()
}

#[cfg(not(target_os = "linux"))]
fn ui_sources() -> Vec<(PathBuf, PathBuf)> {
    Vec::new()
}

/// The East Asian language the user reads first, as `ja`, `ko` or `zh`.
fn east_asian_language() -> Option<String> {
    sys_locale::get_locales()
        .filter_map(|locale| locale.split(['-', '_']).next().map(str::to_lowercase))
        .find(|language| matches!(language.as_str(), "ja" | "ko" | "zh"))
}

/// Whether the user reads traditional rather than simplified Chinese, as in Taiwan and Hong Kong.
fn reads_traditional() -> bool {
    sys_locale::get_locales()
        .find(|locale| locale.starts_with("zh"))
        .is_some_and(|locale| ["hant", "tw", "hk", "mo"].iter().any(|part| locale.to_lowercase().contains(part)))
}
