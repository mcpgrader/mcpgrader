use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mcpgrader_core::redact_url;
use reqwest::header::{HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use tracing::debug;
use url::Url;

use crate::error::{Failure, ProbeError};

/// Redirects followed before giving up.
const MAX_REDIRECTS: usize = 3;
/// Cap on one JSON response body or one SSE event. rmcp's own default is 16 MiB.
pub const MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;

/// The `User-Agent` of every HTTP request unless `--user-agent` or a `User-Agent` header says otherwise.
pub const DEFAULT_USER_AGENT: &str = concat!(
    "mcpgrader/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/mcpgrader/mcpgrader)"
);

/// Where the last followed redirect pointed (redacted: no query or fragment).
#[derive(Clone, Default)]
pub struct RedirectLog(Arc<Mutex<Option<String>>>);

impl RedirectLog {
    pub fn final_url(&self) -> Option<String> {
        self.0.lock().ok()?.clone()
    }
}

/// Build the transport for `url` with `headers` sent on every request and `user_agent`
/// (default [`DEFAULT_USER_AGENT`]) as the `User-Agent` unless `headers` has one.
///
/// Redirects are followed only for 307 and 308 (the ones that keep the POST
/// body), only to the same origin, and at most [`MAX_REDIRECTS`] times. Anything
/// else is returned as the response, so headers never reach another host.
pub fn connect(
    url: &Url,
    headers: &[(String, String)],
    user_agent: Option<&str>,
) -> Result<(StreamableHttpClientTransport<reqwest::Client>, RedirectLog), ProbeError> {
    let custom_headers = parse_headers(headers)?;
    let log = RedirectLog::default();
    let client = build_client(user_agent, None, &log)?;

    let config = StreamableHttpClientTransportConfig::with_uri(url.as_str())
        .custom_headers(custom_headers)
        .max_json_response_size(MAX_RESPONSE_BYTES)
        .max_sse_event_size(MAX_RESPONSE_BYTES);
    Ok((
        StreamableHttpClientTransport::with_client(client, config),
        log,
    ))
}

/// The reqwest client both the rmcp transport and the raw probes use: same
/// redirect policy, no connection reuse. `default_headers` are sent on every request
/// and win over `user_agent` (default [`DEFAULT_USER_AGENT`]) when they hold a `User-Agent`.
pub fn build_client(
    user_agent: Option<&str>,
    default_headers: Option<&HashMap<HeaderName, HeaderValue>>,
    log: &RedirectLog,
) -> Result<reqwest::Client, ProbeError> {
    let mut builder = reqwest::Client::builder()
        // A new connection per request avoids stalls from half-read responses.
        .pool_max_idle_per_host(0)
        .redirect(redirect_policy(log.clone()));
    let user_agent = user_agent.unwrap_or(DEFAULT_USER_AGENT);
    let user_agent = HeaderValue::from_str(user_agent)
        .map_err(|_| ProbeError::InvalidHeader("User-Agent".to_string()))?;
    builder = builder.user_agent(user_agent);
    if let Some(headers) = default_headers {
        builder = builder.default_headers(
            headers
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
        );
    }
    builder
        .build()
        .map_err(|error| ProbeError::Connect(Failure::other(error.without_url().to_string())))
}

/// Whether one of `headers` probably carries credentials: `Cookie`, or a name containing
/// `auth`, `token`, `key`, `secret`, `session`, `bearer`, `credential`, `jwt`, `signature` or `password` (case-insensitive). `User-Agent` alone never does.
pub fn has_auth_header(headers: &[(String, String)]) -> bool {
    const MARKERS: [&str; 11] = [
        "cookie",
        "auth",
        "token",
        "key",
        "secret",
        "session",
        "bearer",
        "credential",
        "jwt",
        "signature",
        "password",
    ];
    headers.iter().any(|(name, _)| {
        let name = name.to_ascii_lowercase();
        MARKERS.iter().any(|marker| name.contains(marker))
    })
}

/// Turn `(name, value)` pairs into header types. Errors name the header, never its value.
pub fn parse_headers(
    headers: &[(String, String)],
) -> Result<HashMap<HeaderName, HeaderValue>, ProbeError> {
    let mut parsed = HashMap::new();
    for (name, value) in headers {
        let invalid = || ProbeError::InvalidHeader(name.clone());
        let header_name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?;
        let mut header_value = HeaderValue::from_str(value).map_err(|_| invalid())?;
        // Keeps the value out of reqwest's and hyper's debug output.
        header_value.set_sensitive(true);
        parsed.insert(header_name, header_value);
    }
    Ok(parsed)
}

fn redirect_policy(log: RedirectLog) -> Policy {
    Policy::custom(move |attempt| {
        let preserves_body = matches!(
            attempt.status(),
            reqwest::StatusCode::TEMPORARY_REDIRECT | reqwest::StatusCode::PERMANENT_REDIRECT
        );
        let same_origin = attempt
            .previous()
            .first()
            .is_some_and(|original| original.origin() == attempt.url().origin());
        if !preserves_body || !same_origin {
            attempt.stop()
        } else if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error(format!("more than {MAX_REDIRECTS} redirects"))
        } else {
            let target = redact_url(attempt.url());
            debug!(status = %attempt.status(), to = %target, "following same-origin redirect");
            if let Ok(mut slot) = log.0.lock() {
                *slot = Some(target);
            }
            attempt.follow()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_like_headers_are_found_by_name() {
        let has = |names: &[&str]| {
            let headers: Vec<_> = names.iter().map(|n| (n.to_string(), "v".into())).collect();
            has_auth_header(&headers)
        };
        assert!(has(&["Authorization"]));
        assert!(has(&["proxy-authorization"]));
        assert!(has(&["Cookie"]));
        assert!(has(&["X-API-Key"]));
        assert!(has(&["X-Access-Token"]));
        assert!(has(&["X-Client-SECRET"]));
        assert!(has(&["Mcp-Session-Id"]));
        assert!(has(&["X-Bearer"]));
        assert!(has(&["X-Credentials"]));
        assert!(has(&["X-JWT"]));
        assert!(has(&["X-Signature"]));
        assert!(has(&["X-Password"]));
        assert!(!has(&["User-Agent"]));
        assert!(!has(&["User-Agent", "Accept-Language", "X-Request-Id"]));
        assert!(!has(&[]));
    }

    /// Serves one request on a free port and returns its `User-Agent` line.
    fn user_agent_seen_by(
        send: impl FnOnce(reqwest::Client, String) -> reqwest::RequestBuilder,
        user_agent: Option<&str>,
        headers: &[(String, String)],
    ) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut seen = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) && !line.trim().is_empty() {
                if line.to_ascii_lowercase().starts_with("user-agent:") {
                    seen = line.trim().to_string();
                }
                line.clear();
            }
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            seen
        });
        let parsed = parse_headers(headers).unwrap();
        let client = build_client(user_agent, Some(&parsed), &RedirectLog::default()).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(send(client, url).send()).unwrap();
        server.join().unwrap()
    }

    #[test]
    fn every_request_carries_the_default_user_agent() {
        let options =
            |client: reqwest::Client, url: String| client.request(reqwest::Method::OPTIONS, url);
        let posted = |client: reqwest::Client, url: String| client.post(url).body("{}");
        let expected = format!("user-agent: {DEFAULT_USER_AGENT}");
        assert_eq!(
            user_agent_seen_by(options, None, &[]).to_ascii_lowercase(),
            expected.to_ascii_lowercase()
        );
        assert_eq!(
            user_agent_seen_by(posted, None, &[]).to_ascii_lowercase(),
            expected.to_ascii_lowercase()
        );
        assert!(DEFAULT_USER_AGENT.starts_with("mcpgrader/"));
        assert!(DEFAULT_USER_AGENT.ends_with(" (+https://github.com/mcpgrader/mcpgrader)"));
    }

    #[test]
    fn a_user_agent_option_replaces_the_default_and_a_header_replaces_both() {
        let post = |client: reqwest::Client, url: String| client.post(url).body("{}");
        let seen = user_agent_seen_by(post, Some("custom/1"), &[]);
        assert!(seen.to_ascii_lowercase().ends_with("custom/1"), "{seen}");
        let seen = user_agent_seen_by(
            post,
            Some("custom/1"),
            &[("User-Agent".into(), "from-header".into())],
        );
        assert!(seen.ends_with("from-header"), "{seen}");
    }

    #[test]
    fn a_bad_user_agent_is_refused_by_header_name() {
        assert!(matches!(
            build_client(Some("bad\nagent"), None, &RedirectLog::default()),
            Err(ProbeError::InvalidHeader(name)) if name == "User-Agent"
        ));
    }

    #[test]
    fn invalid_header_error_names_the_header_but_not_the_value() {
        let error = parse_headers(&[("Good-Name".into(), "bad\nvalue-secret".into())]).unwrap_err();
        let text = error.to_string();
        assert!(text.contains("Good-Name"));
        assert!(!text.contains("secret"));
        assert!(parse_headers(&[("bad name".into(), "x".into())]).is_err());
        assert!(parse_headers(&[("X-Ok".into(), "v".into())]).is_ok());
    }
}
