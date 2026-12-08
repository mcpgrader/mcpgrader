use std::time::Duration;

use mcpgrader_core::{EXCERPT_CHARS, excerpt, redact_text};
use url::Url;

/// Length cap for the raw detail of a failure, shown only with `-v`.
pub const DETAIL_CHARS: usize = 1000;

/// What went wrong when a probe could not talk to a server, in terms a user can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    AuthRequired,
    ConnectionRefused,
    DnsFailure,
    TlsFailure,
    NotFound,
    MethodNotAllowed,
    Timeout,
    ProcessExited,
    SpawnFailed,
    Other,
}

impl FailureKind {
    /// The stable name used in JSON output.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthRequired => "auth_required",
            Self::ConnectionRefused => "connection_refused",
            Self::DnsFailure => "dns_failure",
            Self::TlsFailure => "tls_failure",
            Self::NotFound => "not_found",
            Self::MethodNotAllowed => "method_not_allowed",
            Self::Timeout => "timeout",
            Self::ProcessExited => "process_exited",
            Self::SpawnFailed => "spawn_failed",
            Self::Other => "other",
        }
    }
}

/// Where a probe was pointed, for the parts of a message that name it.
pub(crate) enum Subject<'a> {
    Http(&'a Url),
    /// `login_hint`: the command is a bridge that may be waiting for a browser login.
    Stdio {
        login_hint: bool,
    },
}

/// What a 401 or 403 told us, read from the typed auth errors.
#[derive(Debug, Clone, Default)]
pub(crate) struct Auth {
    /// A 403 that names a scope: the token was accepted but is not enough.
    pub insufficient_scope: bool,
    /// Whether `WWW-Authenticate` is a Bearer challenge that points at OAuth.
    pub oauth: bool,
}

impl Auth {
    pub(crate) fn from_challenge(header: &str, insufficient_scope: bool) -> Self {
        Self {
            insufficient_scope,
            oauth: advertises_oauth(header),
        }
    }
}

/// A `Bearer` challenge with a `resource_metadata` or `realm` parameter. Only the
/// scheme and parameter names are read; the server's values are never shown.
fn advertises_oauth(header: &str) -> bool {
    let header = header.trim_start();
    let Some((scheme, params)) = header.split_once(char::is_whitespace) else {
        return false;
    };
    scheme.eq_ignore_ascii_case("bearer")
        && params.split(',').any(|param| {
            param.split_once('=').is_some_and(|(name, _)| {
                matches!(
                    name.trim().to_ascii_lowercase().as_str(),
                    "resource_metadata" | "realm"
                )
            })
        })
}

/// What the typed errors of a failed handshake said, beyond the kind.
#[derive(Debug, Clone, Default)]
pub(crate) struct Evidence {
    /// An HTTP status the transport reported that has no class of its own.
    pub status: Option<u16>,
    pub auth: Option<Auth>,
    /// The text of a JSON-RPC error the server sent. Server-controlled.
    pub rpc_message: Option<String>,
}

/// A classified connection failure: a plain-English `message` that is safe to
/// print, and the raw `detail` (cleaned and cut short) for `-v`.
#[derive(Debug, Clone)]
pub struct Failure {
    kind: FailureKind,
    message: String,
    detail: String,
    /// The server closed its output, which for a child process usually means it exited.
    closed: bool,
    evidence: Evidence,
}

impl Failure {
    /// A failure with no more specific class than "could not talk to the server".
    pub(crate) fn other(detail: impl Into<String>) -> Self {
        Self::classified(FailureKind::Other, detail.into(), false)
    }

    pub(crate) fn classified(kind: FailureKind, detail: String, closed: bool) -> Self {
        Self {
            kind,
            message: String::new(),
            detail,
            closed,
            evidence: Evidence::default(),
        }
    }

    pub(crate) fn with_evidence(mut self, evidence: Evidence) -> Self {
        self.evidence = evidence;
        self
    }

    /// The child exited. The message gives the exit code only: stderr is the
    /// server's own text and may hold secrets, so its last line goes in the `-v`
    /// detail, redacted and cut short.
    pub(crate) fn process_exited(code: Option<i32>, stderr_tail: &str, detail: String) -> Self {
        let status = code.map_or("killed by a signal".to_string(), |code| {
            format!("code {code}")
        });
        let mut message = format!("the server process exited ({status}) before answering");
        let mut detail = excerpt(&detail, DETAIL_CHARS - EXCERPT_CHARS - 32);
        if let Some(line) = stderr_tail
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
        {
            message.push_str(" (run with -v to see the server's stderr)");
            detail.push_str(&format!(
                "; last stderr line: {}",
                excerpt(&redact_text(line), EXCERPT_CHARS)
            ));
        }
        Self {
            kind: FailureKind::ProcessExited,
            message,
            detail,
            closed: true,
            evidence: Evidence::default(),
        }
    }

    pub fn kind(&self) -> FailureKind {
        self.kind
    }

    /// The raw cause, cleaned and cut to about 1,000 characters.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    pub(crate) fn kind_is_closed_other(&self) -> bool {
        self.kind == FailureKind::Other && self.closed
    }

    /// Write the user-facing message, now that the subject is known. `scrub`
    /// removes secrets (URL queries) from the detail before it is cut short.
    /// `auth_sent` says whether the user supplied an auth-like `--header` (see `has_auth_header`).
    pub(crate) fn finish(
        mut self,
        subject: &Subject<'_>,
        timeout: Duration,
        auth_sent: bool,
        scrub: impl Fn(&str) -> String,
    ) -> Self {
        self.detail = excerpt(&scrub(&self.detail), DETAIL_CHARS);
        if self.kind == FailureKind::ProcessExited {
            return self;
        }
        // HTTP advice means nothing for a child process, and a JSON-RPC error
        // can say anything, so only the HTTP subject keeps these classes.
        if matches!(subject, Subject::Stdio { .. })
            && matches!(
                self.kind,
                FailureKind::AuthRequired | FailureKind::NotFound | FailureKind::MethodNotAllowed
            )
        {
            self.kind = FailureKind::Other;
            self.evidence.auth = None;
        }
        let host = match subject {
            Subject::Http(url) => url.host_str().unwrap_or("the server").to_string(),
            Subject::Stdio { .. } => "the server".to_string(),
        };
        let host_port = match subject {
            Subject::Http(url) => match (url.host_str(), url.port_or_known_default()) {
                (Some(host), Some(port)) => format!("{host}:{port}"),
                _ => host.clone(),
            },
            Subject::Stdio { .. } => host.clone(),
        };
        self.message = match self.kind {
            FailureKind::AuthRequired => auth_message(&self.evidence, auth_sent),
            FailureKind::ConnectionRefused => {
                format!("connection refused at {host_port}, is the server running?")
            }
            FailureKind::DnsFailure => format!("could not resolve {host}"),
            FailureKind::TlsFailure => format!("TLS handshake failed with {host}"),
            FailureKind::NotFound => match subject {
                Subject::Http(url) => {
                    format!("HTTP 404 at {}, check the URL", mcpgrader_core::redact_url(url))
                }
                Subject::Stdio { .. } => "could not talk to the server".to_string(),
            },
            FailureKind::MethodNotAllowed => "the endpoint rejected POST (HTTP 405); it may only support the older HTTP+SSE transport".to_string(),
            FailureKind::Timeout => match subject {
                Subject::Http(_) => format!("timed out after {}", seconds(timeout)),
                Subject::Stdio { login_hint } => start_timeout_message(timeout, *login_hint),
            },
            FailureKind::ProcessExited | FailureKind::SpawnFailed | FailureKind::Other => {
                if let Some(status) = self.evidence.status {
                    status_message(status)
                } else if let Some(rpc) = &self.evidence.rpc_message {
                    format!("the server returned an error: {}", excerpt(&scrub(rpc), EXCERPT_CHARS))
                } else {
                    format!(
                        "could not talk to the server: {}",
                        excerpt(&self.detail, EXCERPT_CHARS)
                    )
                }
            }
        };
        self
    }
}

/// `HTTP 403 Forbidden`. Never the response body, which is the server's text.
fn status_message(status: u16) -> String {
    let reason = reqwest::StatusCode::from_u16(status)
        .ok()
        .and_then(|status| status.canonical_reason());
    match reason {
        Some(reason) => format!("HTTP {status} {reason}"),
        None => format!("HTTP {status}"),
    }
}

fn auth_message(evidence: &Evidence, auth_sent: bool) -> String {
    let auth = evidence.auth.clone().unwrap_or_default();
    if auth.insufficient_scope {
        return "the token was accepted but lacks the required scope".to_string();
    }
    let mut message = if auth_sent {
        "the server rejected the credentials that were sent (HTTP 401)".to_string()
    } else {
        "needs authentication: the server refused the request without credentials. Pass them with --header \"Authorization: Bearer <token>\" (or the header the server expects)".to_string()
    };
    if auth.oauth {
        message.push_str(". The server advertises OAuth sign-in");
    }
    message
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.message.is_empty() {
            write!(
                f,
                "could not talk to the server: {}",
                excerpt(&self.detail, EXCERPT_CHARS)
            )
        } else {
            f.write_str(&self.message)
        }
    }
}

/// `15s`, or `1.5s` when it is not a whole number of seconds.
fn seconds(duration: Duration) -> String {
    if duration.subsec_nanos() == 0 {
        format!("{}s", duration.as_secs())
    } else {
        format!("{:.1}s", duration.as_secs_f64())
    }
}

/// A stdio server that did not answer in time. With `login_hint`, it may be waiting for a browser login.
fn start_timeout_message(timeout: Duration, login_hint: bool) -> String {
    let mut message = format!(
        "timed out after {} waiting for the server to start",
        seconds(timeout)
    );
    if login_hint {
        message.push_str(". If it opens a browser to log in (mcp-remote, OAuth), finish the login, or log in once with `npx -y mcp-remote <url>` first, then run mcpgrader again.");
    }
    message
}

/// Why starting a command failed, in a few words.
fn spawn_reason(error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => "not found".to_string(),
        std::io::ErrorKind::PermissionDenied => "permission denied".to_string(),
        _ => excerpt(&error.to_string(), EXCERPT_CHARS),
    }
}

/// Why a probe failed outright. Problems that still leave a usable snapshot go
/// in `Snapshot::errors` instead.
#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("no command given")]
    EmptyCommand,

    #[error("could not start {command}: {}", spawn_reason(.source))]
    Spawn {
        command: String,
        // `#[source]` lets error reporters walk the cause chain.
        #[source]
        source: std::io::Error,
    },

    /// Names the header only: its value is a secret.
    #[error("invalid HTTP header `{0}`")]
    InvalidHeader(String),

    /// Does not repeat the URL: it can carry a token.
    #[error("invalid URL")]
    InvalidUrl,

    #[error("{0}")]
    Connect(Failure),

    #[error("timed out after {}", seconds(*.0))]
    ConnectTimeout(Duration),

    /// The connect phase of a stdio command timed out.
    #[error("{}", start_timeout_message(*.0, *.1))]
    StartTimeout(Duration, bool),

    #[error("timed out after {}", seconds(*.0))]
    TotalTimeout(Duration),

    #[error("could not listen for shutdown signals: {0}")]
    Signals(#[source] std::io::Error),

    /// Ctrl-C or SIGTERM arrived. The server has already been shut down.
    #[error("interrupted")]
    Interrupted,
}

impl ProbeError {
    /// The class of failure, when it is one of the ones a user can act on.
    pub fn kind(&self) -> Option<FailureKind> {
        match self {
            Self::Connect(failure) => Some(failure.kind()),
            Self::ConnectTimeout(_) | Self::StartTimeout(..) | Self::TotalTimeout(_) => {
                Some(FailureKind::Timeout)
            }
            Self::Spawn { .. } => Some(FailureKind::SpawnFailed),
            _ => None,
        }
    }

    /// The raw cause, cleaned and cut to about 1,000 characters, for `-v`.
    pub fn detail(&self) -> Option<String> {
        match self {
            Self::Connect(failure) if !failure.detail().is_empty() => {
                Some(failure.detail().to_string())
            }
            Self::Spawn { source, .. } => Some(excerpt(&source.to_string(), DETAIL_CHARS)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_plain_english() {
        let url = Url::parse("http://127.0.0.1:9/mcp?token=SECRET").unwrap();
        let subject = Subject::Http(&url);
        let timeout = Duration::from_secs(15);
        let finish = |kind| {
            Failure::classified(kind, "raw".into(), false)
                .finish(&subject, timeout, false, |text| text.to_string())
                .to_string()
        };
        assert_eq!(
            finish(FailureKind::ConnectionRefused),
            "connection refused at 127.0.0.1:9, is the server running?"
        );
        assert_eq!(
            finish(FailureKind::DnsFailure),
            "could not resolve 127.0.0.1"
        );
        assert_eq!(
            finish(FailureKind::TlsFailure),
            "TLS handshake failed with 127.0.0.1"
        );
        let not_found = finish(FailureKind::NotFound);
        assert_eq!(
            not_found,
            "HTTP 404 at http://127.0.0.1:9/mcp?<redacted>, check the URL"
        );
        assert!(!not_found.contains("SECRET"));
        assert!(finish(FailureKind::MethodNotAllowed).contains("HTTP 405"));
        assert_eq!(finish(FailureKind::Timeout), "timed out after 15s");
        assert!(finish(FailureKind::AuthRequired).starts_with("needs authentication"));
        assert_eq!(
            finish(FailureKind::Other),
            "could not talk to the server: raw"
        );
    }

    #[test]
    fn spawn_and_timeout_errors_read_plainly() {
        let error = ProbeError::Spawn {
            command: "nope".into(),
            source: std::io::Error::from(std::io::ErrorKind::NotFound),
        };
        assert_eq!(error.to_string(), "could not start nope: not found");
        assert_eq!(error.kind(), Some(FailureKind::SpawnFailed));
        assert_eq!(
            ProbeError::TotalTimeout(Duration::from_secs(2)).to_string(),
            "timed out after 2s"
        );
    }

    #[test]
    fn a_stdio_start_timeout_hints_at_a_browser_login() {
        let expected = "timed out after 120s waiting for the server to start. If it opens a browser to log in (mcp-remote, OAuth), finish the login, or log in once with `npx -y mcp-remote <url>` first, then run mcpgrader again.";
        let error = ProbeError::StartTimeout(Duration::from_secs(120), true);
        assert_eq!(error.to_string(), expected);
        assert_eq!(error.kind(), Some(FailureKind::Timeout));
        let failure = Failure::classified(FailureKind::Timeout, "raw".into(), false).finish(
            &Subject::Stdio { login_hint: true },
            Duration::from_secs(120),
            false,
            |t| t.to_string(),
        );
        assert_eq!(failure.to_string(), expected);
    }

    #[test]
    fn an_ordinary_stdio_start_timeout_does_not_mention_logins() {
        let plain = "timed out after 15s waiting for the server to start";
        assert_eq!(
            ProbeError::StartTimeout(Duration::from_secs(15), false).to_string(),
            plain
        );
        let failure = Failure::classified(FailureKind::Timeout, "raw".into(), false).finish(
            &Subject::Stdio { login_hint: false },
            Duration::from_secs(15),
            false,
            |t| t.to_string(),
        );
        assert_eq!(failure.to_string(), plain);
    }

    #[test]
    fn process_exit_message_has_only_the_code_and_stderr_goes_to_the_detail() {
        let tail = format!(
            "first\nAPI_KEY=hunter2 Bearer abc123 postgres://u:pw@h.test/x {}\n",
            "boom\u{1b}[2J ".repeat(100)
        );
        let failure = Failure::process_exited(Some(3), &tail, "closed".into());
        let text = failure.to_string();
        assert_eq!(
            text,
            "the server process exited (code 3) before answering (run with -v to see the server's stderr)"
        );
        let detail = failure.detail();
        assert!(detail.contains("last stderr line: API_KEY=<redacted> Bearer <redacted>"));
        assert!(detail.contains("postgres://<redacted>@h.test/x"));
        for secret in ["hunter2", "abc123", "u:pw"] {
            assert!(!detail.contains(secret), "{detail}");
        }
        assert!(!detail.contains('\u{1b}') && !detail.contains("first"));
        assert!(detail.chars().count() <= DETAIL_CHARS);
    }

    fn auth_failure(auth_sent: bool, subject: &Subject<'_>, auth: Auth) -> String {
        Failure::classified(FailureKind::AuthRequired, "raw".into(), false)
            .with_evidence(Evidence {
                auth: Some(auth),
                ..Evidence::default()
            })
            .finish(subject, Duration::from_secs(1), auth_sent, |t| {
                t.to_string()
            })
            .to_string()
    }

    #[test]
    fn auth_advice_depends_on_whether_auth_was_sent() {
        let url = Url::parse("http://127.0.0.1:9/mcp").unwrap();
        let subject = Subject::Http(&url);
        let none = auth_failure(false, &subject, Auth::default());
        assert_eq!(
            none,
            "needs authentication: the server refused the request without credentials. Pass them with --header \"Authorization: Bearer <token>\" (or the header the server expects)"
        );
        assert!(!none.contains('\u{2026}'));
        assert_eq!(
            auth_failure(true, &subject, Auth::default()),
            "the server rejected the credentials that were sent (HTTP 401)"
        );
        let scope = Auth {
            insufficient_scope: true,
            oauth: false,
        };
        assert_eq!(
            auth_failure(true, &subject, scope.clone()),
            "the token was accepted but lacks the required scope"
        );
        assert_eq!(
            auth_failure(false, &subject, scope),
            "the token was accepted but lacks the required scope"
        );
    }

    #[test]
    fn oauth_is_mentioned_only_for_a_bearer_challenge_with_parameters() {
        let url = Url::parse("http://127.0.0.1:9/mcp").unwrap();
        let subject = Subject::Http(&url);
        let message =
            |header: &str| auth_failure(false, &subject, Auth::from_challenge(header, false));
        assert!(message("Bearer resource_metadata=\"https://x/.well-known\"").contains("OAuth"));
        assert!(message("bearer realm=\"x\", error=\"invalid_token\"").contains("OAuth"));
        assert!(!message("Basic realm=\"x\"").contains("OAuth"));
        assert!(!message("Bearer").contains("OAuth"));
        assert!(!message("Bearer error=\"invalid_token\"").contains("OAuth"));
        assert!(!message("").contains("OAuth"));
    }

    #[test]
    fn stdio_never_gets_http_advice() {
        for kind in [
            FailureKind::AuthRequired,
            FailureKind::NotFound,
            FailureKind::MethodNotAllowed,
        ] {
            let failure = Failure::classified(kind, "raw".into(), false)
                .with_evidence(Evidence {
                    rpc_message: Some("HTTP 401 Unauthorized".into()),
                    ..Evidence::default()
                })
                .finish(
                    &Subject::Stdio { login_hint: false },
                    Duration::from_secs(1),
                    false,
                    |t| t.to_string(),
                );
            let text = failure.to_string();
            assert_eq!(text, "the server returned an error: HTTP 401 Unauthorized");
            assert!(!text.contains("--header") && !text.contains("URL"));
        }
    }

    #[test]
    fn an_unclassified_status_shows_no_body() {
        let url = Url::parse("http://127.0.0.1:9/mcp?token=SECRET").unwrap();
        let failure =
            Failure::classified(FailureKind::Other, "forbidden?token=SECRET".into(), false)
                .with_evidence(Evidence {
                    status: Some(403),
                    ..Evidence::default()
                })
                .finish(&Subject::Http(&url), Duration::from_secs(1), false, |t| {
                    t.to_string()
                });
        assert_eq!(failure.to_string(), "HTTP 403 Forbidden");
        assert!(failure.detail().contains("forbidden"));
    }
}
