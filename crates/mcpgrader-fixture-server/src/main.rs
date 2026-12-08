//! Test-only MCP server that speaks raw JSON-RPC, over stdio by default.
//!
//! It does not use rmcp on purpose: later tests can make it send broken data.
//! Tools come from a JSON file: either an array of tools, or an object with a
//! `tools` array (so a saved snapshot works as input).
//!
//! By default it behaves like a legacy server: `server/discover` gets a
//! method-not-found error and the client falls back to `initialize`. With
//! `--modern` it answers `server/discover` like a 2026-07-28 server: results
//! carry `resultType`, `ttlMs` and `cacheScope`, tools come back in a fixed
//! order, and a request without the `_meta` keys is rejected with `-32602`.
//! `--modern-sloppy` is a modern server that gets those details wrong (see
//! [`Args::modern_sloppy`]). `--resources` adds an empty resource list and a
//! `resources/read` that always answers not-found.
//! `--ignore-discover` makes it stay silent on `server/discover`.
//! Every method it receives is logged to stderr.
//!
//! `tools/call` is rejected as unknown unless `--callable` is given, so the
//! tests that check the probe never calls tools keep working. With it, a call
//! to a listed tool answers with the tool's `fixtureStructuredContent` (default
//! `{"ok": true}`) as `structuredContent`, an `isError` result when the tool
//! has `"fixtureIsError": true`, and the arguments echoed as text content (so
//! tests can prove the probe never stores it). `--call-delay-ms` sleeps before
//! each answer, `--call-hang` never answers a call (the `notifications/cancelled` the client
//! sends is still logged) and `--bad-output` returns content that breaks any object `outputSchema`.
//!
//! With `--http <port>` it serves the same JSON-RPC over Streamable HTTP on
//! 127.0.0.1 instead: each POST gets a plain JSON response (no SSE), the legacy
//! `initialize` reply carries an `Mcp-Session-Id`, and GET gets 405 (no server
//! push). Port 0 picks a free port. The first line on stdout is
//! `listening 127.0.0.1:<port>`. Received header names (never values) are
//! logged to stderr as `header <name>`. A modern HTTP server rejects a request whose
//! `Mcp-Method` header is missing or differs from the body with HTTP 400 and `-32020`,
//! unless `--accept-mismatched-method-header` is given.
//! `--emit-log-notifications` sends a `notifications/message` before every `tools/list`
//! reply, whether or not the request asked for logs (an SSE stream over HTTP).
//! `--startup-log` writes one `notifications/message` to stdout as soon as a stdio server starts.
//! `--startup-delay-ms <n>` makes a stdio server sleep that long before the startup log and before reading stdin.
//! `--response-delay-ms <n>` makes an HTTP server wait that long before answering every request.
//! `--hang-options` makes an HTTP server accept `OPTIONS` requests and never answer them.
//!
//! The tools file may also carry `fixturePrompts`, `fixtureResources` and `fixtureResourceTemplates` arrays (in the
//! object form). Each one advertises its capability and is served by the matching list method.
//! `--page-size <n>` serves every list in pages of `n` with a `nextCursor` (the cursor is the
//! offset). `--endless-cursor` never stops paging (one item per page, a new cursor each time)
//! and `--repeat-cursor` answers every `tools/list` page with the same cursor.
//! `--fail-list <method>` (repeatable) answers that method with an internal error.
//! `--oversize-reply <method>` adds 11 MiB of padding to the reply to that method.
//! Over HTTP, `--redirect-hops <n>` redirects `/hop/0` to `/hop/1` and so on up to `/hop/<n>`
//! (which is served normally), with `--redirect-status` (default 307); `--redirect-to <url>`
//! redirects every `/hop/...` request to that URL instead. Every HTTP request is logged to
//! stderr as `request <METHOD> <path>` (path only, never the query).

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use serde_json::{Value, json};

const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INTERNAL_ERROR: i64 = -32603;
const HEADER_MISMATCH: i64 = -32020;
/// How much `--oversize-reply` adds: more than the probe's 10 MiB cap.
const OVERSIZE_BYTES: usize = 11 * 1024 * 1024;
/// The pre-2026-07-28 resource-not-found code, which a modern server must not emit.
const OLD_RESOURCE_NOT_FOUND: i64 = -32002;
const META_PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_NAME: &str = "fixture-server";
const SERVER_VERSION: &str = "0.0.0";

#[derive(Debug, Parser)]
struct Args {
    /// JSON file with the tools to serve.
    #[arg(long, value_name = "FILE")]
    tools: PathBuf,

    /// Answer `server/discover` instead of rejecting it, and follow the 2026-07-28 rules.
    #[arg(long)]
    modern: bool,

    /// Like `--modern`, with faults: requests without `_meta` are accepted,
    /// `ttlMs` is left out of `tools/list`, tools come back reversed on every second
    /// `tools/list`, and a missing resource gets `-32002`.
    #[arg(long)]
    modern_sloppy: bool,

    /// Advertise `resources`: an empty list, no templates, and a `resources/read` that is always not-found.
    #[arg(long)]
    resources: bool,

    /// Never answer `server/discover` (a legacy server that ignores unknown methods).
    #[arg(long)]
    ignore_discover: bool,

    /// Serve Streamable HTTP on 127.0.0.1:<port> (0 picks a free port) instead of stdio.
    #[arg(long, value_name = "PORT")]
    http: Option<u16>,

    /// Answer `tools/call` for listed tools instead of rejecting it.
    #[arg(long)]
    callable: bool,

    /// With `--callable`: sleep this many milliseconds before answering each call.
    #[arg(long, value_name = "MS", default_value_t = 0, requires = "callable")]
    call_delay_ms: u64,

    /// With `--callable`: never answer a `tools/call`.
    #[arg(long, requires = "callable")]
    call_hang: bool,

    /// With `--callable`: return structuredContent that violates an object `outputSchema`.
    #[arg(long, requires = "callable")]
    bad_output: bool,

    /// With `--http`: accept a missing or mismatched `Mcp-Method` header, as a faulty modern server does.
    #[arg(long, requires = "http")]
    accept_mismatched_method_header: bool,

    /// Send a `notifications/message` before each `tools/list` reply, even without a log level in `_meta`.
    #[arg(long)]
    emit_log_notifications: bool,

    /// Over stdio, write a `notifications/message` as soon as the server starts.
    #[arg(long, conflicts_with = "http")]
    startup_log: bool,

    /// Over stdio, sleep this many milliseconds before the startup log and before reading stdin.
    #[arg(long, conflicts_with = "http")]
    startup_delay_ms: Option<u64>,

    /// With `--http`: wait this many milliseconds before answering every request, like a distant server.
    #[arg(long, value_name = "MS", requires = "http")]
    response_delay_ms: Option<u64>,

    /// With `--http`: accept requests but never answer them.
    #[arg(long, requires = "http")]
    hang: bool,

    /// With `--http`: accept `OPTIONS` requests but never answer them.
    #[arg(long, requires = "http")]
    hang_options: bool,

    /// Serve every list in pages of this many items, with a `nextCursor` until the last page.
    #[arg(long, value_name = "N")]
    page_size: Option<usize>,

    /// Never stop paging `tools/list`: one tool per page and a new cursor every time.
    #[arg(long)]
    endless_cursor: bool,

    /// Answer every `tools/list` page with the same `nextCursor`.
    #[arg(long)]
    repeat_cursor: bool,

    /// Answer this list method with an internal error (repeatable).
    #[arg(long, value_name = "METHOD")]
    fail_list: Vec<String>,

    /// Pad the reply to this method with 11 MiB.
    #[arg(long, value_name = "METHOD")]
    oversize_reply: Option<String>,

    /// With `--http`: redirect `/hop/<k>` to `/hop/<k+1>` while `k` is below this.
    #[arg(long, value_name = "N", requires = "http")]
    redirect_hops: Option<usize>,

    /// With `--http`: the status of the redirects.
    #[arg(long, value_name = "CODE", default_value_t = 307, requires = "http")]
    redirect_status: u16,

    /// With `--http`: redirect every `/hop/...` request to this URL.
    #[arg(long, value_name = "URL", requires = "http")]
    redirect_to: Option<String>,
}

/// What the tools file holds.
struct Content {
    tools: Vec<Value>,
    prompts: Option<Vec<Value>>,
    resources: Option<Vec<Value>>,
    templates: Option<Vec<Value>>,
}

fn load_content(path: &PathBuf) -> Result<Content, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let root: Value = serde_json::from_str(&text).map_err(|e| format!("invalid JSON: {e}"))?;
    let list = |key: &str| root.get(key).and_then(Value::as_array).cloned();
    let tools = if root.is_array() {
        root.as_array().cloned()
    } else {
        list("tools")
    };
    Ok(Content {
        tools: tools
            .ok_or_else(|| "expected a JSON array or an object with a `tools` array".to_string())?,
        prompts: list("fixturePrompts"),
        resources: list("fixtureResources"),
        templates: list("fixtureResourceTemplates"),
    })
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// How the server behaves, plus the little state it keeps.
struct Fixture {
    tools: Vec<Value>,
    prompts: Option<Vec<Value>>,
    resource_list: Option<Vec<Value>>,
    templates: Option<Vec<Value>>,
    page_size: Option<usize>,
    endless_cursor: bool,
    repeat_cursor: bool,
    fail_list: Vec<String>,
    oversize_reply: Option<String>,
    modern: bool,
    sloppy: bool,
    resources: bool,
    ignore_discover: bool,
    callable: bool,
    call_delay_ms: u64,
    call_hang: bool,
    bad_output: bool,
    emit_log_notifications: bool,
    /// `tools/list` calls answered so far, for the sloppy order flip.
    tools_lists: usize,
}

impl Fixture {
    fn new(content: Content, args: &Args) -> Self {
        Self {
            tools: content.tools,
            prompts: content.prompts,
            resource_list: content.resources,
            templates: content.templates,
            page_size: args.page_size,
            endless_cursor: args.endless_cursor,
            repeat_cursor: args.repeat_cursor,
            fail_list: args.fail_list.clone(),
            oversize_reply: args.oversize_reply.clone(),
            modern: args.modern || args.modern_sloppy,
            sloppy: args.modern_sloppy,
            resources: args.resources,
            ignore_discover: args.ignore_discover,
            callable: args.callable,
            call_delay_ms: args.call_delay_ms,
            call_hang: args.call_hang,
            bad_output: args.bad_output,
            emit_log_notifications: args.emit_log_notifications,
            tools_lists: 0,
        }
    }

    fn has_resources(&self) -> bool {
        self.resources || self.resource_list.is_some() || self.templates.is_some()
    }

    fn capabilities(&self) -> Value {
        let mut capabilities = json!({ "tools": {} });
        if self.has_resources() {
            capabilities["resources"] = json!({});
        }
        if self.prompts.is_some() {
            capabilities["prompts"] = json!({});
        }
        capabilities
    }

    /// One page of `items` for the request in `message`, and its `nextCursor`. The cursor is
    /// the offset of the next page.
    fn page(&self, items: &[Value], message: &Value) -> (Vec<Value>, Option<String>) {
        let offset = message
            .pointer("/params/cursor")
            .and_then(Value::as_str)
            .and_then(|cursor| cursor.parse::<usize>().ok())
            .unwrap_or(0);
        if self.repeat_cursor {
            return (items.to_vec(), Some("same".to_string()));
        }
        if self.endless_cursor {
            let item = items.get(offset % items.len().max(1)).cloned();
            return (item.into_iter().collect(), Some((offset + 1).to_string()));
        }
        let Some(size) = self.page_size.filter(|size| *size > 0) else {
            return (items.to_vec(), None);
        };
        let end = (offset + size).min(items.len());
        let page = items.get(offset..end).unwrap_or_default().to_vec();
        (page, (end < items.len()).then(|| end.to_string()))
    }

    /// The body of a list reply: `key` holds one page, plus `nextCursor` when there is more.
    fn list_body(&self, key: &str, items: &[Value], message: &Value) -> Value {
        let (page, next) = self.page(items, message);
        let mut body = json!({ key: page });
        if let Some(next) = next {
            body["nextCursor"] = json!(next);
        }
        body
    }

    /// A modern result: `resultType`, and the cache fields unless sloppy. The
    /// discover result always has them: rmcp refuses to connect without.
    fn modern_result(&self, mut body: Value, always_cache: bool) -> Value {
        body["resultType"] = json!("complete");
        if always_cache || !self.sloppy {
            body["ttlMs"] = json!(0);
            body["cacheScope"] = json!("public");
        }
        body
    }

    fn has_meta(message: &Value) -> bool {
        let meta = message.pointer("/params/_meta");
        meta.and_then(|meta| meta.get(META_PROTOCOL_VERSION))
            .is_some()
            && meta.and_then(|meta| meta.get(META_CAPABILITIES)).is_some()
    }

    /// Notifications sent before the reply to `message`.
    fn notifications_before(&self, message: &Value) -> Vec<Value> {
        let is_list = message.get("method").and_then(Value::as_str) == Some("tools/list");
        if self.emit_log_notifications && is_list && message.get("id").is_some() {
            vec![json!({
                "jsonrpc": "2.0",
                "method": "notifications/message",
                "params": { "level": "info", "logger": "fixture", "data": "listing tools" }
            })]
        } else {
            Vec::new()
        }
    }

    /// The reply to one incoming message, or `None` for notifications and noise.
    fn handle(&mut self, message: &Value) -> Option<Value> {
        // Notifications such as `notifications/initialized` have no id and get no reply.
        let id = message.get("id")?;
        let method = message.get("method")?.as_str()?;
        if self.ignore_discover && method == "server/discover" {
            return None;
        }
        let needs_meta = matches!(
            method,
            "tools/list"
                | "prompts/list"
                | "resources/list"
                | "resources/templates/list"
                | "resources/read"
        );
        if self.modern && !self.sloppy && needs_meta && !Self::has_meta(message) {
            return Some(error(
                id,
                INVALID_PARAMS,
                "Missing required _meta keys: protocolVersion and clientCapabilities",
            ));
        }
        if self.fail_list.iter().any(|failing| failing == method) {
            return Some(error(id, INTERNAL_ERROR, "Internal error"));
        }
        let mut reply = match method {
            "server/discover" if self.modern => result(
                id,
                self.modern_result(
                    json!({
                        "supportedVersions": ["2026-07-28"],
                        "capabilities": self.capabilities(),
                        "_meta": { "io.modelcontextprotocol/serverInfo": {
                            "name": SERVER_NAME, "version": SERVER_VERSION } }
                    }),
                    true,
                ),
            ),
            "initialize" => {
                let version = message
                    .pointer("/params/protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("2025-11-25");
                result(
                    id,
                    json!({
                        "protocolVersion": version,
                        "capabilities": self.capabilities(),
                        "serverInfo": { "name": SERVER_NAME, "version": SERVER_VERSION }
                    }),
                )
            }
            "tools/list" if self.modern => {
                self.tools_lists += 1;
                let mut tools = self.tools.clone();
                if self.sloppy && self.tools_lists & 1 == 0 {
                    tools.reverse();
                }
                result(
                    id,
                    self.modern_result(self.list_body("tools", &tools, message), false),
                )
            }
            "tools/list" => result(id, self.list_body("tools", &self.tools, message)),
            "prompts/list" if self.prompts.is_some() => {
                let items = self.prompts.as_deref().unwrap_or_default();
                result(
                    id,
                    self.with_cache(self.list_body("prompts", items, message)),
                )
            }
            "resources/list" if self.has_resources() => {
                let items = self.resource_list.as_deref().unwrap_or_default();
                result(
                    id,
                    self.with_cache(self.list_body("resources", items, message)),
                )
            }
            "resources/templates/list" if self.has_resources() => {
                let items = self.templates.as_deref().unwrap_or_default();
                result(
                    id,
                    self.with_cache(self.list_body("resourceTemplates", items, message)),
                )
            }
            "resources/read" if self.has_resources() => {
                let code = if !self.modern || self.sloppy {
                    OLD_RESOURCE_NOT_FOUND
                } else {
                    INVALID_PARAMS
                };
                error(id, code, "Resource not found")
            }
            "tools/call" if self.callable && self.call_hang => return None,
            "tools/call" if self.callable => self.call(id, message),
            "ping" => result(id, json!({})),
            _ => error(id, METHOD_NOT_FOUND, "Method not found"),
        };
        if self.oversize_reply.as_deref() == Some(method) {
            let padding = json!("x".repeat(OVERSIZE_BYTES));
            if reply.get("error").is_some() {
                reply["error"]["data"] = padding;
            } else {
                reply["result"]["padding"] = padding;
            }
        }
        Some(reply)
    }

    /// Answer a `tools/call` from the tool's fixture definition.
    fn call(&self, id: &Value, message: &Value) -> Value {
        let name = message.pointer("/params/name").and_then(Value::as_str);
        let Some(tool) = self
            .tools
            .iter()
            .find(|tool| tool.get("name").and_then(Value::as_str) == name)
        else {
            return error(id, INVALID_PARAMS, "Unknown tool");
        };
        if self.call_delay_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(self.call_delay_ms));
        }
        let structured = if self.bad_output {
            json!("not an object")
        } else {
            tool.get("fixtureStructuredContent")
                .cloned()
                .unwrap_or_else(|| json!({ "ok": true }))
        };
        let echoed = message
            .pointer("/params/arguments")
            .map_or_else(String::new, Value::to_string);
        result(
            id,
            self.with_cache(json!({
                "content": [{ "type": "text", "text": echoed }],
                "structuredContent": structured,
                "isError": tool.get("fixtureIsError") == Some(&json!(true))
            })),
        )
    }

    fn with_cache(&self, body: Value) -> Value {
        if self.modern {
            self.modern_result(body, false)
        } else {
            body
        }
    }
}

/// The redirect flags of an HTTP server.
struct Redirects {
    hops: Option<usize>,
    status: u16,
    to: Option<String>,
}

impl Redirects {
    /// Where a request for `path` is sent, if it is redirected.
    fn location(&self, path: &str, query: Option<&str>) -> Option<String> {
        let hop: usize = path.strip_prefix("/hop/")?.parse().ok()?;
        let query = query.map_or_else(String::new, |query| format!("?{query}"));
        if let Some(to) = &self.to {
            return Some(format!("{to}{query}"));
        }
        (hop < self.hops?).then(|| format!("/hop/{}{query}", hop + 1))
    }
}

/// Serve `Fixture::handle` over Streamable HTTP until the process is killed.
fn serve_http(
    port: u16,
    mut fixture: Fixture,
    hang: bool,
    hang_options: bool,
    accept_mismatched_method_header: bool,
    response_delay: Option<std::time::Duration>,
    redirects: Redirects,
) -> ExitCode {
    use tiny_http::{Header, Method, Response, Server};

    let server = match Server::http(("127.0.0.1", port)) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("fixture-server: cannot listen on port {port}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let Some(addr) = server.server_addr().to_ip() else {
        return ExitCode::FAILURE;
    };
    println!("listening {addr}");
    let _ = std::io::stdout().flush();

    let json = || Header::from_bytes("Content-Type", "application/json").expect("valid header");
    // Requests kept open (never answered) in `--hang` mode.
    let mut held = Vec::new();
    for mut request in server.incoming_requests() {
        for header in request.headers() {
            eprintln!(
                "fixture-server: header {}",
                header.field.as_str().as_str().to_ascii_lowercase()
            );
        }
        // The path only: a query can hold a secret.
        let url = request.url().to_string();
        let (path, query) = url
            .split_once('?')
            .map_or((url.as_str(), None), |(p, q)| (p, Some(q)));
        eprintln!("fixture-server: request {} {path}", request.method());
        if let Some(location) = redirects.location(path, query) {
            let mut sink = String::new();
            let _ = request.as_reader().read_to_string(&mut sink);
            let response = Response::empty(redirects.status)
                .with_header(Header::from_bytes("Location", location).expect("valid header"));
            let _ = request.respond(response);
            continue;
        }
        if hang || (hang_options && *request.method() == Method::Options) {
            held.push(request);
            continue;
        }
        if let Some(delay) = response_delay {
            std::thread::sleep(delay);
        }
        let _ = match request.method() {
            Method::Post => {
                let mut body = String::new();
                let _ = request.as_reader().read_to_string(&mut body);
                let message = serde_json::from_str::<Value>(&body).unwrap_or(Value::Null);
                if let Some(method) = message.get("method").and_then(Value::as_str) {
                    eprintln!("fixture-server: received {method}");
                }
                let method_header = request
                    .headers()
                    .iter()
                    .find(|header| header.field.equiv("Mcp-Method"))
                    .map(|header| header.value.as_str().to_string());
                let body_method = message.get("method").and_then(Value::as_str);
                let header_mismatch = fixture.modern
                    && !accept_mismatched_method_header
                    && message.get("id").is_some()
                    && method_header.as_deref() != body_method;
                if header_mismatch {
                    let reply = error(
                        &message["id"],
                        HEADER_MISMATCH,
                        "Header mismatch: Mcp-Method is missing or does not match the request body",
                    );
                    let response = Response::from_string(reply.to_string())
                        .with_header(json())
                        .with_status_code(400);
                    let _ = request.respond(response);
                    continue;
                }
                let notifications = fixture.notifications_before(&message);
                match fixture.handle(&message) {
                    Some(reply) if !notifications.is_empty() => {
                        let mut stream = String::new();
                        for frame in notifications.iter().chain(std::iter::once(&reply)) {
                            stream.push_str(&format!("event: message\ndata: {frame}\n\n"));
                        }
                        let event_stream = Header::from_bytes("Content-Type", "text/event-stream")
                            .expect("valid header");
                        request.respond(Response::from_string(stream).with_header(event_stream))
                    }
                    Some(reply) => {
                        // A modern server answers an invalid request with HTTP 400.
                        let status = if fixture.modern
                            && reply.pointer("/error/code") == Some(&json!(INVALID_PARAMS))
                        {
                            400
                        } else {
                            200
                        };
                        let mut response = Response::from_string(reply.to_string())
                            .with_header(json())
                            .with_status_code(status);
                        if message.get("method").and_then(Value::as_str) == Some("initialize") {
                            response.add_header(
                                Header::from_bytes("Mcp-Session-Id", "fixture-session")
                                    .expect("valid header"),
                            );
                        }
                        request.respond(response)
                    }
                    // Notifications are acknowledged without a body.
                    None => request.respond(Response::empty(202)),
                }
            }
            Method::Delete => request.respond(Response::empty(200)),
            _ => request.respond(Response::empty(405)),
        };
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args = Args::parse();
    let content = match load_content(&args.tools) {
        Ok(content) => content,
        Err(message) => {
            eprintln!("fixture-server: {message}");
            return ExitCode::FAILURE;
        }
    };

    if let Some(port) = args.http {
        return serve_http(
            port,
            Fixture::new(content, &args),
            args.hang,
            args.hang_options,
            args.accept_mismatched_method_header,
            args.response_delay_ms.map(std::time::Duration::from_millis),
            Redirects {
                hops: args.redirect_hops,
                status: args.redirect_status,
                to: args.redirect_to.clone(),
            },
        );
    }

    let mut fixture = Fixture::new(content, &args);
    let mut stdout = std::io::stdout().lock();
    if let Some(ms) = args.startup_delay_ms {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    if args.startup_log {
        let startup = json!({
            "jsonrpc": "2.0",
            "method": "notifications/message",
            "params": { "level": "info", "logger": "fixture", "data": "starting up" }
        });
        if writeln!(stdout, "{startup}")
            .and_then(|()| stdout.flush())
            .is_err()
        {
            return ExitCode::FAILURE;
        }
    }
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        // Lets tests check which methods the client sent (the probe must never send `tools/call`).
        if let Some(method) = message.get("method").and_then(Value::as_str) {
            eprintln!("fixture-server: received {method}");
        }
        let notifications = fixture.notifications_before(&message);
        if let Some(reply) = fixture.handle(&message) {
            let mut frames = notifications.iter().chain(std::iter::once(&reply));
            // One JSON document per line, flushed so the client sees it immediately.
            let written = frames
                .try_for_each(|frame| writeln!(stdout, "{frame}"))
                .and_then(|()| stdout.flush());
            if written.is_err() {
                break;
            }
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> Vec<Value> {
        vec![
            json!({ "name": "a", "inputSchema": { "type": "object" } }),
            json!({ "name": "b", "inputSchema": { "type": "object" } }),
        ]
    }

    fn fixture(flags: &[&str]) -> Fixture {
        let mut argv = vec!["fixture-server", "--tools", "unused.json"];
        argv.extend_from_slice(flags);
        let content = Content {
            tools: tools(),
            prompts: None,
            resources: None,
            templates: None,
        };
        Fixture::new(content, &Args::parse_from(argv))
    }

    fn request(id: u64, method: &str, with_meta: bool) -> Value {
        let mut message = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if with_meta {
            message["params"] = json!({ "_meta": {
                META_PROTOCOL_VERSION: "2026-07-28", META_CAPABILITIES: {} } });
        }
        message
    }

    fn names(reply: &Value) -> Vec<&str> {
        reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn legacy_mode_rejects_discover() {
        let reply = fixture(&[])
            .handle(&request(1, "server/discover", false))
            .unwrap();
        assert_eq!(reply["error"]["code"], METHOD_NOT_FOUND);
    }

    #[test]
    fn modern_mode_answers_discover_with_cache_fields() {
        let reply = fixture(&["--modern"])
            .handle(&request(1, "server/discover", true))
            .unwrap();
        assert_eq!(reply["result"]["supportedVersions"][0], "2026-07-28");
        assert_eq!(reply["result"]["resultType"], "complete");
        assert_eq!(reply["result"]["ttlMs"], 0);
        assert_eq!(reply["result"]["cacheScope"], "public");
    }

    #[test]
    fn modern_mode_rejects_requests_without_meta_and_keeps_order() {
        let mut modern = fixture(&["--modern"]);
        let reply = modern.handle(&request(1, "tools/list", false)).unwrap();
        assert_eq!(reply["error"]["code"], INVALID_PARAMS);
        for id in 2..5 {
            let reply = modern.handle(&request(id, "tools/list", true)).unwrap();
            assert_eq!(names(&reply), ["a", "b"]);
        }
    }

    #[test]
    fn sloppy_mode_accepts_missing_meta_drops_ttl_and_flips_order() {
        let mut sloppy = fixture(&["--modern-sloppy", "--resources"]);
        let first = sloppy.handle(&request(1, "tools/list", false)).unwrap();
        assert_eq!(names(&first), ["a", "b"]);
        assert!(first["result"].get("ttlMs").is_none());
        let second = sloppy.handle(&request(2, "tools/list", true)).unwrap();
        assert_eq!(names(&second), ["b", "a"]);
        let read = sloppy.handle(&request(3, "resources/read", true)).unwrap();
        assert_eq!(read["error"]["code"], OLD_RESOURCE_NOT_FOUND);
    }

    #[test]
    fn modern_resource_not_found_is_invalid_params() {
        let mut modern = fixture(&["--modern", "--resources"]);
        let read = modern.handle(&request(1, "resources/read", true)).unwrap();
        assert_eq!(read["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn initialize_echoes_the_requested_version() {
        let message = json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" } });
        let reply = fixture(&[]).handle(&message).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
    }

    #[test]
    fn tools_call_is_rejected_unless_callable() {
        let call = json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": { "name": "a", "arguments": { "q": "x" } } });
        let reply = fixture(&[]).handle(&call).unwrap();
        assert_eq!(reply["error"]["code"], METHOD_NOT_FOUND);
        let reply = fixture(&["--callable"]).handle(&call).unwrap();
        assert_eq!(reply["result"]["structuredContent"], json!({ "ok": true }));
        assert_eq!(reply["result"]["isError"], false);
        let bad = fixture(&["--callable", "--bad-output"])
            .handle(&call)
            .unwrap();
        assert_eq!(bad["result"]["structuredContent"], "not an object");
    }

    #[test]
    fn log_notifications_come_only_before_tools_list_replies_when_asked() {
        let list = request(1, "tools/list", true);
        assert!(
            fixture(&["--modern"])
                .notifications_before(&list)
                .is_empty()
        );
        let loud = fixture(&["--modern", "--emit-log-notifications"]);
        let sent = loud.notifications_before(&list);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["method"], "notifications/message");
        assert!(
            loud.notifications_before(&request(2, "server/discover", true))
                .is_empty()
        );
    }

    #[test]
    fn lists_tools_and_ignores_notifications() {
        let mut legacy = fixture(&[]);
        let list = legacy.handle(&request(3, "tools/list", false)).unwrap();
        assert_eq!(list["result"]["tools"][0]["name"], "a");
        let notification = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(legacy.handle(&notification).is_none());
    }

    fn numbered(count: usize) -> Content {
        let tools = (0..count)
            .map(|n| json!({ "name": format!("t{n}"), "inputSchema": { "type": "object" } }))
            .collect();
        Content {
            tools,
            prompts: Some(vec![json!({ "name": "p" })]),
            resources: None,
            templates: None,
        }
    }

    fn page_of(fixture: &mut Fixture, cursor: Option<&str>) -> Value {
        let mut message = request(1, "tools/list", false);
        if let Some(cursor) = cursor {
            message["params"] = json!({ "cursor": cursor });
        }
        fixture.handle(&message).unwrap()
    }

    #[test]
    fn page_size_serves_pages_with_offset_cursors_until_the_last() {
        let args = Args::parse_from(["fixture-server", "--tools", "x", "--page-size", "2"]);
        let mut fixture = Fixture::new(numbered(5), &args);
        let first = page_of(&mut fixture, None);
        assert_eq!(names(&first), ["t0", "t1"]);
        assert_eq!(first["result"]["nextCursor"], "2");
        let last = page_of(&mut fixture, Some("4"));
        assert_eq!(names(&last), ["t4"]);
        assert!(last["result"].get("nextCursor").is_none());
        let past_the_end = page_of(&mut fixture, Some("99"));
        assert!(names(&past_the_end).is_empty());
    }

    #[test]
    fn endless_and_repeated_cursors_never_end() {
        let endless = Args::parse_from(["fixture-server", "--tools", "x", "--endless-cursor"]);
        let mut fixture = Fixture::new(numbered(3), &endless);
        let reply = page_of(&mut fixture, Some("7"));
        assert_eq!(names(&reply), ["t1"]);
        assert_eq!(reply["result"]["nextCursor"], "8");
        let repeat = Args::parse_from(["fixture-server", "--tools", "x", "--repeat-cursor"]);
        let mut fixture = Fixture::new(numbered(3), &repeat);
        let reply = page_of(&mut fixture, Some("same"));
        assert_eq!(reply["result"]["nextCursor"], "same");
    }

    #[test]
    fn prompts_and_resources_are_advertised_only_when_the_file_has_them() {
        let plain = fixture(&[]);
        assert_eq!(plain.capabilities(), json!({ "tools": {} }));
        let args = Args::parse_from(["fixture-server", "--tools", "x"]);
        let mut with = Fixture::new(numbered(1), &args);
        assert_eq!(with.capabilities(), json!({ "tools": {}, "prompts": {} }));
        let reply = with.handle(&request(1, "prompts/list", false)).unwrap();
        assert_eq!(reply["result"]["prompts"][0]["name"], "p");
        let missing = with.handle(&request(2, "resources/list", false)).unwrap();
        assert_eq!(missing["error"]["code"], METHOD_NOT_FOUND);
    }

    #[test]
    fn fail_list_and_oversize_reply_change_only_the_named_method() {
        let args = Args::parse_from([
            "fixture-server",
            "--tools",
            "x",
            "--fail-list",
            "prompts/list",
            "--oversize-reply",
            "tools/list",
        ]);
        let mut fixture = Fixture::new(numbered(1), &args);
        let failed = fixture.handle(&request(1, "prompts/list", false)).unwrap();
        assert_eq!(failed["error"]["code"], INTERNAL_ERROR);
        let big = page_of(&mut fixture, None);
        assert_eq!(
            big["result"]["padding"].as_str().unwrap().len(),
            OVERSIZE_BYTES
        );
        let ping = fixture.handle(&request(3, "ping", false)).unwrap();
        assert!(ping["result"].get("padding").is_none());
    }

    #[test]
    fn redirects_walk_the_hops_keep_the_query_and_can_leave_the_origin() {
        let hops = Redirects {
            hops: Some(2),
            status: 307,
            to: None,
        };
        assert_eq!(
            hops.location("/hop/0", Some("a=b")).as_deref(),
            Some("/hop/1?a=b")
        );
        assert_eq!(hops.location("/hop/1", None).as_deref(), Some("/hop/2"));
        assert_eq!(hops.location("/hop/2", None), None);
        assert_eq!(hops.location("/mcp", None), None);
        let away = Redirects {
            hops: None,
            status: 308,
            to: Some("http://other/x".into()),
        };
        assert_eq!(
            away.location("/hop/0", Some("q=1")).as_deref(),
            Some("http://other/x?q=1")
        );
        assert_eq!(away.location("/mcp", None), None);
    }
}
