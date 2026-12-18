//! Files on the far end of an SSH connection over SFTP.

use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc::{self, Receiver}};
use std::time::Duration;

use russh::client::Handle;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use super::{Client, HostCheck, runtime};

/// How long one file operation may take to start talking.
const SETUP_TIMEOUT: Duration = Duration::from_secs(20);
/// Transfer buffer size per chunk.
const CHUNK: usize = 128 * 1024;

/// A file or directory on either end.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// Last-modified Unix timestamp in seconds, if available.
    pub modified: Option<u64>,
    /// POSIX permission bits (e.g. `0o755`), if available.
    pub permissions: Option<u32>,
}

/// How a transfer is going.
pub struct Progress {
    pub name: String,
    total: AtomicU64,
    done: AtomicU64,
    cancelled: AtomicBool,
    /// When the transfer began, for its speed.
    started: std::time::Instant,
    /// Starting byte offset (non-zero when resuming), subtracted when computing speed.
    base: u64,
    result: Mutex<Option<Result<(), String>>>,
}

impl Progress {
    fn new(name: String, total: u64) -> Self {
        Self::with_offset(name, total, 0)
    }

    fn with_offset(name: String, total: u64, offset: u64) -> Self {
        Self {
            name,
            total: AtomicU64::new(total),
            done: AtomicU64::new(offset),
            cancelled: AtomicBool::new(false),
            started: std::time::Instant::now(),
            base: offset,
            result: Mutex::new(None),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    /// Bytes a second transferred during this session.
    pub fn speed(&self) -> f64 {
        let seconds = self.started.elapsed().as_secs_f64();
        let moved = self.done().saturating_sub(self.base);
        if seconds < 0.05 { 0.0 } else { moved as f64 / seconds }
    }

    /// `None` while the transfer runs, then how it ended.
    pub fn result(&self) -> Option<Result<(), String>> {
        self.result.lock().unwrap().clone()
    }

    fn set_total(&self, total: u64) {
        self.total.store(total, Ordering::Relaxed);
    }

    fn finish(&self, result: Result<(), String>) {
        *self.result.lock().unwrap() = Some(result);
    }
}

impl Client {
    /// Return the cached SFTP session for short metadata operations, opening one lazily.
    async fn shared_sftp(self: &Arc<Self>) -> Result<Arc<SftpSession>, String> {
        let mut guard = self.sftp.lock().await;
        if let Some(session) = guard.as_ref() {
            return Ok(Arc::clone(session));
        }
        let fresh = Arc::new(open_sftp(Arc::clone(&self.handle)).await?);
        *guard = Some(Arc::clone(&fresh));
        Ok(fresh)
    }

    async fn drop_shared_sftp(self: &Arc<Self>) {
        *self.sftp.lock().await = None;
    }

    /// The directory a session starts in.
    pub fn home(self: &Arc<Self>) -> Result<String, String> {
        self.call(|sftp| async move {
            sftp.canonicalize(".").await.map_err(|error| format!("The home directory could not be read: {error}"))
        })
    }

    /// The directory a session starts in, asynchronously.
    pub fn home_async(self: &Arc<Self>) -> Receiver<Result<String, String>> {
        self.start(|sftp| async move { sftp.canonicalize(".").await.map_err(|error| error.to_string()) })
    }

    /// The entries of `path`, directories first and each group sorted by name.
    pub fn list(self: &Arc<Self>, path: String) -> Result<Vec<Entry>, String> {
        self.call(move |sftp| listing(sftp, path.clone()))
    }

    /// Like [`list`], without waiting: the answer comes back on the channel.
    pub fn list_async(self: &Arc<Self>, path: String) -> Receiver<Result<Vec<Entry>, String>> {
        self.start(move |sftp| listing(sftp, path.clone()))
    }

    pub fn create_dir(self: &Arc<Self>, path: String) -> Result<(), String> {
        self.call(move |sftp| {
            let path = path.clone();
            async move { sftp.create_dir(&path).await.map_err(|error| format!("{path} could not be created: {error}")) }
        })
    }

    pub fn create_dir_async(self: &Arc<Self>, path: String) -> Receiver<Result<(), String>> {
        self.start(move |sftp| {
            let path = path.clone();
            async move { sftp.create_dir(&path).await.map_err(|error| format!("{path} could not be created: {error}")) }
        })
    }

    pub fn remove(self: &Arc<Self>, path: String) -> Result<(), String> {
        self.call(move |sftp| {
            let path = path.clone();
            async move { sftp.remove_file(&path).await.map_err(|error| format!("{path} could not be removed: {error}")) }
        })
    }

    /// Remove a remote file, or recursively remove a directory and all its contents.
    pub fn remove_async(self: &Arc<Self>, path: String, dir: bool) -> Receiver<Result<(), String>> {
        self.start(move |sftp| {
            let path = path.clone();
            async move {
                if dir {
                    remove_dir_recursive(&sftp, &path).await
                } else {
                    sftp.remove_file(&path).await.map_err(|error| format!("{path} could not be removed: {error}"))
                }
            }
        })
    }

    pub fn rename_async(self: &Arc<Self>, from: String, to: String) -> Receiver<Result<(), String>> {
        self.start(move |sftp| {
            let (from, to) = (from.clone(), to.clone());
            async move { sftp.rename(&from, &to).await.map_err(|error| format!("{from} could not be renamed: {error}")) }
        })
    }

    /// Change POSIX permissions (e.g. `0o755`) on a remote file or directory.
    pub fn chmod_async(self: &Arc<Self>, path: String, mode: u32) -> Receiver<Result<(), String>> {
        self.start(move |sftp| {
            let path = path.clone();
            async move {
                let attrs = FileAttributes { permissions: Some(mode), ..Default::default() };
                sftp.set_metadata(&path, attrs).await.map_err(|error| format!("chmod failed on {path}: {error}"))
            }
        })
    }

    /// Copy a local file to the far end, in the background.
    pub fn upload(self: &Arc<Self>, local: PathBuf, remote: String) -> Arc<Progress> {
        self.upload_at(local, remote, 0)
    }

    /// Copy a local file to the far end starting at byte `offset` (for resume).
    pub fn upload_at(self: &Arc<Self>, local: PathBuf, remote: String, offset: u64) -> Arc<Progress> {
        let total = std::fs::metadata(&local).map(|metadata| metadata.len()).unwrap_or(0);
        let progress = Arc::new(Progress::with_offset(name_of(&remote), total, offset.min(total)));
        let client = Arc::clone(self);
        let shown = Arc::clone(&progress);
        let finished = Arc::clone(&progress);
        runtime().spawn(async move {
            let result = async {
                let sftp = open_sftp(Arc::clone(&client.handle)).await?;
                upload_one(&sftp, &local, &remote, offset, &shown).await
            }
            .await;
            finished.finish(result);
        });
        progress
    }

    /// Recursively upload a local directory and all nested files to `remote`.
    pub fn upload_dir(self: &Arc<Self>, local: PathBuf, remote: String) -> Arc<Progress> {
        let name = format!("{}/", name_of(&remote));
        let progress = Arc::new(Progress::new(name, 0));
        let client = Arc::clone(self);
        let shown = Arc::clone(&progress);
        let finished = Arc::clone(&progress);
        runtime().spawn(async move {
            let result = async {
                let mut dirs_to_make = Vec::new();
                let mut files_to_copy = Vec::new();
                let mut total = 0u64;
                collect_local_tree(&local, &remote, &mut dirs_to_make, &mut files_to_copy, &mut total)?;
                shown.set_total(total);
                let sftp = open_sftp(Arc::clone(&client.handle)).await?;
                for dir in dirs_to_make {
                    if shown.is_cancelled() {
                        return Err("Transfer cancelled.".to_owned());
                    }
                    let _ = sftp.create_dir(&dir).await;
                }
                for (src, dst) in files_to_copy {
                    if shown.is_cancelled() {
                        return Err("Transfer cancelled.".to_owned());
                    }
                    upload_one(&sftp, &src, &dst, 0, &shown).await?;
                }
                Ok(())
            }
            .await;
            finished.finish(result);
        });
        progress
    }

    /// Copy a file from the far end, in the background.
    pub fn download(self: &Arc<Self>, remote: String, local: PathBuf) -> Arc<Progress> {
        self.download_at(remote, local, 0)
    }

    /// Copy a file from the far end starting at byte `offset` (for resume).
    pub fn download_at(self: &Arc<Self>, remote: String, local: PathBuf, offset: u64) -> Arc<Progress> {
        let progress = Arc::new(Progress::with_offset(name_of(&remote), offset, offset));
        let client = Arc::clone(self);
        let shown = Arc::clone(&progress);
        let finished = Arc::clone(&progress);
        runtime().spawn(async move {
            let result = async {
                let sftp = open_sftp(Arc::clone(&client.handle)).await?;
                download_one(&sftp, &remote, &local, offset, &shown, true).await
            }
            .await;
            finished.finish(result);
        });
        progress
    }

    /// Recursively download a remote directory and all nested files to `local`.
    pub fn download_dir(self: &Arc<Self>, remote: String, local: PathBuf) -> Arc<Progress> {
        let name = format!("{}/", name_of(&remote));
        let progress = Arc::new(Progress::new(name, 0));
        let client = Arc::clone(self);
        let shown = Arc::clone(&progress);
        let finished = Arc::clone(&progress);
        runtime().spawn(async move {
            let result = async {
                let sftp = open_sftp(Arc::clone(&client.handle)).await?;
                let mut dirs_to_make = Vec::new();
                let mut files_to_copy = Vec::new();
                let mut total = 0u64;
                collect_remote_tree(&sftp, &remote, &local, &mut dirs_to_make, &mut files_to_copy, &mut total).await?;
                shown.set_total(total);
                for dir in dirs_to_make {
                    if shown.is_cancelled() {
                        return Err("Transfer cancelled.".to_owned());
                    }
                    tokio::fs::create_dir_all(&dir)
                        .await
                        .map_err(|error| format!("{} could not be created: {error}", dir.display()))?;
                }
                for (src, dst) in files_to_copy {
                    if shown.is_cancelled() {
                        return Err("Transfer cancelled.".to_owned());
                    }
                    download_one(&sftp, &src, &dst, 0, &shown, false).await?;
                }
                Ok(())
            }
            .await;
            finished.finish(result);
        });
        progress
    }

    /// Run one short operation on the shared SFTP session and wait for it.
    fn call<T, F, Fut>(self: &Arc<Self>, work: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: Fn(Arc<SftpSession>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<T, String>> + Send + 'static,
    {
        self.start(work).recv_timeout(SETUP_TIMEOUT * 2).map_err(|_| "The far end did not answer in time.".to_owned())?
    }

    /// Start one short operation on the shared SFTP session (retrying once on a fresh
    /// channel if the cached session dropped).
    fn start<T, F, Fut>(self: &Arc<Self>, work: F) -> mpsc::Receiver<Result<T, String>>
    where
        T: Send + 'static,
        F: Fn(Arc<SftpSession>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<T, String>> + Send + 'static,
    {
        let (reply, answered) = mpsc::channel();
        let client = Arc::clone(self);
        runtime().spawn(async move {
            let mut result = Err("SFTP unavailable.".to_owned());
            for attempt in 0..2 {
                let sftp = match client.shared_sftp().await {
                    Ok(sftp) => sftp,
                    Err(error) => {
                        result = Err(error);
                        break;
                    },
                };
                match tokio::time::timeout(SETUP_TIMEOUT, work(sftp)).await {
                    Ok(Ok(value)) => {
                        result = Ok(value);
                        break;
                    },
                    Ok(Err(error)) => {
                        result = Err(error);
                        // Only retry on a fresh channel if this was the cached session's first try.
                        if attempt == 0 {
                            client.drop_shared_sftp().await;
                        }
                    },
                    Err(_) => {
                        client.drop_shared_sftp().await;
                        result = Err("The far end did not answer in time.".to_owned());
                    },
                }
            }
            let _ = reply.send(result);
        });
        answered
    }
}

async fn upload_one(sftp: &SftpSession, local: &Path, remote: &str, offset: u64, shown: &Progress) -> Result<(), String> {
    let mut source = tokio::fs::File::open(local).await.map_err(|error| format!("{} could not be read: {error}", local.display()))?;
    if offset > 0 {
        source.seek(SeekFrom::Start(offset)).await.map_err(|error| format!("{} could not be seeked: {error}", local.display()))?;
    }
    let mut target = if offset > 0 {
        let mut f = sftp
            .open_with_flags(remote, OpenFlags::WRITE | OpenFlags::CREATE)
            .await
            .map_err(|error| format!("{remote} could not be opened: {error}"))?;
        f.seek(SeekFrom::Start(offset)).await.map_err(|error| format!("{remote} could not be seeked: {error}"))?;
        f
    } else {
        sftp.create(remote).await.map_err(|error| format!("{remote} could not be written: {error}"))?
    };
    let mut buffer = vec![0u8; CHUNK];
    loop {
        if shown.is_cancelled() {
            return Err("Transfer cancelled.".to_owned());
        }
        let read = source.read(&mut buffer).await.map_err(|error| format!("{} could not be read: {error}", local.display()))?;
        if read == 0 {
            break;
        }
        target.write_all(&buffer[..read]).await.map_err(|error| format!("{remote} could not be written: {error}"))?;
        shown.done.fetch_add(read as u64, Ordering::Relaxed);
    }
    target.flush().await.map_err(|error| format!("{remote} could not be written: {error}"))?;
    Ok(())
}

async fn download_one(sftp: &SftpSession, remote: &str, local: &Path, offset: u64, shown: &Progress, update_total: bool) -> Result<(), String> {
    let mut source = sftp.open(remote).await.map_err(|error| format!("{remote} could not be read: {error}"))?;
    if update_total {
        shown.set_total(source.metadata().await.map(|metadata| metadata.len()).unwrap_or(0));
    }
    if offset > 0 {
        source.seek(SeekFrom::Start(offset)).await.map_err(|error| format!("{remote} could not be seeked: {error}"))?;
    }
    let mut target = if offset > 0 {
        let mut f = tokio::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .open(local)
            .await
            .map_err(|error| format!("{} could not be written: {error}", local.display()))?;
        f.seek(SeekFrom::Start(offset)).await.map_err(|error| format!("{} could not be seeked: {error}", local.display()))?;
        f
    } else {
        tokio::fs::File::create(local).await.map_err(|error| format!("{} could not be written: {error}", local.display()))?
    };
    let mut buffer = vec![0u8; CHUNK];
    loop {
        if shown.is_cancelled() {
            drop(target);
            if offset == 0 {
                let _ = tokio::fs::remove_file(local).await;
            }
            return Err("Transfer cancelled.".to_owned());
        }
        let read = source.read(&mut buffer).await.map_err(|error| format!("{remote} could not be read: {error}"))?;
        if read == 0 {
            break;
        }
        target.write_all(&buffer[..read]).await.map_err(|error| format!("{} could not be written: {error}", local.display()))?;
        shown.done.fetch_add(read as u64, Ordering::Relaxed);
    }
    target.flush().await.map_err(|error| format!("{} could not be written: {error}", local.display()))?;
    Ok(())
}

fn collect_local_tree(
    local: &Path,
    remote: &str,
    dirs: &mut Vec<String>,
    files: &mut Vec<(PathBuf, String)>,
    total: &mut u64,
) -> Result<(), String> {
    dirs.push(remote.to_owned());
    let listing = std::fs::read_dir(local).map_err(|error| format!("{} could not be read: {error}", local.display()))?;
    for entry in listing.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let src = entry.path();
        let dst = remote_join(remote, &name);
        let Ok(meta) = std::fs::metadata(&src) else { continue };
        if meta.is_dir() {
            collect_local_tree(&src, &dst, dirs, files, total)?;
        } else if meta.is_file() {
            *total = total.saturating_add(meta.len());
            files.push((src, dst));
        }
    }
    Ok(())
}

fn collect_remote_tree<'a>(
    sftp: &'a SftpSession,
    remote: &'a str,
    local: &'a Path,
    dirs: &'a mut Vec<PathBuf>,
    files: &'a mut Vec<(String, PathBuf)>,
    total: &'a mut u64,
) -> std::pin::Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
    Box::pin(async move {
        dirs.push(local.to_path_buf());
        let entries = sftp.read_dir(remote).await.map_err(|error| format!("{remote} could not be read: {error}"))?;
        let items: Vec<(String, bool, u64)> = entries
            .map(|entry| {
                let meta = entry.metadata();
                (entry.file_name().to_string(), meta.file_type().is_dir(), meta.len())
            })
            .collect();
        for (name, dir, len) in items {
            if name == "." || name == ".." {
                continue;
            }
            let src = remote_join(remote, &name);
            let dst = local.join(&name);
            if dir {
                collect_remote_tree(sftp, &src, &dst, dirs, files, total).await?;
            } else {
                *total = total.saturating_add(len);
                files.push((src, dst));
            }
        }
        Ok(())
    })
}

fn remove_dir_recursive<'a>(
    sftp: &'a SftpSession,
    path: &'a str,
) -> std::pin::Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
    Box::pin(async move {
        let entries = sftp.read_dir(path).await.map_err(|error| format!("{path} could not be read: {error}"))?;
        let items: Vec<(String, bool)> = entries
            .map(|entry| (entry.file_name().to_string(), entry.metadata().file_type().is_dir()))
            .collect();
        for (name, is_dir) in items {
            if name == "." || name == ".." {
                continue;
            }
            let child = remote_join(path, &name);
            if is_dir {
                remove_dir_recursive(sftp, &child).await?;
            } else {
                sftp.remove_file(&child).await.map_err(|error| format!("{child} could not be removed: {error}"))?;
            }
        }
        sftp.remove_dir(path).await.map_err(|error| format!("{path} could not be removed: {error}"))
    })
}

/// Read one directory: directories first, and each group sorted by name.
async fn listing(sftp: Arc<SftpSession>, path: String) -> Result<Vec<Entry>, String> {
    let raw: Vec<(String, bool, bool, u64, Option<u64>, Option<u32>)> = sftp
        .read_dir(&path)
        .await
        .map_err(|error| format!("{path} could not be read: {error}"))?
        .map(|entry| {
            let attributes = entry.metadata();
            let kind = attributes.file_type();
            (
                entry.file_name().to_string(),
                kind.is_dir(),
                kind.is_symlink(),
                attributes.len(),
                attributes.mtime.map(u64::from),
                attributes.permissions.map(|p| p & 0o7777),
            )
        })
        .collect();
    let mut entries = Vec::with_capacity(raw.len());
    for (name, mut dir, symlink, mut size, mut modified, mut permissions) in raw {
        if symlink {
            let full = remote_join(&path, &name);
            if let Ok(target) = sftp.metadata(&full).await {
                dir = target.file_type().is_dir();
                size = target.len();
                modified = target.mtime.map(u64::from).or(modified);
                permissions = target.permissions.map(|p| p & 0o7777).or(permissions);
            }
        }
        entries.push(Entry { name, dir, size, modified, permissions });
    }
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(entries)
}

/// A new SFTP channel on the connection.
async fn open_sftp(handle: Arc<Handle<HostCheck>>) -> Result<SftpSession, String> {
    let open = async {
        let channel = handle
            .channel_open_session()
            .await
            .map_err(|error| format!("The server would not open a file channel: {error}"))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|error| format!("The server has no file transfer: {error}"))?;
        SftpSession::new(channel.into_stream()).await.map_err(|error| format!("The file transfer could not start: {error}"))
    };
    tokio::time::timeout(SETUP_TIMEOUT, open).await.map_err(|_| "The server did not start a file transfer in time.".to_owned())?
}

fn remote_join(directory: &str, name: &str) -> String {
    if directory.ends_with('/') {
        format!("{directory}{name}")
    } else {
        format!("{directory}/{name}")
    }
}

/// The last part of a remote path.
fn name_of(remote: &str) -> String {
    remote.rsplit('/').next().unwrap_or(remote).to_owned()
}
