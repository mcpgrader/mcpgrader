//! Sorting a failed handshake into a [`FailureKind`].
//!
//! Typed errors are checked first: reqwest error kinds, HTTP status errors and
//! `io::ErrorKind`. Substrings are used only where the type is erased, such as
//! the HTTP status inside a JSON-RPC error message.

use std::error::Error;
use std::io::ErrorKind;

use reqwest::StatusCode;
use rmcp::service::ClientInitializeError;
use rmcp::transport::streamable_http_client::{
    AuthRequiredError, HttpStatusError, InsufficientScopeError, StreamableHttpError,
};

use crate::error::{Failure, FailureKind};

/// Classify a handshake failure. The detail is the full cause, not yet cut short.
pub fn classify_init(error: &ClientInitializeError) -> Failure {
    Failure::classified(kind_of(error), describe_init(error), is_closed(error))
}

fn kind_of(error: &ClientInitializeError) -> FailureKind {
    if error.is_authorization_required() {
        return FailureKind::AuthRequired;
    }
    match error {
        ClientInitializeError::LegacyFallbackFailed { discover, fallback } => {
            // The legacy attempt ran last, so its failure is the more telling one.
            match kind_of(fallback) {
                FailureKind::Other => kind_of(discover),
                kind => kind,
            }
        }
        ClientInitializeError::TransportError { error, .. } => {
            chain_kind(Some(error.error.as_ref()))
        }
        ClientInitializeError::JsonRpcError(data) => status_kind(&data.message),
        _ => FailureKind::Other,
    }
}

/// Whether the server closed its end: its output ended, or writing to it hit a closed pipe.
fn is_closed(error: &ClientInitializeError) -> bool {
    match error {
        ClientInitializeError::ConnectionClosed(_) => true,
        ClientInitializeError::TransportError { error, .. } => {
            let mut current: Option<&(dyn Error + 'static)> = Some(error.error.as_ref());
            while let Some(error) = current {
                if error.downcast_ref::<std::io::Error>().is_some_and(|io| {
                    matches!(
                        io.kind(),
                        ErrorKind::BrokenPipe
                            | ErrorKind::UnexpectedEof
                            | ErrorKind::ConnectionReset
                            | ErrorKind::ConnectionAborted
                    )
                }) {
                    return true;
                }
                current = error.source();
            }
            false
        }
        ClientInitializeError::LegacyFallbackFailed { discover, fallback } => {
            is_closed(discover) || is_closed(fallback)
        }
        _ => false,
    }
}

/// Walk an error and its sources until one of them says what happened.
fn chain_kind(mut current: Option<&(dyn Error + 'static)>) -> FailureKind {
    while let Some(error) = current {
        let kind = if error.is::<AuthRequiredError>() || error.is::<InsufficientScopeError>() {
            FailureKind::AuthRequired
        } else if let Some(http) = error.downcast_ref::<StreamableHttpError<reqwest::Error>>() {
            http_error_kind(http)
        } else if let Some(reqwest) = error.downcast_ref::<reqwest::Error>() {
            reqwest_kind(reqwest)
        } else if let Some(io) = error.downcast_ref::<std::io::Error>() {
            io_kind(io)
        } else {
            text_kind(&error.to_string())
        };
        if kind != FailureKind::Other {
            return kind;
        }
        current = error.source();
    }
    FailureKind::Other
}

fn http_error_kind(error: &StreamableHttpError<reqwest::Error>) -> FailureKind {
    match error {
        StreamableHttpError::AuthRequired(_) | StreamableHttpError::InsufficientScope(_) => {
            FailureKind::AuthRequired
        }
        StreamableHttpError::SessionExpired => FailureKind::NotFound,
        StreamableHttpError::HttpStatus(HttpStatusError { status, .. }) => {
            status_code_kind(*status)
        }
        StreamableHttpError::UnexpectedServerResponse(text) => status_kind(text),
        StreamableHttpError::Client(error) => reqwest_kind(error),
        StreamableHttpError::Io(error) => io_kind(error),
        _ => FailureKind::Other,
    }
}

fn reqwest_kind(error: &reqwest::Error) -> FailureKind {
    if let Some(status) = error.status() {
        let kind = status_code_kind(status.as_u16());
        if kind != FailureKind::Other {
            return kind;
        }
    }
    if error.is_timeout() {
        return FailureKind::Timeout;
    }
    // The causes (hyper, io, rustls) hang off `source`.
    match chain_kind(error.source()) {
        FailureKind::Other if error.is_connect() => text_kind(&format!("{error:?}")),
        kind => kind,
    }
}

fn io_kind(error: &std::io::Error) -> FailureKind {
    match error.kind() {
        ErrorKind::ConnectionRefused => FailureKind::ConnectionRefused,
        ErrorKind::TimedOut => FailureKind::Timeout,
        _ => text_kind(&error.to_string()),
    }
}

fn status_code_kind(status: u16) -> FailureKind {
    match StatusCode::from_u16(status) {
        Ok(StatusCode::UNAUTHORIZED) => FailureKind::AuthRequired,
        Ok(StatusCode::NOT_FOUND) => FailureKind::NotFound,
        Ok(StatusCode::METHOD_NOT_ALLOWED) => FailureKind::MethodNotAllowed,
        _ => FailureKind::Other,
    }
}

/// The HTTP status rmcp wrote into a message, such as
/// `server/discover rejected with HTTP 404 Not Found: <body>`. The status is
/// only read from the start of the phrase, never from the body that follows.
fn status_kind(message: &str) -> FailureKind {
    if let Some(rest) = message.strip_prefix("HTTP ") {
        return leading_status_kind(rest);
    }
    for marker in ["rejected with HTTP ", "unexpected server response: HTTP "] {
        if let Some(rest) = message.split(marker).nth(1) {
            return leading_status_kind(rest);
        }
    }
    FailureKind::Other
}

fn leading_status_kind(text: &str) -> FailureKind {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().map_or(FailureKind::Other, status_code_kind)
}

/// Substring matching, for causes whose type is not reachable (hyper's DNS and rustls errors).
fn text_kind(text: &str) -> FailureKind {
    match status_kind(text) {
        FailureKind::Other => {}
        kind => return kind,
    }
    let text = text.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
    if text.starts_with("auth required") {
        FailureKind::AuthRequired
    } else if has(&[
        "dns error",
        "failed to lookup address",
        "name or service not known",
        "nodename nor servname",
        "no such host",
    ]) {
        FailureKind::DnsFailure
    } else if has(&[
        "tls",
        "certificate",
        "handshake",
        "invalidcontenttype",
        "corrupt message",
        "received fatal alert",
    ]) {
        FailureKind::TlsFailure
    } else if text.contains("connection refused") {
        FailureKind::ConnectionRefused
    } else {
        FailureKind::Other
    }
}

/// Like `Display`, but spells out both attempts when discover and initialize
/// both failed, and drops rmcp's very long transport type path.
fn describe_init(error: &ClientInitializeError) -> String {
    let text = match error {
        ClientInitializeError::LegacyFallbackFailed { discover, fallback } => format!(
            "server/discover failed ({}) and initialize failed ({})",
            describe_init(discover),
            describe_init(fallback)
        ),
        other => other.to_string(),
    };
    strip_transport_type(&text)
}

/// `Transport [rmcp::transport::worker::WorkerTransport<...>] error: x` becomes `Transport error: x`.
pub fn strip_transport_type(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("Transport [") {
        let after = &rest[start + "Transport [".len()..];
        match after.find("] error:") {
            Some(end) => {
                out.push_str(&rest[..start]);
                out.push_str("Transport error:");
                rest = &after[end + "] error:".len()..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_read_from_the_phrase_not_the_body() {
        assert_eq!(
            status_kind("server/discover rejected with HTTP 404 Not Found: <html>"),
            FailureKind::NotFound
        );
        assert_eq!(
            status_kind("unexpected server response: HTTP 405 Method Not Allowed: x"),
            FailureKind::MethodNotAllowed
        );
        assert_eq!(
            status_kind("server/discover rejected with HTTP 400 Bad Request: HTTP 404"),
            FailureKind::Other
        );
        assert_eq!(status_kind("something HTTP 404"), FailureKind::Other);
        assert_eq!(
            status_kind("HTTP 401 Unauthorized: <html>"),
            FailureKind::AuthRequired
        );
    }

    #[test]
    fn text_fallbacks_cover_erased_types() {
        assert_eq!(
            text_kind("dns error: failed to lookup address information"),
            FailureKind::DnsFailure
        );
        assert_eq!(
            text_kind("invalid peer certificate: UnknownIssuer"),
            FailureKind::TlsFailure
        );
        assert_eq!(text_kind("Auth required"), FailureKind::AuthRequired);
        assert_eq!(text_kind("boom"), FailureKind::Other);
    }

    #[test]
    fn io_kinds_are_matched_by_type() {
        assert_eq!(
            io_kind(&std::io::Error::from(ErrorKind::ConnectionRefused)),
            FailureKind::ConnectionRefused
        );
        assert_eq!(
            io_kind(&std::io::Error::from(ErrorKind::TimedOut)),
            FailureKind::Timeout
        );
    }

    #[test]
    fn the_transport_type_path_is_dropped() {
        let text = "Send message error Transport [rmcp::transport::worker::WorkerTransport<a<b>>] error: Auth required, when x";
        assert_eq!(
            strip_transport_type(text),
            "Send message error Transport error: Auth required, when x"
        );
    }
}
