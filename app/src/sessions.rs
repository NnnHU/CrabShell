//! The sessions the user saved, and the passwords kept out of them.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The name the keychain knows this application by.
const SERVICE: &str = "CrabShell";

/// How many lines a terminal keeps of what scrolled out of view.
pub const SCROLLBACK: usize = 10_000;

/// The ways a session may log in. Both are tried unless the session says otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Method {
    #[serde(default = "yes")]
    pub password: bool,
    #[serde(default = "yes")]
    pub public_key: bool,
}

fn yes() -> bool {
    true
}

impl Default for Method {
    /// Both ways, as a session tries them unless it says otherwise.
    fn default() -> Self {
        Self { password: true, public_key: true }
    }
}

/// Connection protocol for a saved session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    #[default]
    Ssh,
    Sftp,
    Telnet,
    Serial,
}

/// An SSH port-forwarding rule saved with a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TunnelKind {
    /// Local port -> remote host:port (`-L`).
    Local,
    /// Remote port -> local host:port (`-R`).
    Remote,
    /// Local SOCKS5 dynamic proxy (`-D`).
    Dynamic,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunnelRule {
    pub kind: TunnelKind,
    #[serde(default = "default_bind")]
    pub bind_host: String,
    pub bind_port: u16,
    #[serde(default)]
    pub target_host: String,
    #[serde(default)]
    pub target_port: u16,
}

fn default_bind() -> String {
    "127.0.0.1".to_owned()
}

/// A saved way to reach a shell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub name: String,
    #[serde(default)]
    pub protocol: Protocol,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub user: String,
    /// A private key file, if this session uses one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<PathBuf>,
    /// The folders it is listed in, as `Work/Site A`. It is at the top of the
    /// session manager when there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default)]
    pub methods: Method,
    /// The size its text starts at, in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<f32>,
    #[serde(default = "default_scrollback")]
    pub scrollback: usize,
    /// Command sent automatically right after login succeeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_command: Option<String>,
    /// Name of another saved SSH session to tunnel through (Jump Host).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jump_host: Option<String>,
    /// Optional HTTP CONNECT or SOCKS5 proxy, e.g. `socks5://127.0.0.1:1080`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    /// Forward local SSH agent to the remote host.
    #[serde(default)]
    pub agent_forwarding: bool,
    /// Port-forwarding rules opened automatically with this session.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tunnels: Vec<TunnelRule>,
    /// Serial device baud rate when `protocol == Protocol::Serial` (default 115200).
    #[serde(default = "default_baud")]
    pub baud: u32,
}

fn default_baud() -> u32 {
    115_200
}

fn default_port() -> u16 {
    22
}

fn default_scrollback() -> usize {
    SCROLLBACK
}

impl Session {
    pub fn new() -> Self {
        Self {
            name: String::new(),
            protocol: Protocol::Ssh,
            host: String::new(),
            port: default_port(),
            user: String::new(),
            key: None,
            folder: None,
            methods: Method { password: true, public_key: true },
            font: None,
            scrollback: SCROLLBACK,
            startup_command: None,
            jump_host: None,
            proxy: None,
            agent_forwarding: false,
            tunnels: Vec::new(),
            baud: default_baud(),
        }
    }

    /// A new session, to be listed in `folder`.
    pub fn in_folder(folder: Option<String>) -> Self {
        Self { folder, ..Self::new() }
    }

    /// The folders of the session manager it is listed in, as a path.
    pub fn path(&self) -> &str {
        self.folder.as_deref().unwrap_or("")
    }

    /// How the session is addressed, as in `k@example.com:2222`.
    pub fn address(&self) -> String {
        match self.protocol {
            Protocol::Ssh | Protocol::Sftp => format!("{}@{}:{}", self.user, self.host, self.port),
            Protocol::Telnet => format!("telnet://{}:{}", self.host, self.port),
            Protocol::Serial => format!("serial://{}@{}", self.host, self.baud),
        }
    }

    /// What the connection needs to know, with optional resolved jump host.
    pub fn connection(&self, secret: Option<String>, jump: Option<crabcore::ssh::Session>) -> crabcore::ssh::Session {
        crabcore::ssh::Session {
            host: self.host.clone(),
            port: self.port,
            user: self.user.clone(),
            key: self.key.clone(),
            secret,
            methods: crabcore::ssh::Methods { public_key: self.methods.public_key, password: self.methods.password },
            jump: jump.map(Box::new),
            proxy: self.proxy.clone(),
            agent_forwarding: self.agent_forwarding,
        }
    }

    /// The name the session's password has in the keychain.
    fn account(&self) -> String {
        self.address()
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    sessions: Vec<Session>,
    /// The folders that hold no session.
    #[serde(default)]
    folders: Vec<String>,
    /// Where the user connected lately, the latest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recent: Vec<String>,
    /// Quick-launch session names or addresses pinned on the links bar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    links: Vec<String>,
}

/// The saved sessions, and where they are saved.
pub struct Sessions {
    pub list: Vec<Session>,
    /// The addresses connected to lately, the latest first.
    pub recent: Vec<String>,
    /// Quick-launch entries shown on the links bar under the address bar.
    pub links: Vec<String>,
    /// The folders that hold no session.
    empty: Vec<String>,
    path: PathBuf,
}

impl Sessions {
    pub fn load() -> Self {
        let path = config_dir().join("sessions.json");
        let stored = fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok()).unwrap_or_default();
        Self { list: stored.sessions, recent: stored.recent, links: stored.links, empty: stored.folders, path }
    }

    /// Write the sessions down, replacing the file in one step so that a crash
    /// cannot leave half of one.
    fn save(&self) {
        let Some(parent) = self.path.parent() else { return };
        if fs::create_dir_all(parent).is_err() {
            return;
        }
        let stored = Stored { sessions: self.list.clone(), folders: self.empty.clone(), recent: self.recent.clone(), links: self.links.clone() };
        let Ok(json) = serde_json::to_vec_pretty(&stored) else { return };
        let temporary = self.path.with_extension("json.new");
        if fs::write(&temporary, json).is_ok() {
            let _ = fs::rename(temporary, &self.path);
        }
    }

    /// Every folder of the session manager, with the ones above others, in order.
    pub fn folders(&self) -> Vec<String> {
        let mut folders: Vec<String> = self
            .list
            .iter()
            .filter_map(|session| session.folder.as_deref())
            .chain(self.empty.iter().map(String::as_str))
            .flat_map(|path| path.split('/').scan(String::new(), |above, part| {
                if !above.is_empty() {
                    above.push('/');
                }
                above.push_str(part);
                Some(above.clone())
            }))
            .collect();
        folders.sort_by_key(|path| path.to_lowercase());
        folders.dedup();
        folders
    }

    /// Add a session, or update the one at `existing`. Returns its index after sorting.
    pub fn replace(&mut self, existing: Option<usize>, session: Session) -> usize {
        let saved = session.clone();
        match existing.filter(|index| *index < self.list.len()) {
            Some(index) => self.list[index] = session,
            None => self.list.push(session),
        }
        self.list.sort_by_key(|session| (session.path().to_lowercase(), session.name.to_lowercase(), session.address().to_lowercase()));
        self.save();
        self.list.iter().position(|entry| entry == &saved).unwrap_or(0)
    }

    pub fn remove(&mut self, index: usize) -> Option<Session> {
        let session = self.list.get(index).cloned()?;
        self.list.remove(index);
        self.save();
        Some(session)
    }

    pub fn new_folder(&mut self, path: String) {
        self.empty.push(path);
        self.empty.retain(|folder| !self.list.iter().any(|session| session.path() == folder));
        self.save();
    }

    /// Give a folder another name, with everything in it.
    pub fn rename_folder(&mut self, from: &str, to: &str) {
        let move_ = |folder: &str| {
            folder
                .strip_prefix(from)
                .filter(|rest| rest.is_empty() || rest.starts_with('/'))
                .map(|rest| format!("{to}{rest}"))
        };
        for session in &mut self.list {
            if let Some(folder) = session.folder.as_deref().and_then(move_) {
                session.folder = Some(folder);
            }
        }
        for folder in &mut self.empty {
            if let Some(moved) = move_(folder) {
                *folder = moved;
            }
        }
        self.save();
    }

    /// Remove a folder and the sessions in it. They are returned to be forgotten.
    pub fn remove_folder(&mut self, path: &str) -> Vec<Session> {
        let inside = |folder: &str| folder == path || folder.starts_with(&format!("{path}/"));
        let (gone, kept): (Vec<Session>, Vec<Session>) = self.list.clone().into_iter().partition(|session| inside(session.path()));
        self.list = kept;
        self.empty.retain(|folder| !inside(folder));
        self.save();
        gone
    }

    /// Note that `address` was connected to.
    pub fn visited(&mut self, address: &str) {
        self.recent.retain(|known| known != address);
        self.recent.insert(0, address.to_owned());
        self.recent.truncate(16);
        self.save();
    }

    /// Pin a session name or address to the links bar.
    pub fn add_link(&mut self, target: &str) {
        let target = target.trim();
        if target.is_empty() || self.links.iter().any(|existing| existing == target) {
            return;
        }
        self.links.push(target.to_owned());
        self.save();
    }

    pub fn remove_link(&mut self, index: usize) {
        if index < self.links.len() {
            self.links.remove(index);
            self.save();
        }
    }

    /// Empty folders preserved for export.
    pub fn empty_folders(&self) -> &[String] {
        &self.empty
    }

    #[cfg(test)]
    pub fn for_test(path: PathBuf) -> Self {
        let _ = fs::remove_file(&path);
        Self { list: Vec::new(), recent: Vec::new(), links: Vec::new(), empty: Vec::new(), path }
    }

/// The password in the keychain, if the system keeps one.
    pub fn password(&self, session: &Session) -> Option<String> {
        keyring::Entry::new(SERVICE, &session.account()).ok()?.get_password().ok()
    }

    pub fn keep_password(&self, session: &Session, secret: &str) {
        if let Ok(entry) = keyring::Entry::new(SERVICE, &session.account()) {
            // A keychain that is not there is not a reason to refuse the connection.
            let _ = entry.set_password(secret);
        }
    }

    pub fn forget_password(&self, session: &Session) {
        if let Ok(entry) = keyring::Entry::new(SERVICE, &session.account()) {
            let _ = entry.delete_credential();
        }
    }
}

/// Where CrabShell keeps its files: the platform's configuration directory.
fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("crabshell")
}

/// The folder a folder is in: the part before its last `/`.
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_sessions() -> Sessions {
        let path = std::env::temp_dir().join(format!("crabshell-sessions-test-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        Sessions { list: Vec::new(), recent: Vec::new(), links: Vec::new(), empty: Vec::new(), path }
    }

    #[test]
    fn rename_folder_respects_path_boundaries() {
        let mut sessions = test_sessions();
        sessions.replace(None, Session { name: "a".into(), host: "h1".into(), user: "u".into(), folder: Some("Work".into()), ..Session::new() });
        sessions.replace(None, Session { name: "b".into(), host: "h2".into(), user: "u".into(), folder: Some("Work/Sub".into()), ..Session::new() });
        sessions.replace(None, Session { name: "c".into(), host: "h3".into(), user: "u".into(), folder: Some("Workshop".into()), ..Session::new() });

        sessions.rename_folder("Work", "Prod");

        let folders: Vec<(&str, &str)> = sessions.list.iter().map(|s| (s.name.as_str(), s.path())).collect();
        assert!(folders.contains(&("a", "Prod")));
        assert!(folders.contains(&("b", "Prod/Sub")));
        assert!(folders.contains(&("c", "Workshop")));
        let _ = fs::remove_file(&sessions.path);
    }

    #[test]
    fn replace_updates_existing_and_allows_distinct_sessions_for_same_address() {
        let mut sessions = test_sessions();
        let i = sessions.replace(None, Session { name: "Prod A".into(), host: "10.0.0.1".into(), user: "k".into(), ..Session::new() });
        let _j = sessions.replace(None, Session { name: "Prod B".into(), host: "10.0.0.1".into(), user: "k".into(), ..Session::new() });
        assert_eq!(sessions.list.len(), 2);

        // Editing the first session's host replaces it in place without leaving a duplicate.
        let mut edited = sessions.list[i].clone();
        edited.host = "10.0.0.2".into();
        sessions.replace(Some(i), edited);
        assert_eq!(sessions.list.len(), 2);
        assert!(sessions.list.iter().any(|s| s.name == "Prod A" && s.host == "10.0.0.2"));
        assert!(sessions.list.iter().any(|s| s.name == "Prod B" && s.host == "10.0.0.1"));
        let _ = fs::remove_file(&sessions.path);
    }
}
