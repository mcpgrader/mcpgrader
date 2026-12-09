//! Snapshot tests: the full JSON report for each fixture snapshot.
//!
//! Review changes with `cargo insta review`, or accept with `INSTA_UPDATE=always`.

use mcpgrader_checks::{run_checks, score_quality};
use mcpgrader_core::Snapshot;
use mcpgrader_report::Report;

fn report_struct(file: &str) -> Report {
    let path = format!(
        "{}/../../fixtures/snapshots/{file}",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let snapshot: Snapshot = serde_json::from_str(&text).unwrap();
    let findings = run_checks(&snapshot, &[]);
    let quality = score_quality(&snapshot, &findings);
    Report::new(&snapshot, findings, quality, &[])
}

fn report_for(file: &str) -> serde_json::Value {
    serde_json::to_value(report_struct(file)).unwrap()
}

/// Text output with the release version replaced, so snapshots survive version bumps.
fn redact_version(text: String) -> String {
    // Only the mcpgrader version: a fixture server may carry the same version number.
    text.replace(
        &format!("mcpgrader {}", env!("CARGO_PKG_VERSION")),
        "mcpgrader [version]",
    )
}

// The macro takes the snapshot name, the value, and redactions: `.version` is
// replaced so the snapshots do not change on every release.
macro_rules! snapshot_report {
    ($name:ident, $file:expr) => {
        #[test]
        fn $name() {
            insta::assert_json_snapshot!(report_for($file), {
                ".version" => "[version]",
            });
        }
    };
}

snapshot_report!(good, "good.json");
snapshot_report!(sloppy, "sloppy.json");
snapshot_report!(malicious, "malicious.json");
snapshot_report!(everything, "everything.json");
snapshot_report!(filesystem, "filesystem.json");
snapshot_report!(memory, "memory.json");
snapshot_report!(false_positives, "false_positives.json");

macro_rules! snapshot_formats {
    ($markdown:ident, $sarif:ident, $junit:ident, $file:expr) => {
        #[test]
        fn $markdown() {
            insta::assert_snapshot!(redact_version(report_struct($file).to_markdown()));
        }

        #[test]
        fn $sarif() {
            let value: serde_json::Value =
                serde_json::from_str(&report_struct($file).to_sarif("mcpgrader.toml").unwrap()).unwrap();
            insta::assert_json_snapshot!(value, {
                ".runs[].tool.driver.version" => "[version]",
            });
        }

        #[test]
        fn $junit() {
            insta::assert_snapshot!(redact_version(report_struct($file).to_junit()));
        }
    };
}

snapshot_formats!(sloppy_markdown, sloppy_sarif, sloppy_junit, "sloppy.json");
snapshot_formats!(
    malicious_markdown,
    malicious_sarif,
    malicious_junit,
    "malicious.json"
);

#[test]
fn sarif_has_the_required_fields() {
    let value: serde_json::Value = serde_json::from_str(
        &report_struct("malicious.json")
            .to_sarif("mcpgrader.toml")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(value["version"], "2.1.0");
    assert!(value["$schema"].as_str().unwrap().contains("sarif-2.1.0"));
    let run = &value["runs"][0];
    let driver = &run["tool"]["driver"];
    assert_eq!(driver["name"], "mcpgrader");
    assert!(!driver["version"].as_str().unwrap().is_empty());
    assert_eq!(
        driver["informationUri"],
        "https://github.com/mcpgrader/mcpgrader"
    );
    let rules = driver["rules"].as_array().unwrap();
    assert_eq!(rules.len(), mcpgrader_checks::registry().len());
    for rule in rules {
        assert!(rule["id"].is_string());
        assert!(rule["shortDescription"]["text"].is_string());
        assert!(
            ["error", "warning", "note"]
                .contains(&rule["defaultConfiguration"]["level"].as_str().unwrap())
        );
    }
    let results = run["results"].as_array().unwrap();
    assert!(!results.is_empty());
    for result in results {
        let id = result["ruleId"].as_str().unwrap();
        let index = result["ruleIndex"].as_u64().unwrap() as usize;
        assert_eq!(rules[index]["id"], id);
        assert!(["error", "warning", "note"].contains(&result["level"].as_str().unwrap()));
        assert!(result["message"]["text"].is_string());
        let location = &result["locations"][0]["logicalLocations"][0];
        let name = location["fullyQualifiedName"].as_str().unwrap();
        assert!(name == "server" || name.starts_with("tool/"), "{name}");
        assert_eq!(location["kind"], "member");
        let fingerprint = result["partialFingerprints"]["mcpgraderFinding/v1"]
            .as_str()
            .unwrap();
        assert_eq!(fingerprint.len(), 64);
    }
}

#[test]
fn markdown_starts_with_the_marker_and_has_a_footer() {
    let text = report_struct("sloppy.json").to_markdown();
    assert!(text.starts_with("<!-- mcpgrader-report -->\n"));
    assert!(text.contains("<details>") && text.contains("</details>"));
    assert!(text.contains("<sub>mcpgrader "));
}

/// How many findings of rule `id` the report has.
fn count_findings(report: &serde_json::Value, id: &str) -> usize {
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["id"] == id)
        .count()
}

#[test]
fn real_filesystem_server_grades_a_or_b_without_false_positives() {
    let report = report_for("filesystem.json");
    let grade = report["grade"].as_str().unwrap();
    assert!(["A", "B"].contains(&grade), "{grade}");
    assert!(report["scores"]["security"].as_u64().unwrap() >= 80);
    assert_eq!(count_findings(&report, "SEC006"), 0);
    assert_eq!(count_findings(&report, "SEC004"), 0);
}

#[test]
fn real_memory_server_grades_a_or_b() {
    let report = report_for("memory.json");
    let grade = report["grade"].as_str().unwrap();
    assert!(["A", "B"].contains(&grade), "{grade}");
}

#[test]
fn everything_gzip_url_parameter_is_not_a_broad_param() {
    let report = report_for("everything.json");
    let gzip_hits = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["id"] == "SEC006" && f["tool"] == "gzip-file-as-resource");
    assert_eq!(gzip_hits.count(), 0);
}

#[test]
fn false_positives_fixture_has_no_security_findings() {
    let report = report_for("false_positives.json");
    let security = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["id"].as_str().unwrap().starts_with("SEC"));
    assert_eq!(security.count(), 0);
}

#[test]
fn false_positives_fixture_has_no_quality_heuristic_findings() {
    let report = report_for("false_positives.json");
    let findings = report["findings"].as_array().unwrap();
    let hits: Vec<_> = findings
        .iter()
        .filter(|f| matches!(f["id"].as_str().unwrap(), "QUAL007" | "QUAL010"))
        .collect();
    assert!(hits.is_empty(), "{hits:#?}");
    // QUAL013 is one finding per server, and never names an action tool.
    let message = findings
        .iter()
        .find(|f| f["id"] == "QUAL013")
        .map(|f| f["message"].as_str().unwrap().to_string())
        .unwrap_or_default();
    for action in [
        "add_watcher",
        "update_page",
        "jira_put",
        "jira_post",
        "conf_put",
    ] {
        assert!(!message.contains(action), "{message}");
    }
}

#[test]
fn good_fixture_is_clean() {
    let report = report_for("good.json");
    assert!(report["scores"]["quality"].as_u64().unwrap() >= 95);
    let bad = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["severity"] != "info");
    assert_eq!(bad.count(), 0);
}

#[test]
fn false_positives_fixture_has_no_thin_rest_proxy_findings() {
    // `get_transcript(url)` and `read_file(path)` are ordinary tools, `jira_get(input)` has no path.
    let report = report_for("false_positives.json");
    assert_eq!(count_findings(&report, "QUAL015"), 0);
}

#[test]
fn qual015_flags_a_thin_rest_proxy() {
    let report = report_for("qual015_positive.json");
    let tools: Vec<&str> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["id"] == "QUAL015")
        .map(|f| f["tool"].as_str().unwrap())
        .collect();
    assert_eq!(tools, ["bitbucket_get"]);
}

#[test]
fn everything_markdown() {
    insta::assert_snapshot!(redact_version(
        report_struct("everything.json").to_markdown()
    ));
}

#[test]
fn modern_migration_markdown() {
    insta::assert_snapshot!(redact_version(
        report_struct("modern_migration.json").to_markdown()
    ));
}

fn qual011(file: &str) -> (serde_json::Value, serde_json::Value) {
    let report = report_for(file);
    let finding = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "QUAL011")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    (report, finding)
}

#[test]
fn qual011_is_free_readiness_info_on_2024_11_05() {
    let (report, finding) = qual011("protocol_2024_11_05.json");
    assert_eq!(finding["severity"], "info");
    assert!(finding["deduction"].is_null(), "{finding:#}");
    assert!(finding["fix"].as_str().unwrap().contains("2025-06-18"));
    assert_eq!(report["scores"]["quality"], 100);
    assert_eq!(report["score"], 100);
    assert_eq!(report["grade"], "A");
}

#[test]
fn qual011_on_2025_03_26_counts_annotations_but_not_title() {
    let (no_title, finding) = qual011("protocol_2025_03_26_no_title.json");
    assert!(finding["deduction"].is_null(), "{finding:#}");
    assert!(finding["fix"].as_str().unwrap().contains("2025-06-18"));
    assert_eq!(no_title["scores"]["quality"], 100);
    let (no_annotations, finding) = qual011("protocol_2025_03_26_no_annotations.json");
    assert_eq!(finding["deduction"], 26);
    assert_eq!(no_annotations["scores"]["quality"], 74);
}

#[test]
fn qual011_costs_the_same_on_2025_06_18() {
    let (report, finding) = qual011("protocol_2025_06_18.json");
    assert_eq!(finding["deduction"], 26);
    assert_eq!(report["scores"]["quality"], 74);
}
