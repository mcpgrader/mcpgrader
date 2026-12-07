//! The only code in the probe that sends `tools/call`.
//!
//! Calls are opt-in: they happen only for the fixtures in `ProbeOptions`, which the
//! CLI fills from the `[server]` of a config file given with `--config`. Every call
//! needs all of:
//!
//! 1. the tool is in `tools/list`, exactly once;
//! 2. the tool has an `inputSchema` that compiles offline, and the fixture arguments
//!    validate against it;
//! 3. two independent gates pass. Let `ro` be `readOnlyHint: true`, `destr` be
//!    `destructiveHint` not `false` (the MCP default is destructive) and `idem` be
//!    `idempotentHint: true`:
//!    - contradiction: `ro` together with `destructiveHint: true` is refused unless
//!      `allow_destructive`;
//!    - destructive gate: pass if `ro`, or not `destr`, or `allow_destructive`;
//!    - side-effect gate: pass if `ro`, or `idem` and not `destr`, or `allow_side_effects`.
//!
//! Annotations are claims the server makes about itself. The gates protect against
//! honest tools that are not annotated read-only; they cannot stop a server that
//! lies. Listing a fixture is the user's real authorization to call that tool.
//!
//! Calls run one at a time, after one warm-up call that is not measured. Each call
//! is bounded by the request timeout and the phase by the deadline the caller
//! passes. A call that times out is cancelled with `notifications/cancelled` and
//! ends that fixture; the deadline ends the whole phase. Calls cut short are never
//! latency samples. The arguments and the text content of results are never stored,
//! printed or logged: they can hold secrets or user data, and no message here
//! repeats an instance path or value.

use std::time::{Duration, Instant};

use mcpgrader_core::{CallResult, clean};
use rmcp::RoleClient;
use rmcp::model::{CallToolRequest, CallToolRequestParams, ClientRequest, ServerResult};
use rmcp::service::{Peer, PeerRequestOptions, ServiceError};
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
/// The reason never repeats an argument value or an instance path.
fn refusal(tools: &[Value], fixture: &CallFixture, opts: &ProbeOptions) -> Option<String> {
    let mut listed = tools
        .iter()
        .filter(|tool| tool.get("name").and_then(Value::as_str) == Some(fixture.tool.as_str()));
    let Some(tool) = listed.next() else {
        return Some("the server does not list this tool".into());
    };
    if listed.next().is_some() {
        return Some("the server lists this tool name more than once".into());
    }

    let Some(schema) = tool.get("inputSchema").filter(|schema| !schema.is_null()) else {
        return Some("the tool has no inputSchema to validate the arguments against".into());
    };
    let Ok(validator) = jsonschema::validator_for(schema) else {
        return Some("the tool's inputSchema cannot be compiled offline".into());
    };
    let args = Value::Object(fixture.args.clone());
    if let Some(error) = validator.iter_errors(&args).next() {
        return Some(format!(
            "the arguments fail the tool's inputSchema at #{} ({})",
            clean(&error.schema_path().to_string()),
            clean(error.kind().keyword())
        ));
    }

    let hint = |name: &str| tool.pointer(&format!("/annotations/{name}"))?.as_bool();
    let read_only = hint("readOnlyHint") == Some(true);
    let destructive_hint = hint("destructiveHint");
    let destructive = destructive_hint != Some(false);
    let idempotent = hint("idempotentHint") == Some(true);

    let mut reasons = Vec::new();
    let mut flags: Vec<&str> = Vec::new();
    if read_only && destructive_hint == Some(true) && !opts.allow_destructive {
        reasons.push("it is annotated both readOnlyHint: true and destructiveHint: true");
        flags.push("--allow-destructive");
    }
    if !(read_only || !destructive || opts.allow_destructive) {
        reasons.push("it may be destructive (destructiveHint is not false)");
        flags.push("--allow-destructive");
    }
    if !(read_only || (idempotent && !destructive) || opts.allow_side_effects) {
        reasons.push(
            "it is not marked safe to repeat (needs readOnlyHint: true, or idempotentHint: true with destructiveHint: false)",
        );
        flags.push("--allow-side-effects");
    }
    flags.dedup();
    if reasons.is_empty() {
        return None;
    }
    Some(format!(
        "{}; pass {} to call it anyway",
        reasons.join("; "),
        flags.join(" and ")
    ))
}

/// Call every fixture that passes [`refusal`]: one warm-up and `calls` measured
/// calls each, until `deadline`.
pub async fn call_fixtures(
    peer: &Peer<RoleClient>,
    tools: &[Value],
    opts: &ProbeOptions,
    deadline: Instant,
) -> CallOutcome {
    let mut outcome = CallOutcome::default();
    for fixture in &opts.fixtures {
        let name = clean(&fixture.tool);
        if Instant::now() >= deadline {
            outcome.notes.push(format!(
                "fixture for {name} and the ones after it were not called: overall timeout reached"
            ));
            break;
        }
        if let Some(reason) = refusal(tools, fixture, opts) {
            eprintln!("mcpgrader: not calling {name}: {reason}");
            outcome
                .notes
                .push(format!("fixture for {name} was not called: {reason}"));
            continue;
        }
        eprintln!(
            "mcpgrader: calling {name} {} times (1 warm-up) with the configured arguments",
            fixture.calls + 1
        );
        let (result, stopped) = call_tool(peer, fixture, opts, deadline, &mut outcome.notes).await;
        outcome.results.push(result);
        if stopped {
            break;
        }
    }
    outcome
}

/// Call one fixture's tool. The flag is true when the whole phase must stop (the
/// deadline or a broken connection). A timeout only ends this fixture.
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
    // The first call is a warm-up (cold start, lazy setup) and is not a sample.
    for attempt in 0..=fixture.calls {
        let warm_up = attempt == 0;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            notes.push(format!("calls to {name} stopped: overall timeout reached"));
            return (result, true);
        }
        let params =
            CallToolRequestParams::new(fixture.tool.clone()).with_arguments(fixture.args.clone());
        let request = ClientRequest::CallToolRequest(CallToolRequest::new(params));
        // On a timeout rmcp sends `notifications/cancelled` for this request id
        // before it returns `ServiceError::Timeout`.
        let options = PeerRequestOptions::with_timeout(opts.request_timeout.min(remaining));
        let started = Instant::now();
        let reply = match peer.send_cancellable_request(request, options).await {
            Ok(handle) => handle.await_response().await,
            Err(error) => Err(error),
        };
        let elapsed = millis(started.elapsed());
        match reply {
            Ok(ServerResult::CallToolResult(reply)) => {
                if warm_up {
                    continue;
                }
                result.durations_ms.push(elapsed);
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
            Ok(_) => {
                notes.push(format!(
                    "calls to {name} stopped: the reply was not a tool result"
                ));
                return (result, false);
            }
            Err(ServiceError::Timeout { .. }) => {
                if Instant::now() >= deadline {
                    notes.push(format!(
                        "a call to {name} was cut short: overall timeout reached"
                    ));
                    return (result, true);
                }
                notes.push(format!(
                    "a call to {name} timed out after {elapsed} ms and was cancelled; its remaining calls were skipped"
                ));
                return (result, false);
            }
            Err(ServiceError::McpError(error)) => {
                if warm_up {
                    continue;
                }
                result.rpc_error_count += 1;
                let code = i64::from(error.code.0);
                if !result.error_codes.contains(&code) {
                    result.error_codes.push(code);
                }
            }
            Err(_) => {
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

    fn good() -> CallFixture {
        fixture("search", json!({ "limit": 1 }))
    }

    fn reason(tool: Value, fixture: &CallFixture, opts: &ProbeOptions) -> Option<String> {
        refusal(&[tool], fixture, opts)
    }

    /// Every combination of the three hints (absent, true, false) and the two flags.
    #[test]
    fn the_refusal_matrix() {
        let states = [None, Some(true), Some(false)];
        for read_only in states {
            for destructive in states {
                for idempotent in states {
                    for allow_destructive in [false, true] {
                        for allow_side_effects in [false, true] {
                            let mut annotations = serde_json::Map::new();
                            for (key, state) in [
                                ("readOnlyHint", read_only),
                                ("destructiveHint", destructive),
                                ("idempotentHint", idempotent),
                            ] {
                                if let Some(value) = state {
                                    annotations.insert(key.into(), json!(value));
                                }
                            }
                            let opts = ProbeOptions {
                                allow_destructive,
                                allow_side_effects,
                                ..ProbeOptions::default()
                            };
                            let message =
                                reason(tool(Value::Object(annotations.clone())), &good(), &opts);

                            let ro = read_only == Some(true);
                            let destr = destructive != Some(false);
                            let idem = idempotent == Some(true);
                            let contradiction_passes =
                                !(ro && destructive == Some(true)) || allow_destructive;
                            let destructive_gate_passes = ro || !destr || allow_destructive;
                            let side_effect_gate_passes =
                                ro || (idem && !destr) || allow_side_effects;
                            let destructive_fails =
                                !contradiction_passes || !destructive_gate_passes;
                            let side_effects_fails = !side_effect_gate_passes;

                            let case = format!(
                                "{annotations:?} allow_destructive={allow_destructive} allow_side_effects={allow_side_effects}: {message:?}"
                            );
                            assert_eq!(
                                message.is_some(),
                                destructive_fails || side_effects_fails,
                                "{case}"
                            );
                            let message = message.unwrap_or_default();
                            assert_eq!(
                                message.contains("--allow-destructive"),
                                destructive_fails,
                                "{case}"
                            );
                            assert_eq!(
                                message.contains("--allow-side-effects"),
                                side_effects_fails,
                                "{case}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_missing_flag_is_named_in_one_message() {
        let message = reason(tool(json!({})), &good(), &ProbeOptions::default()).unwrap();
        assert!(message.contains("--allow-destructive and --allow-side-effects"));
    }

    #[test]
    fn unknown_and_duplicate_tools_are_refused() {
        let opts = ProbeOptions::default();
        let read_only = tool(json!({ "readOnlyHint": true }));
        let missing = fixture("other", json!({}));
        assert!(
            reason(read_only.clone(), &missing, &opts)
                .unwrap()
                .contains("does not list")
        );
        let message = refusal(&[read_only.clone(), read_only], &good(), &opts).unwrap();
        assert!(message.contains("more than once"));
    }

    #[test]
    fn tools_without_a_usable_input_schema_are_refused() {
        let opts = ProbeOptions::default();
        let args = fixture("search", json!({}));
        for schema in [None, Some(json!(null))] {
            let mut bare = json!({ "name": "search", "annotations": { "readOnlyHint": true } });
            if let Some(schema) = schema {
                bare["inputSchema"] = schema;
            }
            assert!(
                reason(bare, &args, &opts)
                    .unwrap()
                    .contains("no inputSchema")
            );
        }
        let broken = json!({
            "name": "search",
            "inputSchema": { "type": "SENTINEL-TYPE" },
            "annotations": { "readOnlyHint": true }
        });
        let message = reason(broken, &args, &opts).unwrap();
        assert!(message.contains("cannot be compiled"));
        assert!(!message.contains("SENTINEL"));
    }

    #[test]
    fn invalid_arguments_are_refused_without_instance_paths_or_values() {
        let read_only = tool(json!({ "readOnlyHint": true }));
        let bad = fixture("search", json!({ "limit": "SENTINEL-SECRET" }));
        let message = reason(read_only.clone(), &bad, &ProbeOptions::default()).unwrap();
        assert!(
            message.contains("inputSchema at #/properties/limit/type (type)"),
            "{message}"
        );
        assert!(!message.contains("SENTINEL"));

        let strict = json!({
            "name": "search",
            "inputSchema": { "type": "object", "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        });
        let extra = fixture("search", json!({ "SENTINEL-KEY": 1 }));
        let message = reason(strict, &extra, &ProbeOptions::default()).unwrap();
        assert!(!message.contains("SENTINEL"), "{message}");
    }
}
