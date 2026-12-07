//! SARIF 2.1.0 output, for GitHub code scanning and other SARIF viewers.
//!
//! A server has no source file, so results carry a logical location
//! (`tool/<name>` or `server`). Code scanning only accepts results that have a
//! physical location, so each result also points at line 1 of a repo-relative
//! file chosen by the caller (see [`render`]).

use mcpgrader_checks::registry;
use std::collections::HashMap;

use mcpgrader_core::{Finding, Severity, clean};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::Report;

const SCHEMA: &str = "https://json.schemastore.org/sarif-2.1.0.json";
const INFORMATION_URI: &str = "https://github.com/mcpgrader/mcpgrader";

fn level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warning",
        Severity::Info => "note",
    }
}

/// Stable id for a finding, so code scanning keeps one alert across runs:
/// sha256 of the rule id, tool and JSON pointer, separated by NUL bytes.
///
/// Findings that share all three would collapse into one alert. For the second
/// and later ones in a report (`with_message`), the message is hashed in too,
/// so they stay apart. The first one never includes it, so a message that
/// changes between runs (a token count, say) does not reopen its alert.
fn fingerprint(finding: &Finding, with_message: bool) -> String {
    let mut hasher = Sha256::new();
    hasher.update(finding.id.as_bytes());
    hasher.update([0]);
    hasher.update(finding.tool.as_deref().unwrap_or("").as_bytes());
    hasher.update([0]);
    hasher.update(finding.json_pointer.as_deref().unwrap_or("").as_bytes());
    if with_message {
        hasher.update([0]);
        hasher.update(finding.message.as_bytes());
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn result(finding: &Finding, rule_index: Option<usize>, file: &str, repeat: bool) -> Value {
    let fingerprint = fingerprint(finding, repeat);
    let name = match &finding.tool {
        Some(tool) => format!("tool/{}", clean(tool)),
        None => "server".to_string(),
    };
    let mut text = clean(&finding.message);
    if let Some(fix) = &finding.fix {
        text.push_str(&format!(" Fix: {}", clean(fix)));
    }
    let mut properties = serde_json::Map::new();
    if let Some(pointer) = &finding.json_pointer {
        properties.insert("jsonPointer".into(), json!(clean(pointer)));
    }
    if let Some(deduction) = finding.deduction {
        properties.insert("deduction".into(), json!(deduction));
    }
    if !finding.affected_tool_names.is_empty() {
        properties.insert("affectedTools".into(), json!(finding.affected_tool_names));
        if let Some(points) = finding.points_lost() {
            properties.insert("pointsLost".into(), json!(points));
        }
    }
    if let Some(default) = finding.default_severity {
        properties.insert("defaultLevel".into(), json!(level(default)));
    }
    let mut value = json!({
        "ruleId": finding.id,
        "level": level(finding.severity),
        "message": { "text": text },
        "locations": [{
            "physicalLocation": {
                "artifactLocation": { "uri": file },
                "region": { "startLine": 1 },
            },
            "logicalLocations": [{ "fullyQualifiedName": name, "kind": "member" }]
        }],
        "partialFingerprints": {
            "mcpgraderFinding/v1": fingerprint,
            "primaryLocationLineHash": format!("{}:1", &fingerprint[..16]),
        },
        "properties": properties,
    });
    if let Some(index) = rule_index {
        value["ruleIndex"] = json!(index);
    }
    value
}

/// `file` is the repo-relative path every result points at.
pub fn render(report: &Report, file: &str) -> Value {
    let checks = registry();
    let rules: Vec<Value> = checks
        .iter()
        .map(|check| {
            let mut rule = json!({
                "id": check.id(),
                "shortDescription": { "text": check.description() },
                "defaultConfiguration": { "level": level(check.default_severity()) },
            });
            if let Some(url) = check.help_uri() {
                rule["helpUri"] = json!(url);
            }
            rule
        })
        .collect();
    let rule_positions: HashMap<&str, usize> = checks
        .iter()
        .enumerate()
        .map(|(index, check)| (check.id(), index))
        .collect();
    let mut seen: HashMap<(&str, Option<&str>, Option<&str>), usize> = HashMap::new();
    let results: Vec<Value> = report
        .findings
        .iter()
        .map(|finding| {
            let key = (
                finding.id.as_str(),
                finding.tool.as_deref(),
                finding.json_pointer.as_deref(),
            );
            let earlier = seen.entry(key).or_default();
            let repeat = *earlier > 0;
            *earlier += 1;
            result(
                finding,
                rule_positions.get(finding.id.as_str()).copied(),
                file,
                repeat,
            )
        })
        .collect();
    let mut run = json!({
        "tool": {
            "driver": {
                "name": "mcpgrader",
                "version": report.version,
                "informationUri": INFORMATION_URI,
                "rules": rules,
            }
        },
        "results": results,
    });
    if !report.severity_overrides.is_empty() {
        let overrides: serde_json::Map<String, Value> = report
            .severity_overrides
            .iter()
            .map(|(id, &severity)| (id.clone(), json!(level(severity))))
            .collect();
        run["properties"] = json!({ "severityOverrides": overrides });
    }
    json!({
        "$schema": SCHEMA,
        "version": "2.1.0",
        "runs": [run],
    })
}

#[cfg(test)]
mod tests {
    use mcpgrader_core::Category;

    use super::*;

    #[test]
    fn overrides_are_recorded_on_the_run_and_the_result() {
        let sarif = render(&crate::tests::overridden_report(), "mcpgrader.toml");
        let run = &sarif["runs"][0];
        assert_eq!(run["properties"]["severityOverrides"]["SEC001"], "note");
        let result = run["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["ruleId"] == "SEC001")
            .unwrap();
        assert_eq!(result["level"], "note");
        assert_eq!(result["properties"]["defaultLevel"], "error");
        let plain = render(&crate::tests::report_for(crate::tests::GOOD), "f");
        assert!(plain["runs"][0].get("properties").is_none());
    }

    #[test]
    fn fingerprint_depends_on_rule_tool_and_pointer_only() {
        let a = Finding::new("QUAL001", Severity::Warn, Category::Quality, "one")
            .with_tool("t")
            .with_pointer("/tools/0");
        let b = Finding::new("QUAL001", Severity::Error, Category::Quality, "two")
            .with_tool("t")
            .with_pointer("/tools/0");
        let c = a.clone().with_tool("u");
        assert_eq!(fingerprint(&a, false), fingerprint(&b, false));
        assert_ne!(fingerprint(&a, false), fingerprint(&c, false));
        assert_eq!(fingerprint(&a, false).len(), 64);
        assert_ne!(fingerprint(&a, true), fingerprint(&b, true));
    }

    fn report_with(findings: Vec<Finding>) -> Report {
        let mut report = crate::tests::report_for(crate::tests::GOOD);
        report.findings = findings;
        report
    }

    #[test]
    fn results_have_a_physical_location_and_distinct_fingerprints() {
        let same = |message: &str| {
            Finding::new("SEC001", Severity::Warn, Category::Security, message)
                .with_tool("t")
                .with_pointer("/tools/0/description")
        };
        let value = render(
            &report_with(vec![same("first"), same("second"), same("second")]),
            "mcpgrader.toml",
        );
        let results = value["runs"][0]["results"].as_array().unwrap();
        for result in results {
            let location = &result["locations"][0];
            assert_eq!(
                location["physicalLocation"]["artifactLocation"]["uri"],
                "mcpgrader.toml"
            );
            assert_eq!(location["physicalLocation"]["region"]["startLine"], 1);
            assert_eq!(
                location["logicalLocations"][0]["fullyQualifiedName"],
                "tool/t"
            );
            let fingerprints = &result["partialFingerprints"];
            let full = fingerprints["mcpgraderFinding/v1"].as_str().unwrap();
            assert_eq!(
                fingerprints["primaryLocationLineHash"],
                format!("{}:1", &full[..16])
            );
        }
        let ids: Vec<&str> = results
            .iter()
            .map(|r| {
                r["partialFingerprints"]["mcpgraderFinding/v1"]
                    .as_str()
                    .unwrap()
            })
            .collect();
        assert_ne!(ids[0], ids[1]);
        assert_eq!(ids[1], ids[2]);
    }

    #[test]
    fn a_grouped_finding_carries_its_tools_and_points_and_a_stable_fingerprint() {
        let grouped = |message: &str, names: &[&str]| {
            let mut finding = Finding::new("QUAL013", Severity::Warn, Category::Quality, message)
                .with_pointer("/tools")
                .with_deduction(3);
            finding.affected_tools = (0..names.len()).collect();
            finding.affected_tool_names = names.iter().map(|n| n.to_string()).collect();
            finding
        };
        let value = render(
            &report_with(vec![
                grouped("2 tools do not say what they return: a, b", &["a", "b"]),
                grouped(
                    "3 tools do not say what they return: a, b, c",
                    &["a", "b", "c"],
                ),
            ]),
            "f",
        );
        let results = value["runs"][0]["results"].as_array().unwrap();
        assert_eq!(results[0]["properties"]["affectedTools"], json!(["a", "b"]));
        assert_eq!(results[0]["properties"]["pointsLost"], 6);
        assert_eq!(results[1]["properties"]["pointsLost"], 9);
        // Same rule and pointer: the first keeps the fingerprint that ignores the message.
        let first = &results[0]["partialFingerprints"]["mcpgraderFinding/v1"];
        let plain = fingerprint(&grouped("anything", &["a"]), false);
        assert_eq!(first.as_str().unwrap(), plain);
    }

    #[test]
    fn help_uri_comes_from_the_registry_not_the_findings() {
        let value = render(&report_with(Vec::new()), "README.md");
        let rules = value["runs"][0]["tool"]["driver"]["rules"]
            .as_array()
            .unwrap();
        let uri = |id: &str| {
            rules
                .iter()
                .find(|r| r["id"] == id)
                .and_then(|r| r.get("helpUri"))
                .cloned()
        };
        assert!(
            uri("QUAL001")
                .unwrap()
                .as_str()
                .unwrap()
                .ends_with("/server/tools")
        );
        assert!(uri("MIG001").unwrap().as_str().unwrap().ends_with("/basic"));
        assert!(uri("SEC001").is_none());
        assert!(uri("PERF004").is_none());
    }

    #[test]
    fn severity_maps_to_sarif_levels() {
        assert_eq!(level(Severity::Error), "error");
        assert_eq!(level(Severity::Warn), "warning");
        assert_eq!(level(Severity::Info), "note");
    }
}
