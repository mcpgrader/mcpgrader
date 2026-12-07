//! The only code in the probe that sends `tools/call`.
//!
//! Calls are opt-in: they happen only for the fixtures in `ProbeOptions`, which the
//! CLI fills from a config file given with `--config`. Every call needs all of:
//!
//! 1. the tool is in `tools/list`;
//! 2. the fixture arguments validate against the tool's `inputSchema` (offline);
//! 3. the tool is not annotated `destructiveHint: true`, unless `allow_destructive`;
//! 4. the tool is annotated `readOnlyHint: true` or `idempotentHint: true`, unless
//!    `allow_unannotated` (a tool with no safety hint at all, or only other hints).
//!
//! Calls run one at a time. Each is bounded by the request timeout and the phase by
//! the deadline the caller passes. The arguments and the text content of results are
//! never stored, printed or logged: they can hold secrets or user data.

use std::time::{Duration, Instant};

use mcpgrader_core::{CallResult, clean};
use rmcp::RoleClient;
use rmcp::model::CallToolRequestParams;
use rmcp::service::{Peer, ServiceError};
use serde_json::Value;

use crate::options::{CallFixture, ProbeOptions};

/// `structuredContent` larger than this (serialized) is dropped, not cut, so it stays valid JSON.
const MAX_STRUCTURED_BYTES: usize = 64 * 1024;

/// What the fixture phase produced.
#[derive(Default)]
pub struct CallOutcome {
    pub results: Vec<CallResult>,
    pub notes: Vec<String>,
}

/// Why `fixture` must not be called against `tools`, or `None` when it may be.
/// The reason never repeats an argument value.
fn refusal(tools: &[Value], fixture: &CallFixture, opts: &ProbeOptions) -> Option<String> {
    let Some(tool) = tools
        .iter()
        .find(|tool| tool.get("name").and_then(Value::as_str) == Some(fixture.tool.as_str()))
    else {
        return Some("the server does not list this tool".into());
    };
    let hint = |name: &str| tool.pointer(&format!("/annotations/{name}"))?.as_bool();

    if let Some(schema) = tool.get("inputSchema") {
        match jsonschema::validator_for(schema) {
            Ok(validator) => {
                let args = Value::Object(fixture.args.clone());
                if let Some(error) = validator.iter_errors(&args).next() {
                    let path = error.instance_path().to_string();
                    let at = if path.is_empty() { "/" } else { &path };
                    return Some(format!(
                        "the arguments do not match the tool's inputSchema (at {at})"
                    ));
                }
            }
            Err(_) => return Some("the tool's inputSchema cannot be compiled offline".into()),
        }
    }
    if hint("destructiveHint") == Some(true) && !opts.allow_destructive {
        return Some(
            "the tool is annotated destructiveHint: true (see --allow-destructive)".into(),
        );
    }
    let marked_safe = hint("readOnlyHint") == Some(true) || hint("idempotentHint") == Some(true);
    if !marked_safe && !opts.allow_unannotated {
        return Some(
            "the tool is not annotated readOnlyHint: true or idempotentHint: true (see --allow-unannotated)"
                .into(),
        );
    }
    None
}

/// Call every fixture that passes [`refusal`], `calls` times each, until `deadline`.
pub async fn call_fixtures(
    peer: &Peer<RoleClient>,
    tools: &[Value],
    opts: &ProbeOptions,
    deadline: Instant,
) -> CallOutcome {
    let mut outcome = CallOutcome::default();
    for fixture in &opts.fixtures {
        let name = clean(&fixture.tool);
        if let Some(reason) = refusal(tools, fixture, opts) {
            eprintln!("mcpgrader: not calling {name}: {reason}");
            outcome
                .notes
                .push(format!("fixture for {name} was not called: {reason}"));
            continue;
        }
        eprintln!(
            "mcpgrader: calling {name} {} times with the configured arguments",
            fixture.calls
        );
        let (result, stopped) = call_tool(peer, fixture, opts, deadline, &mut outcome.notes).await;
        outcome.results.push(result);
        if stopped {
            break;
        }
    }
    outcome
}

/// Call one fixture's tool. The flag is true when the phase must stop (deadline or a broken connection).
async fn call_tool(
    peer: &Peer<RoleClient>,
    fixture: &CallFixture,
    opts: &ProbeOptions,
    deadline: Instant,
    notes: &mut Vec<String>,
) -> (CallResult, bool) {
    let name = clean(&fixture.tool);
    let mut result = CallResult {
        tool: fixture.tool.clone(),
        ..CallResult::default()
    };
    for _ in 0..fixture.calls {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            notes.push(format!("calls to {name} stopped: overall timeout reached"));
            return (result, true);
        }
        let params =
            CallToolRequestParams::new(fixture.tool.clone()).with_arguments(fixture.args.clone());
        let started = Instant::now();
        let reply =
            tokio::time::timeout(opts.request_timeout.min(remaining), peer.call_tool(params)).await;
        result.durations_ms.push(millis(started.elapsed()));
        match reply {
            Err(_) => notes.push(format!("a call to {name} timed out")),
            Ok(Ok(reply)) => {
                if reply.is_error == Some(true) {
                    result.is_error_count += 1;
                }
                if let Some(content) = reply.structured_content
                    && result.structured_content.is_none()
                    && !result.structured_content_truncated
                {
                    let size = serde_json::to_vec(&content).map_or(usize::MAX, |bytes| bytes.len());
                    if size > MAX_STRUCTURED_BYTES {
                        result.structured_content_truncated = true;
                    } else {
                        result.structured_content = Some(content);
                    }
                }
            }
            Ok(Err(ServiceError::McpError(error))) => {
                let code = i64::from(error.code.0);
                if !result.error_codes.contains(&code) {
                    result.error_codes.push(code);
                }
            }
            Ok(Err(_)) => {
                notes.push(format!("calls to {name} stopped: the connection failed"));
                return (result, true);
            }
        }
    }
    (result, false)
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn fixture(tool: &str, args: Value) -> CallFixture {
        CallFixture {
            tool: tool.into(),
            args: args.as_object().unwrap().clone(),
            calls: 3,
        }
    }

    fn tool(annotations: Value) -> Value {
        json!({
            "name": "search",
            "inputSchema": {
                "type": "object",
                "properties": { "limit": { "type": "integer" } },
                "required": ["limit"]
            },
            "annotations": annotations
        })
    }

    fn reason(tool: Value, fixture: &CallFixture, opts: &ProbeOptions) -> Option<String> {
        refusal(&[tool], fixture, opts)
    }

    #[test]
    fn read_only_and_idempotent_tools_are_allowed() {
        let ok = fixture("search", json!({ "limit": 1 }));
        let opts = ProbeOptions::default();
        assert!(reason(tool(json!({ "readOnlyHint": true })), &ok, &opts).is_none());
        assert!(reason(tool(json!({ "idempotentHint": true })), &ok, &opts).is_none());
    }

    #[test]
    fn destructive_tools_need_the_flag() {
        let ok = fixture("search", json!({ "limit": 1 }));
        let destructive = tool(json!({ "readOnlyHint": true, "destructiveHint": true }));
        let mut opts = ProbeOptions::default();
        assert!(
            reason(destructive.clone(), &ok, &opts)
                .unwrap()
                .contains("destructiveHint")
        );
        opts.allow_destructive = true;
        assert!(reason(destructive, &ok, &opts).is_none());
    }

    #[test]
    fn unannotated_tools_need_the_flag() {
        let ok = fixture("search", json!({ "limit": 1 }));
        let mut opts = ProbeOptions::default();
        for annotations in [json!(null), json!({}), json!({ "destructiveHint": false })] {
            let tool = tool(annotations);
            assert!(
                reason(tool.clone(), &ok, &opts)
                    .unwrap()
                    .contains("--allow-unannotated")
            );
            opts.allow_unannotated = true;
            assert!(reason(tool, &ok, &opts).is_none());
            opts.allow_unannotated = false;
        }
    }

    #[test]
    fn unknown_tools_are_refused() {
        let missing = fixture("other", json!({}));
        let opts = ProbeOptions::default();
        assert!(
            reason(tool(json!({ "readOnlyHint": true })), &missing, &opts)
                .unwrap()
                .contains("does not list")
        );
    }

    #[test]
    fn invalid_arguments_are_refused_without_echoing_them() {
        let bad = fixture("search", json!({ "limit": "SENTINEL-SECRET" }));
        let message = reason(
            tool(json!({ "readOnlyHint": true })),
            &bad,
            &ProbeOptions::default(),
        )
        .unwrap();
        assert!(message.contains("inputSchema") && message.contains("/limit"));
        assert!(!message.contains("SENTINEL"));
    }
}
