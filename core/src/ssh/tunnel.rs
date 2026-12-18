//! SSH port forwarding: Local (`-L`), Remote (`-R`), and Dynamic SOCKS5 (`-D`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::{Client, runtime};

/// Type of SSH port-forwarding tunnel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForwardKind {
    Local,
    Remote,
    Dynamic,
}

/// Configuration for one SSH port-forwarding rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardSpec {
    pub kind: ForwardKind,
    pub bind_host: String,
    pub bind_port: u16,
    pub target_host: String,
    pub target_port: u16,
}

impl ForwardSpec {
    pub fn summary(&self) -> String {
        match self.kind {
            ForwardKind::Local => format!("L {}:{} -> {}:{}", self.bind_host, self.bind_port, self.target_host, self.target_port),
            ForwardKind::Remote => format!("R {}:{} -> {}:{}", self.bind_host, self.bind_port, self.target_host, self.target_port),
            ForwardKind::Dynamic => format!("D {}:{} (SOCKS5)", self.bind_host, self.bind_port),
        }
    }
}

/// Shared table mapping remotely forwarded ports to local target addresses.
pub(crate) type RemoteMap = Arc<Mutex<HashMap<u32, (String, u16)>>>;

/// A running port forward; dropping it shuts down its listener/registration.
pub struct ActiveForward {
    pub spec: ForwardSpec,
    stop: watch::Sender<bool>,
    status: Arc<Mutex<String>>,
    client: Arc<Client>,
}

impl ActiveForward {
    pub fn status(&self) -> String {
        self.status.lock().unwrap().clone()
    }

    pub fn stop(&self) {
        let _ = self.stop.send(true);
        if self.spec.kind == ForwardKind::Remote {
            let bind_host = self.spec.bind_host.clone();
            let bind_port = u32::from(self.spec.bind_port);
            let client = Arc::clone(&self.client);
            client.remote_forwards.lock().unwrap().remove(&bind_port);
            runtime().spawn(async move {
                let _ = client.handle.cancel_tcpip_forward(bind_host, bind_port).await;
            });
        }
        *self.status.lock().unwrap() = "Stopped".to_owned();
    }
}

impl Drop for ActiveForward {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

impl Client {
    /// Start an SSH port forward (Local `-L`, Remote `-R`, or Dynamic SOCKS5 `-D`).
    pub fn start_forward(self: &Arc<Self>, spec: ForwardSpec) -> Arc<ActiveForward> {
        let (stop, mut rx) = watch::channel(false);
        let status = Arc::new(Mutex::new("Starting…".to_owned()));
        let forward = Arc::new(ActiveForward {
            spec: spec.clone(),
            stop,
            status: Arc::clone(&status),
            client: Arc::clone(self),
        });
        let client = Arc::clone(self);
        runtime().spawn(async move {
            match spec.kind {
                ForwardKind::Local => run_local(client, spec, status, &mut rx).await,
                ForwardKind::Dynamic => run_dynamic(client, spec, status, &mut rx).await,
                ForwardKind::Remote => run_remote(client, spec, status, &mut rx).await,
            }
        });
        forward
    }
}

async fn run_local(client: Arc<Client>, spec: ForwardSpec, status: Arc<Mutex<String>>, stop: &mut watch::Receiver<bool>) {
    let bind = format!("{}:{}", spec.bind_host, spec.bind_port);
    let listener = match TcpListener::bind(&bind).await {
        Ok(listener) => listener,
        Err(error) => {
            *status.lock().unwrap() = format!("Bind failed: {error}");
            return;
        },
    };
    *status.lock().unwrap() = format!("Listening on {bind}");
    loop {
        tokio::select! {
            _ = stop.changed() => {
                if *stop.borrow() {
                    break;
                }
            },
            accepted = listener.accept() => {
                let Ok((mut tcp, peer)) = accepted else { break };
                let handle = Arc::clone(&client.handle);
                let host = spec.target_host.clone();
                let port = u32::from(spec.target_port);
                runtime().spawn(async move {
                    if let Ok(channel) = handle.channel_open_direct_tcpip(host, port, peer.ip().to_string(), u32::from(peer.port())).await {
                        let mut stream = channel.into_stream();
                        let _ = tokio::io::copy_bidirectional(&mut tcp, &mut stream).await;
                    }
                });
            }
        }
    }
}

async fn run_dynamic(client: Arc<Client>, spec: ForwardSpec, status: Arc<Mutex<String>>, stop: &mut watch::Receiver<bool>) {
    let bind = format!("{}:{}", spec.bind_host, spec.bind_port);
    let listener = match TcpListener::bind(&bind).await {
        Ok(listener) => listener,
        Err(error) => {
            *status.lock().unwrap() = format!("Bind failed: {error}");
            return;
        },
    };
    *status.lock().unwrap() = format!("SOCKS5 on {bind}");
    loop {
        tokio::select! {
            _ = stop.changed() => {
                if *stop.borrow() {
                    break;
                }
            },
            accepted = listener.accept() => {
                let Ok((tcp, peer)) = accepted else { break };
                let handle = Arc::clone(&client.handle);
                runtime().spawn(async move {
                    let _ = handle_socks5(tcp, peer, handle).await;
                });
            }
        }
    }
}

async fn run_remote(client: Arc<Client>, spec: ForwardSpec, status: Arc<Mutex<String>>, stop: &mut watch::Receiver<bool>) {
    let port = u32::from(spec.bind_port);
    client.remote_forwards.lock().unwrap().insert(port, (spec.target_host.clone(), spec.target_port));
    match client.handle.tcpip_forward(spec.bind_host.clone(), port).await {
        Ok(_) => {
            *status.lock().unwrap() = format!("Remote {}:{} active", spec.bind_host, spec.bind_port);
        },
        Err(error) => {
            client.remote_forwards.lock().unwrap().remove(&port);
            *status.lock().unwrap() = format!("Remote forward refused: {error}");
            return;
        },
    }
    let _ = stop.changed().await;
    client.remote_forwards.lock().unwrap().remove(&port);
    let _ = client.handle.cancel_tcpip_forward(spec.bind_host, port).await;
}

/// Minimal RFC 1928 SOCKS5 CONNECT handler forwarding TCP streams over SSH `direct-tcpip`.
async fn handle_socks5(
    mut tcp: TcpStream,
    peer: std::net::SocketAddr,
    handle: Arc<russh::client::Handle<super::HostCheck>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut header = [0u8; 2];
    tcp.read_exact(&mut header).await?;
    if header[0] != 0x05 {
        return Ok(());
    }
    let mut methods = vec![0u8; usize::from(header[1])];
    tcp.read_exact(&mut methods).await?;
    // Reply: SOCKS5, no authentication required (0x00).
    tcp.write_all(&[0x05, 0x00]).await?;

    let mut req = [0u8; 4];
    tcp.read_exact(&mut req).await?;
    if req[0] != 0x05 || req[1] != 0x01 {
        tcp.write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
        return Ok(());
    }
    let host = match req[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            tcp.read_exact(&mut ip).await?;
            std::net::Ipv4Addr::from(ip).to_string()
        },
        0x03 => {
            let mut len = [0u8; 1];
            tcp.read_exact(&mut len).await?;
            let mut domain = vec![0u8; usize::from(len[0])];
            tcp.read_exact(&mut domain).await?;
            String::from_utf8_lossy(&domain).into_owned()
        },
        0x04 => {
            let mut ip = [0u8; 16];
            tcp.read_exact(&mut ip).await?;
            std::net::Ipv6Addr::from(ip).to_string()
        },
        _ => {
            tcp.write_all(&[0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
            return Ok(());
        },
    };
    let mut port_buf = [0u8; 2];
    tcp.read_exact(&mut port_buf).await?;
    let port = u16::from_be_bytes(port_buf);

    match handle.channel_open_direct_tcpip(host, u32::from(port), peer.ip().to_string(), u32::from(peer.port())).await {
        Ok(channel) => {
            tcp.write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
            let mut stream = channel.into_stream();
            let _ = tokio::io::copy_bidirectional(&mut tcp, &mut stream).await;
        },
        Err(_) => {
            tcp.write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
        },
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_spec_summaries() {
        let local = ForwardSpec {
            kind: ForwardKind::Local,
            bind_host: "127.0.0.1".into(),
            bind_port: 8080,
            target_host: "10.0.0.2".into(),
            target_port: 80,
        };
        assert_eq!(local.summary(), "L 127.0.0.1:8080 -> 10.0.0.2:80");

        let remote = ForwardSpec { kind: ForwardKind::Remote, ..local.clone() };
        assert_eq!(remote.summary(), "R 127.0.0.1:8080 -> 10.0.0.2:80");

        let dynamic = ForwardSpec { kind: ForwardKind::Dynamic, ..local };
        assert_eq!(dynamic.summary(), "D 127.0.0.1:8080 (SOCKS5)");
    }
}
