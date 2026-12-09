use std::time::Duration;

use serde_json::{Map, Value};

use crate::progress::Progress;

/// One configured tool-call fixture: call `tool` `calls` times with `args`.
/// The arguments may hold secrets, so `Debug` never shows them.
#[derive(Clone)]
pub struct CallFixture {
    pub tool: String,
    pub args: Map<String, Value>,
    pub calls: u32,
}

impl std::fmt::Debug for CallFixture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallFixture")
            .field("tool", &self.tool)
            .field("args", &format_args!("(redacted)"))
            .field("calls", &self.calls)
            .finish()
    }
}

/// Knobs for a probe run.
#[derive(Clone)]
pub struct ProbeOptions {
    /// Extra environment variables for the server, on top of `PATH` and `HOME`.
    pub env: Vec<(String, String)>,
    /// Extra HTTP headers for every request (HTTP targets only). Values are secrets.
    pub headers: Vec<(String, String)>,
    /// `User-Agent` for every HTTP request (HTTP targets only). `None` means
    /// [`crate::http::DEFAULT_USER_AGENT`]. A `User-Agent` among `headers` wins.
    pub user_agent: Option<String>,
    /// Time allowed to connect and complete the lifecycle handshake. `None` means
    /// [`ProbeOptions::CONNECT_TIMEOUT`], except for a command with an `mcp-remote`
    /// argument, which may wait for a browser login and gets `total_timeout`.
    pub connect_timeout: Option<Duration>,
    /// Time allowed for each individual request (one page of a list).
    pub request_timeout: Duration,
    /// Time allowed for the whole probe, raw probes included.
    pub total_timeout: Duration,
    /// Time allowed for each raw probe request. The first request of a raw stdio
    /// session gets more, to cover server start-up (see `raw_first_timeout`).
    pub raw_request_timeout: Duration,
    /// Send the raw JSON-RPC probes after the normal collection.
    pub raw: bool,
    /// Start a package-manager command (npx, uvx, ...) once before measuring, so startup
    /// time leaves out download time. Other commands are never started twice for this.
    pub warmup: bool,
    /// Tools to call, from the config file only. Empty means the probe never sends `tools/call`.
    pub fixtures: Vec<CallFixture>,
    /// Call tools that may be destructive (`destructiveHint` is not `false`) or that contradict themselves.
    pub allow_destructive: bool,
    /// Call tools that are not read-only and not marked idempotent with `destructiveHint: false`.
    pub allow_side_effects: bool,
    /// Told which phase the probe is in. `None` (the default) reports nothing.
    pub progress: Option<Progress>,
}

impl ProbeOptions {
    /// Default for `connect_timeout`.
    pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

    /// The connect timeout in effect for a server started with `cmd`.
    pub(crate) fn connect_timeout_for_command(&self, cmd: &[String]) -> Duration {
        self.connect_timeout
            .unwrap_or(if crate::stdio::is_mcp_remote(cmd) {
                self.total_timeout
            } else {
                Self::CONNECT_TIMEOUT
            })
    }

    /// The connect timeout in effect for an HTTP server.
    pub(crate) fn connect_timeout_or_default(&self) -> Duration {
        self.connect_timeout.unwrap_or(Self::CONNECT_TIMEOUT)
    }

    /// Default for `raw_request_timeout`.
    pub const RAW_REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
}

impl Default for ProbeOptions {
    fn default() -> Self {
        Self {
            env: Vec::new(),
            headers: Vec::new(),
            user_agent: None,
            connect_timeout: None,
            request_timeout: Duration::from_secs(10),
            total_timeout: Duration::from_secs(120),
            raw_request_timeout: Self::RAW_REQUEST_TIMEOUT,
            raw: true,
            warmup: true,
            fixtures: Vec::new(),
            allow_destructive: false,
            allow_side_effects: false,
            progress: None,
        }
    }
}

// Hand-written so that header values never reach a debug log.
impl std::fmt::Debug for ProbeOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let header_names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("ProbeOptions")
            .field("env", &self.env)
            .field(
                "headers",
                &format_args!("{header_names:?} (values redacted)"),
            )
            .field("user_agent", &self.user_agent)
            .field("connect_timeout", &self.connect_timeout)
            .field("request_timeout", &self.request_timeout)
            .field("total_timeout", &self.total_timeout)
            .field("raw_request_timeout", &self.raw_request_timeout)
            .field("raw", &self.raw)
            .field("warmup", &self.warmup)
            .field("fixtures", &self.fixtures)
            .field("allow_destructive", &self.allow_destructive)
            .field("allow_side_effects", &self.allow_side_effects)
            .field("progress", &self.progress.is_some())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn mcp_remote_may_wait_for_a_login_for_the_whole_total_timeout() {
        let opts = ProbeOptions::default();
        let remote = cmd(&["npx", "-y", "mcp-remote", "https://example.com/mcp"]);
        assert_eq!(
            opts.connect_timeout_for_command(&remote),
            opts.total_timeout
        );
        assert_eq!(opts.total_timeout, Duration::from_secs(120));
        let other = cmd(&["npx", "-y", "other"]);
        assert_eq!(
            opts.connect_timeout_for_command(&other),
            Duration::from_secs(15)
        );
        assert_eq!(opts.connect_timeout_or_default(), Duration::from_secs(15));
    }

    #[test]
    fn an_explicit_connect_timeout_wins() {
        let opts = ProbeOptions {
            connect_timeout: Some(Duration::from_secs(7)),
            ..ProbeOptions::default()
        };
        let remote = cmd(&["npx", "mcp-remote", "https://example.com/mcp"]);
        assert_eq!(
            opts.connect_timeout_for_command(&remote),
            Duration::from_secs(7)
        );
        assert_eq!(opts.connect_timeout_or_default(), Duration::from_secs(7));
    }
}
