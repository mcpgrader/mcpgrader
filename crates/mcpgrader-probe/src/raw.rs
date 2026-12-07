//! Raw JSON-RPC probes, sent in a short second session after the normal collection.
//!
//! rmcp hides what a server really does (error codes, result fields, behaviour
//! without `_meta`), so these frames are written by hand. Only safe, read-only
//! methods are ever sent: `initialize` and `notifications/initialized` for
//! legacy servers, `server/discover`, `tools/list` (also with a wrong or missing
//! `Mcp-Method` header over HTTP), and `resources/read` for a URI that does not
//! exist. Never `tools/call`, never `ping`.
//!
//! A failure here becomes a note and leaves the rest of the snapshot alone.

use std::time::Duration;

use mcpgrader_core::{EXCERPT_CHARS, Era, RawProbe, RawReply, RawToolsList, excerpt};
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout};
use url::Url;

use crate::http::MAX_RESPONSE_BYTES;

/// The protocol version that has no `initialize`.
const MODERN_VERSION: &str = "2026-07-28";
/// The version sent in a legacy `initialize`.
const LEGACY_VERSION: &str = "2025-11-25";
/// A URI no server should have. Reading it is safe and shows the not-found error code.
const MISSING_URI: &str = "mcpgrader-nonexistent://probe";
/// How many `tools/list` calls are compared for a stable order.
const TOOLS_LIST_CALLS: usize = 3;
/// A method other than `tools/list`, sent in `Mcp-Method` to see whether a server notices.
const WRONG_METHOD: &str = "prompts/list";
const MESSAGE_NOTIFICATION: &str = "notifications/message";

/// What a raw HTTP request sends in its `Mcp-Method` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MethodHeader {
    /// The request's own method, as a conforming client sends it.
    Matching,
    /// A different method.
    Other(&'static str),
    /// No header at all.
    Omitted,
}

/// A raw JSON-RPC connection, over a child's pipes or HTTP POSTs.
pub struct Session {
    transport: Transport,
    next_id: u64,
    request_timeout: Duration,
    /// Allowed for the first request only, which also covers server start-up.
    first_timeout: Option<Duration>,
    /// Set by the first request that times out. The session is over after that.
    timed_out: Option<Duration>,
    method_header: MethodHeader,
    /// The method in flight for each `notifications/message` seen.
    message_notifications: Vec<String>,
    /// Whether a reply has arrived on stdio. Log notifications before the first reply
    /// are start-up logs and are not counted.
    seen_reply: bool,
}

enum Transport {
    Stdio {
        stdin: ChildStdin,
        // The cap bounds everything this session reads, since a server could send forever.
        reader: BufReader<tokio::io::Take<ChildStdout>>,
    },
    Http {
        client: reqwest::Client,
        url: Url,
        modern: bool,
        session_id: Option<String>,
        protocol_version: Option<String>,
    },
}

impl Session {
    pub fn stdio(
        stdout: ChildStdout,
        stdin: ChildStdin,
        request_timeout: Duration,
        first_timeout: Duration,
    ) -> Self {
        Self {
            transport: Transport::Stdio {
                stdin,
                reader: BufReader::new(stdout.take(MAX_RESPONSE_BYTES as u64 * 4)),
            },
            next_id: 1,
            request_timeout,
            first_timeout: Some(first_timeout),
            timed_out: None,
            method_header: MethodHeader::Matching,
            message_notifications: Vec::new(),
            seen_reply: false,
        }
    }

    pub fn http(client: reqwest::Client, url: Url, request_timeout: Duration) -> Self {
        Self {
            transport: Transport::Http {
                client,
                url,
                modern: false,
                session_id: None,
                protocol_version: None,
            },
            next_id: 1,
            request_timeout,
            first_timeout: None,
            timed_out: None,
            method_header: MethodHeader::Matching,
            message_notifications: Vec::new(),
            seen_reply: true,
        }
    }

    fn is_http(&self) -> bool {
        matches!(self.transport, Transport::Http { .. })
    }

    /// Whether a request has timed out, which ends the session.
    fn is_stopped(&self) -> bool {
        self.timed_out.is_some()
    }

    /// End an HTTP session the server opened, so it can free it. Best effort.
    pub async fn close(&mut self) {
        let Transport::Http {
            client,
            url,
            session_id: Some(session_id),
            protocol_version,
            ..
        } = &self.transport
        else {
            return;
        };
        let mut request = client
            .delete(url.clone())
            .header("Mcp-Session-Id", session_id.as_str());
        if let Some(version) = protocol_version.as_deref() {
            request = request.header("MCP-Protocol-Version", version);
        }
        let _ = tokio::time::timeout(self.request_timeout, request.send()).await;
    }

    /// The time allowed for the next request or notification.
    fn next_timeout(&mut self) -> Duration {
        self.first_timeout.take().unwrap_or(self.request_timeout)
    }

    /// Tell an HTTP session which lifecycle it speaks, so it sends the right headers.
    fn set_modern(&mut self, is_modern: bool) {
        if let Transport::Http {
            modern,
            protocol_version,
            ..
        } = &mut self.transport
        {
            *modern = is_modern;
            if is_modern {
                *protocol_version = Some(MODERN_VERSION.to_string());
            }
        }
    }

    /// Send a request and wait for its reply, within the per-request timeout.
    async fn request(&mut self, method: &str, params: Value) -> Result<RawReply, String> {
        let id = self.next_id;
        self.next_id += 1;
        let frame = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let timeout = self.next_timeout();
        match tokio::time::timeout(timeout, self.exchange(id, method, &frame)).await {
            Ok(result) => result.map_err(|error| excerpt(&error, EXCERPT_CHARS)),
            Err(_) => {
                self.timed_out = Some(timeout);
                Err(format!("timed out after {timeout:?}"))
            }
        }
    }

    /// Send a notification. The reply (if any) is not read.
    async fn notify(&mut self, method: &str) -> Result<(), String> {
        let frame = json!({ "jsonrpc": "2.0", "method": method });
        let timeout = self.next_timeout();
        let send = async {
            if let Transport::Stdio { stdin, .. } = &mut self.transport {
                return write_line(stdin, &frame).await;
            }
            self.http_post(method, &frame).await.map(|_| ())
        };
        match tokio::time::timeout(timeout, send).await {
            Ok(result) => result.map_err(|error| excerpt(&error, EXCERPT_CHARS)),
            Err(_) => {
                self.timed_out = Some(timeout);
                Err(format!("timed out after {timeout:?}"))
            }
        }
    }

    async fn exchange(&mut self, id: u64, method: &str, frame: &Value) -> Result<RawReply, String> {
        if let Transport::Stdio { stdin, reader } = &mut self.transport {
            write_line(stdin, frame).await?;
            let mut line = String::new();
            loop {
                line.clear();
                let read = reader
                    .read_line(&mut line)
                    .await
                    .map_err(|e| e.to_string())?;
                if read == 0 {
                    return Err("server closed its output".into());
                }
                if let Ok(message) = serde_json::from_str::<Value>(line.trim()) {
                    if is_message_notification(&message) {
                        if self.seen_reply {
                            self.message_notifications.push(method.to_string());
                        }
                    } else if is_reply_to(&message, id) || is_null_id_error(&message) {
                        self.seen_reply = true;
                        return Ok(to_reply(&message, None));
                    }
                }
            }
        }
        let (status, bytes, sse) = self.http_post(method, frame).await?;
        let count = count_message_notifications(&bytes, sse);
        self.message_notifications
            .extend(std::iter::repeat_n(method.to_string(), count));
        match parse_http_reply(&bytes, sse, id) {
            Some(message) => Ok(to_reply(&message, Some(status))),
            None if !(200..300).contains(&status) => Ok(RawReply {
                http_status: Some(status),
                ..RawReply::default()
            }),
            None => Err("response was not a JSON-RPC reply".into()),
        }
    }

    /// POST one frame. Returns the HTTP status, the body, and whether it is an SSE stream.
    /// For SSE the read stops as soon as the reply to this request has arrived.
    async fn http_post(
        &mut self,
        method: &str,
        frame: &Value,
    ) -> Result<(u16, Vec<u8>, bool), String> {
        let method_header = self.method_header;
        let Transport::Http {
            client,
            url,
            modern,
            session_id,
            protocol_version,
        } = &mut self.transport
        else {
            return Err("not an HTTP session".into());
        };
        let mut request = client
            .post(url.clone())
            .header(ACCEPT, "application/json, text/event-stream")
            .header(CONTENT_TYPE, "application/json")
            .body(frame.to_string());
        if let Some(session_id) = session_id.as_deref() {
            request = request.header("Mcp-Session-Id", session_id);
        }
        if let Some(version) = protocol_version.as_deref() {
            request = request.header("MCP-Protocol-Version", version);
        }
        if *modern {
            match method_header {
                MethodHeader::Matching => request = request.header("Mcp-Method", method),
                MethodHeader::Other(other) => request = request.header("Mcp-Method", other),
                MethodHeader::Omitted => {}
            }
            if let Some(uri) = frame.pointer("/params/uri").and_then(Value::as_str) {
                request = request.header("Mcp-Name", uri);
            }
        }
        let mut response = request
            .send()
            .await
            .map_err(|e| e.without_url().to_string())?;
        let status = response.status().as_u16();
        if method == "initialize"
            && let Some(value) = response.headers().get("mcp-session-id")
        {
            *session_id = value.to_str().ok().map(str::to_string);
        }
        let sse = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.contains("text/event-stream"));
        let id = frame.get("id").and_then(Value::as_u64);
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| e.without_url().to_string())?
        {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_RESPONSE_BYTES {
                return Err("response too large".into());
            }
            if sse && id.is_some_and(|id| parse_http_reply(&body, true, id).is_some()) {
                break;
            }
        }
        // A legacy `initialize` reply names the version to put in later headers.
        if method == "initialize" && !*modern {
            let negotiated =
                id.and_then(|id| parse_http_reply(&body, sse, id))
                    .and_then(|message| {
                        message
                            .pointer("/result/protocolVersion")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    });
            *protocol_version = Some(negotiated.unwrap_or_else(|| LEGACY_VERSION.to_string()));
        }
        Ok((status, body, sse))
    }
}

async fn write_line(stdin: &mut ChildStdin, frame: &Value) -> Result<(), String> {
    let mut line = frame.to_string();
    line.push('\n');
    stdin
        .write_all(line.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    stdin.flush().await.map_err(|e| e.to_string())
}

fn is_message_notification(message: &Value) -> bool {
    message.get("id").is_none()
        && message.get("method").and_then(Value::as_str) == Some(MESSAGE_NOTIFICATION)
}

/// How many `notifications/message` an HTTP response body carries: in an SSE stream,
/// or in a plain JSON array.
fn count_message_notifications(body: &[u8], sse: bool) -> usize {
    let text = String::from_utf8_lossy(body);
    if !sse {
        return match serde_json::from_str::<Value>(text.trim()) {
            Ok(Value::Array(items)) => items.iter().filter(|m| is_message_notification(m)).count(),
            _ => 0,
        };
    }
    let text = text.replace("\r\n", "\n");
    text.split("\n\n")
        .filter(|event| {
            let data: Vec<&str> = event
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(|data| data.strip_prefix(' ').unwrap_or(data))
                .collect();
            serde_json::from_str::<Value>(&data.join("\n"))
                .is_ok_and(|message| is_message_notification(&message))
        })
        .count()
}

fn is_reply_to(message: &Value, id: u64) -> bool {
    message.get("id").and_then(Value::as_u64) == Some(id)
        && (message.get("result").is_some() || message.get("error").is_some())
}

/// A JSON-RPC error with a null id, which a server sends when it could not read
/// the request id. Only one request is ever in flight, so it answers that one.
fn is_null_id_error(message: &Value) -> bool {
    message.get("id").is_some_and(Value::is_null) && message.get("error").is_some()
}

fn to_reply(message: &Value, http_status: Option<u16>) -> RawReply {
    RawReply {
        result: message.get("result").cloned(),
        error: message.get("error").cloned(),
        http_status,
    }
}

/// The JSON-RPC reply in an HTTP body. In an SSE stream it must answer `id`. In a
/// plain JSON body any reply counts, because a server rejecting a malformed
/// request may not know which id to echo.
fn parse_http_reply(body: &[u8], sse: bool, id: u64) -> Option<Value> {
    let text = String::from_utf8_lossy(body);
    if sse {
        return text
            .replace("\r\n", "\n")
            .split("\n\n")
            .filter_map(|event| {
                let data: Vec<&str> = event
                    .lines()
                    .filter_map(|line| line.strip_prefix("data:"))
                    .map(|data| data.strip_prefix(' ').unwrap_or(data))
                    .collect();
                serde_json::from_str::<Value>(&data.join("\n")).ok()
            })
            .find(|message| is_reply_to(message, id));
    }
    match serde_json::from_str::<Value>(text.trim()).ok()? {
        Value::Array(items) => items.into_iter().find(|message| is_reply_to(message, id)),
        message if message.get("result").is_some() || message.get("error").is_some() => {
            Some(message)
        }
        _ => None,
    }
}

/// Send one legacy `initialize` and report whether any reply came back in time.
/// Used to warm up a package-manager command; the session is not used afterwards.
pub async fn first_reply(session: &mut Session) -> bool {
    let params = json!({
        "protocolVersion": LEGACY_VERSION,
        "capabilities": {},
        "clientInfo": { "name": "mcpgrader", "version": env!("CARGO_PKG_VERSION") },
    });
    session.request("initialize", params).await.is_ok()
}

/// Send the probe sequence for a server of `era` that advertised `capabilities`.
///
/// `probe` and `notes` are filled in as it goes, so whatever was gathered
/// survives if the caller cuts this short.
pub async fn run(
    session: &mut Session,
    era: Era,
    capabilities: &Value,
    probe: &mut RawProbe,
    notes: &mut Vec<String>,
) {
    let modern = era != Era::Legacy;
    session.set_modern(modern);
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": MODERN_VERSION,
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let with_meta = |mut params: Value| {
        if modern {
            params["_meta"] = meta.clone();
        }
        params
    };

    if !modern {
        let params = json!({
            "protocolVersion": LEGACY_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "mcpgrader", "version": env!("CARGO_PKG_VERSION") },
        });
        match call(session, probe, notes, "initialize", params).await {
            Some(reply) if reply.error.is_none() => {}
            _ => return,
        }
        if let Err(error) = session.notify("notifications/initialized").await {
            if session.is_stopped() {
                notes.push(format!(
                    "raw probe stopped: notifications/initialized {error}"
                ));
            } else {
                notes.push(format!(
                    "raw probe: notifications/initialized failed: {error}"
                ));
            }
            return;
        }
    }

    // `server/discover` always carries the modern `_meta`, even for a legacy
    // server, to see how it reacts.
    let discover_params = json!({ "_meta": meta });
    probe.discover = call(session, probe, notes, "server/discover", discover_params).await;

    if capabilities.get("tools").is_some() {
        for _ in 0..TOOLS_LIST_CALLS {
            let Some(reply) = call(session, probe, notes, "tools/list", with_meta(json!({}))).await
            else {
                break;
            };
            match reply.result {
                Some(result) => probe.tools_lists.push(summarize_tools_list(&result)),
                None => {
                    notes.push("raw probe: tools/list returned an error".to_string());
                    break;
                }
            }
        }
        if modern {
            probe.no_meta = call(session, probe, notes, "tools/list", json!({}))
                .await
                .map(without_tools);
        }
        if modern && session.is_http() {
            let mismatched = MethodHeader::Other(WRONG_METHOD);
            probe.method_header_mismatch =
                header_probe(session, probe, notes, mismatched, with_meta(json!({}))).await;
            probe.method_header_missing = header_probe(
                session,
                probe,
                notes,
                MethodHeader::Omitted,
                with_meta(json!({})),
            )
            .await;
        }
    }

    if capabilities.get("resources").is_some() {
        let params = with_meta(json!({ "uri": MISSING_URI }));
        if let Some(reply) = call(session, probe, notes, "resources/read", params).await {
            probe.resource_read_error = reply.error;
        }
    }
}

/// A `tools/list` whose `Mcp-Method` header is `header`. Over HTTP only.
async fn header_probe(
    session: &mut Session,
    probe: &mut RawProbe,
    notes: &mut Vec<String>,
    header: MethodHeader,
    params: Value,
) -> Option<RawReply> {
    session.method_header = header;
    let reply = call(session, probe, notes, "tools/list", params).await;
    session.method_header = MethodHeader::Matching;
    reply.map(without_tools)
}

/// Keep the snapshot small: the tool list itself is already recorded.
fn without_tools(mut reply: RawReply) -> RawReply {
    if let Some(Value::Object(result)) = reply.result.as_mut() {
        result.remove("tools");
    }
    reply
}

/// Send one request, recording its error code (if any) and turning a failure into a note.
async fn call(
    session: &mut Session,
    probe: &mut RawProbe,
    notes: &mut Vec<String>,
    method: &str,
    params: Value,
) -> Option<RawReply> {
    if session.is_stopped() {
        return None;
    }
    let sent = session.request(method, params).await;
    probe
        .notifications_message
        .clone_from(&session.message_notifications);
    match sent {
        Ok(reply) => {
            if let Some(code) = reply.error_code()
                && !probe.error_codes.contains(&code)
            {
                probe.error_codes.push(code);
            }
            Some(reply)
        }
        Err(error) => {
            if session.is_stopped() {
                notes.push(format!("raw probe stopped: {method} {error}"));
            } else {
                notes.push(format!("raw probe: {method} failed: {error}"));
            }
            None
        }
    }
}

/// Reduce a `tools/list` result to the tool names in order plus every other field.
fn summarize_tools_list(result: &Value) -> RawToolsList {
    let names = result
        .get("tools")
        .and_then(Value::as_array)
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool.get("name")?.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let mut fields = result.clone();
    if let Value::Object(map) = &mut fields {
        map.remove("tools");
    }
    RawToolsList { names, fields }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sse_and_json_bodies() {
        let sse = b"event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}\n\n";
        assert!(parse_http_reply(sse, true, 2).is_some());
        assert!(parse_http_reply(sse, true, 3).is_none());
        // A plain JSON error may carry a null id.
        let body = br#"{"jsonrpc":"2.0","id":null,"error":{"code":-32602,"message":"x"}}"#;
        assert!(parse_http_reply(body, false, 9).is_some());
        assert!(parse_http_reply(b"not json", false, 1).is_none());
    }

    #[test]
    fn null_id_errors_answer_the_pending_request() {
        let error = json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700 } });
        assert!(is_null_id_error(&error));
        assert!(!is_null_id_error(&json!({ "id": null, "result": {} })));
        assert!(!is_null_id_error(&json!({ "id": 1, "error": {} })));
    }

    #[test]
    fn counts_log_notifications_in_sse_and_json_array_bodies() {
        let log = r#"{"jsonrpc":"2.0","method":"notifications/message","params":{}}"#;
        let reply = r#"{"jsonrpc":"2.0","id":1,"result":{}}"#;
        let sse = format!("data: {log}\n\ndata: {reply}\n\n");
        assert_eq!(count_message_notifications(sse.as_bytes(), true), 1);
        let array = format!("[{log},{log},{reply}]");
        assert_eq!(count_message_notifications(array.as_bytes(), false), 2);
        assert_eq!(count_message_notifications(reply.as_bytes(), false), 0);
        assert_eq!(count_message_notifications(b"not json", false), 0);
    }

    #[test]
    fn tools_list_summary_keeps_names_in_order_and_other_fields() {
        let result = json!({
            "tools": [{ "name": "b" }, { "name": "a", "description": "x" }],
            "ttlMs": 0,
            "nextCursor": null,
        });
        let summary = summarize_tools_list(&result);
        assert_eq!(summary.names, ["b", "a"]);
        assert_eq!(summary.fields, json!({ "ttlMs": 0, "nextCursor": null }));
    }
}
