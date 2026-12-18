//! SSH: a shell on another computer.
//!
//! The connection is made on a background runtime, because the user may have to
//! answer something first: the fingerprint of a host never seen before, or a
//! password. [`connect`] returns at once with the two ends of that conversation,
//! and the ready [`RemoteShell`] when it is up.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use russh::client::{self, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::agent::client::AgentClient;
use russh::keys::known_hosts::{check_known_hosts_path, learn_known_hosts_path};
use russh::keys::{self, Algorithm, EcdsaCurve, HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{ChannelMsg, MethodKind, Sig, cipher, compression, kex, mac};
use tokio::sync::mpsc as tchannel;

mod files;
mod tunnel;

pub use files::{Entry, Progress};
pub use tunnel::{ActiveForward, ForwardKind, ForwardSpec};

use crate::output::Output;
use crate::pty::{ExitStatus, Size, Waker};
use crate::shell::Shell;

/// How long a connection may take to be up.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

/// What to connect to, and how to log in.
#[derive(Clone, Debug, Default)]
pub struct Session {
    pub host: String,
    pub port: u16,
    pub user: String,
    /// A private key file, if the session has one.
    pub key: Option<PathBuf>,
    /// A password or key passphrase from the keychain. It is asked for when it is not here
    /// or does not work.
    pub secret: Option<String>,
    /// The ways this session may log in.
    pub methods: Methods,
    /// Optional jump host session to tunnel this connection through.
    pub jump: Option<Box<Session>>,
    /// Optional HTTP CONNECT (`http://host:port`) or SOCKS5 (`socks5://host:port`) proxy.
    pub proxy: Option<String>,
    /// Request SSH agent forwarding on the shell channel.
    pub agent_forwarding: bool,
}

/// The ways a session may log in. Both are tried unless the session says otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Methods {
    /// The keys of the agent, then the key files.
    pub public_key: bool,
    /// A password, which also answers the server's questions.
    pub password: bool,
}

impl Methods {
    pub const ALL: Self = Self { public_key: true, password: true };
}

/// Something the user has to answer before the connection can go on.
#[derive(Clone, Debug)]
pub enum Request {
    /// The host was never connected to before.
    HostKey { host: String, port: u16, fingerprint: String, algorithm: String },
    /// The host answers with another key than the one it did before, which is
    /// either a reinstalled server or an attack. The connection is refused either
    /// way; this lets the user know why.
    HostKeyChanged { host: String, port: u16, fingerprint: String, algorithm: String },
    /// A password or a key passphrase.
    Secret { prompt: String, kind: Secret },
}

/// What a [`Request::Secret`] is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Secret {
    Password,
    Passphrase,
    /// A one-time challenge such as an OTP / 2FA code that should never be saved.
    Challenge,
}

#[derive(Debug)]
pub enum Answer {
    /// Yes, and remember it.
    Yes,
    /// Yes, for this connection only.
    Once,
    No,
    Text(String),
}

/// Why a connection could not be made.
#[derive(Debug)]
pub enum ConnectError {
    /// The user said no, or closed the window.
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "The connection was cancelled."),
            Self::Failed(why) => write!(f, "{why}"),
        }
    }
}

/// A connection that is being made.
pub struct Connecting {
    /// What the connection needs to know from the user, as it needs it.
    pub requests: Receiver<Request>,
    /// The shell, or why there is none.
    pub ready: Receiver<Result<RemoteShell, ConnectError>>,
    answers: tchannel::UnboundedSender<Answer>,
}

impl Connecting {
    /// Answer the oldest [`Request`] that is still waiting.
    pub fn answer(&self, answer: Answer) {
        let _ = self.answers.send(answer);
    }
}

/// Connect, and return at once: the work goes on in the background runtime.
pub fn connect(session: Session, size: Size, waker: Waker) -> Connecting {
    let (requests, request_rx) = channel();
    let (answers, answer_rx) = tchannel::unbounded_channel();
    let (ready, ready_rx) = channel();
    let asker = Asker {
        requests,
        answers: Arc::new(tokio::sync::Mutex::new(answer_rx)),
        waker: waker.clone(),
    };
    runtime().spawn(async move {
        let result = open(session, size, asker).await;
        let _ = ready.send(result);
        waker();
    });
    Connecting { requests: request_rx, ready: ready_rx, answers }
}

/// A connection to another computer, shared by the shell and the file transfers
/// that run over it.
pub struct Client {
    handle: Arc<Handle<HostCheck>>,
    sftp: tokio::sync::Mutex<Option<Arc<russh_sftp::client::SftpSession>>>,
    remote_forwards: tunnel::RemoteMap,
    pub session: Session,
}

/// A shell on the far end of an SSH connection.
#[derive(Clone)]
pub struct RemoteShell(Arc<Inner>);

impl RemoteShell {
    /// The connection the shell runs on, for files as well.
    pub fn client(&self) -> Arc<Client> {
        Arc::clone(&self.0.client)
    }
}

struct Inner {
    client: Arc<Client>,
    input: tchannel::UnboundedSender<Vec<u8>>,
    resize: tchannel::UnboundedSender<(u32, u32)>,
    control: tchannel::UnboundedSender<Control>,
    output: Arc<Output>,
    exit: Arc<Mutex<Option<ExitStatus>>>,
}

enum Control {
    Terminate,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.output.close();
    }
}

impl Shell for RemoteShell {
    fn collect_output(&self, into: &mut Vec<u8>) {
        self.0.output.copy_to(into);
    }

    fn write(&self, bytes: &[u8]) {
        let _ = self.0.input.send(bytes.to_vec());
    }

    fn resize(&self, size: Size) -> std::io::Result<()> {
        let _ = self.0.resize.send((u32::from(size.cols), u32::from(size.rows)));
        Ok(())
    }

    fn exit_status(&self) -> std::io::Result<Option<ExitStatus>> {
        Ok(self.0.exit.lock().unwrap().clone())
    }

    fn kill(&self) -> std::io::Result<()> {
        let _ = self.0.control.send(Control::Terminate);
        Ok(())
    }
}

/// The runtime every connection and session runs on, started when one is first needed.
pub(crate) fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("ssh")
            .enable_all()
            .build()
            .expect("the SSH runtime could not be started")
    })
}

/// Asks the application what the user says.
#[derive(Clone)]
struct Asker {
    requests: Sender<Request>,
    answers: Arc<tokio::sync::Mutex<tchannel::UnboundedReceiver<Answer>>>,
    waker: Waker,
}

impl Asker {
    /// Put the question to the user, and wait for the answer. `None` when the window is gone.
    async fn ask(&self, request: Request) -> Option<Answer> {
        self.requests.send(request).ok()?;
        (self.waker)();
        self.answers.lock().await.recv().await
    }
}

/// What the server has to prove before the connection is trusted, plus callbacks
/// for remote port-forwarding and agent-forwarding channels.
pub(crate) struct HostCheck {
    host: String,
    port: u16,
    known_hosts: Option<PathBuf>,
    asker: Asker,
    cancelled: Arc<AtomicBool>,
    host_error: Arc<Mutex<Option<String>>>,
    remote_forwards: tunnel::RemoteMap,
    agent_forwarding: bool,
}

impl client::Handler for HostCheck {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let public = key.public_key();
        let details = || (public.fingerprint(HashAlg::Sha256).to_string(), public.algorithm().to_string());
        let host = self.host.clone();
        let port = self.port;
        let (fingerprint, algorithm) = details();
        let unknown = Request::HostKey { host, port, fingerprint, algorithm };

        // Without a known hosts file there is nothing to compare against, so the
        // first key is the one to confirm.
        let Some(path) = &self.known_hosts else {
            let accepted = matches!(self.asker.ask(unknown).await, Some(Answer::Yes | Answer::Once));
            if !accepted {
                self.cancelled.store(true, Ordering::Relaxed);
            }
            return Ok(accepted);
        };

        match check_known_hosts_path(&self.host, self.port, &public, path) {
            Ok(true) => Ok(true),
            Ok(false) => match self.asker.ask(unknown).await {
                Some(Answer::Yes) => {
                    // Recording it is what makes the next connection certain.
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = learn_known_hosts_path(&self.host, self.port, &public, path);
                    Ok(true)
                },
                Some(Answer::Once) => Ok(true),
                _ => {
                    self.cancelled.store(true, Ordering::Relaxed);
                    Ok(false)
                },
            },
            Err(keys::Error::KeyChanged { .. }) => {
                let host = self.host.clone();
                let port = self.port;
                let (fingerprint, algorithm) = details();
                // Whatever the user answers: a host that changed its key is not
                // trusted on the strength of a dialog.
                let _ = self.asker.ask(Request::HostKeyChanged { host, port, fingerprint, algorithm }).await;
                self.cancelled.store(true, Ordering::Relaxed);
                Ok(false)
            },
            Err(error) => {
                *self.host_error.lock().unwrap() = Some(format!("Could not verify {}: {error}", path.display()));
                Ok(false)
            },
        }
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        open: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let target = self.remote_forwards.lock().unwrap().get(&connected_port).cloned();
        if let Some((host, port)) = target {
            open.accept().await;
            runtime().spawn(async move {
                if let Ok(mut local) = tokio::net::TcpStream::connect((host.as_str(), port)).await {
                    let mut remote = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut local, &mut remote).await;
                }
            });
        }
        Ok(())
    }

    #[cfg(unix)]
    async fn server_channel_open_agent_forward(
        &mut self,
        channel: russh::Channel<client::Msg>,
        open: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        if !self.agent_forwarding {
            return Ok(());
        }
        if let Ok(sock) = std::env::var("SSH_AUTH_SOCK") {
            open.accept().await;
            runtime().spawn(async move {
                if let Ok(mut agent) = tokio::net::UnixStream::connect(sock).await {
                    let mut remote = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut agent, &mut remote).await;
                }
            });
        }
        Ok(())
    }
}

async fn open(session: Session, size: Size, asker: Asker) -> Result<RemoteShell, ConnectError> {
    let remote_forwards = Arc::new(Mutex::new(std::collections::HashMap::new()));
    let handle = connect_handle(&session, &asker, Arc::clone(&remote_forwards)).await?;

    let client = Arc::new(Client {
        handle: Arc::new(handle),
        sftp: tokio::sync::Mutex::new(None),
        remote_forwards,
        session,
    });
    let shell = open_shell(&client, size, asker.waker.clone()).await?;
    (asker.waker)();
    Ok(shell)
}

fn connect_handle<'a>(
    session: &'a Session,
    asker: &'a Asker,
    remote_forwards: tunnel::RemoteMap,
) -> std::pin::Pin<Box<dyn Future<Output = Result<Handle<HostCheck>, ConnectError>> + Send + 'a>> {
    Box::pin(async move {
        let cancelled = Arc::new(AtomicBool::new(false));
        let host_error = Arc::new(Mutex::new(None));
        let handler = HostCheck {
            host: session.host.clone(),
            port: session.port,
            known_hosts: known_hosts(),
            asker: asker.clone(),
            cancelled: Arc::clone(&cancelled),
            host_error: Arc::clone(&host_error),
            remote_forwards,
            agent_forwarding: session.agent_forwarding,
        };
        let cfg = Arc::new(config());
        let connect_result = if let Some(jump) = &session.jump {
            let jump_map = Arc::new(Mutex::new(std::collections::HashMap::new()));
            let jump_handle = connect_handle(jump, asker, jump_map).await?;
            let channel = jump_handle
                .channel_open_direct_tcpip(session.host.clone(), u32::from(session.port), "127.0.0.1", 0)
                .await
                .map_err(|error| ConnectError::Failed(format!("Jump host could not reach {}:{}: {error}", session.host, session.port)))?;
            let stream = channel.into_stream();
            tokio::time::timeout(CONNECT_TIMEOUT, client::connect_stream(cfg, stream, handler)).await
        } else if let Some(proxy) = session.proxy.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let stream = dial_proxy(proxy, &session.host, session.port).await?;
            tokio::time::timeout(CONNECT_TIMEOUT, client::connect_stream(cfg, stream, handler)).await
        } else {
            let address = (session.host.clone(), session.port);
            tokio::time::timeout(CONNECT_TIMEOUT, client::connect(cfg, address, handler)).await
        };

        let mut handle = match connect_result {
            Ok(Ok(handle)) => handle,
            Ok(Err(_)) if cancelled.load(Ordering::Relaxed) => return Err(ConnectError::Cancelled),
            Ok(Err(error)) => {
                if let Some(why) = host_error.lock().unwrap().take() {
                    return Err(ConnectError::Failed(why));
                }
                return Err(ConnectError::Failed(format!("Could not connect to {}:{}: {error}", session.host, session.port)));
            },
            Err(_) => {
                return Err(ConnectError::Failed(format!("Connecting to {}:{} took too long.", session.host, session.port)));
            },
        };

        authenticate(&mut handle, session, asker).await?;
        Ok(handle)
    })
}

/// Dial an HTTP CONNECT (`http://host:port`) or SOCKS5 (`socks5://host:port`) proxy.
async fn dial_proxy(proxy: &str, target_host: &str, target_port: u16) -> Result<tokio::net::TcpStream, ConnectError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (socks, addr) = if let Some(rest) = proxy.strip_prefix("socks5://") {
        (true, rest)
    } else if let Some(rest) = proxy.strip_prefix("http://") {
        (false, rest)
    } else {
        (false, proxy)
    };
    let mut tcp = tokio::time::timeout(CONNECT_TIMEOUT, tokio::net::TcpStream::connect(addr))
        .await
        .map_err(|_| ConnectError::Failed(format!("Proxy {proxy} timed out.")))?
        .map_err(|error| ConnectError::Failed(format!("Could not reach proxy {proxy}: {error}")))?;

    if socks {
        tcp.write_all(&[0x05, 0x01, 0x00]).await.map_err(|e| ConnectError::Failed(e.to_string()))?;
        let mut greeting = [0u8; 2];
        tcp.read_exact(&mut greeting).await.map_err(|e| ConnectError::Failed(e.to_string()))?;
        if greeting != [0x05, 0x00] {
            return Err(ConnectError::Failed(format!("SOCKS5 proxy {proxy} rejected no-auth handshake.")));
        }
        let host_bytes = target_host.as_bytes();
        if host_bytes.len() > 255 {
            return Err(ConnectError::Failed("Target hostname too long for SOCKS5.".to_owned()));
        }
        let mut req = Vec::with_capacity(7 + host_bytes.len());
        req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
        req.extend_from_slice(host_bytes);
        req.extend_from_slice(&target_port.to_be_bytes());
        tcp.write_all(&req).await.map_err(|e| ConnectError::Failed(e.to_string()))?;
        let mut rep = [0u8; 4];
        tcp.read_exact(&mut rep).await.map_err(|e| ConnectError::Failed(e.to_string()))?;
        if rep[1] != 0x00 {
            return Err(ConnectError::Failed(format!("SOCKS5 proxy could not connect to {target_host}:{target_port} (code {}).", rep[1])));
        }
        let skip = match rep[3] {
            0x01 => 4 + 2,
            0x04 => 16 + 2,
            0x03 => {
                let mut l = [0u8; 1];
                tcp.read_exact(&mut l).await.map_err(|e| ConnectError::Failed(e.to_string()))?;
                usize::from(l[0]) + 2
            },
            _ => 0,
        };
        let mut discard = vec![0u8; skip];
        tcp.read_exact(&mut discard).await.map_err(|e| ConnectError::Failed(e.to_string()))?;
    } else {
        let req = format!("CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\n\r\n");
        tcp.write_all(req.as_bytes()).await.map_err(|e| ConnectError::Failed(e.to_string()))?;
        let mut buf = Vec::new();
        let mut byte = [0u8; 1];
        while buf.len() < 4096 {
            tcp.read_exact(&mut byte).await.map_err(|e| ConnectError::Failed(e.to_string()))?;
            buf.push(byte[0]);
            if buf.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let first_line = String::from_utf8_lossy(&buf).lines().next().unwrap_or("").to_owned();
        if !first_line.contains(" 200") {
            return Err(ConnectError::Failed(format!("HTTP proxy refused CONNECT: {first_line}")));
        }
    }
    Ok(tcp)
}

/// Open a terminal channel and start the login shell on it.
async fn open_shell(client: &Arc<Client>, size: Size, waker: Waker) -> Result<RemoteShell, ConnectError> {
    let handle = &client.handle;
    let channel = handle
        .channel_open_session()
        .await
        .map_err(|error| ConnectError::Failed(format!("The server would not open a session: {error}")))?;
    channel
        .request_pty(false, "xterm-256color", u32::from(size.cols), u32::from(size.rows), 0, 0, &[])
        .await
        .map_err(|error| ConnectError::Failed(format!("The server refused a terminal: {error}")))?;
    if client.session.agent_forwarding {
        let _ = channel.agent_forward(false).await;
    }
    channel
        .request_shell(false)
        .await
        .map_err(|error| ConnectError::Failed(format!("The server refused a shell: {error}")))?;

    let (mut reader, writer) = channel.split();
    let output = Arc::new(Output::default());
    let exit = Arc::new(Mutex::new(None));
    let (input, mut writes) = tchannel::unbounded_channel::<Vec<u8>>();
    let (resize, mut resizes) = tchannel::unbounded_channel::<(u32, u32)>();
    let (control, mut controls) = tchannel::unbounded_channel::<Control>();

    let sink = Arc::clone(&output);
    let ended = Arc::clone(&exit);
    runtime().spawn(async move {
        let mut status = None;
        while let Some(message) = reader.wait().await {
            match message {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    sink.push_async(&data).await;
                    waker();
                },
                ChannelMsg::ExitStatus { exit_status } => status = Some(ExitStatus::Code(exit_status)),
                ChannelMsg::ExitSignal { signal_name, .. } => {
                    status = Some(ExitStatus::Signal(signal(signal_name)));
                },
                _ => (),
            }
        }
        *ended.lock().unwrap() = Some(status.unwrap_or(ExitStatus::Closed));
        waker();
    });

    runtime().spawn(async move {
        loop {
            tokio::select! {
                Some(bytes) = writes.recv() => {
                    if writer.data_bytes(bytes).await.is_err() {
                        break;
                    }
                },
                Some((cols, rows)) = resizes.recv() => {
                    let _ = writer.window_change(cols, rows, 0, 0).await;
                },
                Some(Control::Terminate) = controls.recv() => {
                    let _ = writer.signal(Sig::TERM).await;
                    let _ = writer.eof().await;
                },
                else => break,
            }
        }
        let _ = writer.close().await;
    });

    Ok(RemoteShell(Arc::new(Inner { client: Arc::clone(client), input, resize, control, output, exit })))
}

/// The algorithms CrabShell offers, in order of preference.
///
/// Only modern ones: the classic Plaintext Password of SSH's first decade, the
/// SHA-1 key exchanges and the CBC ciphers are not offered at all, and
/// compression is off because it costs more than it saves on a fast link.
fn config() -> client::Config {
    use russh::Preferred;
    client::Config {
        client_id: russh::SshId::Standard(Cow::Borrowed(concat!("SSH-2.0-CrabShell_", env!("CARGO_PKG_VERSION")))),
        preferred: Preferred {
            kex: Cow::Owned(vec![kex::CURVE25519, kex::CURVE25519_PRE_RFC_8731, kex::ECDH_SHA2_NISTP256]),
            key: Cow::Owned(vec![
                Algorithm::Ed25519,
                Algorithm::Ecdsa { curve: EcdsaCurve::NistP256 },
                Algorithm::Ecdsa { curve: EcdsaCurve::NistP384 },
                Algorithm::Ecdsa { curve: EcdsaCurve::NistP521 },
                Algorithm::Rsa { hash: Some(HashAlg::Sha512) },
                Algorithm::Rsa { hash: Some(HashAlg::Sha256) },
            ]),
            cipher: Cow::Owned(vec![
                cipher::CHACHA20_POLY1305,
                cipher::AES_256_GCM,
                cipher::AES_128_GCM,
                cipher::AES_256_CTR,
                cipher::AES_128_CTR,
            ]),
            mac: Cow::Owned(vec![
                mac::HMAC_SHA256_ETM,
                mac::HMAC_SHA512_ETM,
                mac::HMAC_SHA256,
                mac::HMAC_SHA512,
            ]),
            compression: Cow::Owned(vec![compression::NONE]),
            ..Preferred::default()
        },
        keepalive_interval: Some(Duration::from_secs(30)),
        keepalive_max: 3,
        nodelay: true,
        ..client::Config::default()
    }
}

/// The name of a signal, as a user knows it.
fn signal(signal_name: Sig) -> String {
    match signal_name {
        Sig::ABRT => "ABRT",
        Sig::ALRM => "ALRM",
        Sig::FPE => "FPE",
        Sig::HUP => "HUP",
        Sig::ILL => "ILL",
        Sig::INT => "INT",
        Sig::KILL => "KILL",
        Sig::PIPE => "PIPE",
        Sig::QUIT => "QUIT",
        Sig::SEGV => "SEGV",
        Sig::TERM => "TERM",
        Sig::USR1 => "USR1",
        Sig::Custom(name) => return name,
    }
    .to_owned()
}

/// The ways to log in a server said it takes, as in `publickey, password`.
fn list(methods: &russh::MethodSet) -> String {
    methods
        .iter()
        .map(|method| <&str>::from(method))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The user's known hosts file. `CRABSHELL_KNOWN_HOSTS` replaces it, which the
/// tests use.
fn known_hosts() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("CRABSHELL_KNOWN_HOSTS") {
        return Some(path.into());
    }
    dirs::home_dir().map(|home| home.join(".ssh").join("known_hosts"))
}

async fn authenticate(handle: &mut Handle<HostCheck>, session: &Session, asker: &Asker) -> Result<(), ConnectError> {
    let user = &session.user;
    let mut methods = None;
    if session.methods.public_key {
        methods = with_agent(handle, user).await?;
        if methods.is_none() {
            return Ok(());
        }
        methods = with_key(handle, session, asker).await?;
        if methods.is_none() {
            return Ok(());
        }
    }
    if !session.methods.password {
        return Err(ConnectError::Failed(format!(
            "{user}@{} did not accept a key, and this session does not use a password.",
            session.host,
        )));
    }

    // A password from the keychain is worth a try, but a stale one is not worth a dialog.
    if let Some(secret) = &session.secret {
        if password(handle, user, secret, None).await? {
            return Ok(());
        }
    }
    if let Some(Some(methods)) = &methods {
        let offered = methods.contains(&MethodKind::Password)
            || methods.contains(&MethodKind::KeyboardInteractive);
        if !offered {
            return Err(ConnectError::Failed(format!(
                "{user}@{} accepts {} to log in, which this session has no key or password for.",
                session.host,
                list(methods),
            )));
        }
    }
    for attempt in 0..3 {
        let prompt = if attempt == 0 {
            format!("Password for {user}@{}:", session.host)
        } else {
            format!("Password refused. Try again for {user}@{}:", session.host)
        };
        let secret = match asker.ask(Request::Secret { prompt, kind: Secret::Password }).await {
            Some(Answer::Text(secret)) => secret,
            _ => return Err(ConnectError::Cancelled),
        };
        if password(handle, user, &secret, Some(asker)).await? {
            return Ok(());
        }
    }
    Err(ConnectError::Failed(format!("{user}@{} refused the password.", session.host)))
}

/// Try every identity the agent holds. Returns `Some(methods)` when none worked,
/// with what the server said it would accept.
/// The hashes an RSA key is offered with, best first. Servers tell which ones they take
/// only once the login is over, and waiting for that costs a second on every connection.
/// A server that takes one of the two takes the other as well; an old one takes neither.
fn hashes(rsa: bool) -> &'static [Option<HashAlg>] {
    match rsa {
        true => &[Some(HashAlg::Sha512), Some(HashAlg::Sha256), None],
        // A key of any other kind is signed one way, which its name already says.
        false => &[None],
    }
}

async fn with_agent(handle: &mut Handle<HostCheck>, user: &str) -> Result<Option<Option<russh::MethodSet>>, ConnectError> {
    // Where the agent listens differs by system: SSH_AUTH_SOCK on Unix, and on Windows
    // the OpenSSH agent's named pipe or Pageant. `dynamic` gives all of them one type.
    #[cfg(unix)]
    let agent = AgentClient::connect_env().await.map(|agent| agent.dynamic());
    #[cfg(windows)]
    let agent = match AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await {
        Ok(agent) => Ok(agent.dynamic()),
        Err(_) => AgentClient::connect_pageant().await.map(|agent| agent.dynamic()),
    };
    #[cfg(not(any(unix, windows)))]
    let agent: Result<AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin>>, ()> = Err(());
    let Ok(mut agent) = agent else {
        return Ok(Some(None));
    };
    let Ok(identities) = agent.request_identities().await else {
        return Ok(Some(None));
    };
    let mut methods = None;
    for identity in identities {
        let key = identity.public_key().into_owned();
        let hashes = hashes(key.algorithm().is_rsa());
        for hash in hashes {
            match handle.authenticate_publickey_with(user, key.clone(), *hash, &mut agent).await {
                Ok(result) if result.success() => return Ok(None),
                Ok(client::AuthResult::Failure { remaining_methods, .. }) => methods = Some(remaining_methods),
                // A refused key, an agent that cannot sign, or a dead session: the next
                // identity or method may still work.
                _ => break,
            }
        }
    }
    Ok(Some(methods))
}

async fn with_key(handle: &mut Handle<HostCheck>, session: &Session, asker: &Asker) -> Result<Option<Option<russh::MethodSet>>, ConnectError> {
    let paths = key_paths(session);
    if paths.is_empty() {
        return Ok(Some(None));
    }
    let explicit = session.key.is_some();
    let mut methods = None;
    for path in paths {
        // Try unencrypted first, then the stored secret (which may actually be a login
        // password), before prompting for a passphrase.
        let key = match keys::load_secret_key(&path, None) {
            Ok(key) => key,
            Err(keys::Error::KeyIsEncrypted) => {
                if let Some(secret) = session.secret.as_deref()
                    && let Ok(key) = keys::load_secret_key(&path, Some(secret))
                {
                    key
                } else {
                    let mut unlocked = None;
                    for attempt in 0..3 {
                        let prompt = if attempt == 0 {
                            format!("Passphrase for {}:", path.display())
                        } else {
                            format!("Wrong passphrase. Try again for {}:", path.display())
                        };
                        let Some(Answer::Text(passphrase)) = asker.ask(Request::Secret { prompt, kind: Secret::Passphrase }).await else {
                            return Err(ConnectError::Cancelled);
                        };
                        if let Ok(key) = keys::load_secret_key(&path, Some(&passphrase)) {
                            unlocked = Some(key);
                            break;
                        }
                    }
                    match unlocked {
                        Some(key) => key,
                        None if explicit => {
                            return Err(ConnectError::Failed(format!("Could not unlock {}: wrong passphrase.", path.display())));
                        },
                        None => continue,
                    }
                }
            },
            Err(error) if explicit => return Err(ConnectError::Failed(format!("Could not read {}: {error}", path.display()))),
            // An unreadable default key in ~/.ssh should not block trying the rest or a password.
            Err(_) => continue,
        };
        let hashes = hashes(key.algorithm().is_rsa());
        for hash in hashes {
            let key = PrivateKeyWithHashAlg::new(Arc::new(key.clone()), *hash);
            match handle.authenticate_publickey(&session.user, key).await {
                Ok(result) if result.success() => return Ok(None),
                Ok(client::AuthResult::Failure { remaining_methods, .. }) => methods = Some(remaining_methods),
                Ok(_) => break,
                Err(error) => return Err(ConnectError::Failed(format!("The key was not accepted: {error}"))),
            }
        }
    }
    Ok(Some(methods))
}

/// The keys to try: the session's own, or the usual ones in `~/.ssh`, as OpenSSH would.
fn key_paths(session: &Session) -> Vec<PathBuf> {
    if let Some(path) = &session.key {
        return vec![path.clone()];
    }
    let Some(home) = dirs::home_dir() else { return Vec::new() };
    ["id_ed25519", "id_ecdsa", "id_rsa"]
        .iter()
        .map(|name| home.join(".ssh").join(name))
        .filter(|path| path.is_file())
        .collect()
}

/// Try the password, then keyboard-interactive (using `secret` on the first round,
/// and prompting the user for any follow-up questions such as OTP codes).
async fn password(handle: &mut Handle<HostCheck>, user: &str, secret: &str, asker: Option<&Asker>) -> Result<bool, ConnectError> {
    let failed = |error: russh::Error| ConnectError::Failed(format!("Logging in failed: {error}"));
    if handle.authenticate_password(user, secret).await.map_err(failed)?.success() {
        return Ok(true);
    }
    let mut response = handle.authenticate_keyboard_interactive_start(user, None).await.map_err(failed)?;
    let mut used_secret = false;
    for _ in 0..8 {
        match response {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                let mut answers = Vec::with_capacity(prompts.len());
                if !used_secret && prompts.len() == 1 {
                    used_secret = true;
                    answers.push(secret.to_owned());
                } else if let Some(asker) = asker {
                    for prompt in &prompts {
                        let text = prompt.prompt.trim();
                        let label = if text.is_empty() { format!("Response for {user}:") } else { text.to_owned() };
                        match asker.ask(Request::Secret { prompt: label, kind: Secret::Challenge }).await {
                            Some(Answer::Text(answer)) => answers.push(answer),
                            _ => return Err(ConnectError::Cancelled),
                        }
                    }
                } else {
                    return Ok(false);
                }
                response = handle.authenticate_keyboard_interactive_respond(answers).await.map_err(failed)?;
            },
        }
    }
    Ok(false)
}
