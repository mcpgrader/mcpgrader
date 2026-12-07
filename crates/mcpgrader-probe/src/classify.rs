//! Sorting a failed handshake into a [`FailureKind`].
//!
//! Typed errors are checked first: reqwest error kinds, HTTP status errors and
//! `io::ErrorKind`. Substrings are used only where the type is erased (hyper's
//! DNS and rustls errors). An HTTP status is read only from a typed transport
//! error, never from the text of a JSON-RPC error, which the server controls.

use std::error::Error;
use std::io::ErrorKind;

use reqwest::StatusCode;
use rmcp::service::ClientInitializeError;
use rmcp::transport::streamable_http_client::{
    AuthRequiredError, HttpStatusError, InsufficientScopeError, StreamableHttpError,
};

use crate::error::{Auth, Evidence, Failure, FailureKind};

/// A kind plus what the typed error said about it.
struct Class {
    kind: FailureKind,
    evidence: Evidence,
}

impl Class {
    fn new(kind: FailureKind) -> Self {
        Self {
            kind,
            evidence: Evidence::default(),
        }
    }

    fn with_status(status: u16) -> Self {
        let mut class = Self::new(status_code_kind(status));
        class.evidence.status = Some(status);
        class
    }

    fn auth(header: &str, insufficient_scope: bool) -> Self {
        let mut class = Self::new(FailureKind::AuthRequired);
        class.evidence.auth = Some(Auth::from_challenge(header, insufficient_scope));
        class
    }
}

/// Classify a handshake failure. The detail is the full cause, not yet cut short.
pub fn classify_init(error: &ClientInitializeError) -> Failure {
    let mut class = class_of(error);
    class.evidence.rpc_message = rpc_message(error);
    Failure::classified(class.kind, describe_init(error), is_closed(error))
        .with_evidence(class.evidence)
}

fn class_of(error: &ClientInitializeError) -> Class {
    let class = match error {
        ClientInitializeError::LegacyFallbackFailed { discover, fallback } => {
            // The legacy attempt ran last, so its failure is the more telling one.
            let class = class_of(fallback);
            if class.kind == FailureKind::Other && class.evidence.status.is_none() {
                class_of(discover)
            } else {
                class
            }
        }
        ClientInitializeError::TransportError { error, .. } => {
            chain_class(Some(error.error.as_ref()))
        }
        _ => Class::new(FailureKind::Other),
    };
    if class.kind == FailureKind::Other && error.is_authorization_required() {
        return Class::new(FailureKind::AuthRequired);
    }
    class
}

/// The text of a JSON-RPC error the server sent. It is server-controlled, so it
/// is only ever shown, never read for meaning.
fn rpc_message(error: &ClientInitializeError) -> Option<String> {
    match error {
        ClientInitializeError::JsonRpcError(data) => Some(data.message.to_string()),
        ClientInitializeError::LegacyFallbackFailed { discover, fallback } => {
            rpc_message(fallback).or_else(|| rpc_message(discover))
        }
        _ => None,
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
fn chain_class(mut current: Option<&(dyn Error + 'static)>) -> Class {
    let mut status = None;
    while let Some(error) = current {
        let class = if let Some(auth) = error.downcast_ref::<AuthRequiredError>() {
            Class::auth(&auth.www_authenticate_header, false)
        } else if let Some(scope) = error.downcast_ref::<InsufficientScopeError>() {
            Class::auth(&scope.www_authenticate_header, true)
        } else if let Some(http) = error.downcast_ref::<StreamableHttpError<reqwest::Error>>() {
            http_error_class(http)
        } else if let Some(reqwest) = error.downcast_ref::<reqwest::Error>() {
            reqwest_class(reqwest)
        } else if let Some(io) = error.downcast_ref::<std::io::Error>() {
            Class::new(io_kind(io))
        } else {
            Class::new(text_kind(&error.to_string()))
        };
        if class.kind != FailureKind::Other {
            return class;
        }
        status = status.or(class.evidence.status);
        current = error.source();
    }
    let mut class = Class::new(FailureKind::Other);
    class.evidence.status = status;
    class
}

fn http_error_class(error: &StreamableHttpError<reqwest::Error>) -> Class {
    match error {
        StreamableHttpError::AuthRequired(error) => {
            Class::auth(&error.www_authenticate_header, false)
        }
        StreamableHttpError::InsufficientScope(error) => {
            Class::auth(&error.www_authenticate_header, true)
        }
        StreamableHttpError::SessionExpired => Class::new(FailureKind::NotFound),
        StreamableHttpError::HttpStatus(HttpStatusError { status, .. }) => {
            Class::with_status(*status)
        }
        StreamableHttpError::UnexpectedServerResponse(text) => {
            leading_status(text).map_or_else(|| Class::new(FailureKind::Other), Class::with_status)
        }
        StreamableHttpError::Client(error) => reqwest_class(error),
        StreamableHttpError::Io(error) => Class::new(io_kind(error)),
        _ => Class::new(FailureKind::Other),
    }
}

fn reqwest_class(error: &reqwest::Error) -> Class {
    let status = error.status().map(|status| status.as_u16());
    if let Some(status) = status
        && status_code_kind(status) != FailureKind::Other
    {
        return Class::with_status(status);
    }
    if error.is_timeout() {
        return Class::new(FailureKind::Timeout);
    }
    // The causes (hyper, io, rustls) hang off `source`. The error itself is not
    // read as text: its message and Debug output carry the URL.
    let mut class = chain_class(error.source());
    if class.kind == FailureKind::Other {
        if error.is_connect() {
            class.kind = source_text_kind(error);
        }
        class.evidence.status = class.evidence.status.or(status);
    }
    class
}

/// The sources of `error` as text (Display and Debug, lowercased), for causes
/// whose type is not reachable. Never includes the error's own URL.
fn source_text_kind(error: &reqwest::Error) -> FailureKind {
    let mut text = String::new();
    let mut current = error.source();
    while let Some(source) = current {
        text.push_str(&format!("{source} {source:?} "));
        current = source.source();
    }
    text_kind(&text)
}

/// The status rmcp writes at the start of an unexpected-response message, such as
/// `HTTP 401 Unauthorized: <body>`. Only the leading phrase is read, never the
/// body that follows, which is the server's text.
fn leading_status(text: &str) -> Option<u16> {
    let rest = text.strip_prefix("HTTP ")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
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

/// Substring matching, for causes whose type is not reachable (hyper's DNS and rustls errors).
fn text_kind(text: &str) -> FailureKind {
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
        "tls handshake",
        "rustls",
        "invalid peer certificate",
        "certificate verify",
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
    fn only_the_leading_status_phrase_is_read() {
        assert_eq!(leading_status("HTTP 401 Unauthorized: <html>"), Some(401));
        assert_eq!(leading_status("HTTP 400 Bad Request: HTTP 404"), Some(400));
        assert_eq!(leading_status("something HTTP 404"), None);
        assert_eq!(leading_status("expect json, got HTTP 404"), None);
    }

    #[test]
    fn a_host_named_tls_is_not_a_tls_failure() {
        assert_eq!(
            text_kind("error sending request for url (https://tls.example.test/mcp)"),
            FailureKind::Other
        );
        assert_eq!(
            text_kind("tcp connect error: Connection refused (os error 61)"),
            FailureKind::ConnectionRefused
        );
        assert_eq!(
            text_kind("rustls: received fatal alert"),
            FailureKind::TlsFailure
        );
        assert_eq!(text_kind("tls handshake eof"), FailureKind::TlsFailure);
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
