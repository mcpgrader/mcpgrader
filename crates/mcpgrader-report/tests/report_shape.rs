//! The JSON report's public shape: schema version, top-level keys and their types, and the
//! keys of a finding, on one fixed snapshot. Tools that read the report depend on this, so a
//! change here is a breaking change and needs `schemaVersion` to move.
//!
//! Review changes with `cargo insta review`, or accept with `INSTA_UPDATE=always`.

use std::collections::BTreeSet;

use mcpgrader_checks::{run_checks, score_quality};
use mcpgrader_core::Snapshot;
use mcpgrader_report::Report;
use serde_json::{Value, json};

/// One clean tool, a copy of it without title and annotations (a quality finding), and a startup
/// time over the PERF001 error limit. That gives a grade capped at B (one error), caps, whyNotA,
/// and findings of two categories besides the legacy migration notes.
fn good_json() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/snapshots/good.json"
    ))
    .unwrap()
}

fn fixed_snapshot() -> Snapshot {
    let mut value: Value = serde_json::from_str(&good_json()).unwrap();
    let clean = value["tools"][0].clone();
    let mut plain = clean.clone();
    plain["name"] = json!("plain_search");
    plain.as_object_mut().unwrap().remove("title");
    plain.as_object_mut().unwrap().remove("annotations");
    value["tools"] = json!([clean, plain]);
    value["timings"]["startupMs"] = json!(10_001);
    serde_json::from_value(value).unwrap()
}

fn report_of(snapshot: &Snapshot) -> Report {
    let findings = run_checks(snapshot, &[]);
    let quality = score_quality(snapshot, &findings);
    Report::new(snapshot, findings, quality, &[])
}

fn report_json() -> Value {
    serde_json::to_value(report_of(&fixed_snapshot())).unwrap()
}

fn keys(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

#[test]
fn the_json_report_matches_the_golden_file() {
    // `version` is the release number; nothing else in the report is volatile (no timestamps,
    // no paths), so one redaction is enough.
    insta::assert_json_snapshot!(report_json(), {
        ".version" => "[version]",
    });
}

#[test]
fn the_schema_version_is_2() {
    assert_eq!(report_json()["schemaVersion"], "2");
}

#[test]
fn top_level_keys_and_their_types_are_stable() {
    let report = report_json();
    let expected: [(&str, &str); 23] = [
        ("schemaVersion", "string"),
        ("tool", "string"),
        ("version", "string"),
        ("rubric", "string"),
        ("securityRules", "string"),
        ("migrationRules", "string"),
        ("performanceRules", "string"),
        ("target", "object"),
        ("server", "object"),
        ("era", "string"),
        ("protocolVersion", "string"),
        ("grade", "string"),
        ("score", "number"),
        ("scoreExact", "number"),
        ("caps", "array"),
        ("whyNotA", "array"),
        ("scores", "object"),
        ("migration", "object"),
        ("metrics", "object"),
        ("findings", "array"),
        ("tools", "array"),
        ("probeErrors", "array"),
        ("probeNotes", "array"),
    ];
    let mut actual: Vec<(&str, &str)> = report
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, value)| (key.as_str(), type_name(value)))
        .collect();
    let mut expected = expected.to_vec();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected, "top-level keys or their types changed");
    assert_eq!(report["tool"], "mcpgrader");
}

#[test]
fn nested_objects_have_the_documented_keys() {
    let report = report_json();
    assert_eq!(keys(&report["server"]), BTreeSet::from(["name", "version"]));
    assert_eq!(
        keys(&report["scores"]),
        BTreeSet::from(["spec", "quality", "security", "performance"])
    );
    assert_eq!(
        keys(&report["metrics"]),
        BTreeSet::from(["startupMs", "toolsListTokens", "toolsListBytes"])
    );
    assert_eq!(
        keys(&report["metrics"]["toolsListTokens"]),
        BTreeSet::from(["o200k_base", "cl100k_base", "claude_est"]),
        "`approximate` appears only when the tokenizer failed"
    );
    let tools = report["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    for tool in tools {
        assert_eq!(
            keys(tool),
            BTreeSet::from(["name", "quality", "tokens", "hash"])
        );
        assert!(tool["hash"].as_str().unwrap().starts_with("sha256:"));
    }
}

#[test]
fn a_finding_has_the_documented_keys_and_types() {
    let report = report_json();
    let findings = report["findings"].as_array().unwrap();
    assert!(findings.len() >= 4, "{findings:#?}");

    // Every finding carries these, with these types (optional ones may be null).
    let always: [(&str, &[&str]); 8] = [
        ("id", &["string"]),
        ("severity", &["string"]),
        ("category", &["string"]),
        ("tool", &["string", "null"]),
        ("message", &["string"]),
        ("fix", &["string", "null"]),
        ("specUrl", &["string", "null"]),
        ("jsonPointer", &["string", "null"]),
    ];
    let optional: [&str; 3] = ["deduction", "affectedTools", "defaultSeverity"];
    for finding in findings {
        for (key, types) in always {
            let value = finding
                .get(key)
                .unwrap_or_else(|| panic!("finding lacks `{key}`: {finding}"));
            assert!(
                types.contains(&type_name(value)),
                "`{key}` is a {} in {finding}",
                type_name(value)
            );
        }
        for key in keys(finding) {
            assert!(
                always.iter().any(|(k, _)| *k == key) || optional.contains(&key),
                "undocumented finding key `{key}` in {finding}"
            );
        }
        assert!(["error", "warn", "info"].contains(&finding["severity"].as_str().unwrap()));
        assert!(
            ["spec", "quality", "security", "performance", "migration"]
                .contains(&finding["category"].as_str().unwrap())
        );
    }

    // The optional keys do show up where they apply.
    let quality = findings
        .iter()
        .find(|f| f["category"] == "quality")
        .expect("the plain tool has a quality finding");
    assert!(quality["deduction"].is_number(), "{quality}");
    // A grouped finding (QUAL013 in the sloppy fixture) lists the names of the tools it covers.
    let sloppy = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/snapshots/sloppy.json"
    ))
    .unwrap();
    let sloppy = serde_json::to_value(report_of(&serde_json::from_str(&sloppy).unwrap())).unwrap();
    let grouped = sloppy["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f.get("affectedTools").is_some())
        .expect("sloppy.json has a grouped finding");
    assert!(
        grouped["affectedTools"]
            .as_array()
            .is_some_and(|names| !names.is_empty() && names.iter().all(Value::is_string)),
        "{grouped}"
    );
    assert!(
        findings.iter().all(|f| f.get("defaultSeverity").is_none()),
        "defaultSeverity is only set when a config override changed the severity"
    );
}

#[test]
fn optional_top_level_keys_are_left_out_when_unused() {
    let report = report_json();
    for key in [
        "severityOverrides",
        "configFile",
        "failUnder",
        "failUnderSource",
        "capsParts",
        "whyNotAParts",
        "disabledRules",
    ] {
        assert!(
            report.get(key).is_none(),
            "`{key}` must not be in the JSON report"
        );
    }
}

#[test]
fn why_not_a_is_present_below_a_and_names_the_cap() {
    // One clean tool and one error: the score is still an A, so the cap is what holds B.
    let mut value: Value = serde_json::from_str(&good_json()).unwrap();
    let clean = value["tools"][0].clone();
    value["tools"] = json!([clean]);
    value["timings"]["startupMs"] = json!(10_001);
    let snapshot: Snapshot = serde_json::from_value(value).unwrap();
    let report = serde_json::to_value(report_of(&snapshot)).unwrap();
    assert_eq!(report["grade"], "B");
    assert!(
        report["score"].as_u64().unwrap() >= 90,
        "{}",
        report["score"]
    );
    let caps: Vec<&str> = report["caps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    assert_eq!(caps.len(), 1, "{caps:?}");
    assert!(
        caps[0].starts_with("capped at B: 1 error (PERF001"),
        "{caps:?}"
    );
    let why: Vec<&str> = report["whyNotA"]
        .as_array()
        .expect("whyNotA must be present below A")
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    assert!(!why.is_empty() && why.len() <= 3, "{why:?}");
    assert!(
        why.contains(&"capped at B (see Caps)"),
        "whyNotA must name the cap that holds the grade down: {why:?}"
    );
}

#[test]
fn why_not_a_is_present_for_the_golden_snapshot_too() {
    let report = report_json();
    assert_eq!(report["grade"], "B");
    let why = report["whyNotA"].as_array().unwrap();
    assert!(!why.is_empty() && why.len() <= 3, "{why:?}");
}

#[test]
fn why_not_a_is_left_out_at_a() {
    let snapshot: Snapshot = serde_json::from_str(&good_json()).unwrap();
    let report = serde_json::to_value(report_of(&snapshot)).unwrap();
    assert_eq!(report["grade"], "A");
    assert_eq!(report["caps"], json!([]), "caps is always present");
    assert!(
        report.get("whyNotA").is_none(),
        "whyNotA must be absent for an A: {}",
        report["whyNotA"]
    );
}
