use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::task::JoinHandle;

/// How much of the child's stderr we keep.
pub const STDERR_TAIL_BYTES: usize = 64 * 1024;

/// Keeps only the last `capacity` bytes pushed into it (a ring buffer).
#[derive(Debug)]
pub struct TailBuffer {
    bytes: VecDeque<u8>,
    capacity: usize,
}

impl TailBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            bytes: VecDeque::new(),
            capacity,
        }
    }

    /// Append `chunk`, dropping the oldest bytes if the buffer would exceed its capacity.
    pub fn push(&mut self, chunk: &[u8]) {
        // Only the last `capacity` bytes of an oversized chunk can survive anyway.
        let chunk = &chunk[chunk.len().saturating_sub(self.capacity)..];
        let overflow = (self.bytes.len() + chunk.len()).saturating_sub(self.capacity);
        self.bytes.drain(..overflow);
        self.bytes.extend(chunk);
    }

    /// The buffered bytes as text. Invalid UTF-8 is replaced, and a multi-byte
    /// character cut in half at the start is dropped.
    pub fn to_text(&self) -> String {
        let bytes: Vec<u8> = self.bytes.iter().copied().collect();
        // 0b10xxxxxx marks a UTF-8 continuation byte.
        let start = bytes
            .iter()
            .position(|b| b & 0b1100_0000 != 0b1000_0000)
            .unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[start..]).into_owned()
    }
}

/// Reads the child's stderr on a background task into a shared [`TailBuffer`].
pub struct StderrCapture {
    buffer: Arc<Mutex<TailBuffer>>,
    task: JoinHandle<()>,
}

impl StderrCapture {
    /// Start draining `stderr` in the background.
    pub fn spawn(stderr: impl AsyncRead + Unpin + Send + 'static) -> Self {
        // Arc<Mutex<..>>: the task and this handle both need to reach the buffer.
        let buffer = Arc::new(Mutex::new(TailBuffer::new(STDERR_TAIL_BYTES)));
        let task_buffer = Arc::clone(&buffer);
        let task = tokio::spawn(async move {
            let mut stderr = stderr;
            let mut chunk = [0u8; 4096];
            while let Ok(n) = stderr.read(&mut chunk).await {
                if n == 0 {
                    break;
                }
                if let Ok(mut buf) = task_buffer.lock() {
                    buf.push(&chunk[..n]);
                }
            }
        });
        Self { buffer, task }
    }

    /// Wait briefly for the stream to end, then return what was captured.
    ///
    /// Call after the child is dead so the pipe has closed. The wait is bounded
    /// in case something else still holds the pipe open.
    pub async fn finish(self) -> String {
        let abort = self.task.abort_handle();
        let finished = tokio::time::timeout(std::time::Duration::from_secs(1), self.task).await;
        if finished.is_err() {
            abort.abort();
        }
        self.buffer
            .lock()
            .map(|buf| buf.to_text())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_everything_under_capacity() {
        let mut buf = TailBuffer::new(10);
        buf.push(b"abc");
        buf.push(b"def");
        assert_eq!(buf.to_text(), "abcdef");
    }

    #[test]
    fn drops_oldest_bytes_when_full() {
        let mut buf = TailBuffer::new(5);
        buf.push(b"abc");
        buf.push(b"defg");
        assert_eq!(buf.to_text(), "cdefg");
    }

    #[test]
    fn oversized_chunk_keeps_only_its_tail() {
        let mut buf = TailBuffer::new(4);
        buf.push(b"xy");
        buf.push(b"0123456789");
        assert_eq!(buf.to_text(), "6789");
    }

    #[test]
    fn zero_capacity_stays_empty() {
        let mut buf = TailBuffer::new(0);
        buf.push(b"abc");
        assert_eq!(buf.to_text(), "");
    }

    #[test]
    fn drops_character_cut_in_half_at_start() {
        // "é" is two bytes (0xC3 0xA9). A capacity of 4 cuts it after "aé" + "bc".
        let mut buf = TailBuffer::new(4);
        buf.push("éabc".as_bytes());
        assert_eq!(buf.to_text(), "abc");
    }

    #[tokio::test]
    async fn capture_reads_until_eof() {
        let capture = StderrCapture::spawn(&b"line one\nline two\n"[..]);
        assert_eq!(capture.finish().await, "line one\nline two\n");
    }
}
