//! Import and export sessions and quick commands in Xshell's `.xts`/`.xsh`
//! archive format as well as CrabShell's native JSON format.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use serde::{Deserialize, Serialize};

use crate::sessions::{Method, SCROLLBACK, Session, Sessions};
use crate::settings::{Command, Settings};

/// What an import found and brought into CrabShell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub added: usize,
    pub updated: usize,
    pub skipped_non_ssh: usize,
    pub commands_added: usize,
    pub encrypted_passwords: usize,
}

impl ImportReport {
    pub fn summary(&self) -> String {
        let mut parts = vec![format!("Imported {} new, {} updated session(s).", self.added, self.updated)];
        if self.commands_added > 0 {
            parts.push(format!("Added {} quick command(s).", self.commands_added));
        }
        if self.skipped_non_ssh > 0 {
            parts.push(format!("Skipped {} non-SSH session(s).", self.skipped_non_ssh));
        }
        if self.encrypted_passwords > 0 {
            parts.push(format!(
                "{} session(s) had Xshell-encrypted passwords (not exported in plain text; enter once on first connect to save in keychain).",
                self.encrypted_passwords
            ));
        }
        parts.join("\n")
    }
}

/// Native JSON bundle (also embedded inside exported `.xts` for lossless CrabShell round-trips).
#[derive(Default, Serialize, Deserialize)]
struct Bundle {
    #[serde(default)]
    sessions: Vec<Session>,
    #[serde(default)]
    folders: Vec<String>,
    #[serde(default)]
    commands: Vec<Command>,
}

/// Export sessions, empty folders and quick commands to `path`.
///
/// Writes a `.json` file when `path` ends with `.json`, otherwise an Xshell-compatible
/// `.xts` ZIP archive containing UTF-16 `.xsh` files, `xts.zcf`, `.qbl` quick commands,
/// and CrabShell's JSON metadata. Passwords are never written to exported files.
pub fn export_file(path: &Path, sessions: &Sessions, settings: &Settings) -> Result<usize, String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|error| format!("Could not create directory: {error}"))?;
    }
    let ext = path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase);
    if ext.as_deref() == Some("json") {
        let bundle = Bundle {
            sessions: sessions.list.clone(),
            folders: sessions.empty_folders().to_vec(),
            commands: settings.commands.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&bundle).map_err(|error| error.to_string())?;
        fs::write(path, bytes).map_err(|error| format!("Could not write {}: {error}", path.display()))?;
        return Ok(sessions.list.len());
    }

    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    entries.push(("xts.zcf".to_owned(), b"[SessionInfo]\r\nVersion=6.0\r\nClear=0\r\nMaster=0\r\n".to_vec()));

    let mut used = HashSet::new();
    for session in &sessions.list {
        let folder = session.path().trim_matches('/');
        let base_name = sanitize_name(if session.name.trim().is_empty() { &session.host } else { &session.name });
        let mut candidate = if folder.is_empty() {
            format!("Xshell/{base_name}.xsh")
        } else {
            format!("Xshell/{folder}/{base_name}.xsh")
        };
        let mut suffix = 2usize;
        while !used.insert(candidate.to_lowercase()) {
            candidate = if folder.is_empty() {
                format!("Xshell/{base_name}_{suffix}.xsh")
            } else {
                format!("Xshell/{folder}/{base_name}_{suffix}.xsh")
            };
            suffix += 1;
        }
        entries.push((candidate, encode_xsh(session)));
    }

    entries.push(("xsl/QuickButton Files/commands.qbl".to_owned(), encode_qbl(&settings.commands)));

    let bundle = Bundle {
        sessions: sessions.list.clone(),
        folders: sessions.empty_folders().to_vec(),
        commands: settings.commands.clone(),
    };
    if let Ok(json) = serde_json::to_vec_pretty(&bundle) {
        entries.push(("crabshell/bundle.json".to_owned(), json));
    }

    let archive = write_zip(&entries)?;
    fs::write(path, archive).map_err(|error| format!("Could not write {}: {error}", path.display()))?;
    Ok(sessions.list.len())
}

/// Import sessions and quick commands from a `.xts` archive, a single `.xsh` file,
/// or a CrabShell `.json` export.
pub fn import_file(path: &Path, target_folder: Option<&str>, sessions: &mut Sessions, settings: &mut Settings) -> Result<ImportReport, String> {
    let bytes = fs::read(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let prefix = target_folder.map(str::trim).filter(|folder| !folder.is_empty()).map(|folder| folder.trim_matches('/'));
    let mut parsed_sessions = Vec::new();
    let mut parsed_folders = Vec::new();
    let mut parsed_commands = Vec::new();
    let mut report = ImportReport::default();

    if bytes.starts_with(b"PK\x03\x04") {
        let entries = read_zip(&bytes)?;
        // Check if this archive was exported by CrabShell (has exact empty folders / commands).
        if let Some((_, raw)) = entries.iter().find(|(name, _)| name == "crabshell/bundle.json")
            && let Ok(bundle) = serde_json::from_slice::<Bundle>(raw)
        {
            parsed_folders.extend(bundle.folders);
            parsed_commands.extend(bundle.commands);
        }
        for (name, data) in &entries {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".xsh") {
                let (folder, stem) = xsh_location(name);
                match parse_xsh(data, &stem, folder) {
                    ParsedXsh::Session(session, had_pw) => {
                        if had_pw {
                            report.encrypted_passwords += 1;
                        }
                        parsed_sessions.push(session);
                    },
                    ParsedXsh::NonSsh => report.skipped_non_ssh += 1,
                    ParsedXsh::Invalid => (),
                }
            } else if lower.ends_with(".qbl") && parsed_commands.is_empty() {
                parsed_commands.extend(parse_qbl(data));
            }
        }
    } else {
        let text = decode_text(&bytes);
        if text.trim_start().starts_with('{') {
            let bundle: Bundle = serde_json::from_str(&text).map_err(|error| format!("Invalid JSON file: {error}"))?;
            parsed_sessions.extend(bundle.sessions);
            parsed_folders.extend(bundle.folders);
            parsed_commands.extend(bundle.commands);
        } else {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported").to_owned();
            match parse_xsh(&bytes, &stem, None) {
                ParsedXsh::Session(session, had_pw) => {
                    if had_pw {
                        report.encrypted_passwords += 1;
                    }
                    parsed_sessions.push(session);
                },
                ParsedXsh::NonSsh => return Err("This .xsh file is not an SSH session.".to_owned()),
                ParsedXsh::Invalid => return Err("Unsupported file format. Expected .xts, .xsh or .json.".to_owned()),
            }
        }
    }

    for folder in parsed_folders {
        let full = combine_folder(prefix, Some(&folder));
        if let Some(full) = full {
            sessions.new_folder(full);
        }
    }

    for mut session in parsed_sessions {
        session.folder = combine_folder(prefix, session.folder.as_deref());
        let existing = sessions.list.iter().position(|saved| {
            saved.folder == session.folder
                && saved.name == session.name
                && saved.address() == session.address()
        });
        if let Some(index) = existing {
            sessions.replace(Some(index), session);
            report.updated += 1;
        } else {
            sessions.replace(None, session);
            report.added += 1;
        }
    }

    if !parsed_commands.is_empty() {
        for command in parsed_commands {
            if !command.label.trim().is_empty()
                && !settings.commands.iter().any(|existing| existing.label == command.label && existing.text == command.text)
            {
                settings.commands.push(command);
                report.commands_added += 1;
            }
        }
    }

    Ok(report)
}

/// Optional native file picker using `zenity` or `kdialog` on Linux; runs in a background
/// thread so the UI never freezes. Returns `None` if no desktop picker is installed.
pub fn pick_file(save: bool, default_name: &str) -> Option<std::sync::mpsc::Receiver<Option<PathBuf>>> {
    #[cfg(target_os = "linux")]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let default_name = default_name.to_owned();
        std::thread::spawn(move || {
            let chosen = run_linux_picker(save, &default_name);
            let _ = tx.send(chosen);
        });
        Some(rx)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (save, default_name);
        None
    }
}

#[cfg(target_os = "linux")]
fn run_linux_picker(save: bool, default_name: &str) -> Option<PathBuf> {
    let mut cmd = std::process::Command::new("zenity");
    cmd.arg("--file-selection");
    if save {
        cmd.arg("--save").arg("--confirm-overwrite").arg(format!("--filename={default_name}"));
        cmd.arg("--file-filter=Xshell / CrabShell (*.xts *.json) | *.xts *.json");
    } else {
        cmd.arg("--file-filter=Xshell / CrabShell (*.xts *.xsh *.json) | *.xts *.xsh *.json");
        cmd.arg("--file-filter=All files | *");
    }
    if let Ok(out) = cmd.output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !text.is_empty() {
            return Some(PathBuf::from(text));
        }
    }
    None
}

enum ParsedXsh {
    Session(Session, bool),
    NonSsh,
    Invalid,
}

fn parse_xsh(bytes: &[u8], name: &str, folder: Option<String>) -> ParsedXsh {
    let text = decode_text(bytes);
    let ini = parse_ini(&text);
    let conn = match ini.get("CONNECTION") {
        Some(section) => section,
        None => return ParsedXsh::Invalid,
    };
    let protocol = conn.get("Protocol").map(String::as_str).unwrap_or("SSH");
    if !protocol.eq_ignore_ascii_case("SSH") {
        return ParsedXsh::NonSsh;
    }
    let host = conn.get("Host").map(|s| s.trim()).unwrap_or("");
    if host.is_empty() {
        return ParsedXsh::Invalid;
    }
    let port = conn.get("Port").and_then(|s| s.trim().parse::<u16>().ok()).filter(|p| *p > 0).unwrap_or(22);

    let auth = ini.get("CONNECTION:AUTHENTICATION");
    let user = auth
        .and_then(|section| section.get("UserName"))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("USER").ok().or_else(|| std::env::var("USERNAME").ok()))
        .unwrap_or_else(|| "root".to_owned());
    let had_password = auth.and_then(|section| section.get("Password")).is_some_and(|pw| !pw.trim().is_empty());

    let methods = match auth.and_then(|section| section.get("AuthMethodList")).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(list) => {
            let codes: Vec<&str> = list.split(',').map(str::trim).collect();
            let password = codes.iter().any(|code| *code == "01" || *code == "20");
            let public_key = codes.iter().any(|code| *code == "10");
            if !password && !public_key { Method::default() } else { Method { password, public_key } }
        },
        None => Method::default(),
    };

    // Only keep UserKey when it points to an existing local file (Windows key names won't exist on Linux).
    let key = auth
        .and_then(|section| section.get("UserKey"))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_file());

    let scrollback = ini
        .get("TERMINAL")
        .and_then(|section| section.get("ScrollbackSize"))
        .and_then(|s| s.trim().parse::<usize>().ok())
        .map(|n| n.min(1_000_000))
        .unwrap_or(SCROLLBACK);

    let font = ini
        .get("TERMINAL:WINDOW")
        .and_then(|section| section.get("FontSize"))
        .and_then(|s| s.trim().parse::<f32>().ok())
        .filter(|size| (7.0..=40.0).contains(size));

    let session = Session {
        name: name.trim().to_owned(),
        host: host.to_owned(),
        port,
        user,
        key,
        folder,
        methods,
        font,
        scrollback,
        ..Session::new()
    };
    ParsedXsh::Session(session, had_password)
}

fn encode_xsh(session: &Session) -> Vec<u8> {
    let mut auth_codes = Vec::new();
    if session.methods.password {
        auth_codes.push("01");
    }
    if session.methods.public_key {
        auth_codes.push("10");
    }
    if session.methods.password {
        auth_codes.push("20");
    }
    if auth_codes.is_empty() {
        auth_codes.extend(["01", "10", "20"]);
    }
    let key = session.key.as_ref().map(|path| path.display().to_string()).unwrap_or_default();
    let font = session.font.map(|size| format!("{size:.0}")).unwrap_or_else(|| "13".to_owned());
    let text = format!(
        "[SessionInfo]\r\nVersion=8.1\r\nDescription=Exported from CrabShell\r\n\r\n\
         [CONNECTION]\r\nProtocol=SSH\r\nHost={}\r\nPort={}\r\n\r\n\
         [CONNECTION:AUTHENTICATION]\r\nUserName={}\r\nPassword=\r\nAuthMethodList={}\r\nUserKey={}\r\n\r\n\
         [TERMINAL]\r\nType=xterm-256color\r\nScrollbackSize={}\r\n\r\n\
         [TERMINAL:WINDOW]\r\nFontSize={}\r\n",
        session.host,
        session.port,
        session.user,
        auth_codes.join(","),
        key,
        session.scrollback,
        font,
    );
    encode_utf16le(&text)
}

fn parse_qbl(bytes: &[u8]) -> Vec<Command> {
    let text = decode_text(bytes);
    let ini = parse_ini(&text);
    let count = ini.get("Info").and_then(|s| s.get("Count")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
    let mut commands = Vec::new();
    for i in 0..count {
        let key = format!("Button{i}");
        if let Some(section) = ini.get(&key)
            && let (Some(label), Some(text)) = (section.get("Label"), section.get("Text"))
            && !label.trim().is_empty()
        {
            commands.push(Command { label: label.clone(), text: text.clone() });
        }
    }
    commands
}

fn encode_qbl(commands: &[Command]) -> Vec<u8> {
    let mut text = format!("[Info]\r\nVersion=1.0\r\nCount={}\r\nExpanded=1\r\n", commands.len());
    for (i, command) in commands.iter().enumerate() {
        text.push_str(&format!("\r\n[Button{i}]\r\nLabel={}\r\nText={}\r\n", command.label, command.text));
    }
    encode_utf16le(&text)
}

fn xsh_location(entry_path: &str) -> (Option<String>, String) {
    let normalized = entry_path.replace('\\', "/");
    let stripped = normalized
        .strip_prefix("Xshell/Sessions/")
        .or_else(|| normalized.strip_prefix("xshell/sessions/"))
        .or_else(|| normalized.strip_prefix("Xshell/"))
        .or_else(|| normalized.strip_prefix("xshell/"))
        .unwrap_or(&normalized);
    let path = Path::new(stripped);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Session").to_owned();
    let folder = path
        .parent()
        .and_then(|p| p.to_str())
        .map(|s| s.trim_matches('/'))
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    (folder, stem)
}

fn combine_folder(prefix: Option<&str>, inner: Option<&str>) -> Option<String> {
    match (prefix.filter(|s| !s.is_empty()), inner.map(|s| s.trim_matches('/')).filter(|s| !s.is_empty())) {
        (Some(p), Some(i)) => Some(format!("{p}/{i}")),
        (Some(p), None) => Some(p.to_owned()),
        (None, Some(i)) => Some(i.to_owned()),
        (None, None) => None,
    }
}

fn sanitize_name(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    if clean.is_empty() { "Session".to_owned() } else { clean }
}

fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else {
        let rest = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        String::from_utf8_lossy(rest).into_owned()
    }
}

fn encode_utf16le(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + text.len() * 2);
    out.extend_from_slice(&[0xFF, 0xFE]);
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

fn parse_ini(text: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if let Some(name) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            current = name.trim().to_owned();
        } else if let Some((k, v)) = trimmed.split_once('=') {
            sections.entry(current.clone()).or_default().insert(k.trim().to_owned(), v.to_owned());
        }
    }
    sections
}

/// Read all unencrypted file entries from a ZIP archive (supports Store and Deflate).
fn read_zip(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if data.len() < 22 {
        return Err("ZIP archive is truncated.".to_owned());
    }
    let min_eocd = data.len().saturating_sub(65_535 + 22);
    let eocd = (min_eocd..=data.len() - 22)
        .rev()
        .find(|&pos| &data[pos..pos + 4] == b"PK\x05\x06")
        .ok_or_else(|| "Could not find ZIP directory header.".to_owned())?;

    let count = u16::from_le_bytes([data[eocd + 10], data[eocd + 11]]) as usize;
    let cd_offset = u32::from_le_bytes([data[eocd + 16], data[eocd + 17], data[eocd + 18], data[eocd + 19]]) as usize;

    let mut pos = cd_offset;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if pos + 46 > data.len() || &data[pos..pos + 4] != b"PK\x01\x02" {
            return Err("Corrupt ZIP central directory.".to_owned());
        }
        let flags = u16::from_le_bytes([data[pos + 8], data[pos + 9]]);
        let method = u16::from_le_bytes([data[pos + 10], data[pos + 11]]);
        let comp_size = u32::from_le_bytes([data[pos + 20], data[pos + 21], data[pos + 22], data[pos + 23]]) as usize;
        let name_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 30], data[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([data[pos + 32], data[pos + 33]]) as usize;
        let local_offset = u32::from_le_bytes([data[pos + 42], data[pos + 43], data[pos + 44], data[pos + 45]]) as usize;

        if pos + 46 + name_len + extra_len + comment_len > data.len() {
            return Err("Truncated ZIP entry header.".to_owned());
        }
        let name = String::from_utf8_lossy(&data[pos + 46..pos + 46 + name_len]).replace('\\', "/");
        pos += 46 + name_len + extra_len + comment_len;

        if name.ends_with('/') || (flags & 1) != 0 {
            continue;
        }
        if local_offset + 30 > data.len() || &data[local_offset..local_offset + 4] != b"PK\x03\x04" {
            return Err(format!("Corrupt local header for {name}."));
        }
        let local_name = u16::from_le_bytes([data[local_offset + 26], data[local_offset + 27]]) as usize;
        let local_extra = u16::from_le_bytes([data[local_offset + 28], data[local_offset + 29]]) as usize;
        let start = local_offset + 30 + local_name + local_extra;
        let end = start.checked_add(comp_size).filter(|&end| end <= data.len()).ok_or_else(|| format!("Truncated entry {name}."))?;
        let slice = &data[start..end];

        let content = match method {
            0 => slice.to_vec(),
            8 => {
                let mut decoder = DeflateDecoder::new(slice);
                let mut buf = Vec::new();
                decoder.read_to_end(&mut buf).map_err(|error| format!("Could not decompress {name}: {error}"))?;
                buf
            },
            _ => continue,
        };
        out.push((name, content));
    }
    Ok(out)
}

/// Write a standard UTF-8 ZIP archive (Deflate when smaller, Store otherwise).
fn write_zip(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    let mut central = Vec::new();
    for (name, content) in entries {
        let offset = body.len() as u32;
        let crc = crc32fast::hash(content);
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(content).map_err(|error| error.to_string())?;
        let deflated = encoder.finish().map_err(|error| error.to_string())?;
        let (method, stored): (u16, &[u8]) = if deflated.len() < content.len() { (8, &deflated) } else { (0, content) };
        let name_bytes = name.as_bytes();
        let flags: u16 = 0x0800; // UTF-8 filename

        // Local file header
        body.extend_from_slice(b"PK\x03\x04");
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&flags.to_le_bytes());
        body.extend_from_slice(&method.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes()); // time + date
        body.extend_from_slice(&crc.to_le_bytes());
        body.extend_from_slice(&(stored.len() as u32).to_le_bytes());
        body.extend_from_slice(&(content.len() as u32).to_le_bytes());
        body.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(name_bytes);
        body.extend_from_slice(stored);

        // Central directory header
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&flags.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(stored.len() as u32).to_le_bytes());
        central.extend_from_slice(&(content.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = body.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    body.extend_from_slice(&central);
    body.extend_from_slice(b"PK\x05\x06");
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&count.to_le_bytes());
    body.extend_from_slice(&count.to_le_bytes());
    body.extend_from_slice(&cd_size.to_le_bytes());
    body.extend_from_slice(&cd_offset.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("crabshell-transfer-{}-{tag}", std::process::id()))
    }

    #[test]
    fn xts_round_trips_sessions_folders_and_commands() {
        let mut src = Sessions::for_test(temp_path("src.json"));
        src.replace(None, Session {
            name: "Web Prod".into(),
            host: "10.0.1.5".into(),
            port: 2222,
            user: "deploy".into(),
            folder: Some("Prod/EU".into()),
            methods: Method { password: false, public_key: true },
            font: Some(15.0),
            scrollback: 25_000,
            ..Session::new()
        });
        src.new_folder("EmptyDir".into());
        let mut src_settings = Settings::default();
        src_settings.commands.push(Command { label: "Logs".into(), text: "tail -f /var/log/syslog".into() });

        let archive = temp_path("export.xts");
        let count = export_file(&archive, &src, &src_settings).expect("export xts");
        assert_eq!(count, 1);

        let mut dst = Sessions::for_test(temp_path("dst.json"));
        let mut dst_settings = Settings::default();
        let report = import_file(&archive, None, &mut dst, &mut dst_settings).expect("import xts");
        assert_eq!(report.added, 1);
        assert_eq!(report.commands_added, 1);
        assert_eq!(dst.list.len(), 1);
        let s = &dst.list[0];
        assert_eq!((s.name.as_str(), s.host.as_str(), s.port, s.user.as_str()), ("Web Prod", "10.0.1.5", 2222, "deploy"));
        assert_eq!(s.folder.as_deref(), Some("Prod/EU"));
        assert_eq!(s.methods, Method { password: false, public_key: true });
        assert_eq!(s.font, Some(15.0));
        assert_eq!(s.scrollback, 25_000);
        assert!(dst.folders().contains(&"EmptyDir".to_owned()));
        assert_eq!(dst_settings.commands.len(), 1);

        // Re-importing the same file updates in place instead of duplicating.
        let again = import_file(&archive, None, &mut dst, &mut dst_settings).expect("re-import");
        assert_eq!((again.added, again.updated), (0, 1));
        assert_eq!(dst.list.len(), 1);

        let _ = fs::remove_file(&archive);
        let _ = fs::remove_file(temp_path("src.json"));
        let _ = fs::remove_file(temp_path("dst.json"));
    }

    #[test]
    fn json_round_trips_into_subfolder() {
        let mut src = Sessions::for_test(temp_path("jsrc.json"));
        src.replace(None, Session { name: "DB".into(), host: "db.internal".into(), user: "admin".into(), ..Session::new() });
        let path = temp_path("bundle.json");
        export_file(&path, &src, &Settings::default()).expect("export json");

        let mut dst = Sessions::for_test(temp_path("jdst.json"));
        let mut settings = Settings::default();
        let report = import_file(&path, Some("Backup"), &mut dst, &mut settings).expect("import json");
        assert_eq!(report.added, 1);
        assert_eq!(dst.list[0].folder.as_deref(), Some("Backup"));

        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(temp_path("jsrc.json"));
        let _ = fs::remove_file(temp_path("jdst.json"));
    }
}
