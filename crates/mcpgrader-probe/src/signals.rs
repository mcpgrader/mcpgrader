use std::io;
use std::sync::LazyLock;

use tokio::sync::watch;

/// Set by [`request_shutdown`]. A program that owns the terminal in raw mode never
/// receives SIGINT from Ctrl-C, so it asks for the same shutdown this way.
static SHUTDOWN: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::channel(false).0);

/// Stop every running and later probe as if Ctrl-C had arrived: each ends with
/// [`crate::ProbeError::Interrupted`] and its server's process group is killed.
pub fn request_shutdown() {
    SHUTDOWN.send_replace(true);
}

async fn requested(receiver: &mut watch::Receiver<bool>) {
    let _ = receiver.wait_for(|requested| *requested).await;
}

/// Listens for the signals that should stop a probe: Ctrl-C (SIGINT) and, on
/// unix, SIGTERM.
///
/// The server runs in its own process group, so a Ctrl-C in the terminal only
/// reaches mcpgrader, never the server. Without this, mcpgrader would die and
/// leave the server's group running.
pub struct ShutdownSignals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
    #[cfg(windows)]
    ctrl_c: tokio::signal::windows::CtrlC,
    requested: watch::Receiver<bool>,
}

impl ShutdownSignals {
    /// Register the handlers. Do this before spawning the server so no signal
    /// can arrive while the server exists but nothing is listening.
    pub fn install() -> io::Result<Self> {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            Ok(Self {
                interrupt: signal(SignalKind::interrupt())?,
                terminate: signal(SignalKind::terminate())?,
                requested: SHUTDOWN.subscribe(),
            })
        }
        #[cfg(windows)]
        {
            Ok(Self {
                ctrl_c: tokio::signal::windows::ctrl_c()?,
                requested: SHUTDOWN.subscribe(),
            })
        }
    }

    /// Resolves when one of the signals arrives.
    pub async fn recv(&mut self) {
        #[cfg(unix)]
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
            () = requested(&mut self.requested) => {}
        }
        #[cfg(windows)]
        tokio::select! {
            _ = self.ctrl_c.recv() => {}
            () = requested(&mut self.requested) => {}
        }
    }
}
