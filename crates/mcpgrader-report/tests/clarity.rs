//! Report clarity: the numbers in a report add up and the fix texts are neutral.

use std::path::{Path, PathBuf};

use mcpgrader_checks::{run_checks, score_quality};
use mcpgrader_core::{Category, Snapshot};
use mcpgrader_report::Report;

fn snapshot_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut files = Vec::new();
    for dir in ["snapshots", "calibration/snapshots"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "json") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

fn report_for_file(path: &Path) -> Report {
    let text = std::fs::read_to_string(path).unwrap();
    let snapshot: Snapshot = serde_json::from_str(&text).unwrap();
    let findings = run_checks(&snapshot, &[]);
    let quality = score_quality(&snapshot, &findings);
    Report::new(&snapshot, findings, quality, &[])
}

#[test]
fn the_deductions_shown_on_findings_add_up_to_100_minus_quality() {
    let files = snapshot_files();
    assert!(files.len() > 50, "{}", files.len());
    for path in files {
        let report = report_for_file(&path);
        let Some(quality) = report.scores.quality else {
            continue;
        };
        let shown: u32 = report
            .findings
            .iter()
            .filter(|f| f.category == Category::Quality)
            .filter_map(|f| f.points_lost())
            .sum();
        if quality == 0 {
            assert!(shown >= 100, "{}: {shown}", path.display());
        } else {
            assert_eq!(shown, 100 - quality, "{}", path.display());
        }
    }
}

/// Words that would make an example in a fix read as a real tool, server or product.
const PLACEHOLDERS: [&str; 10] = [
    "github",
    "gitlab",
    "jira",
    "slack",
    "issue",
    "repository",
    "pull request",
    "create_comment",
    "search_",
    "matching",
];

#[test]
fn no_fix_text_carries_a_tool_specific_placeholder() {
    let mut fixes = std::collections::BTreeSet::new();
    for path in snapshot_files() {
        for finding in report_for_file(&path).findings {
            fixes.extend(finding.fix);
        }
    }
    assert!(fixes.len() > 20, "{}", fixes.len());
    for fix in &fixes {
        let lower = fix.to_lowercase();
        for word in PLACEHOLDERS {
            assert!(!lower.contains(word), "{word:?} in fix: {fix}");
        }
    }
    assert!(
        fixes.contains("Say what the tool returns, e.g. the fields or the shape of the result"),
        "{fixes:#?}"
    );
}

#[test]
fn backtick_tool_names_in_why_not_a_and_caps_stay_well_formed() {
    let tools: Vec<serde_json::Value> = ["a`b", "`", "ok one", "x``y"]
        .iter()
        .map(|name| {
            serde_json::json!({ "name": name, "description": "x", "inputSchema": { "type": "object" } })
        })
        .collect();
    let mut snapshot: Snapshot =
        serde_json::from_str(include_str!("../../../fixtures/snapshots/sloppy.json")).unwrap();
    snapshot.tools = tools;
    let findings = run_checks(&snapshot, &[]);
    let quality = score_quality(&snapshot, &findings);
    let report = Report::new(&snapshot, findings, quality, &[]);
    assert!(report.why_not_a.iter().any(|why| why.contains("a`b")));
    let markdown = report.to_markdown();
    for line in markdown
        .lines()
        .filter(|line| line.starts_with("- Quality") || line.starts_with("- capped"))
    {
        // Every backtick is either escaped or part of a name's code span: no unescaped
        // backtick is left over from a name.
        let unescaped = line.replace("\\`", "");
        assert_eq!(unescaped.matches('`').count() % 2, 0, "{line}");
        assert!(!line.contains("a`b"), "{line}");
        assert!(!line.contains("x``y"), "{line}");
    }
    assert!(markdown.contains("\\`"), "{markdown}");
}
