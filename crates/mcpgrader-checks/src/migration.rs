//! Migration checks (MIG rules): is this server ready for MCP 2026-07-28?
//!
//! Most of them read the raw JSON-RPC probes in `Snapshot::raw`, so a snapshot
//! taken without them (`--no-raw`, or by an older mcpgrader) skips those rules.
//!
//! The "error*" rules are errors only for a server that claims 2026-07-28. For a
//! legacy server every MIG finding is `info`, and the grade ignores them: they
//! only feed the migration readiness line (see [`readiness`]).

use std::collections::BTreeMap;

use mcpgrader_core::{Category, Era, Finding, RawProbe, RawReply, Severity, Snapshot, clean};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::Rule;
use crate::view::{ToolView, pointer_escape, tools};

/// Bump when a MIG rule's logic or severity changes.
pub const MIGRATION_RULES_VERSION: &str = "v3";

/// The protocol version the MIG rules measure readiness for.
pub const MIGRATION_TARGET: &str = "2026-07-28";

const SPEC_URL: &str = "https://modelcontextprotocol.io/specification/2026-07-28/basic";
const TRANSPORT_URL: &str =
    "https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http";
const TOOLS_URL: &str = "https://modelcontextprotocol.io/specification/2026-07-28/server/tools";
const LOGGING_URL: &str =
    "https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/logging";

/// The schema keyword that mirrors a tool parameter into an `Mcp-Param-{name}` header.
pub const HEADER_KEYWORD: &str = "x-mcp-header";

/// Error codes the spec defines in the reserved `-32020..-32099` range.
const DEFINED_CODES: [i64; 3] = [-32020, -32021, -32022];
/// The pre-2026-07-28 resource-not-found code, now reserved.
const RESERVED_CODE: i64 = -32002;

pub const MIG001: Rule = Rule {
    id: "MIG001",
    help_uri: Some(SPEC_URL),
    category: Category::Migration,
    severity: Severity::Error,
    description: "Server must implement `server/discover`",
    run: discover_missing,
};

pub const MIG002: Rule = Rule {
    id: "MIG002",
    help_uri: Some(SPEC_URL),
    category: Category::Migration,
    severity: Severity::Error,
    description: "Server must not need the `initialize` handshake",
    run: needs_initialize,
};

pub const MIG003: Rule = Rule {
    id: "MIG003",
    help_uri: Some(SPEC_URL),
    category: Category::Migration,
    severity: Severity::Error,
    description: "A request without the required `_meta` keys must be rejected with -32602",
    run: meta_not_enforced,
};

pub const MIG004: Rule = Rule {
    id: "MIG004",
    help_uri: Some(SPEC_URL),
    category: Category::Migration,
    severity: Severity::Error,
    description: "Cacheable results must carry `ttlMs` and `cacheScope`",
    run: cache_fields,
};

pub const MIG005: Rule = Rule {
    id: "MIG005",
    help_uri: Some(SPEC_URL),
    category: Category::Migration,
    severity: Severity::Warn,
    description: "`tools/list` should return tools in a deterministic order",
    run: unstable_order,
};

pub const MIG007: Rule = Rule {
    id: "MIG007",
    help_uri: Some(SPEC_URL),
    category: Category::Migration,
    severity: Severity::Error,
    description: "Server must not emit retired or undefined error codes",
    run: old_error_codes,
};

pub const MIG008: Rule = Rule {
    id: "MIG008",
    help_uri: Some(SPEC_URL),
    category: Category::Migration,
    severity: Severity::Warn,
    description: "Results should carry `resultType` (`complete` or `input_required`)",
    run: result_type,
};

pub const MIG009: Rule = Rule {
    id: "MIG009",
    help_uri: Some(SPEC_URL),
    category: Category::Migration,
    severity: Severity::Info,
    description: "Server advertises a deprecated feature (logging)",
    run: deprecated_features,
};

pub const MIG011: Rule = Rule {
    id: "MIG011",
    help_uri: Some(SPEC_URL),
    category: Category::Migration,
    severity: Severity::Warn,
    description: "Tasks must be advertised under `capabilities.extensions`",
    run: tasks_outside_extension,
};

pub const MIG012: Rule = Rule {
    id: "MIG012",
    help_uri: Some(TRANSPORT_URL),
    category: Category::Migration,
    severity: Severity::Error,
    description: "HTTP: a request with a missing or mismatched `Mcp-Method` header must be rejected with 400 and -32020",
    run: method_header_not_enforced,
};

pub const MIG013: Rule = Rule {
    id: "MIG013",
    help_uri: Some(TOOLS_URL),
    category: Category::Migration,
    severity: Severity::Warn,
    description: "`x-mcp-header` annotations must follow the tools page rules",
    run: bad_header_annotations,
};

pub const MIG014: Rule = Rule {
    id: "MIG014",
    help_uri: Some(LOGGING_URL),
    category: Category::Migration,
    severity: Severity::Warn,
    description: "`notifications/message` must not be sent for a request without `io.modelcontextprotocol/logLevel`",
    run: unrequested_log_messages,
};

/// Whether the server claims 2026-07-28. Dual servers do, so they are held to it.
fn is_modern(snapshot: &Snapshot) -> bool {
    snapshot.era != Era::Legacy
}

/// A finding for `rule`. The severity is `severity` for a modern server and
/// `info` for a legacy one.
fn finding(rule: &Rule, snapshot: &Snapshot, severity: Severity, message: String) -> Finding {
    let mut finding = rule.finding(message).with_spec_url(SPEC_URL);
    finding.severity = if is_modern(snapshot) {
        severity
    } else {
        Severity::Info
    };
    finding
}

/// Cut server text short for use in a message.
fn excerpt(text: &str) -> String {
    let short: String = text.chars().take(40).collect();
    if short.chars().count() < text.chars().count() {
        format!("{short}...")
    } else {
        short
    }
}

/// The raw probes, if the snapshot has them and the server is modern.
fn modern_raw(snapshot: &Snapshot) -> Option<&RawProbe> {
    snapshot.raw.as_ref().filter(|_| is_modern(snapshot))
}

/// Why a modern server's raw `server/discover` did not work, if it did not.
fn discover_problem(raw: &RawProbe) -> Option<&'static str> {
    let Some(reply) = raw.discover.as_ref() else {
        return Some("`server/discover` got no reply (it failed or timed out)");
    };
    if reply.error_code() == Some(-32601) {
        return Some("`server/discover` was rejected as method not found");
    }
    let no_body = reply.result.is_none() && reply.error.is_none();
    if no_body
        && reply
            .http_status
            .is_some_and(|status| (400..500).contains(&status))
    {
        return Some("`server/discover` got an HTTP 4xx with no JSON-RPC reply");
    }
    None
}

fn discover_missing(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let message = if snapshot.era == Era::Legacy {
        "No working `server/discover` (method not found or not answered)".to_string()
    } else {
        match snapshot.raw.as_ref().and_then(discover_problem) {
            Some(problem) => problem.to_string(),
            None => return Vec::new(),
        }
    };
    vec![
        finding(rule, snapshot, Severity::Error, message)
            .with_fix("Implement `server/discover`, which 2026-07-28 requires of every server"),
    ]
}

fn needs_initialize(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    if snapshot.era != Era::Legacy {
        return Vec::new();
    }
    vec![
        finding(
            rule,
            snapshot,
            Severity::Error,
            "Server needs the `initialize` handshake, which 2026-07-28 removes".into(),
        )
        .with_fix(
            "Answer requests statelessly: read the protocol version and client capabilities from each request's `_meta`",
        ),
    ]
}

fn meta_not_enforced(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    // A dual server also speaks the legacy lifecycle, so it may rightly accept a
    // request without `_meta`: the reply does not show a modern violation.
    if snapshot.era == Era::Dual {
        return Vec::new();
    }
    let Some(reply) = modern_raw(snapshot).and_then(|raw| raw.no_meta.as_ref()) else {
        return Vec::new();
    };
    let message = if reply.result.is_some() {
        "A `tools/list` without the required `_meta` keys was accepted".to_string()
    } else {
        match reply.error_code() {
            Some(-32602) | None => return Vec::new(),
            Some(code) => format!(
                "A `tools/list` without the required `_meta` keys was rejected with {code}, not -32602"
            ),
        }
    };
    vec![
        finding(rule, snapshot, Severity::Error, message).with_fix(
            "Reject requests missing `io.modelcontextprotocol/protocolVersion` or `io.modelcontextprotocol/clientCapabilities` with -32602 (HTTP 400)",
        ),
    ]
}

fn method_header_not_enforced(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let Some(raw) = modern_raw(snapshot) else {
        return Vec::new();
    };
    let accepted = |reply: &Option<RawReply>| reply.as_ref().is_some_and(|r| r.result.is_some());
    let mut findings = Vec::new();
    for (reply, what) in [
        (
            &raw.method_header_mismatch,
            "A `tools/list` whose `Mcp-Method` header named another method",
        ),
        (
            &raw.method_header_missing,
            "A `tools/list` without an `Mcp-Method` header",
        ),
    ] {
        if accepted(reply) {
            findings.push(
                finding(
                    rule,
                    snapshot,
                    Severity::Error,
                    format!("{what} was accepted. Servers must reject it with HTTP 400 and -32020 (HeaderMismatch)"),
                )
                .with_fix("Compare the `Mcp-Method` header with the method in the body before handling a request, and reject a missing or different value with HTTP 400 and JSON-RPC error -32020"),
            );
        }
    }
    findings
}

/// Whether `c` is an RFC 9110 `tchar`.
fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)
}

/// Quote server text in a message, cut short and with control characters made visible.
fn quote(text: &str) -> String {
    clean(&excerpt(text))
}

/// Where `x-mcp-header` appears in a schema. `reachable` is true when every step
/// from the root is a `properties` key, which is the only place the spec allows it.
struct HeaderSite {
    pointer: String,
    reachable: bool,
}

/// Collect every `x-mcp-header` keyword in `schema`. Keywords that hold plain data
/// (`default`, `const`, `enum`, `examples`) are not searched.
fn header_sites(schema: &Value, pointer: &str, reachable: bool, out: &mut Vec<HeaderSite>) {
    match schema {
        Value::Object(map) => {
            if map.contains_key(HEADER_KEYWORD) {
                out.push(HeaderSite {
                    pointer: pointer.to_string(),
                    reachable,
                });
            }
            for (key, value) in map {
                if matches!(key.as_str(), "default" | "const" | "enum" | "examples") {
                    continue;
                }
                let at = format!("{pointer}/{}", pointer_escape(key));
                match (key.as_str(), value) {
                    ("properties", Value::Object(properties)) => {
                        for (name, property) in properties {
                            let at = format!("{at}/{}", pointer_escape(name));
                            header_sites(property, &at, reachable, out);
                        }
                    }
                    _ => header_sites(value, &at, false, out),
                }
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                header_sites(item, &format!("{pointer}/{index}"), false, out);
            }
        }
        _ => {}
    }
}

/// The types in a property's `type` that a header cannot carry. Only integer,
/// string and boolean are allowed, and `null` next to them is harmless.
fn disallowed_types(property: &Value) -> Vec<String> {
    let kinds: Vec<&Value> = match property.get("type") {
        Some(Value::Array(kinds)) => kinds.iter().collect(),
        Some(kind) => vec![kind],
        None => Vec::new(),
    };
    let multiple = kinds.len() > 1;
    kinds
        .into_iter()
        .filter_map(Value::as_str)
        .filter(|kind| !matches!(*kind, "integer" | "string" | "boolean"))
        .filter(|kind| !(multiple && *kind == "null"))
        .map(str::to_string)
        .collect()
}

/// What breaks the tools-page rules for one `x-mcp-header` value.
fn header_value_problems(value: &Value) -> Vec<String> {
    let Some(name) = value.as_str() else {
        return vec!["the value is not a string".to_string()];
    };
    let mut problems = Vec::new();
    if name.is_empty() {
        problems.push("the value is empty".to_string());
    } else if name.chars().any(char::is_control) {
        problems.push("the value contains control characters".to_string());
    } else if !name.chars().all(is_token_char) {
        problems.push(format!(
            "`{}` is not an RFC 9110 token (letters, digits and !#$%&'*+-.^_`|~ only)",
            quote(name)
        ));
    }
    problems
}

/// Only direct properties of the schema root are checked for value, type and
/// uniqueness. A header on a nested object property is accepted as reachable but
/// otherwise left alone. Anywhere that is not a `properties` chain is flagged.
fn bad_header_annotations(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let mut findings = Vec::new();
    for tool in tools(snapshot) {
        let Some(schema) = tool.value.get("inputSchema") else {
            continue;
        };
        let mut sites = Vec::new();
        header_sites(
            schema,
            &format!("/tools/{}/inputSchema", tool.index),
            true,
            &mut sites,
        );
        if sites.is_empty() {
            continue;
        }

        let annotated: Vec<(&String, &Value, &Value)> = tool
            .properties()
            .into_iter()
            .flatten()
            .filter_map(|(key, property)| Some((key, property, property.get(HEADER_KEYWORD)?)))
            .collect();
        let mut by_name: BTreeMap<String, Vec<&String>> = BTreeMap::new();
        for (key, _, value) in &annotated {
            if let Some(name) = value.as_str() {
                by_name
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .push(key);
            }
        }

        for (key, property, value) in &annotated {
            let mut problems = header_value_problems(value);
            let kinds = disallowed_types(property);
            if !kinds.is_empty() {
                problems.push(format!(
                    "the type is `{}`, and only integer, string and boolean are allowed",
                    quote(&kinds.join(", "))
                ));
            }
            if let Some(name) = value.as_str()
                && by_name
                    .get(&name.to_ascii_lowercase())
                    .is_some_and(|keys| keys.len() > 1)
            {
                problems.push(
                    "another parameter uses the same name (header names are case-insensitive)"
                        .to_string(),
                );
            }
            if !problems.is_empty() {
                findings.push(header_finding(
                    rule,
                    snapshot,
                    &tool,
                    key,
                    &problems.join("; "),
                ));
            }
        }

        for site in sites.iter().filter(|site| !site.reachable) {
            findings.push(
                finding(
                    rule,
                    snapshot,
                    Severity::Warn,
                    format!(
                        "`{HEADER_KEYWORD}` at {} is not statically reachable from the schema root",
                        clean(&site.pointer)
                    ),
                )
                .with_fix("Only put `x-mcp-header` on properties reached through `properties` keys alone, never through `items`, `oneOf`, `anyOf`, `allOf`, `not`, `if`/`then`/`else` or `$ref`")
                .with_tool(tool.display_name())
                .with_pointer(site.pointer.clone()),
            );
        }
    }
    findings
}

fn header_finding(
    rule: &Rule,
    snapshot: &Snapshot,
    tool: &ToolView<'_>,
    key: &str,
    problems: &str,
) -> Finding {
    finding(
        rule,
        snapshot,
        Severity::Warn,
        format!("Parameter `{}`: {problems}", quote(key)),
    )
    .with_fix("Give `x-mcp-header` a unique, non-empty RFC 9110 token on an integer, string or boolean parameter. HTTP clients drop a tool whose annotation breaks these rules")
    .with_tool(tool.display_name())
    .with_pointer(tool.pointer(&format!(
        "/inputSchema/properties/{}/{HEADER_KEYWORD}",
        pointer_escape(key)
    )))
}

fn unrequested_log_messages(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let Some(raw) = modern_raw(snapshot) else {
        return Vec::new();
    };
    if raw.notifications_message == 0 {
        return Vec::new();
    }
    vec![
        finding(
            rule,
            snapshot,
            Severity::Warn,
            format!(
                "Server sent {} `notifications/message` while handling requests without `io.modelcontextprotocol/logLevel`",
                raw.notifications_message
            ),
        )
        .with_fix("Send `notifications/message` only for a request whose `_meta` has `io.modelcontextprotocol/logLevel`, at or above that level, on that request's own response stream"),
    ]
}

/// What is wrong with `ttlMs` and `cacheScope` in a complete result, if anything.
fn cache_problem(result: &Value) -> Option<&'static str> {
    // An `input_required` result is not cached.
    if result.get("resultType").and_then(Value::as_str) == Some("input_required") {
        return None;
    }
    let ttl_ok = result
        .get("ttlMs")
        .is_some_and(|ttl| ttl.is_u64() || ttl.as_i64().is_some_and(|n| n >= 0));
    let scope_ok = matches!(
        result.get("cacheScope").and_then(Value::as_str),
        Some("public" | "private")
    );
    match (ttl_ok, scope_ok) {
        (true, true) => None,
        (false, true) => Some("`ttlMs` (an integer of at least 0)"),
        (true, false) => Some("`cacheScope` (`public` or `private`)"),
        (false, false) => Some("`ttlMs` and `cacheScope`"),
    }
}

/// The modern results the raw probes captured, with the method that produced each.
/// Only the first `tools/list`: the others would repeat the same finding.
fn raw_results(raw: &RawProbe) -> Vec<(&'static str, &Value)> {
    let discover = raw
        .discover
        .as_ref()
        .and_then(|reply| reply.result.as_ref())
        .map(|result| ("server/discover", result));
    let tools = raw
        .tools_lists
        .first()
        .map(|list| ("tools/list", &list.fields));
    discover.into_iter().chain(tools).collect()
}

fn cache_fields(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let Some(raw) = modern_raw(snapshot) else {
        return Vec::new();
    };
    raw_results(raw)
        .into_iter()
        .filter_map(|(method, result)| {
            let problem = cache_problem(result)?;
            Some(
                finding(
                    rule,
                    snapshot,
                    Severity::Error,
                    format!("`{method}` result lacks a valid {problem}"),
                )
                .with_fix("Add `ttlMs` (integer, 0 or more) and `cacheScope` (`public` or `private`) to every cacheable result"),
            )
        })
        .collect()
}

fn unstable_order(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let Some(raw) = &snapshot.raw else {
        return Vec::new();
    };
    let Some((first, rest)) = raw.tools_lists.split_first() else {
        return Vec::new();
    };
    let sorted = |names: &[String]| {
        let mut sorted = names.to_vec();
        sorted.sort();
        sorted
    };
    let reordered = rest
        .iter()
        .any(|list| list.names != first.names && sorted(&list.names) == sorted(&first.names));
    if !reordered {
        return Vec::new();
    }
    vec![
        finding(
            rule,
            snapshot,
            Severity::Warn,
            format!(
                "`tools/list` returned the same {} tools in a different order across {} calls",
                first.names.len(),
                raw.tools_lists.len()
            ),
        )
        .with_fix("Return tools in a stable order, for example sorted by name"),
    ]
}

fn old_error_codes(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let Some(raw) = &snapshot.raw else {
        return Vec::new();
    };
    raw.error_codes
        .iter()
        .filter_map(|&code| {
            let (message, fix) = if code == RESERVED_CODE {
                (
                    format!("Error code {code} is reserved and must not be emitted"),
                    "Report a missing resource with -32602",
                )
            } else if (-32099..=-32020).contains(&code) && !DEFINED_CODES.contains(&code) {
                (
                    format!("Error code {code} is in the reserved -32020..-32099 range but the spec does not define it"),
                    "Do not emit codes the spec does not define in -32020..-32099",
                )
            } else {
                return None;
            };
            Some(finding(rule, snapshot, Severity::Error, message).with_fix(fix))
        })
        .collect()
}

fn result_type(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let Some(raw) = modern_raw(snapshot) else {
        return Vec::new();
    };
    raw_results(raw)
        .into_iter()
        .filter_map(|(method, result)| match result.get("resultType") {
            None => Some(
                finding(
                    rule,
                    snapshot,
                    Severity::Warn,
                    format!("`{method}` result has no `resultType`"),
                )
                .with_fix("Set `resultType` to `complete` (or `input_required`) on every result"),
            ),
            Some(Value::String(kind)) if kind == "complete" || kind == "input_required" => None,
            Some(other) => {
                let shown = other
                    .as_str()
                    .map_or_else(|| other.to_string(), str::to_string);
                Some(
                    finding(
                        rule,
                        snapshot,
                        Severity::Error,
                        format!(
                            "`{method}` result has an unknown `resultType`: {}",
                            excerpt(&shown)
                        ),
                    )
                    .with_fix("Use `complete` or `input_required`"),
                )
            }
        })
        .collect()
}

fn capabilities(snapshot: &Snapshot) -> Option<&Map<String, Value>> {
    snapshot.capabilities.as_object()
}

fn has_capability(snapshot: &Snapshot, name: &str) -> bool {
    capabilities(snapshot).is_some_and(|caps| caps.get(name).is_some_and(|value| !value.is_null()))
}

fn deprecated_features(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    if !has_capability(snapshot, "logging") {
        return Vec::new();
    }
    vec![
        finding(
            rule,
            snapshot,
            Severity::Info,
            "Server advertises `logging`, which is deprecated in 2026-07-28 but not removed".into(),
        )
        .with_fix(
            "Plan to move off protocol logging eventually; write logs to stderr or your own telemetry",
        ),
    ]
}

const TASKS_EXTENSION: &str = "io.modelcontextprotocol/tasks";

fn has_tasks_extension(snapshot: &Snapshot) -> bool {
    capabilities(snapshot)
        .and_then(|caps| caps.get("extensions")?.get(TASKS_EXTENSION))
        .is_some()
}

fn tasks_outside_extension(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    if !has_capability(snapshot, "tasks") {
        return Vec::new();
    }
    vec![
        finding(
            rule,
            snapshot,
            Severity::Warn,
            "Server advertises a top-level `tasks` capability. Tasks moved to an extension".into(),
        )
        .with_fix(
            "Advertise tasks under `capabilities.extensions[\"io.modelcontextprotocol/tasks\"]`",
        ),
    ]
}

/// How ready a server is for 2026-07-28: rules passed out of rules that could be checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Readiness {
    pub target: String,
    pub passed: u32,
    pub total: u32,
    pub era: Era,
}

/// Whether `rule` had evidence to be judged for this snapshot.
fn applicable(rule: &Rule, snapshot: &Snapshot) -> bool {
    let modern = is_modern(snapshot);
    let raw = snapshot.raw.as_ref();
    match rule.id {
        "MIG001" | "MIG002" => true,
        "MIG003" => {
            modern
                && snapshot.era != Era::Dual
                && raw
                    .and_then(|raw| raw.no_meta.as_ref())
                    .is_some_and(|reply| reply.result.is_some() || reply.error.is_some())
        }
        "MIG004" | "MIG008" => modern && raw.is_some_and(|raw| !raw_results(raw).is_empty()),
        "MIG005" => raw.is_some_and(|raw| raw.tools_lists.len() > 1),
        "MIG007" => raw.is_some_and(|raw| {
            !raw.error_codes.is_empty()
                || raw.discover.is_some()
                || !raw.tools_lists.is_empty()
                || raw.no_meta.is_some()
                || raw.resource_read_error.is_some()
        }),
        "MIG009" => has_capability(snapshot, "logging"),
        "MIG011" => has_capability(snapshot, "tasks") || has_tasks_extension(snapshot),
        "MIG012" => {
            modern
                && raw.is_some_and(|raw| {
                    raw.method_header_mismatch.is_some() || raw.method_header_missing.is_some()
                })
        }
        "MIG013" => tools(snapshot).any(|tool| {
            let mut sites = Vec::new();
            if let Some(schema) = tool.value.get("inputSchema") {
                header_sites(schema, "", true, &mut sites);
            }
            !sites.is_empty()
        }),
        "MIG014" => {
            modern && raw.is_some_and(|raw| raw.discover.is_some() || !raw.tools_lists.is_empty())
        }
        _ => false,
    }
}

/// Count the MIG rules that passed and that could be checked, given the
/// `findings` already produced for `snapshot`. Rules in `disabled` are left out.
pub fn readiness(snapshot: &Snapshot, findings: &[Finding], disabled: &[String]) -> Readiness {
    let mut passed = 0;
    let mut total = 0;
    for rule in RULES {
        let off = disabled.iter().any(|id| id.eq_ignore_ascii_case(rule.id));
        if off || !applicable(rule, snapshot) {
            continue;
        }
        total += 1;
        if !findings.iter().any(|finding| finding.id == rule.id) {
            passed += 1;
        }
    }
    Readiness {
        target: MIGRATION_TARGET.to_string(),
        passed,
        total,
        era: snapshot.era,
    }
}

/// Every MIG rule, in report order.
static RULES: &[&Rule] = &[
    &MIG001, &MIG002, &MIG003, &MIG004, &MIG005, &MIG007, &MIG008, &MIG009, &MIG011, &MIG012,
    &MIG013, &MIG014,
];

#[cfg(test)]
mod tests {
    use mcpgrader_core::{RawReply, RawToolsList};
    use serde_json::json;

    use super::*;
    use crate::testutil::snapshot_with_tools;

    fn modern() -> Snapshot {
        let mut snapshot = snapshot_with_tools(vec![]);
        snapshot.era = Era::Modern;
        snapshot.protocol_version = MIGRATION_TARGET.into();
        snapshot.capabilities = json!({ "tools": {} });
        snapshot
    }

    fn ok_fields() -> Value {
        json!({ "resultType": "complete", "ttlMs": 0, "cacheScope": "public" })
    }

    fn list(names: &[&str], fields: Value) -> RawToolsList {
        RawToolsList {
            names: names.iter().map(ToString::to_string).collect(),
            fields,
        }
    }

    fn error_reply(code: i64) -> RawReply {
        RawReply {
            error: Some(json!({ "code": code, "message": "m" })),
            ..RawReply::default()
        }
    }

    /// A modern snapshot that passes every rule.
    fn good() -> Snapshot {
        let mut snapshot = modern();
        snapshot.raw = Some(RawProbe {
            discover: Some(RawReply {
                result: Some(ok_fields()),
                ..RawReply::default()
            }),
            tools_lists: vec![
                list(&["a", "b"], ok_fields()),
                list(&["a", "b"], ok_fields()),
                list(&["a", "b"], ok_fields()),
            ],
            no_meta: Some(error_reply(-32602)),
            method_header_mismatch: None,
            method_header_missing: None,
            notifications_message: 0,
            resource_read_error: None,
            error_codes: vec![-32602],
        });
        snapshot
    }

    fn tool_with_properties(properties: Value) -> Value {
        json!({ "name": "t", "inputSchema": { "type": "object", "properties": properties } })
    }

    fn header_findings(properties: Value) -> Vec<Finding> {
        let mut snapshot = good();
        snapshot.tools = vec![tool_with_properties(properties)];
        run(&MIG013, &snapshot)
    }

    fn run(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
        (rule.run)(rule, snapshot)
    }

    fn all(snapshot: &Snapshot) -> Vec<Finding> {
        RULES.iter().flat_map(|rule| run(rule, snapshot)).collect()
    }

    #[test]
    fn a_good_modern_server_passes_everything() {
        let snapshot = good();
        assert!(all(&snapshot).is_empty());
        let ready = readiness(&snapshot, &[], &[]);
        // Logging and tasks are not advertised, so MIG009 and MIG011 do not count.
        // MIG014 has evidence from the raw requests, MIG012 and MIG013 do not.
        assert_eq!((ready.passed, ready.total), (8, 8));
    }

    #[test]
    fn mig001_and_mig002_flag_legacy_as_info() {
        let snapshot = snapshot_with_tools(vec![]);
        for rule in [&MIG001, &MIG002] {
            let findings = run(rule, &snapshot);
            assert_eq!(findings.len(), 1);
            assert_eq!(findings[0].severity, Severity::Info);
            assert_eq!(findings[0].category, Category::Migration);
        }
    }

    #[test]
    fn mig001_flags_a_modern_server_whose_raw_discover_was_rejected() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().discover = Some(error_reply(-32601));
        let findings = run(&MIG001, &snapshot);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, Severity::Error);
        assert!(run(&MIG002, &snapshot).is_empty());
        assert!(run(&MIG001, &good()).is_empty());
    }

    #[test]
    fn mig001_flags_a_modern_server_whose_raw_discover_got_no_usable_reply() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().discover = None;
        let missing = run(&MIG001, &snapshot);
        assert_eq!(missing.len(), 1);
        assert!(missing[0].message.contains("no reply"));

        snapshot.raw.as_mut().unwrap().discover = Some(RawReply {
            http_status: Some(404),
            ..RawReply::default()
        });
        let http = run(&MIG001, &snapshot);
        assert_eq!(http.len(), 1);
        assert!(http[0].message.contains("HTTP 4xx"));

        // Another JSON-RPC error is not "missing", and without raw there is no evidence.
        snapshot.raw.as_mut().unwrap().discover = Some(error_reply(-32602));
        assert!(run(&MIG001, &snapshot).is_empty());
        snapshot.raw = None;
        assert!(run(&MIG001, &snapshot).is_empty());
    }

    #[test]
    fn mig003_flags_accepted_or_wrongly_rejected_requests_without_meta() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().no_meta = Some(RawReply {
            result: Some(json!({})),
            ..RawReply::default()
        });
        let accepted = run(&MIG003, &snapshot);
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].severity, Severity::Error);

        snapshot.raw.as_mut().unwrap().no_meta = Some(error_reply(-32600));
        let wrong = run(&MIG003, &snapshot);
        assert!(wrong[0].message.contains("-32600"));

        assert!(run(&MIG003, &good()).is_empty());
        // A bare HTTP 400 with no JSON-RPC error says nothing about the code.
        snapshot.raw.as_mut().unwrap().no_meta = Some(RawReply {
            http_status: Some(400),
            ..RawReply::default()
        });
        assert!(run(&MIG003, &snapshot).is_empty());
    }

    #[test]
    fn mig003_skips_dual_servers() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().no_meta = Some(RawReply {
            result: Some(json!({})),
            ..RawReply::default()
        });
        assert_eq!(run(&MIG003, &snapshot).len(), 1);
        snapshot.era = Era::Dual;
        assert!(run(&MIG003, &snapshot).is_empty());
        assert!(!applicable(&MIG003, &snapshot));
    }

    #[test]
    fn mig003_skips_legacy_servers_and_snapshots_without_raw() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().no_meta = Some(RawReply {
            result: Some(json!({})),
            ..RawReply::default()
        });
        snapshot.era = Era::Legacy;
        assert!(run(&MIG003, &snapshot).is_empty());
        snapshot.era = Era::Modern;
        snapshot.raw = None;
        assert!(run(&MIG003, &snapshot).is_empty());
    }

    #[test]
    fn mig004_flags_missing_or_invalid_cache_fields() {
        let mut snapshot = good();
        let raw = snapshot.raw.as_mut().unwrap();
        raw.discover.as_mut().unwrap().result =
            Some(json!({ "resultType": "complete", "cacheScope": "public" }));
        raw.tools_lists[0].fields =
            json!({ "resultType": "complete", "ttlMs": -1, "cacheScope": "shared" });
        let findings = run(&MIG004, &snapshot);
        assert_eq!(findings.len(), 2);
        assert!(findings[0].message.contains("server/discover"));
        assert!(findings[0].message.contains("`ttlMs`"));
        assert!(findings[1].message.contains("`ttlMs` and `cacheScope`"));
        assert!(findings.iter().all(|f| f.severity == Severity::Error));
    }

    #[test]
    fn mig004_accepts_input_required_and_skips_legacy() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().tools_lists[0].fields =
            json!({ "resultType": "input_required" });
        assert!(run(&MIG004, &snapshot).is_empty());
        snapshot.raw.as_mut().unwrap().tools_lists[0].fields = json!({});
        assert_eq!(run(&MIG004, &snapshot).len(), 1);
        snapshot.era = Era::Legacy;
        assert!(run(&MIG004, &snapshot).is_empty());
    }

    #[test]
    fn mig005_flags_the_same_tools_in_a_different_order() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().tools_lists[1] = list(&["b", "a"], ok_fields());
        let findings = run(&MIG005, &snapshot);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, Severity::Warn);
        assert!(run(&MIG005, &good()).is_empty());
    }

    #[test]
    fn mig005_ignores_a_changing_tool_set() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().tools_lists[1] = list(&["a", "c"], ok_fields());
        assert!(run(&MIG005, &snapshot).is_empty());
    }

    #[test]
    fn mig007_flags_the_reserved_code_and_undefined_codes_in_the_range() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().error_codes = vec![
            -32602, -32002, -32001, -32042, -32050, -32021, -32601, -32100,
        ];
        let findings = run(&MIG007, &snapshot);
        let messages: Vec<&str> = findings.iter().map(|f| f.message.as_str()).collect();
        // -32001 is a common SDK code outside the reserved range.
        assert_eq!(findings.len(), 3, "{messages:?}");
        assert!(messages[0].starts_with("Error code -32002 is reserved"));
        assert!(messages[1].contains("-32042"));
        assert!(messages[2].contains("-32050"));
        assert!(findings.iter().all(|f| f.severity == Severity::Error));
    }

    #[test]
    fn mig007_is_info_for_legacy_and_skips_without_raw() {
        let mut snapshot = snapshot_with_tools(vec![]);
        snapshot.raw = Some(RawProbe {
            error_codes: vec![-32002],
            ..RawProbe::default()
        });
        let findings = run(&MIG007, &snapshot);
        assert_eq!(findings[0].severity, Severity::Info);
        snapshot.raw = None;
        assert!(run(&MIG007, &snapshot).is_empty());
    }

    #[test]
    fn mig008_warns_when_absent_and_errors_when_unknown() {
        let mut snapshot = good();
        let raw = snapshot.raw.as_mut().unwrap();
        raw.discover.as_mut().unwrap().result = Some(json!({ "ttlMs": 0, "cacheScope": "public" }));
        raw.tools_lists[0].fields =
            json!({ "resultType": "partial", "ttlMs": 0, "cacheScope": "public" });
        let findings = run(&MIG008, &snapshot);
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].severity, Severity::Warn);
        assert_eq!(findings[1].severity, Severity::Error);
        assert!(findings[1].message.contains("partial"));
        assert!(run(&MIG008, &good()).is_empty());
    }

    #[test]
    fn mig009_flags_logging_only() {
        let mut snapshot = good();
        assert!(run(&MIG009, &snapshot).is_empty());
        snapshot.capabilities = json!({ "tools": {}, "logging": {} });
        let findings = run(&MIG009, &snapshot);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, Severity::Info);
        assert!(findings[0].message.contains("not removed"));
        snapshot.era = Era::Legacy;
        assert_eq!(run(&MIG009, &snapshot)[0].severity, Severity::Info);
    }

    #[test]
    fn mig011_flags_a_top_level_tasks_capability() {
        let mut snapshot = good();
        snapshot.capabilities = json!({
            "extensions": { "io.modelcontextprotocol/tasks": {} }
        });
        assert!(run(&MIG011, &snapshot).is_empty());
        snapshot.capabilities = json!({ "tasks": { "list": {} } });
        let findings = run(&MIG011, &snapshot);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, Severity::Warn);
    }

    fn accepted() -> Option<RawReply> {
        Some(RawReply {
            result: Some(json!({})),
            http_status: Some(200),
            ..RawReply::default()
        })
    }

    fn rejected() -> Option<RawReply> {
        Some(RawReply {
            error: Some(json!({ "code": -32020, "message": "m" })),
            http_status: Some(400),
            ..RawReply::default()
        })
    }

    #[test]
    fn mig012_flags_an_accepted_mismatch_and_an_accepted_missing_header() {
        let mut snapshot = good();
        let raw = snapshot.raw.as_mut().unwrap();
        raw.method_header_mismatch = accepted();
        raw.method_header_missing = accepted();
        let findings = run(&MIG012, &snapshot);
        assert_eq!(findings.len(), 2);
        assert!(findings[0].message.contains("named another method"));
        assert!(findings[1].message.contains("without an `Mcp-Method`"));
        assert!(findings.iter().all(|f| f.severity == Severity::Error));
        assert!(applicable(&MIG012, &snapshot));

        let raw = snapshot.raw.as_mut().unwrap();
        raw.method_header_mismatch = rejected();
        assert_eq!(run(&MIG012, &snapshot).len(), 1);
    }

    #[test]
    fn mig012_passes_rejections_and_skips_stdio_legacy_and_missing_evidence() {
        let mut snapshot = good();
        assert!(run(&MIG012, &snapshot).is_empty());
        assert!(!applicable(&MIG012, &snapshot));

        let raw = snapshot.raw.as_mut().unwrap();
        raw.method_header_mismatch = rejected();
        raw.method_header_missing = rejected();
        assert!(run(&MIG012, &snapshot).is_empty());
        assert!(applicable(&MIG012, &snapshot));

        let raw = snapshot.raw.as_mut().unwrap();
        raw.method_header_mismatch = accepted();
        snapshot.era = Era::Legacy;
        let findings = run(&MIG012, &snapshot);
        assert!(findings.is_empty());
        assert!(!applicable(&MIG012, &snapshot));
    }

    #[test]
    fn mig013_passes_valid_annotations() {
        let findings = header_findings(json!({
            "region": { "type": "string", "x-mcp-header": "Region" },
            "count": { "type": "integer", "x-mcp-header": "Count" },
            "dry_run": { "type": "boolean", "x-mcp-header": "X.Dry-Run_1" },
            "plain": { "type": "number" },
        }));
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn mig013_flags_bad_values() {
        for value in [
            json!(""),
            json!("Has Space"),
            json!("a:b"),
            json!("tab\there"),
            json!(7),
        ] {
            let findings = header_findings(json!({
                "p": { "type": "string", "x-mcp-header": value }
            }));
            assert_eq!(findings.len(), 1, "{value}");
            assert_eq!(findings[0].severity, Severity::Warn);
            assert_eq!(findings[0].tool.as_deref(), Some("t"));
        }
        let crlf = header_findings(json!({ "p": { "type": "string", "x-mcp-header": "A\r\nB" } }));
        assert!(crlf[0].message.contains("control characters"));
        assert!(!crlf[0].message.contains('\r'));
    }

    #[test]
    fn mig013_flags_types_other_than_integer_string_boolean() {
        for kind in [
            json!("number"),
            json!("object"),
            json!("array"),
            json!(["string", "number"]),
        ] {
            let findings = header_findings(json!({
                "p": { "type": kind, "x-mcp-header": "P" }
            }));
            assert_eq!(findings.len(), 1, "{kind}");
            assert!(
                findings[0]
                    .message
                    .contains("only integer, string and boolean")
            );
        }
        let nullable = header_findings(json!({
            "p": { "type": ["string", "null"], "x-mcp-header": "P" }
        }));
        assert!(nullable.is_empty());
    }

    #[test]
    fn mig013_flags_names_that_repeat_case_insensitively() {
        let findings = header_findings(json!({
            "a": { "type": "string", "x-mcp-header": "Region" },
            "b": { "type": "string", "x-mcp-header": "region" },
            "c": { "type": "string", "x-mcp-header": "Other" },
        }));
        assert_eq!(findings.len(), 2);
        assert!(findings.iter().all(|f| f.message.contains("same name")));
    }

    #[test]
    fn mig013_flags_annotations_that_are_not_statically_reachable() {
        let findings = header_findings(json!({
            "list": { "type": "array", "items": { "type": "string", "x-mcp-header": "Item" } },
            "either": { "oneOf": [{ "type": "string", "x-mcp-header": "Either" }] },
            "nested": { "type": "object", "properties": {
                "inner": { "type": "string", "x-mcp-header": "Inner" } } },
            "defaulted": { "type": "string", "default": { "x-mcp-header": "Data" } },
        }));
        // The nested property is reachable and its other rules are out of scope.
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(
            findings
                .iter()
                .all(|f| f.message.contains("not statically reachable"))
        );
        let pointers: Vec<&str> = findings
            .iter()
            .filter_map(|f| f.json_pointer.as_deref())
            .collect();
        assert!(
            pointers
                .iter()
                .any(|p| p.ends_with("/properties/list/items"))
        );
        assert!(
            pointers
                .iter()
                .any(|p| p.ends_with("/properties/either/oneOf/0"))
        );
    }

    #[test]
    fn mig013_ignores_tools_without_annotations_and_is_info_for_legacy() {
        assert!(header_findings(json!({ "p": { "type": "number" } })).is_empty());
        let mut snapshot = good();
        assert!(!applicable(&MIG013, &snapshot));
        snapshot.tools = vec![tool_with_properties(
            json!({ "p": { "type": "number", "x-mcp-header": "P" } }),
        )];
        assert!(applicable(&MIG013, &snapshot));
        snapshot.era = Era::Legacy;
        assert_eq!(run(&MIG013, &snapshot)[0].severity, Severity::Info);
    }

    #[test]
    fn mig014_flags_log_notifications_sent_without_a_log_level() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().notifications_message = 3;
        let findings = run(&MIG014, &snapshot);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, Severity::Warn);
        assert!(findings[0].message.contains('3'));
        assert!(run(&MIG014, &good()).is_empty());
        assert!(applicable(&MIG014, &good()));
    }

    #[test]
    fn mig014_skips_legacy_servers_and_snapshots_without_raw() {
        let mut snapshot = good();
        snapshot.raw.as_mut().unwrap().notifications_message = 1;
        snapshot.era = Era::Legacy;
        assert!(run(&MIG014, &snapshot).is_empty());
        assert!(!applicable(&MIG014, &snapshot));
        snapshot.era = Era::Modern;
        snapshot.raw = None;
        assert!(run(&MIG014, &snapshot).is_empty());
    }

    #[test]
    fn readiness_counts_only_rules_that_had_evidence() {
        // Legacy without raw or capabilities: only MIG001 and MIG002 are judged.
        let snapshot = snapshot_with_tools(vec![]);
        let findings = all(&snapshot);
        let ready = readiness(&snapshot, &findings, &[]);
        assert_eq!((ready.passed, ready.total), (0, 2));
        assert_eq!(ready.era, Era::Legacy);
        assert_eq!(ready.target, "2026-07-28");
        let ready = readiness(&snapshot, &findings, &["mig001".into()]);
        assert_eq!((ready.passed, ready.total), (0, 1));
    }

    #[test]
    fn readiness_counts_mig009_mig011_and_mig007_only_with_their_evidence() {
        let mut snapshot = good();
        let ready = readiness(&snapshot, &[], &[]);
        assert_eq!(ready.total, 8);

        snapshot.capabilities = json!({ "tools": {}, "logging": {} });
        let findings = all(&snapshot);
        let ready = readiness(&snapshot, &findings, &[]);
        assert_eq!((ready.passed, ready.total), (8, 9));

        snapshot.capabilities = json!({ "extensions": { TASKS_EXTENSION: {} } });
        let ready = readiness(&snapshot, &all(&snapshot), &[]);
        assert_eq!((ready.passed, ready.total), (9, 9));

        snapshot.raw = Some(RawProbe::default());
        assert!(!applicable(&MIG007, &snapshot));
        snapshot.raw.as_mut().unwrap().error_codes.push(-32601);
        assert!(applicable(&MIG007, &snapshot));
    }
}
