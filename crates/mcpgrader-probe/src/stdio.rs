use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap};
use tokio::process::{ChildStdin, ChildStdout};
use tracing::debug;

use crate::error::ProbeError;
use crate::stderr::StderrCapture;

/// How long a server gets to exit by itself after we close its stdin.
const EXIT_GRACE: Duration = Duration::from_secs(2);

/// A spawned MCP server process.
pub struct StdioServer {
    // `dyn ChildWrapper` is a trait object: the concrete type depends on which
    // process-wrap wrappers (here, the process group) were applied.
    child: Box<dyn ChildWrapper>,
}

/// The server's stdout and stdin, which together form the JSON-RPC transport.
pub struct StdioIo {
    pub stdout: ChildStdout,
    pub stdin: ChildStdin,
}

/// Spawn `cmd` with a clean environment, in its own process group.
pub fn spawn(cmd: &[String], env: &[(String, String)]) -> Result<StdioServer, ProbeError> {
    let (program, args) = cmd.split_first().ok_or(ProbeError::EmptyCommand)?;

    let mut command = CommandWrap::with_new(program, |command| {
        command.args(args);
        command.env_clear();
        for key in ["PATH", "HOME"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command.envs(env.iter().map(|(k, v)| (k, v)));
        command
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            // stderr gets its own pipe so it never mixes into the JSON-RPC stream.
            .stderr(std::process::Stdio::piped())
            // Safety net if we panic before reaching `shutdown`.
            .kill_on_drop(true);
    });

    // A process group lets us kill the server and everything it spawned
    // (for example `npx` starting `node`) with one signal.
    #[cfg(unix)]
    command.wrap(process_wrap::tokio::ProcessGroup::leader());
    #[cfg(windows)]
    command.wrap(process_wrap::tokio::JobObject);

    let child = command.spawn().map_err(|source| ProbeError::Spawn {
        command: program.clone(),
        source,
    })?;
    Ok(StdioServer { child })
}

impl StdioServer {
    /// Take the stderr pipe and start capturing it in the background.
    pub fn take_stderr(&mut self) -> Option<StderrCapture> {
        self.child.stderr().take().map(StderrCapture::spawn)
    }

    /// Take stdout and stdin for use as the MCP transport. Call once.
    pub fn take_io(&mut self) -> StdioIo {
        StdioIo {
            stdout: self
                .child
                .stdout()
                .take()
                .expect("stdout is piped and taken only once"),
            stdin: self
                .child
                .stdin()
                .take()
                .expect("stdin is piped and taken only once"),
        }
    }

    /// Stop the server for good: give it a moment to exit once its stdin is
    /// closed, then kill the whole process group.
    ///
    /// Returns how it exited, when it did so within the grace period.
    pub async fn shutdown(mut self) -> Option<std::process::ExitStatus> {
        let status = match tokio::time::timeout(EXIT_GRACE, self.child.wait()).await {
            Ok(status) => status.ok(),
            Err(_) => {
                debug!("server did not exit after stdin closed; killing it");
                None
            }
        };
        // Also reaps any grandchildren still in the group. Killing a group that
        // is already gone is an error we do not care about.
        // `kill()` returns a boxed future, so it must be pinned before awaiting.
        if let Err(error) = Box::into_pin(self.child.kill()).await {
            debug!("error while killing server process group: {error}");
        }
        status
    }
}
