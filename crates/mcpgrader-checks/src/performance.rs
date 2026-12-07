//! Performance checks: PERF001 and PERF002 from the timings the probe recorded,
//! PERF003 and PERF006 from the opt-in tool-call fixtures, PERF004 and PERF005
//! from the size of the `tools/list` payload.

use mcpgrader_core::{Category, Finding, LIST_BASELINE_CAP_MS, Severity, Snapshot};

use crate::Rule;
use crate::metrics::{byte_split, tools_list_metrics};

/// Printed in every report. Bump it when a PERF threshold or the Performance score bands change.
pub const PERF_RULES_VERSION: &str = "v5";

/// PERF004 describes the token band of the tool list: nothing up to `TOKENS_NOTE`
/// `o200k_base` tokens, an info note up to `TOKENS_WARN`, a warning up to
/// `TOKENS_ERROR` and an error above. The Performance score takes the band's points
/// (see grading.rs), not this finding.
const TOKENS_NOTE: usize = 1_500;
const TOKENS_WARN: usize = 5_000;
const TOKENS_ERROR: usize = 20_000;
/// PERF004 names this many of the most expensive tools.
const TOP_TOOLS: usize = 5;
/// PERF005 only reports a tool list larger than this many bytes.
const PAYLOAD_NOTE_BYTES: usize = 20 * 1024;

/// PERF001: startup slower than this warns, slower than the error limit fails.
const STARTUP_WARN_MS: u64 = 2_000;
const STARTUP_ERROR_MS: u64 = 10_000;
/// PERF002: a `tools/list` slower than this warns, after the network round trip is subtracted.
const LIST_WARN_MS: u64 = 500;
/// PERF003: a tool whose p95 call duration is over this warns.
const CALL_P95_WARN_MS: u64 = 1_000;
/// PERF003 needs at least this many samples, or a p95 says nothing.
const CALL_MIN_SAMPLES: usize = 10;

pub const PERF001: Rule = Rule {
    id: "PERF001",
    help_uri: None,
    category: Category::Performance,
    severity: Severity::Warn,
    description: "Server takes over 2 s (warn) or 10 s (error) to answer its first request",
    run: startup,
};

pub const PERF002: Rule = Rule {
    id: "PERF002",
    help_uri: None,
    category: Category::Performance,
    severity: Severity::Warn,
    description: "tools/list takes over 500 ms beyond the network round trip",
    run: list_latency,
};

pub const PERF003: Rule = Rule {
    id: "PERF003",
    help_uri: None,
    category: Category::Performance,
    severity: Severity::Warn,
    description: "Tool call p95 latency is over 1 s (only with opt-in call fixtures)",
    run: call_latency,
};

pub const PERF004: Rule = Rule {
    id: "PERF004",
    help_uri: None,
    category: Category::Performance,
    severity: Severity::Info,
    description: "tools/list costs over 1,500 tokens (info), 5,000 (warn) or 20,000 (error) in o200k_base",
    run: list_tokens,
};

pub const PERF005: Rule = Rule {
    id: "PERF005",
    help_uri: None,
    category: Category::Performance,
    severity: Severity::Info,
    description: "tools/list payload is over 20 KB: shows the description and schema share",
    run: list_payload,
};

pub const PERF006: Rule = Rule {
    id: "PERF006",
    help_uri: None,
    category: Category::Performance,
    severity: Severity::Info,
    description: "Every fixture call to a tool failed (isError or a JSON-RPC error): the fixture arguments are probably wrong",
    run: fixture_errors,
};

fn startup(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let ms = snapshot.timings.startup_ms;
    if ms <= STARTUP_WARN_MS {
        return Vec::new();
    }
    let note = if snapshot.timings.startup_includes_package_manager {
        " (includes package-manager time)"
    } else {
        ""
    };
    let mut finding = rule
        .finding(format!(
            "Server took {ms} ms to start answering requests{note}"
        ))
        .with_fix("Do slow setup lazily, after the first response, so clients can connect quickly.")
        .with_pointer("/timings/startupMs");
    if ms > STARTUP_ERROR_MS {
        finding.severity = Severity::Error;
    }
    vec![finding]
}

fn list_latency(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let timings = &snapshot.timings;
    let Some(&measured) = timings.list_ms.get("tools/list") else {
        return Vec::new();
    };
    let baseline = timings.list_baseline_ms;
    let ms = measured.saturating_sub(baseline.unwrap_or(0));
    if ms <= LIST_WARN_MS {
        return Vec::new();
    }
    let message = if baseline.is_some_and(|b| b >= LIST_BASELINE_CAP_MS) {
        format!(
            "tools/list took {ms} ms beyond network round-trip (the round-trip is capped at {LIST_BASELINE_CAP_MS} ms); if the list is built per request, consider caching it"
        )
    } else if baseline.is_some() {
        format!(
            "tools/list took {ms} ms beyond network round-trip; if the list is built per request, consider caching it"
        )
    } else {
        format!("tools/list took {ms} ms; if the list is built per request, consider caching it")
    };
    vec![
        rule.finding(message)
            .with_fix("If the tool list is built on every request, build it once and reuse it.")
            .with_pointer("/timings/listMs/tools~1list"),
    ]
}

/// Nearest-rank percentile of an ascending, non-empty slice.
fn percentile(sorted: &[u64], percent: usize) -> u64 {
    let rank = (sorted.len() * percent).div_ceil(100).max(1);
    sorted[rank - 1]
}

fn call_latency(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (index, call) in snapshot.calls.iter().enumerate() {
        if call.durations_ms.len() < CALL_MIN_SAMPLES {
            continue;
        }
        let mut sorted = call.durations_ms.clone();
        sorted.sort_unstable();
        let p95 = percentile(&sorted, 95);
        if p95 <= CALL_P95_WARN_MS {
            continue;
        }
        findings.push(
            rule.finding(format!(
                "{} calls: p50 {} ms, p95 {p95} ms, max {} ms",
                sorted.len(),
                percentile(&sorted, 50),
                sorted[sorted.len() - 1]
            ))
            .with_tool(call.tool.clone())
            .with_fix("Cache or precompute what the tool returns, and do slow work in the background instead of before replying.")
            .with_pointer(format!("/calls/{index}/durationsMs")),
        );
    }
    findings
}

fn fixture_errors(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (index, call) in snapshot.calls.iter().enumerate() {
        let results = call.durations_ms.len();
        let rpc_errors = call.rpc_error_count as usize;
        let is_errors = call.is_error_count as usize;
        if results + rpc_errors > 0 && is_errors == results {
            findings.push(
                rule.finding(format!(
                    "all {} fixture calls failed ({is_errors} returned isError: true, {rpc_errors} returned a JSON-RPC error), so the fixture arguments are probably wrong and no latency was measured for a working call",
                    results + rpc_errors
                ))
                .with_tool(call.tool.clone())
                .with_fix("Fix the `args` of this `[[probe.fixture]]` so the tool succeeds.")
                .with_pointer(format!("/calls/{index}")),
            );
        }
    }
    findings
}

fn list_tokens(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let metrics = tools_list_metrics(snapshot);
    let total = metrics.tokens.o200k_base;
    if total <= TOKENS_NOTE {
        return Vec::new();
    }
    let mut costs: Vec<(usize, &str, usize)> = snapshot
        .tools
        .iter()
        .enumerate()
        .zip(&metrics.per_tool)
        .map(|((index, tool), &tokens)| {
            let name = tool
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("(unnamed)");
            (tokens, name, index)
        })
        .collect();
    // Most expensive first; ties keep list order.
    costs.sort_by(|a, b| b.0.cmp(&a.0).then(a.2.cmp(&b.2)));
    let top: Vec<String> = costs
        .iter()
        .take(TOP_TOOLS)
        .map(|(tokens, name, _)| format!("{name} ({tokens})"))
        .collect();
    let mut finding = rule
        .finding(format!(
            "tool list costs {total} tokens (o200k_base); top: {}",
            top.join(", ")
        ))
        .with_fix("Shorten descriptions, drop unused parameters and trim schema boilerplate, or split rarely used tools into a separate server.")
        .with_pointer("/tools");
    if total > TOKENS_ERROR {
        finding.severity = Severity::Error;
    } else if total > TOKENS_WARN {
        finding.severity = Severity::Warn;
    }
    vec![finding]
}

fn list_payload(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let split = byte_split(snapshot);
    if split.total <= PAYLOAD_NOTE_BYTES {
        return Vec::new();
    }
    let share = |part: usize| part * 100 / split.total;
    vec![
        rule.finding(format!(
            "tool list is {} bytes: descriptions {} bytes ({}%), schemas {} bytes ({}%)",
            split.total,
            split.descriptions,
            share(split.descriptions),
            split.schemas,
            share(split.schemas),
        ))
        .with_pointer("/tools"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::snapshot_with_tools;

    fn timed(startup_ms: u64, list_ms: u64) -> Snapshot {
        let mut snapshot = snapshot_with_tools(vec![]);
        snapshot.timings.startup_ms = startup_ms;
        snapshot
            .timings
            .list_ms
            .insert("tools/list".to_string(), list_ms);
        snapshot
    }

    #[test]
    fn startup_warns_then_errors() {
        assert!(startup(&PERF001, &timed(2_000, 0)).is_empty());
        let warn = startup(&PERF001, &timed(2_001, 0));
        assert_eq!(warn[0].severity, Severity::Warn);
        assert!(startup(&PERF001, &timed(10_000, 0))[0].severity == Severity::Warn);
        let error = startup(&PERF001, &timed(10_001, 0));
        assert_eq!(error[0].severity, Severity::Error);
    }

    #[test]
    fn list_latency_warns_over_500_ms() {
        assert!(list_latency(&PERF002, &timed(0, 500)).is_empty());
        let found = list_latency(&PERF002, &timed(0, 501));
        assert_eq!(found[0].severity, Severity::Warn);
        assert_eq!(
            found[0].json_pointer.as_deref(),
            Some("/timings/listMs/tools~1list")
        );
    }

    #[test]
    fn list_latency_subtracts_the_network_baseline() {
        let mut snapshot = timed(0, 900);
        snapshot.timings.list_baseline_ms = Some(450);
        assert!(list_latency(&PERF002, &snapshot).is_empty());
        snapshot.timings.list_baseline_ms = Some(300);
        let found = list_latency(&PERF002, &snapshot);
        assert_eq!(found.len(), 1);
        assert!(
            found[0]
                .message
                .starts_with("tools/list took 600 ms beyond network round-trip"),
            "{}",
            found[0].message
        );
        // A baseline above the sample floors at zero.
        snapshot.timings.list_baseline_ms = Some(2_000);
        assert!(list_latency(&PERF002, &snapshot).is_empty());
    }

    #[test]
    fn a_capped_baseline_is_said_in_the_message() {
        let mut snapshot = timed(0, 1_600);
        snapshot.timings.list_baseline_ms = Some(LIST_BASELINE_CAP_MS);
        let found = list_latency(&PERF002, &snapshot);
        assert_eq!(found.len(), 1);
        assert!(
            found[0]
                .message
                .contains("tools/list took 600 ms beyond network round-trip (the round-trip is capped at 1000 ms)"),
            "{}",
            found[0].message
        );
        snapshot.timings.list_baseline_ms = Some(999);
        assert!(
            !list_latency(&PERF002, &snapshot)[0]
                .message
                .contains("capped")
        );
    }

    #[test]
    fn startup_says_when_package_manager_time_is_included() {
        let mut snapshot = timed(3_000, 0);
        assert!(
            !startup(&PERF001, &snapshot)[0]
                .message
                .contains("package-manager")
        );
        snapshot.timings.startup_includes_package_manager = true;
        assert!(
            startup(&PERF001, &snapshot)[0]
                .message
                .contains("includes package-manager time")
        );
    }

    fn with_calls(durations_ms: Vec<u64>, is_error_count: u32, rpc_error_count: u32) -> Snapshot {
        let mut snapshot = snapshot_with_tools(vec![]);
        snapshot.calls.push(mcpgrader_core::CallResult {
            tool: "search".into(),
            durations_ms,
            is_error_count,
            rpc_error_count,
            ..Default::default()
        });
        snapshot
    }

    #[test]
    fn call_latency_warns_when_p95_is_over_1_s() {
        let fast = with_calls(vec![100; 10], 0, 0);
        assert!(call_latency(&PERF003, &fast).is_empty());
        let mut durations = vec![100; 9];
        durations.push(1_001);
        let found = call_latency(&PERF003, &with_calls(durations, 0, 0));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].severity, Severity::Warn);
        assert_eq!(found[0].tool.as_deref(), Some("search"));
        assert!(
            found[0]
                .message
                .contains("p50 100 ms, p95 1001 ms, max 1001 ms")
        );
        assert!(call_latency(&PERF003, &snapshot_with_tools(vec![])).is_empty());
    }

    #[test]
    fn call_latency_needs_ten_samples() {
        assert!(call_latency(&PERF003, &with_calls(vec![5_000; 9], 0, 0)).is_empty());
        assert_eq!(
            call_latency(&PERF003, &with_calls(vec![5_000; 10], 0, 0)).len(),
            1
        );
    }

    #[test]
    fn one_slow_call_in_twenty_does_not_move_p95() {
        let mut durations = vec![100; 19];
        durations.push(5_000);
        assert!(call_latency(&PERF003, &with_calls(durations, 0, 0)).is_empty());
    }

    #[test]
    fn fixture_errors_need_every_call_to_fail() {
        assert!(fixture_errors(&PERF006, &with_calls(vec![1, 2], 1, 0)).is_empty());
        assert!(fixture_errors(&PERF006, &with_calls(vec![1, 2], 2, 1)).len() == 1);
        assert!(fixture_errors(&PERF006, &with_calls(vec![1], 0, 1)).is_empty());
        let found = fixture_errors(&PERF006, &with_calls(vec![1, 2], 2, 0));
        assert_eq!(found[0].severity, Severity::Info);
        assert!(found[0].message.contains("all 2 fixture calls failed"));
        let rpc_only = fixture_errors(&PERF006, &with_calls(vec![], 0, 3));
        assert!(
            rpc_only[0]
                .message
                .contains("(0 returned isError: true, 3 returned a JSON-RPC error)")
        );
        assert!(fixture_errors(&PERF006, &with_calls(vec![], 0, 0)).is_empty());
    }

    #[test]
    fn missing_list_timing_is_fine() {
        assert!(list_latency(&PERF002, &snapshot_with_tools(vec![])).is_empty());
    }

    fn big_tools(count: usize, words: usize) -> Snapshot {
        let tools = (0..count)
            .map(|i| {
                serde_json::json!({
                    "name": format!("tool_{i}"),
                    "description": (0..words).map(|w| format!("word{w}x{i}")).collect::<Vec<_>>().join(" "),
                    "inputSchema": { "type": "object" }
                })
            })
            .collect();
        snapshot_with_tools(tools)
    }

    #[test]
    fn small_tool_lists_are_quiet() {
        let snapshot = big_tools(3, 10);
        assert!(list_tokens(&PERF004, &snapshot).is_empty());
        assert!(list_payload(&PERF005, &snapshot).is_empty());
    }

    #[test]
    fn token_cost_warns_then_errors_and_names_the_top_five() {
        let warn = list_tokens(&PERF004, &big_tools(8, 200));
        assert_eq!(warn[0].severity, Severity::Warn);
        let top = warn[0].message.split("top: ").nth(1).unwrap();
        assert_eq!(top.split(", ").count(), 5, "{top}");
        let error = list_tokens(&PERF004, &big_tools(8, 2_000));
        assert_eq!(error[0].severity, Severity::Error);
    }

    #[test]
    fn large_payload_reports_the_split() {
        let found = list_payload(&PERF005, &big_tools(8, 500));
        assert_eq!(found[0].severity, Severity::Info);
        assert!(
            found[0].message.contains("descriptions"),
            "{}",
            found[0].message
        );
    }
}
