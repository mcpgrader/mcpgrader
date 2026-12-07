use std::time::Duration;

/// Knobs for a probe run.
#[derive(Clone)]
pub struct ProbeOptions {
    /// Extra environment variables for the server, on top of `PATH` and `HOME`.
    pub env: Vec<(String, String)>,
    /// Extra HTTP headers for every request (HTTP targets only). Values are secrets.
    pub headers: Vec<(String, String)>,
    /// Time allowed to connect and complete the lifecycle handshake.
    pub connect_timeout: Duration,
    /// Time allowed for each individual request (one page of a list).
    pub request_timeout: Duration,
    /// Time allowed for the whole probe, raw probes included.
    pub total_timeout: Duration,
    /// Time allowed for each raw probe request. The first request of a raw stdio
    /// session gets more, to cover server start-up (see `raw_first_timeout`).
    pub raw_request_timeout: Duration,
    /// Send the raw JSON-RPC probes after the normal collection.
    pub raw: bool,
}

impl ProbeOptions {
    /// Default for `raw_request_timeout`.
    pub const RAW_REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
}

impl Default for ProbeOptions {
    fn default() -> Self {
        Self {
            env: Vec::new(),
            headers: Vec::new(),
            connect_timeout: Duration::from_secs(15),
            request_timeout: Duration::from_secs(10),
            total_timeout: Duration::from_secs(120),
            raw_request_timeout: Self::RAW_REQUEST_TIMEOUT,
            raw: true,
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
            .field("connect_timeout", &self.connect_timeout)
            .field("request_timeout", &self.request_timeout)
            .field("total_timeout", &self.total_timeout)
            .field("raw_request_timeout", &self.raw_request_timeout)
            .field("raw", &self.raw)
            .finish()
    }
}
