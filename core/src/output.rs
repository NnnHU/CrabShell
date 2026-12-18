//! The output of a shell, waiting for the application to take it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};

use tokio::sync::Notify;

/// How much output may wait for the consumer; the shell is held back beyond that.
const MAX_PENDING: usize = 4 * 1024 * 1024;

/// Output that has arrived but was not taken yet.
///
/// It holds so much at most: past that the producer waits, and the pseudo-terminal
/// or SSH channel in turn holds the shell back.
#[derive(Default)]
pub(crate) struct Output {
    bytes: Mutex<Vec<u8>>,
    room: Condvar,
    async_room: Notify,
    closed: AtomicBool,
}

impl Output {
    /// Add output from a blocking thread.
    pub fn push(&self, piece: &[u8]) {
        let mut bytes = self.bytes.lock().unwrap();
        while bytes.len() > MAX_PENDING && !self.closed.load(Ordering::Relaxed) {
            bytes = self.room.wait(bytes).unwrap();
        }
        if self.closed.load(Ordering::Relaxed) {
            return;
        }
        bytes.extend_from_slice(piece);
    }

    /// Add output from an async task without blocking runtime worker threads.
    pub async fn push_async(&self, piece: &[u8]) {
        loop {
            let notified = self.async_room.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut bytes = self.bytes.lock().unwrap();
                if self.closed.load(Ordering::Relaxed) {
                    return;
                }
                if bytes.len() <= MAX_PENDING {
                    bytes.extend_from_slice(piece);
                    return;
                }
            }
            notified.await;
        }
    }

    /// Append the output to `into`, leaving none: the producer goes on filling it meanwhile.
    pub fn copy_to(&self, into: &mut Vec<u8>) {
        let mut bytes = self.bytes.lock().unwrap();
        into.extend_from_slice(&bytes);
        bytes.clear();
        self.room.notify_one();
        self.async_room.notify_waiters();
    }

    /// Wake any blocked producer so it can exit once the shell is dropped.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        let mut bytes = self.bytes.lock().unwrap();
        bytes.clear();
        self.room.notify_all();
        self.async_room.notify_waiters();
    }
}
