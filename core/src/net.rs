//! Additional shell transports: Telnet (RFC 854 TCP) and Unix Serial ports (`/dev/tty*`).

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::output::Output;
use crate::pty::{ExitStatus, Size, Waker};
use crate::shell::Shell;

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;
const OPT_ECHO: u8 = 1;
const OPT_SGA: u8 = 3;
const OPT_NAWS: u8 = 31;

/// A Telnet session implementing [`Shell`].
#[derive(Clone)]
pub struct TelnetShell(Arc<TelnetInner>);

struct TelnetInner {
    stream: TcpStream,
    input: Sender<Vec<u8>>,
    output: Arc<Output>,
    exit: Arc<Mutex<Option<ExitStatus>>>,
}

impl TelnetShell {
    pub fn connect(host: &str, port: u16, size: Size, waker: Waker) -> io::Result<Self> {
        let addr = (host, port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::AddrNotAvailable, format!("Could not resolve {host}:{port}")))?;
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(15))?;
        let _ = stream.set_nodelay(true);
        let mut reader = stream.try_clone()?;
        let mut writer = stream.try_clone()?;
        let output = Arc::new(Output::default());
        let exit = Arc::new(Mutex::new(None));
        let (input, pending) = channel::<Vec<u8>>();

        let tx_neg = input.clone();
        let arrived = Arc::clone(&output);
        let ended = Arc::clone(&exit);
        let wake_r = waker.clone();
        thread::Builder::new().name("telnet-read".into()).spawn(move || {
            let mut buf = [0u8; 8192];
            let mut clean = Vec::with_capacity(8192);
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        clean.clear();
                        let mut reply = Vec::new();
                        parse_telnet(&buf[..n], &mut clean, &mut reply, size);
                        if !reply.is_empty() {
                            let _ = tx_neg.send(reply);
                        }
                        if !clean.is_empty() {
                            arrived.push(&clean);
                            wake_r();
                        }
                    },
                }
            }
            *ended.lock().unwrap() = Some(ExitStatus::Closed);
            wake_r();
        })?;

        thread::Builder::new().name("telnet-write".into()).spawn(move || {
            for bytes in pending {
                if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
                    break;
                }
            }
        })?;

        Ok(Self(Arc::new(TelnetInner { stream, input, output, exit })))
    }
}

impl Drop for TelnetInner {
    fn drop(&mut self) {
        self.output.close();
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

impl Shell for TelnetShell {
    fn collect_output(&self, into: &mut Vec<u8>) {
        self.0.output.copy_to(into);
    }

    fn write(&self, bytes: &[u8]) {
        // Escape literal 0xFF bytes for Telnet.
        let mut out = Vec::with_capacity(bytes.len());
        for &b in bytes {
            out.push(b);
            if b == IAC {
                out.push(IAC);
            }
        }
        let _ = self.0.input.send(out);
    }

    fn resize(&self, size: Size) -> io::Result<()> {
        let cols = size.cols.to_be_bytes();
        let rows = size.rows.to_be_bytes();
        let _ = self.0.input.send(vec![IAC, SB, OPT_NAWS, cols[0], cols[1], rows[0], rows[1], IAC, SE]);
        Ok(())
    }

    fn exit_status(&self) -> io::Result<Option<ExitStatus>> {
        Ok(self.0.exit.lock().unwrap().clone())
    }

    fn kill(&self) -> io::Result<()> {
        let _ = self.0.stream.shutdown(Shutdown::Both);
        Ok(())
    }
}

fn parse_telnet(data: &[u8], clean: &mut Vec<u8>, reply: &mut Vec<u8>, size: Size) {
    let mut i = 0;
    while i < data.len() {
        if data[i] != IAC {
            clean.push(data[i]);
            i += 1;
            continue;
        }
        if i + 1 >= data.len() {
            break;
        }
        match data[i + 1] {
            IAC => {
                clean.push(IAC);
                i += 2;
            },
            DO | DONT | WILL | WONT if i + 2 < data.len() => {
                let cmd = data[i + 1];
                let opt = data[i + 2];
                match (cmd, opt) {
                    (DO, OPT_NAWS) => {
                        let cols = size.cols.to_be_bytes();
                        let rows = size.rows.to_be_bytes();
                        reply.extend_from_slice(&[IAC, WILL, OPT_NAWS, IAC, SB, OPT_NAWS, cols[0], cols[1], rows[0], rows[1], IAC, SE]);
                    },
                    (DO, OPT_SGA) => reply.extend_from_slice(&[IAC, WILL, OPT_SGA]),
                    (DO, _) => reply.extend_from_slice(&[IAC, WONT, opt]),
                    (WILL, OPT_ECHO | OPT_SGA) => reply.extend_from_slice(&[IAC, DO, opt]),
                    (WILL, _) => reply.extend_from_slice(&[IAC, DONT, opt]),
                    _ => (),
                }
                i += 3;
            },
            SB => {
                i += 2;
                while i + 1 < data.len() && !(data[i] == IAC && data[i + 1] == SE) {
                    i += 1;
                }
                i = (i + 2).min(data.len());
            },
            _ => i += 2,
        }
    }
}

/// A serial-port terminal session (`/dev/ttyUSB0`, `/dev/ttyACM0`, etc. on Unix).
#[derive(Clone)]
pub struct SerialShell(Arc<SerialInner>);

struct SerialInner {
    input: Sender<Vec<u8>>,
    output: Arc<Output>,
    exit: Arc<Mutex<Option<ExitStatus>>>,
}

impl SerialShell {
    #[cfg(unix)]
    pub fn open(device: &str, baud: u32, waker: Waker) -> io::Result<Self> {
        use std::os::unix::io::AsRawFd;
        let file = std::fs::OpenOptions::new().read(true).write(true).open(device)?;
        configure_termios(file.as_raw_fd(), baud)?;
        let mut reader = file.try_clone()?;
        let mut writer = file;
        let output = Arc::new(Output::default());
        let exit = Arc::new(Mutex::new(None));
        let (input, pending) = channel::<Vec<u8>>();

        let arrived = Arc::clone(&output);
        let ended = Arc::clone(&exit);
        thread::Builder::new().name("serial-read".into()).spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        arrived.push(&buf[..n]);
                        waker();
                    },
                }
            }
            *ended.lock().unwrap() = Some(ExitStatus::Closed);
            waker();
        })?;

        thread::Builder::new().name("serial-write".into()).spawn(move || {
            for bytes in pending {
                if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
                    break;
                }
            }
        })?;

        Ok(Self(Arc::new(SerialInner { input, output, exit })))
    }

    #[cfg(not(unix))]
    pub fn open(_device: &str, _baud: u32, _waker: Waker) -> io::Result<Self> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Serial ports are currently supported on Unix/Linux."))
    }
}

impl Drop for SerialInner {
    fn drop(&mut self) {
        self.output.close();
    }
}

impl Shell for SerialShell {
    fn collect_output(&self, into: &mut Vec<u8>) {
        self.0.output.copy_to(into);
    }

    fn write(&self, bytes: &[u8]) {
        let _ = self.0.input.send(bytes.to_vec());
    }

    fn resize(&self, _size: Size) -> io::Result<()> {
        Ok(())
    }

    fn exit_status(&self) -> io::Result<Option<ExitStatus>> {
        Ok(self.0.exit.lock().unwrap().clone())
    }

    fn kill(&self) -> io::Result<()> {
        self.0.output.close();
        *self.0.exit.lock().unwrap() = Some(ExitStatus::Closed);
        Ok(())
    }
}

#[cfg(unix)]
fn configure_termios(fd: std::os::unix::io::RawFd, baud: u32) -> io::Result<()> {
    let speed = match baud {
        9_600 => libc::B9600,
        19_200 => libc::B19200,
        38_400 => libc::B38400,
        57_600 => libc::B57600,
        115_200 => libc::B115200,
        230_400 => libc::B230400,
        _ => libc::B115200,
    };
    unsafe {
        let mut tio: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut tio) != 0 {
            return Err(io::Error::last_os_error());
        }
        libc::cfmakeraw(&mut tio);
        libc::cfsetispeed(&mut tio, speed);
        libc::cfsetospeed(&mut tio, speed);
        tio.c_cflag |= libc::CLOCAL | libc::CREAD;
        if libc::tcsetattr(fd, libc::TCSANOW, &tio) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
