//! SSH helper tools: `~/.ssh/config` import, Host Key Manager (`known_hosts`),
//! and SSH keypair generator.

use std::fs;
use std::path::{Path, PathBuf};

use crate::sessions::{Session, Sessions};

/// One entry from `~/.ssh/known_hosts`.
#[derive(Clone, Debug)]
pub struct KnownHostEntry {
    pub line_index: usize,
    pub host: String,
    pub key_type: String,
    pub key_preview: String,
}

fn known_hosts_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("CRABSHELL_KNOWN_HOSTS") {
        return Some(path.into());
    }
    dirs::home_dir().map(|home| home.join(".ssh").join("known_hosts"))
}

/// Read all active host-key lines from `~/.ssh/known_hosts`.
pub fn list_known_hosts() -> Vec<KnownHostEntry> {
    let Some(path) = known_hosts_path() else { return Vec::new() };
    let Ok(text) = fs::read_to_string(path) else { return Vec::new() };
    text.lines()
        .enumerate()
        .filter_map(|(line_index, line)| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return None;
            }
            let mut parts = trimmed.split_whitespace();
            let first = parts.next()?;
            // Skip optional @cert-authority / @revoked marker
            let host = if first.starts_with('@') { parts.next()? } else { first };
            let key_type = parts.next()?;
            let key_data = parts.next()?;
            let preview = if key_data.len() > 24 {
                format!("{}…{}", &key_data[..12], &key_data[key_data.len() - 8..])
            } else {
                key_data.to_owned()
            };
            Some(KnownHostEntry {
                line_index,
                host: host.to_owned(),
                key_type: key_type.to_owned(),
                key_preview: preview,
            })
        })
        .collect()
}

/// Remove a specific line from `~/.ssh/known_hosts`.
pub fn remove_known_host(line_index: usize) -> Result<(), String> {
    let path = known_hosts_path().ok_or_else(|| "Could not locate known_hosts.".to_owned())?;
    let text = fs::read_to_string(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let kept: Vec<&str> = text
        .lines()
        .enumerate()
        .filter(|(idx, _)| *idx != line_index)
        .map(|(_, line)| line)
        .collect();
    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    fs::write(&path, out).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

/// Generate a new OpenSSH keypair using `ssh-keygen` and return the public key line.
pub fn generate_key(algo: &str, path: &Path, comment: &str, passphrase: &str) -> Result<String, String> {
    if path.exists() {
        return Err(format!("{} already exists. Choose a new file name.", path.display()));
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create folder: {e}"))?;
    }
    let mut cmd = std::process::Command::new("ssh-keygen");
    cmd.arg("-q").arg("-t").arg(algo);
    if algo == "rsa" {
        cmd.arg("-b").arg("4096");
    }
    cmd.arg("-f").arg(path).arg("-C").arg(comment).arg("-N").arg(passphrase);
    let output = cmd.output().map_err(|e| format!("Could not launch ssh-keygen: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if stderr.is_empty() { "ssh-keygen failed.".to_owned() } else { stderr });
    }
    let pub_path = PathBuf::from(format!("{}.pub", path.display()));
    fs::read_to_string(&pub_path).map(|s| s.trim().to_owned()).map_err(|e| format!("Key created, but could not read {}: {e}", pub_path.display()))
}

/// Import concrete Host entries from `~/.ssh/config` into the `SSH Config` folder.
pub fn import_ssh_config(sessions: &mut Sessions) -> Result<(usize, usize), String> {
    let path = dirs::home_dir()
        .map(|home| home.join(".ssh").join("config"))
        .ok_or_else(|| "Could not locate ~/.ssh/config.".to_owned())?;
    let text = fs::read_to_string(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let parsed = parse_ssh_config(&text);
    let (mut added, mut updated) = (0, 0);
    for mut session in parsed {
        session.folder = Some("SSH Config".to_owned());
        let existing = sessions.list.iter().position(|s| s.folder == session.folder && s.name == session.name);
        if let Some(index) = existing {
            sessions.replace(Some(index), session);
            updated += 1;
        } else {
            sessions.replace(None, session);
            added += 1;
        }
    }
    Ok((added, updated))
}

/// Parse OpenSSH client config text into CrabShell sessions (skipping wildcard hosts).
pub fn parse_ssh_config(text: &str) -> Vec<Session> {
    let default_user = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "root".to_owned());
    let home = dirs::home_dir();
    let mut blocks: Vec<(Vec<String>, Session)> = Vec::new();
    let mut current: Option<(Vec<String>, Session)> = None;

    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = split_kv(line) else { continue };
        match key.to_ascii_lowercase().as_str() {
            "host" => {
                if let Some(block) = current.take() {
                    blocks.push(block);
                }
                let aliases: Vec<String> = value
                    .split_whitespace()
                    .filter(|alias| !alias.contains('*') && !alias.contains('?') && !alias.starts_with('!'))
                    .map(str::to_owned)
                    .collect();
                if !aliases.is_empty() {
                    let mut s = Session::new();
                    s.user = default_user.clone();
                    current = Some((aliases, s));
                }
            },
            "hostname" => {
                if let Some((_, s)) = &mut current {
                    s.host = value.trim().to_owned();
                }
            },
            "user" => {
                if let Some((_, s)) = &mut current {
                    s.user = value.trim().to_owned();
                }
            },
            "port" => {
                if let Some((_, s)) = &mut current
                    && let Ok(port) = value.trim().parse::<u16>()
                    && port > 0
                {
                    s.port = port;
                }
            },
            "identityfile" => {
                if let Some((_, s)) = &mut current
                    && s.key.is_none()
                {
                    let expanded = expand_tilde(value.trim().trim_matches('"'), home.as_deref());
                    s.key = Some(expanded);
                }
            },
            "proxyjump" => {
                if let Some((_, s)) = &mut current
                    && !value.trim().eq_ignore_ascii_case("none")
                {
                    s.jump_host = Some(value.trim().to_owned());
                }
            },
            "forwardagent" => {
                if let Some((_, s)) = &mut current {
                    s.agent_forwarding = value.trim().eq_ignore_ascii_case("yes");
                }
            },
            _ => (),
        }
    }
    if let Some(block) = current {
        blocks.push(block);
    }

    let mut out = Vec::new();
    for (aliases, base) in blocks {
        for alias in aliases {
            let mut session = base.clone();
            session.name = alias.clone();
            if session.host.is_empty() {
                session.host = alias;
            }
            out.push(session);
        }
    }
    out
}

fn split_kv(line: &str) -> Option<(&str, &str)> {
    let idx = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let key = &line[..idx];
    let rest = line[idx..].trim_start_matches(|c: char| c.is_whitespace() || c == '=');
    (!key.is_empty() && !rest.is_empty()).then_some((key, rest))
}

fn expand_tilde(raw: &str, home: Option<&Path>) -> PathBuf {
    if let (Some(rest), Some(home)) = (raw.strip_prefix("~/"), home) {
        home.join(rest)
    } else {
        PathBuf::from(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openssh_config_hosts() {
        let cfg = r#"
# Global defaults
Host *
    ServerAliveInterval 30

Host prod-web
    HostName 10.0.0.10
    User deploy
    Port 2222
    IdentityFile ~/.ssh/id_prod
    ProxyJump bastion
    ForwardAgent yes

Host bastion
    HostName 203.0.113.5
    User ops
"#;
        let list = parse_ssh_config(cfg);
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].name.as_str(), list[0].host.as_str(), list[0].user.as_str(), list[0].port), ("prod-web", "10.0.0.10", "deploy", 2222));
        assert_eq!(list[0].jump_host.as_deref(), Some("bastion"));
        assert!(list[0].agent_forwarding);
        assert_eq!((list[1].name.as_str(), list[1].host.as_str(), list[1].user.as_str(), list[1].port), ("bastion", "203.0.113.5", "ops", 22));
    }
}
