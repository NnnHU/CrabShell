//! What the user chose for the whole window, kept from one run to the next.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;
use crate::theme::Theme;

/// A button under a terminal that sends `text` when it is clicked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub label: String,
    pub text: String,
}

/// A keyword highlight rule applied to terminal output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighlightRule {
    pub pattern: String,
    /// RGB hex colour such as `#F0724E`.
    pub color: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

fn default_window_size() -> [f32; 2] {
    [1180.0, 760.0]
}

fn default_dock_open() -> String {
    "sessions".to_owned()
}

fn default_scheme() -> String {
    "CrabShell Deep Sea".to_owned()
}

fn default_cursor() -> String {
    "block".to_owned()
}

pub fn default_highlights() -> Vec<HighlightRule> {
    vec![
        HighlightRule { pattern: "ERROR|FATAL|CRITICAL|FAIL(?:ED)?".into(), color: "#F06050".into(), enabled: true },
        HighlightRule { pattern: "WARN(?:ING)?".into(), color: "#E8B04B".into(), enabled: true },
        HighlightRule { pattern: "\\b(?:OK|SUCCESS|PASS(?:ED)?)\\b".into(), color: "#4CC38A".into(), enabled: true },
        HighlightRule { pattern: "\\b\\d{1,3}(?:\\.\\d{1,3}){3}\\b".into(), color: "#5EC2E6".into(), enabled: false },
    ]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// UI display language (`auto` follows OS locale).
    #[serde(default)]
    pub language: Lang,
    /// The size the text of a new terminal starts at.
    pub font: f32,
    /// Whether closing the window asks first while a session is connected.
    pub confirm_close: bool,
    pub commands: Vec<Command>,
    /// Terminal colour scheme name.
    #[serde(default = "default_scheme")]
    pub color_scheme: String,
    /// Terminal cursor style: `block`, `beam`, or `underline`.
    #[serde(default = "default_cursor")]
    pub cursor_shape: String,
    /// Keyword highlight rules shown in the terminal.
    #[serde(default = "default_highlights")]
    pub highlights: Vec<HighlightRule>,
    #[serde(default = "yes")]
    pub highlights_enabled: bool,
    /// Show dotfiles in the SFTP file manager.
    #[serde(default = "yes")]
    pub show_hidden_files: bool,
    /// Persisted window geometry and panel visibility.
    #[serde(default = "default_window_size")]
    pub window_size: [f32; 2],
    #[serde(default = "default_dock_open")]
    pub dock_open: String,
    #[serde(default = "yes")]
    pub dock_expanded: bool,
    #[serde(default = "yes")]
    pub dock_pinned: bool,
    #[serde(default = "yes")]
    pub show_compose: bool,
    #[serde(default = "yes")]
    pub show_address: bool,
    #[serde(default = "yes")]
    pub show_status: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::DeepSea,
            language: Lang::Auto,
            font: 13.0,
            confirm_close: true,
            commands: Vec::new(),
            color_scheme: default_scheme(),
            cursor_shape: default_cursor(),
            highlights: default_highlights(),
            highlights_enabled: false,
            show_hidden_files: true,
            window_size: default_window_size(),
            dock_open: default_dock_open(),
            dock_expanded: true,
            dock_pinned: true,
            show_compose: true,
            show_address: true,
            show_status: true,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let read = fs::read(path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        read.unwrap_or_default()
    }

    pub fn save(&self) {
        let path = path();
        if let Some(parent) = path.parent()
            && fs::create_dir_all(parent).is_err()
        {
            return;
        }
        if let Ok(json) = serde_json::to_vec_pretty(self)
            && fs::write(path.with_extension("json.new"), json).is_ok()
        {
            let _ = fs::rename(path.with_extension("json.new"), path);
        }
    }
}

fn path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("crabshell").join("settings.json")
}
