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

/// Where the last followed redirect pointed (redacted: no query or fragment).
#[derive(Clone, Default)]
pub struct RedirectLog(Arc<Mutex<Option<String>>>);

impl RedirectLog {
    pub fn final_url(&self) -> Option<String> {
        self.0.lock().ok()?.clone()
    }
}

/// Build the transport for `url` with `headers` sent on every request.
///
/// Redirects are followed only for 307 and 308 (the ones that keep the POST
/// body), only to the same origin, and at most [`MAX_REDIRECTS`] times. Anything
/// else is returned as the response, so headers never reach another host.
pub fn connect(
    url: &Url,
    headers: &[(String, String)],
) -> Result<(StreamableHttpClientTransport<reqwest::Client>, RedirectLog), ProbeError> {
    let custom_headers = parse_headers(headers)?;
    let log = RedirectLog::default();
    let client = build_client(None, &log)?;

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
/// redirect policy, no connection reuse. `default_headers` are sent on every request.
pub fn build_client(
    default_headers: Option<&HashMap<HeaderName, HeaderValue>>,
    log: &RedirectLog,
) -> Result<reqwest::Client, ProbeError> {
    let mut builder = reqwest::Client::builder()
        // A new connection per request avoids stalls from half-read responses.
        .pool_max_idle_per_host(0)
        .redirect(redirect_policy(log.clone()));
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
    fn invalid_header_error_names_the_header_but_not_the_value() {
        let error = parse_headers(&[("Good-Name".into(), "bad\nvalue-secret".into())]).unwrap_err();
        let text = error.to_string();
        assert!(text.contains("Good-Name"));
        assert!(!text.contains("secret"));
        assert!(parse_headers(&[("bad name".into(), "x".into())]).is_err());
        assert!(parse_headers(&[("X-Ok".into(), "v".into())]).is_ok());
    }
}
