//! Performance checks: PERF001 and PERF002 from the timings the probe recorded,
//! PERF004 and PERF005 from the size of the `tools/list` payload.

use mcpgrader_core::{Category, Finding, Severity, Snapshot};

use crate::Rule;
use crate::metrics::{byte_split, tools_list_metrics};

/// Printed in every report. Bump it when a PERF threshold or the token bonus changes.
pub const PERF_RULES_VERSION: &str = "v2";

/// PERF004: a tool list over this many `o200k_base` tokens warns, over the error limit fails.
const TOKENS_WARN: usize = 5_000;
const TOKENS_ERROR: usize = 15_000;
/// PERF004 names this many of the most expensive tools.
const TOP_TOOLS: usize = 5;
/// PERF005 only reports a tool list larger than this many bytes.
const PAYLOAD_NOTE_BYTES: usize = 20 * 1024;

/// PERF001: startup slower than this warns, slower than the error limit fails.
const STARTUP_WARN_MS: u64 = 2_000;
const STARTUP_ERROR_MS: u64 = 10_000;
/// PERF002: a `tools/list` slower than this warns.
const LIST_WARN_MS: u64 = 500;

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
    description: "tools/list takes over 500 ms",
    run: list_latency,
};

pub const PERF004: Rule = Rule {
    id: "PERF004",
    help_uri: None,
    category: Category::Performance,
    severity: Severity::Warn,
    description: "tools/list costs over 5,000 tokens (warn) or 15,000 tokens (error) in o200k_base",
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

fn startup(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let ms = snapshot.timings.startup_ms;
    if ms <= STARTUP_WARN_MS {
        return Vec::new();
    }
    let mut finding = rule
        .finding(format!("Server took {ms} ms to start answering requests"))
        .with_fix("Do slow setup lazily, after the first response, so clients can connect quickly.")
        .with_pointer("/timings/startupMs");
    if ms > STARTUP_ERROR_MS {
        finding.severity = Severity::Error;
    }
    vec![finding]
}

fn list_latency(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    match snapshot.timings.list_ms.get("tools/list") {
        Some(&ms) if ms > LIST_WARN_MS => vec![
            rule.finding(format!("tools/list took {ms} ms"))
                .with_fix("Build the tool list once at startup instead of on every request.")
                .with_pointer("/timings/listMs/tools~1list"),
        ],
        _ => Vec::new(),
    }
}

fn list_tokens(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let metrics = tools_list_metrics(snapshot);
    let total = metrics.tokens.o200k_base;
    if total <= TOKENS_WARN {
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
