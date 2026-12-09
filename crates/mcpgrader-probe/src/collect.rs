use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::time::{Duration, Instant};

use mcpgrader_core::{
    CallResult, EXCERPT_CHARS, Era, RawProbe, ServerInfo, Snapshot, Target, Timings, excerpt,
    list_failure,
};
use rmcp::ClientServiceExt;
use rmcp::RoleClient;
use rmcp::model::{
    ClientCapabilities, ClientConfig, Implementation, PaginatedRequestParams, ProtocolVersion,
};
use rmcp::service::{ClientLifecycleMode, ServiceError};
use rmcp::transport::IntoTransport;
use serde::Serialize;
use serde_json::Value;
use tracing::debug;

use crate::call::call_fixtures;
use crate::classify::{classify_init, strip_transport_type};
use crate::error::{Failure, ProbeError};
use crate::options::ProbeOptions;
use crate::progress::{Phase, Progress};

/// Safety cap so a server that never stops returning cursors cannot hang us.
const MAX_PAGES: usize = 100;
/// How long to wait for rmcp to wind down the connection.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);

/// Everything gathered from a live connection, before the target and stderr are attached.
pub struct Collected {
    server: ServerInfo,
    era: Era,
    protocol_version: String,
    capabilities: Value,
    tools: Vec<Value>,
    tools_second_list: Option<Vec<Value>>,
    prompts: Vec<Value>,
    resources: Vec<Value>,
    resource_templates: Vec<Value>,
    timings: Timings,
    errors: Vec<String>,
    notes: Vec<String>,
    raw: Option<RawProbe>,
    calls: Vec<CallResult>,
}

impl Collected {
    pub fn add_note(&mut self, note: String) {
        self.notes.push(note);
    }

    pub fn era(&self) -> Era {
        self.era
    }

    /// How long the main probe took to connect, in milliseconds.
    pub fn startup_ms(&self) -> u64 {
        self.timings.startup_ms
    }

    /// Record how the stdio startup was measured: after a warm-up start, or from a cold
    /// package-manager start.
    pub fn set_startup_context(&mut self, warm: bool, includes_package_manager: bool) {
        self.timings.startup_warm = warm;
        self.timings.startup_includes_package_manager = includes_package_manager;
    }

    /// Whether `tools/list` was timed, so a network baseline is worth measuring.
    pub fn has_list_timing(&self) -> bool {
        self.timings.list_samples.is_some()
    }

    pub fn set_list_baseline(&mut self, ms: u64) {
        self.timings.list_baseline_ms = Some(ms);
    }

    pub fn capabilities(&self) -> &Value {
        &self.capabilities
    }

    /// Attach the raw probe results, plus the notes about any raw request that failed.
    pub fn set_raw(&mut self, raw: RawProbe, notes: Vec<String>) {
        self.raw = Some(raw);
        self.notes.extend(notes);
    }

    /// Apply `scrub` to every recorded error and note, and to every string in the raw probes.
    pub fn scrub(&mut self, scrub: impl Fn(&str) -> String) {
        for text in self.errors.iter_mut().chain(self.notes.iter_mut()) {
            *text = scrub(text);
        }
        if let Some(raw) = &self.raw
            && let Ok(mut value) = serde_json::to_value(raw)
        {
            scrub_strings(&mut value, &scrub);
            self.raw = serde_json::from_value(value).ok();
        }
    }

    pub fn into_snapshot(self, target: Target, stderr_tail: String) -> Snapshot {
        Snapshot {
            mcpgrader_version: env!("CARGO_PKG_VERSION").to_string(),
            target,
            server: self.server,
            era: self.era,
            protocol_version: self.protocol_version,
            capabilities: self.capabilities,
            tools: self.tools,
            tools_second_list: self.tools_second_list,
            prompts: self.prompts,
            resources: self.resources,
            resource_templates: self.resource_templates,
            timings: self.timings,
            stderr_tail,
            errors: self.errors,
            notes: self.notes,
            raw: self.raw,
            calls: self.calls,
        }
    }
}

fn scrub_strings(value: &mut Value, scrub: &impl Fn(&str) -> String) {
    match value {
        Value::String(text) => *text = scrub(text),
        Value::Array(items) => items.iter_mut().for_each(|item| scrub_strings(item, scrub)),
        Value::Object(map) => map.values_mut().for_each(|item| scrub_strings(item, scrub)),
        _ => {}
    }
}

/// Connect over `transport`, detect the era, and list everything the server offers.
/// `started` is when the server was spawned (or the request sent), for the startup timing.
/// `tools/list` is timed up to `list_samples` times (reusing the session) and the median kept.
pub async fn collect<T, E, A>(
    transport: T,
    opts: &ProbeOptions,
    started: Instant,
    list_samples: usize,
) -> Result<Collected, ProbeError>
where
    T: IntoTransport<RoleClient, E, A>,
    E: std::error::Error + Send + Sync + 'static,
{
    let client = ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("mcpgrader", env!("CARGO_PKG_VERSION")),
    );
    // Auto sends `server/discover` first (the 2026-07-28 lifecycle) and falls
    // back to a legacy `initialize` if the server rejects it or stays silent.
    let lifecycle = ClientLifecycleMode::Auto {
        preferred_versions: vec![ProtocolVersion::V_2026_07_28],
        legacy_version: Some(ProtocolVersion::LATEST_WITH_INITIALIZE),
    };

    // rmcp turns the transport (stdio pipes or an HTTP client) into a JSON-RPC stream.
    let connecting = client.serve_with_lifecycle(transport, lifecycle);
    let connect_timeout = opts.connect_timeout_or_default();
    let mut service = tokio::time::timeout(connect_timeout, connecting)
        .await
        .map_err(|_| ProbeError::ConnectTimeout(connect_timeout))?
        .map_err(|error| ProbeError::Connect(classify_init(&error)))?;
    let startup_ms = millis(started.elapsed());

    let info = service.peer().peer_info().ok_or_else(|| {
        ProbeError::Connect(Failure::other("server sent no handshake information"))
    })?;
    // Once `initialize` is gone from a protocol version, only the discover path can reach it.
    let era = if info.protocol_version.has_initialize() {
        Era::Legacy
    } else {
        Era::Modern
    };
    debug!(?era, version = %info.protocol_version, startup_ms, "connected");

    let mut run = ListRun::new(opts);
    let server = match &info.server_info {
        Some(server) => ServerInfo {
            name: server.name.clone(),
            version: server.version.clone(),
            title: server.title.clone(),
        },
        None => {
            run.errors
                .push("server did not report its name and version".into());
            ServerInfo {
                name: String::new(),
                version: String::new(),
                title: None,
            }
        }
    };
    let capabilities = serde_json::to_value(&info.capabilities).unwrap_or(Value::Null);

    let peer = service.peer();
    let mut tools = Vec::new();
    let mut tools_second_list = None;
    let mut prompts = Vec::new();
    let mut resources = Vec::new();
    let mut resource_templates = Vec::new();

    let list_tools = |cursor: Option<String>| async move {
        let page = peer.list_tools(page_params(cursor)).await;
        let page = page.map_err(|e| describe_service_error(&e))?;
        Ok((to_values(&page.tools)?, page.next_cursor))
    };

    // Only list what the server advertises.
    let mut tools_samples = Vec::new();
    if info.capabilities.tools.is_some() {
        tools = run.list("tools/list", list_tools).await;
        if !run.failed_methods.contains("tools/list") {
            tools_samples.push(run.list_ms["tools/list"]);
        }
    }
    // A second full pass, to spot servers whose tool definitions change between
    // calls. Only tried when the first pass fully succeeded, and only kept when
    // the second does too; otherwise a note (not an error) says why it is missing.
    if info.capabilities.tools.is_some() && !run.failed_methods.contains("tools/list") {
        let pass = Instant::now();
        tools_second_list = run.relist("tools/list", list_tools).await;
        if tools_second_list.is_some() && list_samples > 1 {
            tools_samples.push(millis(pass.elapsed()));
        }
        // More timing passes, never kept: only the first two are compared.
        while tools_samples.len() < list_samples && tools_second_list.is_some() {
            let pass = Instant::now();
            if run.walk("tools/list", list_tools).await.1.is_some() {
                break;
            }
            tools_samples.push(millis(pass.elapsed()));
        }
    }
    let list_sample_count = tools_samples.len();
    if let Some(median) = median(&mut tools_samples) {
        run.list_ms.insert("tools/list".to_string(), median);
    }
    if info.capabilities.prompts.is_some() || info.capabilities.resources.is_some() {
        Progress::report(&opts.progress, Phase::ListingPromptsAndResources);
    }
    if info.capabilities.prompts.is_some() {
        prompts = run
            .list("prompts/list", |cursor| async move {
                let page = peer.list_prompts(page_params(cursor)).await;
                let page = page.map_err(|e| describe_service_error(&e))?;
                Ok((to_values(&page.prompts)?, page.next_cursor))
            })
            .await;
    }
    // Resource templates are part of the `resources` capability.
    if info.capabilities.resources.is_some() {
        resources = run
            .list("resources/list", |cursor| async move {
                let page = peer.list_resources(page_params(cursor)).await;
                let page = page.map_err(|e| describe_service_error(&e))?;
                Ok((to_values(&page.resources)?, page.next_cursor))
            })
            .await;
        resource_templates = run
            .list("resources/templates/list", |cursor| async move {
                let page = peer.list_resource_templates(page_params(cursor)).await;
                let page = page.map_err(|e| describe_service_error(&e))?;
                Ok((to_values(&page.resource_templates)?, page.next_cursor))
            })
            .await;
    }

    // The one place that may send `tools/call`, and only for configured fixtures. The
    // deadline leaves a second of the total budget for closing the connection.
    let mut calls = Vec::new();
    if !opts.fixtures.is_empty() {
        let deadline = started + opts.total_timeout.saturating_sub(Duration::from_secs(1));
        let outcome = call_fixtures(peer, &tools, opts, deadline).await;
        calls = outcome.results;
        run.notes.extend(outcome.notes);
    }

    let protocol_version = info.protocol_version.to_string();
    // Cancels the service, which closes the child's stdin or the HTTP session.
    let _ = service.close_with_timeout(CLOSE_TIMEOUT).await;

    Ok(Collected {
        server,
        era,
        protocol_version,
        capabilities,
        tools,
        tools_second_list,
        prompts,
        resources,
        resource_templates,
        timings: Timings {
            startup_ms,
            list_ms: run.list_ms,
            list_samples: u32::try_from(list_sample_count)
                .ok()
                .filter(|&count| count > 0),
            ..Timings::default()
        },
        errors: run.errors,
        notes: run.notes,
        raw: None,
        calls,
    })
}

/// Accumulates timings, errors and notes while listing.
struct ListRun<'a> {
    opts: &'a ProbeOptions,
    list_ms: BTreeMap<String, u64>,
    /// Failures that make the report incomplete.
    errors: Vec<String>,
    /// Remarks that do not, such as a skipped second pass.
    notes: Vec<String>,
    /// List methods whose first pass failed, so a second pass is not attempted.
    failed_methods: BTreeSet<String>,
}

impl<'a> ListRun<'a> {
    fn new(opts: &'a ProbeOptions) -> Self {
        Self {
            opts,
            list_ms: BTreeMap::new(),
            errors: Vec::new(),
            notes: Vec::new(),
            failed_methods: BTreeSet::new(),
        }
    }

    /// Walk every page of one list method, following `nextCursor`.
    ///
    /// `fetch` gets the cursor (None for the first page) and returns the page's
    /// items plus the next cursor. Failures are recorded in `errors` and the
    /// items gathered so far are returned.
    async fn list<F, Fut>(&mut self, method: &str, fetch: F) -> Vec<Value>
    where
        F: FnMut(Option<String>) -> Fut,
        Fut: Future<Output = Result<(Vec<Value>, Option<String>), String>>,
    {
        let started = Instant::now();
        let (items, failure) = self.walk(method, fetch).await;
        if let Some(message) = failure {
            self.errors.push(list_failure(method, &message));
            self.failed_methods.insert(method.to_string());
        }
        self.list_ms
            .insert(method.to_string(), millis(started.elapsed()));
        items
    }

    /// A second pass over a list method that already ran once. Returns the
    /// items only when every page succeeded; otherwise records a note (not an
    /// error: the first pass already succeeded) and returns `None`.
    async fn relist<F, Fut>(&mut self, method: &str, fetch: F) -> Option<Vec<Value>>
    where
        F: FnMut(Option<String>) -> Fut,
        Fut: Future<Output = Result<(Vec<Value>, Option<String>), String>>,
    {
        match self.walk(method, fetch).await {
            (items, None) => Some(items),
            (_, Some(message)) => {
                self.notes
                    .push(format!("second {method} pass skipped: {message}"));
                None
            }
        }
    }

    /// Fetch pages until there is no cursor. Returns what was gathered and, if
    /// the walk stopped early, why.
    async fn walk<F, Fut>(&self, method: &str, mut fetch: F) -> (Vec<Value>, Option<String>)
    where
        F: FnMut(Option<String>) -> Fut,
        Fut: Future<Output = Result<(Vec<Value>, Option<String>), String>>,
    {
        let mut items = Vec::new();
        let mut cursor = None;
        let mut pages = 0;
        // Only the first walk reports, so the count never falls back on a timing or second pass.
        let tools = method == "tools/list" && !self.list_ms.contains_key(method);
        if tools {
            Progress::report(&self.opts.progress, Phase::ListingTools { count: 0 });
        }
        loop {
            pages += 1;
            if pages > MAX_PAGES {
                return (items, Some(format!("more than {MAX_PAGES} pages")));
            }
            match tokio::time::timeout(self.opts.request_timeout, fetch(cursor.take())).await {
                Err(_) => {
                    let timeout = self.opts.request_timeout;
                    return (
                        items,
                        Some(format!("timed out after {}", whole_seconds(timeout))),
                    );
                }
                Ok(Err(message)) => return (items, Some(message)),
                Ok(Ok((page, next))) => {
                    items.extend(page);
                    if tools {
                        Progress::report(
                            &self.opts.progress,
                            Phase::ListingTools { count: items.len() },
                        );
                    }
                    match next {
                        Some(next) => cursor = Some(next),
                        None => return (items, None),
                    }
                }
            }
        }
    }
}

fn page_params(cursor: Option<String>) -> Option<PaginatedRequestParams> {
    Some(PaginatedRequestParams::default().with_cursor(cursor))
}

/// Convert rmcp's typed items to raw JSON values.
fn to_values<T: Serialize>(items: &[T]) -> Result<Vec<Value>, String> {
    items
        .iter()
        .map(|item| serde_json::to_value(item).map_err(|e| e.to_string()))
        .collect()
}

/// Middle value (the mean of the two middle values for an even count). Sorts `values`.
pub fn median(values: &mut [u64]) -> Option<u64> {
    values.sort_unstable();
    let mid = values.len() / 2;
    match values.len() {
        0 => None,
        n if n % 2 == 1 => Some(values[mid]),
        _ => Some((values[mid - 1] + values[mid]) / 2),
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// A list request's failure as one short line: no transport type paths, no
/// control characters, and nothing past about 200 characters of server text.
fn describe_service_error(error: &ServiceError) -> String {
    excerpt(&strip_transport_type(&error.to_string()), EXCERPT_CHARS)
}

fn whole_seconds(duration: Duration) -> String {
    format!("{}s", duration.as_secs().max(1))
}

#[cfg(test)]
mod tests {
    use rmcp::model::{ErrorData, Tool, ToolAnnotations};
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn only_the_first_tools_walk_reports_progress() {
        use std::sync::{Arc, Mutex};
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let opts = ProbeOptions {
            progress: Some(Progress::new(move |phase| sink.lock().unwrap().push(phase))),
            ..ProbeOptions::default()
        };
        let mut run = ListRun::new(&opts);
        let pages = |cursor: Option<String>| async move {
            Ok(match cursor.as_deref() {
                None => (vec![json!(1), json!(2)], Some("next".to_string())),
                _ => (vec![json!(3)], None),
            })
        };
        run.list("tools/list", pages).await;
        run.relist("tools/list", pages).await;
        run.walk("tools/list", pages).await;
        let counts: Vec<usize> = seen
            .lock()
            .unwrap()
            .iter()
            .filter_map(|phase| match phase {
                Phase::ListingTools { count } => Some(*count),
                _ => None,
            })
            .collect();
        assert_eq!(counts, [0, 2, 3]);
    }

    #[test]
    fn list_errors_are_one_short_clean_line() {
        let message = format!("<html>\r\n{}\u{1b}]0;x\u{7}", "<p>no</p>\n".repeat(20_000));
        let error = ServiceError::McpError(ErrorData::internal_error(message, None));
        let text = describe_service_error(&error);
        assert!(text.chars().count() <= EXCERPT_CHARS, "{}", text.len());
        assert!(!text.contains(['\n', '\r', '\u{1b}']), "{text:?}");
        assert!(text.starts_with("Mcp error"), "{text}");
    }

    /// Pins the hash of a full rmcp `Tool` as the probe serializes it. If rmcp
    /// changes how a `Tool` serializes this fails: bump `HASH_INPUT` in
    /// `mcpgrader-checks` (lockfiles made earlier no longer match) and re-pin.
    #[test]
    fn hash_of_a_full_rmcp_tool_is_pinned() {
        let schema = json!({
            "type": "object",
            "properties": { "query": { "type": "string", "description": "Text to search for." } },
            "required": ["query"]
        });
        let output = json!({ "type": "object", "properties": { "titles": { "type": "array" } } });
        let tool = Tool::new(
            "search_issues",
            "Searches the issue tracker and returns a list of titles.",
            schema.as_object().unwrap().clone(),
        )
        .with_title("Search issues")
        .with_raw_output_schema(std::sync::Arc::new(output.as_object().unwrap().clone()))
        .with_annotations(ToolAnnotations::with_title("Search").read_only(true));

        let values = to_values(&[tool]).unwrap();
        assert_eq!(
            mcpgrader_checks::tool_hash(&values[0]),
            "sha256:055b5a6dbd198fac70727b0219ebbe156c8cb5aae2916dc6b18955aaf06b4292"
        );
    }
}
