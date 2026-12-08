use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap};
use tokio::process::{ChildStdin, ChildStdout};
use tracing::debug;

use crate::error::ProbeError;
use crate::stderr::StderrCapture;

/// How long a server gets to exit by itself after we close its stdin.
const EXIT_GRACE: Duration = Duration::from_secs(2);

/// Whether `cmd` runs a package through a package manager that may download it first:
/// `npx`, `uvx`, `bunx`, `pipx run`, `pnpm dlx` or `yarn dlx`. A leading
/// `env` with its `KEY=VALUE` words and flags, and a path before the program, are skipped.
pub fn is_package_runner(cmd: &[String]) -> bool {
    let program_name = |word: &str| {
        let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
        let name = name.to_ascii_lowercase();
        for suffix in [".exe", ".cmd", ".bat"] {
            if let Some(stem) = name.strip_suffix(suffix) {
                return stem.to_string();
            }
        }
        name
    };
    let mut words = cmd.iter().map(String::as_str).peekable();
    if words.peek().is_some_and(|word| program_name(word) == "env") {
        words.next();
        while words
            .peek()
            .is_some_and(|word| word.starts_with('-') || word.contains('='))
        {
            words.next();
        }
    }
    let Some(program) = words.next() else {
        return false;
    };
    matches!(
        (program_name(program).as_str(), words.next()),
        ("npx" | "uvx" | "bunx", _) | ("pipx", Some("run")) | ("pnpm" | "yarn", Some("dlx"))
    )
}

/// Whether any argument is the `mcp-remote` package or program, a bridge whose startup
/// opens OAuth flows. Starting it twice would trigger them twice, so it is never warmed up.
pub fn is_mcp_remote(cmd: &[String]) -> bool {
    cmd.iter().any(|word| names_mcp_remote(word))
}

/// `mcp-remote`, `mcp-remote@1.2.3`, `npm:mcp-remote` or a path to a program called
/// `mcp-remote` (also `.cmd` or `.exe`). Not a scoped package, a longer name or a URL.
fn names_mcp_remote(word: &str) -> bool {
    let word = word.strip_prefix("npm:").unwrap_or(word);
    if word.starts_with('@') || word.contains("://") {
        return false;
    }
    let base = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = base.split('@').next().unwrap_or(base);
    let name = name
        .strip_suffix(".cmd")
        .or_else(|| name.strip_suffix(".exe"))
        .unwrap_or(name);
    name == "mcp-remote"
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn runner(words: &[&str]) -> bool {
        is_package_runner(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn recognises_package_runners_only() {
        assert!(runner(&["npx", "-y", "pkg"]));
        assert!(runner(&["/usr/local/bin/npx", "pkg"]));
        assert!(runner(&["npx.cmd", "pkg"]));
        assert!(runner(&["env", "A=1", "uvx", "pkg"]));
        assert!(runner(&["bunx", "pkg"]));
        assert!(runner(&["pipx", "run", "pkg"]));
        assert!(runner(&["pnpm", "dlx", "pkg"]));
        assert!(runner(&["yarn", "dlx", "pkg"]));
        assert!(!runner(&["docker", "run", "-i", "image"]));
        assert!(!runner(&["node", "server.js"]));
        assert!(!runner(&["pnpm", "start"]));
        assert!(!runner(&["docker", "ps"]));
        assert!(!runner(&["pipx", "install", "pkg"]));
        assert!(!runner(&[]));
    }

    #[test]
    fn mcp_remote_is_found_by_package_or_program_name() {
        let cmd = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        for words in [
            &["npx", "-y", "mcp-remote", "https://x"][..],
            &["npx", "-y", "mcp-remote@0.1.29", "https://x"],
            &["npx", "mcp-remote@latest", "https://x"],
            &["mcp-remote", "https://x"],
            &["bunx", "mcp-remote"],
            &["npx", "npm:mcp-remote"],
            &["/usr/local/bin/mcp-remote", "https://x"],
            &["C:\\tools\\mcp-remote.cmd"],
            &["mcp-remote.exe"],
        ] {
            assert!(is_mcp_remote(&cmd(words)), "{words:?}");
        }
        for words in [
            &["npx", "-y", "other"][..],
            &["npx", "-y", "@acme/mcp-remote-utils"],
            &["npx", "-y", "@acme/mcp-remote"],
            &["npx", "-y", "mcp-remote-utils"],
            &["server", "--name", "my-mcp-remote-test"],
            &["npx", "other", "https://example.com/mcp-remote"],
            &["npx", "other", "--url=mcp-remote"],
            &[],
        ] {
            assert!(!is_mcp_remote(&cmd(words)), "{words:?}");
        }
    }
}
