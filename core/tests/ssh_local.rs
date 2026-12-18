//! CrabShell against a real OpenSSH server on this machine.
//!
//! Ignored by default because it needs a server and a key it accepts.
//! `tools/sshd-test.sh` sets both up on port 2222; then run
//!
//! ```text
//! CRABSHELL_SSH_TEST_KEY=/tmp/crabshell-sshd/client_ed25519 \
//! CRABSHELL_SSH_TEST_USER=$USER \
//!     cargo test -p crabcore --release --test ssh_local -- --ignored --nocapture
//! ```

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crabcore::Shell;
use crabcore::pty::{ExitStatus, Size};
use crabcore::ssh::{self, Answer, ConnectError, Methods, RemoteShell, Request, Session};

const HOST: &str = "127.0.0.1";
const PORT: u16 = 2222;

/// The tests set `CRABSHELL_KNOWN_HOSTS`, which is process-wide, so they take turns.
static ENVIRONMENT: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn environment() -> std::sync::MutexGuard<'static, ()> {
    ENVIRONMENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn size() -> Size {
    Size { cols: 80, rows: 24, cell_width: 0, cell_height: 0 }
}

/// Answer what the connection asks, saying yes to a new host key, and wait for the shell.
fn connect(session: Session) -> Result<RemoteShell, ConnectError> {
    let connecting = ssh::connect(session, size(), Arc::new(|| ()));
    let started = Instant::now();
    loop {
        while let Ok(request) = connecting.requests.try_recv() {
            println!("asked: {request:?}");
            match request {
                Request::HostKey { .. } => connecting.answer(Answer::Yes),
                Request::Secret { .. } => connecting.answer(Answer::Text("no password".into())),
                Request::HostKeyChanged { .. } => connecting.answer(Answer::No),
            }
        }
        match connecting.ready.try_recv() {
            Ok(result) => return result,
            Err(std::sync::mpsc::TryRecvError::Empty) if started.elapsed() < Duration::from_secs(30) => {
                std::thread::sleep(Duration::from_millis(20));
            },
            Err(std::sync::mpsc::TryRecvError::Empty) => panic!("the connection did not finish"),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => panic!("the connection stopped without saying how"),
        }
    }
}

#[test]
#[ignore = "needs an SSH server; see the top of this file"]
fn runs_a_shell_and_refuses_a_changed_host_key() {
    let _environment = environment();
    let key = std::env::var("CRABSHELL_SSH_TEST_KEY").expect("CRABSHELL_SSH_TEST_KEY");
    let user = std::env::var("CRABSHELL_SSH_TEST_USER").expect("CRABSHELL_SSH_TEST_USER");
    let known = std::env::temp_dir().join(format!("crabshell-known-hosts-{}", std::process::id()));
    let _ = std::fs::remove_file(&known);
    // SAFETY: this test runs on its own, so nothing else reads the environment.
    unsafe { std::env::set_var("CRABSHELL_KNOWN_HOSTS", &known) };

    let session = Session { host: HOST.into(), port: PORT, user, key: Some(key.clone().into()), secret: None, methods: Methods::ALL, ..Default::default() };
    let shell = connect(session.clone()).expect("the shell should come up");

    shell.write(b"echo marker-$((6*7))\n");
    let text = read_until(&shell, "marker-42");
    assert!(text.contains("marker-42"), "the shell did not answer: {text:?}");

    let _ = shell.resize(Size { cols: 100, rows: 40, cell_width: 0, cell_height: 0 });
    shell.write(b"stty size\n");
    let text = read_until(&shell, "40 100");
    assert!(text.contains("40 100"), "the size did not reach the far end: {text:?}");

    shell.write(b"exit\n");
    let started = Instant::now();
    let status = loop {
        if let Some(status) = shell.exit_status().unwrap() {
            break status;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "the shell did not end");
        std::thread::sleep(Duration::from_millis(20));
    };
    println!("ended {status}");
    assert_eq!(status, ExitStatus::Code(0));

    // A host whose key is not the recorded one is refused.
    let public = std::fs::read_to_string(format!("{key}.pub")).expect("the key's public half");
    let parts: Vec<&str> = public.split_whitespace().collect();
    let mut file = std::fs::File::create(&known).unwrap();
    // An ed25519 key that is not the server's, so only the key itself differs.
    writeln!(file, "[{HOST}]:{PORT} {} {}", parts[0], parts[1]).unwrap();
    drop(file);

    match connect(session) {
        Err(ConnectError::Cancelled) => (),
        Err(other) => panic!("a changed key gave the wrong error: {other}"),
        Ok(_) => panic!("a changed key was accepted"),
    }
}

/// Read from the shell until `wanted` shows up, or the shell ends.
fn read_until(shell: &RemoteShell, wanted: &str) -> String {
    let mut text = String::new();
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        let mut bytes = Vec::new();
        shell.collect_output(&mut bytes);
        text.push_str(&String::from_utf8_lossy(&bytes));
        if text.contains(wanted) || shell.exit_status().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    text
}

#[test]
#[ignore = "needs an SSH server; see the top of this file"]
fn moves_files() {
    let _environment = environment();
    let key = std::env::var("CRABSHELL_SSH_TEST_KEY").expect("CRABSHELL_SSH_TEST_KEY");
    let user = std::env::var("CRABSHELL_SSH_TEST_USER").expect("CRABSHELL_SSH_TEST_USER");
    let known = std::env::temp_dir().join(format!("crabshell-known-hosts-files-{}", std::process::id()));
    let _ = std::fs::remove_file(&known);
    // SAFETY: this test runs on its own, so nothing else reads the environment.
    unsafe { std::env::set_var("CRABSHELL_KNOWN_HOSTS", &known) };

    let session = Session { host: HOST.into(), port: PORT, user, key: Some(key.into()), secret: None, methods: Methods::ALL, ..Default::default() };
    let shell = connect(session).expect("the shell should come up");
    let client = shell.client();
    let home = client.home().expect("the home directory");
    let name = format!("crabshell-test-{}.bin", std::process::id());
    let remote = format!("{home}/{name}");

    let here = std::env::temp_dir().join(format!("crabshell-sftp-{}", std::process::id()));
    std::fs::create_dir_all(&here).unwrap();
    let local = here.join(&name);
    let data: Vec<u8> = (0..1024 * 1024).map(|index| (index * 31 % 251) as u8).collect();
    std::fs::write(&local, &data).unwrap();

    let progress = client.upload(local.clone(), remote.clone());
    assert_eq!(wait(&progress), Some(Ok(())), "the upload failed");
    let listed = client.list(home.clone()).expect("a listing");
    let entry = listed.iter().find(|entry| entry.name == name).expect("the uploaded file in the listing");
    assert_eq!(entry.size, data.len() as u64);

    let back = here.join(format!("back-{name}"));
    let progress = client.download(remote.clone(), back.clone());
    assert_eq!(wait(&progress), Some(Ok(())), "the download failed");
    assert_eq!(std::fs::read(&back).unwrap(), data, "the file came back different");

    client.remove(remote).expect("removing the file");
    assert!(!client.list(home).unwrap().iter().any(|entry| entry.name == name), "the file is still there");
    let _ = std::fs::remove_dir_all(&here);
}

#[test]
#[ignore = "needs an SSH server; see the top of this file"]
fn sftp_recursive_dir_chmod_resume_and_local_tunnel() {
    let _environment = environment();
    let key = std::env::var("CRABSHELL_SSH_TEST_KEY").expect("CRABSHELL_SSH_TEST_KEY");
    let user = std::env::var("CRABSHELL_SSH_TEST_USER").expect("CRABSHELL_SSH_TEST_USER");
    let known = std::env::temp_dir().join(format!("crabshell-known-hosts-adv-{}", std::process::id()));
    let _ = std::fs::remove_file(&known);
    // SAFETY: this test runs on its own, so nothing else reads the environment.
    unsafe { std::env::set_var("CRABSHELL_KNOWN_HOSTS", &known) };

    let session = Session { host: HOST.into(), port: PORT, user, key: Some(key.into()), secret: None, methods: Methods::ALL, ..Default::default() };
    let shell = connect(session).expect("the shell should come up");
    let client = shell.client();
    let home = client.home().expect("home dir");

    // 1. Recursive upload_dir + chmod_async + download_dir + recursive remove_async.
    let base = std::env::temp_dir().join(format!("crabshell-dir-{}", std::process::id()));
    let src = base.join("src");
    let nested = src.join("sub");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(src.join("a.txt"), b"alpha-content").unwrap();
    std::fs::write(nested.join("b.txt"), b"beta-content-12345").unwrap();

    let remote_dir = format!("{home}/crabshell-tree-{}", std::process::id());
    let up = client.upload_dir(src.clone(), remote_dir.clone());
    assert_eq!(wait(&up), Some(Ok(())), "upload_dir failed");

    let remote_a = format!("{remote_dir}/a.txt");
    let chmod_rx = client.chmod_async(remote_a.clone(), 0o600);
    assert_eq!(chmod_rx.recv_timeout(Duration::from_secs(10)).unwrap(), Ok(()), "chmod failed");
    let entries = client.list(remote_dir.clone()).expect("list remote dir");
    let entry_a = entries.iter().find(|e| e.name == "a.txt").expect("a.txt in remote dir");
    assert_eq!(entry_a.permissions.map(|m| m & 0o777), Some(0o600));

    let dst = base.join("dst");
    let down = client.download_dir(remote_dir.clone(), dst.clone());
    assert_eq!(wait(&down), Some(Ok(())), "download_dir failed");
    assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), b"alpha-content");
    assert_eq!(std::fs::read(dst.join("sub/b.txt")).unwrap(), b"beta-content-12345");

    // Resume upload_at from halfway.
    let full = b"0123456789ABCDEF0123456789abcdef";
    let local_res = base.join("resume.bin");
    std::fs::write(&local_res, full).unwrap();
    let remote_res = format!("{remote_dir}/resume.bin");
    std::fs::write(base.join("half.bin"), &full[..12]).unwrap();
    assert_eq!(wait(&client.upload(base.join("half.bin"), remote_res.clone())), Some(Ok(())));
    assert_eq!(wait(&client.upload_at(local_res, remote_res.clone(), 12)), Some(Ok(())));
    let dl_res = base.join("dl-resume.bin");
    assert_eq!(wait(&client.download(remote_res, dl_res.clone())), Some(Ok(())));
    assert_eq!(std::fs::read(&dl_res).unwrap(), full);

    let rm_rx = client.remove_async(remote_dir.clone(), true);
    assert_eq!(rm_rx.recv_timeout(Duration::from_secs(15)).unwrap(), Ok(()), "recursive remove failed");
    let _ = std::fs::remove_dir_all(&base);

    // 2. Local (-L) SSH port forwarding against an ephemeral local echo server.
    let echo = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let echo_port = echo.local_addr().unwrap().port();
    let echo_handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = echo.accept() {
            use std::io::Read;
            let mut buf = [0u8; 64];
            if let Ok(n) = stream.read(&mut buf) {
                let _ = stream.write_all(&buf[..n]);
            }
        }
    });

    // Pick a free local bind port.
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let bind_port = probe.local_addr().unwrap().port();
    drop(probe);

    let forward = client.start_forward(crabcore::ssh::ForwardSpec {
        kind: crabcore::ssh::ForwardKind::Local,
        bind_host: "127.0.0.1".into(),
        bind_port,
        target_host: "127.0.0.1".into(),
        target_port: echo_port,
    });
    let started = Instant::now();
    while !forward.status().starts_with("Listening") && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(forward.status().starts_with("Listening"), "tunnel status: {}", forward.status());

    let mut conn = std::net::TcpStream::connect(("127.0.0.1", bind_port)).expect("connect through tunnel");
    conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    conn.write_all(b"ping-crab-shell").unwrap();
    let mut reply = [0u8; 32];
    let n = std::io::Read::read(&mut conn, &mut reply).unwrap();
    assert_eq!(&reply[..n], b"ping-crab-shell");
    forward.stop();
    let _ = echo_handle.join();
}

/// Wait for a transfer to end, and say how.
fn wait(progress: &std::sync::Arc<crabcore::ssh::Progress>) -> Option<Result<(), String>> {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(30) {
        if let Some(result) = progress.result() {
            return Some(result);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    None
}
