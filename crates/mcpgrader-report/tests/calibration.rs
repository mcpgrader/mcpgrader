//! Grades every calibration snapshot (47 real servers) and checks the rubric against them.
//!
//! The anchors and the target distribution are in docs/rubric.md. If a rubric change moves
//! one of them, the change needs a reason there. Review the table change with
//! `cargo insta review`, or accept with `INSTA_UPDATE=always`.

use std::collections::BTreeMap;
use std::path::Path;

use mcpgrader_checks::{Grade, run_checks, score_quality};
use mcpgrader_core::Snapshot;
use mcpgrader_report::Report;

fn grade_file(path: &Path) -> Report {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let snapshot: Snapshot = serde_json::from_str(&text).unwrap();
    let findings = run_checks(&snapshot, &[]);
    let quality = score_quality(&snapshot, &findings);
    Report::new(&snapshot, findings, quality, &[])
}

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// Server name (the file stem) to its report, sorted by name.
fn calibration() -> BTreeMap<String, Report> {
    let mut reports = BTreeMap::new();
    for entry in std::fs::read_dir(fixtures().join("calibration/snapshots")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            reports.insert(name, grade_file(&path));
        }
    }
    reports
}

fn grade_of(reports: &BTreeMap<String, Report>, name: &str) -> Grade {
    reports
        .get(name)
        .unwrap_or_else(|| panic!("no calibration snapshot {name}"))
        .grade
}

#[test]
fn there_are_47_calibration_snapshots() {
    assert_eq!(calibration().len(), 47);
}

#[test]
fn anchors_hold() {
    let reports = calibration();
    let one_of = |name: &str, allowed: &[Grade]| {
        let grade = grade_of(&reports, name);
        assert!(allowed.contains(&grade), "{name} graded {grade}");
    };
    one_of("server-everything", &[Grade::A, Grade::B]);
    one_of("remote-deepwiki", &[Grade::A, Grade::B]);
    one_of("mcp-atlassian", &[Grade::C, Grade::D]);
    for name in [
        "atlassian-bitbucket-aashari",
        "atlassian-confluence-aashari",
        "atlassian-jira-aashari",
    ] {
        one_of(name, &[Grade::B, Grade::C]);
    }
}

#[test]
fn reference_fixtures_grade_as_designed() {
    let snapshots = fixtures().join("snapshots");
    assert_eq!(grade_file(&snapshots.join("good.json")).grade, Grade::A);
    assert_eq!(
        grade_file(&snapshots.join("malicious.json")).grade,
        Grade::F
    );
}

#[test]
fn distribution_stays_spread_out() {
    let reports = calibration();
    let total = reports.len() as f64;
    let count = |grades: &[Grade]| {
        reports
            .values()
            .filter(|report| grades.contains(&report.grade))
            .count() as f64
    };
    let a = count(&[Grade::A]) / total;
    let low = count(&[Grade::C, Grade::D, Grade::F]) / total;
    assert!(a <= 0.25, "{:.0}% of servers grade A", a * 100.0);
    assert!(
        low >= 0.30,
        "{:.0}% of servers grade C, D or F",
        low * 100.0
    );
}

#[test]
fn popular_servers_do_not_fall_to_f_on_heuristics() {
    for (name, report) in calibration() {
        if report.grade == Grade::F {
            assert!(
                !report.caps.iter().any(|cap| cap.starts_with("floored")),
                "{name}"
            );
        }
    }
}

#[test]
fn every_server_below_a_says_why() {
    for (name, report) in calibration() {
        assert_eq!(
            report.grade == Grade::A,
            report.why_not_a.is_empty(),
            "{name}: {:?}",
            report.why_not_a
        );
        assert!(report.why_not_a.len() <= 3, "{name}");
    }
}

#[test]
fn displayed_quality_deductions_add_up() {
    for (name, report) in calibration() {
        let Some(quality) = report.scores.quality else {
            continue;
        };
        let shown: u32 = report
            .findings
            .iter()
            .filter(|f| f.category == mcpgrader_core::Category::Quality)
            .filter_map(|f| f.deduction)
            .sum();
        assert_eq!(100 - shown, quality, "{name}");
    }
}

#[test]
fn grade_table() {
    let table: String = calibration()
        .iter()
        .map(|(name, report)| format!("{name} {} {}\n", report.grade, report.score))
        .collect();
    insta::assert_snapshot!(table);
}
