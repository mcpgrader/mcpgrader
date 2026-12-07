//! Category scores, the overall score, the letter grade and the caps on it.
//!
//! The formula is in docs/design.md section 4. Quality scores come from
//! [`crate::score_quality`]; the other categories are 100 minus a deduction per finding.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use mcpgrader_core::{Category, Era, Finding, Severity, Snapshot, failed_list_method};
use serde::Serialize;

use crate::QualityScores;
use crate::metrics::tools_list_metrics;

/// Points taken off per finding, by severity: (error, warn, info).
const SPEC_DEDUCTIONS: (u32, u32, u32) = (15, 5, 1);
const SECURITY_DEDUCTIONS: (u32, u32, u32) = (25, 8, 2);
const PERFORMANCE_DEDUCTIONS: (u32, u32, u32) = (20, 7, 0);

/// The most one security rule can take off through warnings and infos combined.
/// Without it, one noisy rule (say, 12 parameters that all trip SEC006) would
/// drag the score to zero even though it is a single kind of concern. Errors are
/// not capped: they still cost their full amount and cap the grade at C.
const SECURITY_RULE_CAP: u32 = 16;

/// A tool list under this many `o200k_base` tokens earns [`SMALL_LIST_BONUS`] Performance points.
const SMALL_LIST_TOKENS: usize = 2_000;
const SMALL_LIST_BONUS: i32 = 5;

/// Overall = 0.30 Spec + 0.30 Quality + 0.25 Security + 0.15 Performance.
const SPEC_WEIGHT: f64 = 0.30;
const QUALITY_WEIGHT: f64 = 0.30;
const SECURITY_WEIGHT: f64 = 0.25;
const PERFORMANCE_WEIGHT: f64 = 0.15;

/// A letter grade. `A` is the best, so the derived order puts better grades first:
/// `Grade::A < Grade::F`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Grade {
    A,
    B,
    C,
    D,
    F,
}

impl Grade {
    /// A for 90 and up, then B, C and D at 80, 70 and 60, otherwise F.
    pub fn from_score(score: u32) -> Self {
        match score {
            90.. => Self::A,
            80..=89 => Self::B,
            70..=79 => Self::C,
            60..=69 => Self::D,
            _ => Self::F,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::F => "F",
        }
    }

    /// Whether this grade is worse than `other`.
    pub fn is_below(self, other: Self) -> bool {
        self > other
    }
}

impl FromStr for Grade {
    type Err = String;

    /// Parse a single letter, `A` to `F`, in either case.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.to_ascii_uppercase().as_str() {
            "A" => Ok(Self::A),
            "B" => Ok(Self::B),
            "C" => Ok(Self::C),
            "D" => Ok(Self::D),
            "F" => Ok(Self::F),
            _ => Err(format!(
                "`{text}` is not a grade, expected one of A, B, C, D, F"
            )),
        }
    }
}

impl fmt::Display for Grade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The four category scores, each 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CategoryScores {
    pub spec: u32,
    /// `None` for a server with no tools.
    pub quality: Option<u32>,
    pub security: u32,
    pub performance: u32,
}

/// The overall result for one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grading {
    pub scores: CategoryScores,
    /// Weighted overall score, 0 to 100, before any cap.
    pub score: u32,
    /// The letter after caps are applied.
    pub grade: Grade,
    /// Why the grade was lowered, e.g. `capped at C: SEC002 (suspicious unicode)`.
    pub caps: Vec<String>,
}

/// Points taken off for every finding in `category`.
///
/// With `rule_cap`, the warn and info deductions of each rule id add up to at
/// most that many points. Errors always count in full.
fn deductions(
    findings: &[Finding],
    category: Category,
    (error, warn, info): (u32, u32, u32),
    rule_cap: Option<u32>,
) -> u32 {
    let mut error_points = 0;
    // Warn and info points so far, per rule id.
    let mut soft_points: BTreeMap<&str, u32> = BTreeMap::new();
    for finding in findings.iter().filter(|f| f.category == category) {
        match finding.severity {
            Severity::Error => error_points += error,
            Severity::Warn => *soft_points.entry(&finding.id).or_default() += warn,
            Severity::Info => *soft_points.entry(&finding.id).or_default() += info,
        }
    }
    let soft_total: u32 = soft_points
        .values()
        .map(|points| rule_cap.map_or(*points, |cap| (*points).min(cap)))
        .sum();
    error_points + soft_total
}

/// 100 minus the deductions for every finding in `category`, floored at 0.
fn deduct(
    findings: &[Finding],
    category: Category,
    weights: (u32, u32, u32),
    rule_cap: Option<u32>,
) -> u32 {
    100u32.saturating_sub(deductions(findings, category, weights, rule_cap))
}

/// Weighted mean of the category scores. Without a quality score the other
/// weights are scaled up so they still add to 1.
fn overall(scores: &CategoryScores) -> u32 {
    let mut weighted = SPEC_WEIGHT * f64::from(scores.spec)
        + SECURITY_WEIGHT * f64::from(scores.security)
        + PERFORMANCE_WEIGHT * f64::from(scores.performance);
    let mut weights = SPEC_WEIGHT + SECURITY_WEIGHT + PERFORMANCE_WEIGHT;
    if let Some(quality) = scores.quality {
        weighted += QUALITY_WEIGHT * f64::from(quality);
        weights += QUALITY_WEIGHT;
    }
    (weighted / weights).round() as u32
}

/// Points added to Performance for a tool list under [`SMALL_LIST_TOKENS`] `o200k_base` tokens.
/// Only a server with no PERF warning or error earns it.
fn token_bonus(snapshot: &Snapshot, findings: &[Finding]) -> i32 {
    let perf_problem = findings
        .iter()
        .any(|f| f.category == Category::Performance && f.severity != Severity::Info);
    if !perf_problem
        && !snapshot.tools.is_empty()
        && tools_list_metrics(snapshot).tokens.o200k_base < SMALL_LIST_TOKENS
    {
        SMALL_LIST_BONUS
    } else {
        0
    }
}

/// Performance score: 100 minus deductions plus the bonus, clamped to 0..=100.
fn performance_score(snapshot: &Snapshot, findings: &[Finding]) -> u32 {
    let deducted = deductions(
        findings,
        Category::Performance,
        PERFORMANCE_DEDUCTIONS,
        None,
    );
    let score = 100 - i64::from(deducted) + i64::from(token_bonus(snapshot, findings));
    score.clamp(0, 100) as u32
}

/// Short label for a security rule, used in cap messages.
fn security_label(id: &str) -> &'static str {
    match id {
        "SEC001" => "suspicious hidden instructions",
        "SEC002" => "suspicious unicode",
        "SEC003" => "terminal control characters",
        "SEC008" => "tools changed since lockfile",
        _ => "security error",
    }
}

/// Names of lists that failed to load, from probe errors built by
/// [`mcpgrader_core::list_failure`], e.g. `tools/list failed: timed out`.
fn failed_lists(errors: &[String]) -> Vec<&'static str> {
    errors
        .iter()
        .filter_map(|error| failed_list_method(error))
        .collect()
}

/// Score and grade a snapshot from its findings and quality scores.
pub fn grade(snapshot: &Snapshot, findings: &[Finding], quality: &QualityScores) -> Grading {
    // Migration findings count as Spec findings for a server that claims
    // 2026-07-28. For a legacy server they are readiness information only.
    let spec_findings: Vec<Finding> = findings
        .iter()
        .filter_map(|finding| match finding.category {
            Category::Spec => Some(finding.clone()),
            Category::Migration if snapshot.era != Era::Legacy => Some(Finding {
                category: Category::Spec,
                ..finding.clone()
            }),
            _ => None,
        })
        .collect();
    let scores = CategoryScores {
        spec: deduct(&spec_findings, Category::Spec, SPEC_DEDUCTIONS, None),
        quality: quality.overall,
        security: deduct(
            findings,
            Category::Security,
            SECURITY_DEDUCTIONS,
            Some(SECURITY_RULE_CAP),
        ),
        performance: performance_score(snapshot, findings),
    };
    let score = overall(&scores);
    let mut grade = Grade::from_score(score);
    let mut caps = Vec::new();

    // Any security error caps the grade at C. The cap is listed even when the
    // score already puts the grade there, so the report says why security matters.
    let security_errors: BTreeSet<&str> = findings
        .iter()
        .filter(|f| f.category == Category::Security && f.severity == Severity::Error)
        .map(|f| f.id.as_str())
        .collect();
    if !security_errors.is_empty() {
        caps.extend(
            security_errors
                .iter()
                .map(|id| format!("capped at C: {id} ({})", security_label(id))),
        );
        grade = grade.max(Grade::C);
    }

    // A list that failed to load means the server was not graded on what it offers.
    let failed = failed_lists(&snapshot.errors);
    if !failed.is_empty() {
        caps.extend(
            failed
                .iter()
                .map(|method| format!("capped at F: {method} failed")),
        );
        grade = Grade::F;
    }

    Grading {
        scores,
        score,
        grade,
        caps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{good_tool, snapshot_with_tools};
    use crate::{run_checks, score_quality};

    fn finding(id: &str, severity: Severity, category: Category) -> Finding {
        Finding::new(id, severity, category, "m")
    }

    fn grading_for(snapshot: &Snapshot, findings: &[Finding]) -> Grading {
        grade(snapshot, findings, &score_quality(snapshot, findings))
    }

    #[test]
    fn small_tool_list_earns_a_performance_bonus_only_without_perf_warnings() {
        let small = snapshot_with_tools(vec![good_tool("a")]);
        assert_eq!(token_bonus(&small, &[]), 5);
        assert_eq!(grading_for(&small, &[]).scores.performance, 100);
        let info = [finding("P", Severity::Info, Category::Performance)];
        assert_eq!(token_bonus(&small, &info), 5);
        assert_eq!(grading_for(&small, &info).scores.performance, 100);
        let one_warn = [finding("P", Severity::Warn, Category::Performance)];
        assert_eq!(token_bonus(&small, &one_warn), 0);
        assert_eq!(grading_for(&small, &one_warn).scores.performance, 93);
        let one_error = [finding("P", Severity::Error, Category::Performance)];
        assert_eq!(grading_for(&small, &one_error).scores.performance, 80);
        // A warning from another category does not take the bonus away.
        let other = [finding("Q", Severity::Warn, Category::Quality)];
        assert_eq!(token_bonus(&small, &other), 5);
        assert_eq!(token_bonus(&snapshot_with_tools(vec![]), &[]), 0);
        let huge = snapshot_with_tools(vec![
            serde_json::json!({ "name": "x", "description": "word ".repeat(3_000) }),
        ]);
        assert_eq!(token_bonus(&huge, &[]), 0);
    }

    #[test]
    fn performance_score_is_clamped_after_the_bonus() {
        let small = snapshot_with_tools(vec![good_tool("a")]);
        let many: Vec<Finding> = (0..10)
            .map(|_| finding("P", Severity::Error, Category::Performance))
            .collect();
        assert_eq!(performance_score(&small, &many), 0);
    }

    #[test]
    fn migration_findings_count_towards_spec_only_for_modern_servers() {
        let findings = vec![
            finding("MIG003", Severity::Error, Category::Migration),
            finding("MIG005", Severity::Warn, Category::Migration),
        ];
        let mut snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        assert_eq!(grading_for(&snapshot, &findings).scores.spec, 100);
        snapshot.era = Era::Modern;
        assert_eq!(grading_for(&snapshot, &findings).scores.spec, 80);
        // A legacy server's migration findings are info: they never cost points either way.
        let notes = vec![finding("MIG001", Severity::Info, Category::Migration)];
        snapshot.era = Era::Legacy;
        assert_eq!(grading_for(&snapshot, &notes).scores.spec, 100);
    }

    #[test]
    fn deductions_per_category_floor_at_zero() {
        let spec = vec![
            finding("S", Severity::Error, Category::Spec),
            finding("S", Severity::Warn, Category::Spec),
            finding("S", Severity::Info, Category::Spec),
        ];
        assert_eq!(deduct(&spec, Category::Spec, SPEC_DEDUCTIONS, None), 79);
        let security = vec![
            finding("S", Severity::Error, Category::Security),
            finding("S", Severity::Warn, Category::Security),
            finding("S", Severity::Info, Category::Security),
        ];
        assert_eq!(
            deduct(&security, Category::Security, SECURITY_DEDUCTIONS, None),
            65
        );
        let perf = vec![
            finding("P", Severity::Error, Category::Performance),
            finding("P", Severity::Warn, Category::Performance),
        ];
        assert_eq!(
            deduct(&perf, Category::Performance, PERFORMANCE_DEDUCTIONS, None),
            73
        );
        let many = vec![finding("S", Severity::Error, Category::Security); 5];
        assert_eq!(
            deduct(
                &many,
                Category::Security,
                SECURITY_DEDUCTIONS,
                Some(SECURITY_RULE_CAP)
            ),
            0
        );
    }

    #[test]
    fn warns_and_infos_are_capped_per_rule_but_errors_are_not() {
        let cap = Some(SECURITY_RULE_CAP);
        let security = Category::Security;
        // Ten SEC006 warns would cost 80, but one rule stops at the cap.
        let warns = vec![finding("SEC006", Severity::Warn, security); 10];
        assert_eq!(deduct(&warns, security, SECURITY_DEDUCTIONS, cap), 84);
        // A different rule has its own cap.
        let mut two_rules = warns.clone();
        two_rules.extend(vec![finding("SEC007", Severity::Info, security); 3]);
        assert_eq!(deduct(&two_rules, security, SECURITY_DEDUCTIONS, cap), 78);
        // Errors on the same rule id still count in full.
        let mut with_error = warns;
        with_error.push(finding("SEC006", Severity::Error, security));
        assert_eq!(deduct(&with_error, security, SECURITY_DEDUCTIONS, cap), 59);
    }

    #[test]
    fn letter_bands() {
        let letters: Vec<_> = [100, 90, 89, 80, 79, 70, 69, 60, 59, 0]
            .map(|score| Grade::from_score(score).as_str())
            .into();
        assert_eq!(letters, ["A", "A", "B", "B", "C", "C", "D", "D", "F", "F"]);
    }

    #[test]
    fn parses_letters() {
        assert_eq!("b".parse(), Ok(Grade::B));
        assert!("E".parse::<Grade>().is_err());
        assert!(Grade::C.is_below(Grade::B));
        assert!(!Grade::B.is_below(Grade::B));
    }

    #[test]
    fn overall_uses_the_weights_and_rescales_without_quality() {
        let scores = CategoryScores {
            spec: 80,
            quality: Some(60),
            security: 100,
            performance: 50,
        };
        // 24 + 18 + 25 + 7.5 = 74.5, rounded to 75.
        assert_eq!(overall(&scores), 75);
        let no_quality = CategoryScores {
            quality: None,
            ..scores
        };
        // (24 + 25 + 7.5) / 0.7 = 80.7.
        assert_eq!(overall(&no_quality), 81);
    }

    #[test]
    fn a_clean_server_gets_an_a() {
        let snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        let findings = run_checks(&snapshot, &[]);
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.score, 100);
        assert_eq!(grading.grade, Grade::A);
        assert!(grading.caps.is_empty());
    }

    #[test]
    fn a_security_error_caps_at_c() {
        let snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        let findings = vec![finding("SEC002", Severity::Error, Category::Security)];
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.grade, Grade::C);
        assert_eq!(grading.caps, ["capped at C: SEC002 (suspicious unicode)"]);
    }

    #[test]
    fn a_cap_never_raises_a_grade() {
        let snapshot = snapshot_with_tools(vec![]);
        let mut findings = vec![finding("SEC001", Severity::Error, Category::Security)];
        findings.extend(vec![finding("SPEC002", Severity::Error, Category::Spec); 7]);
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.grade, Grade::F);
        assert_eq!(grading.caps.len(), 1);
    }

    #[test]
    fn a_failed_list_gives_f() {
        let mut snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        snapshot.errors = vec!["tools/list failed: timed out after 10s".into()];
        let grading = grading_for(&snapshot, &[]);
        assert_eq!(grading.grade, Grade::F);
        assert_eq!(grading.caps, ["capped at F: tools/list failed"]);

        snapshot.errors = vec!["resources/templates/list failed: boom".into()];
        assert_eq!(grading_for(&snapshot, &[]).grade, Grade::F);
    }

    #[test]
    fn server_text_cannot_fake_a_failed_list() {
        let mut snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        snapshot.errors = vec![
            "server said: tools/list failed: x".into(),
            "evil/list failed: x".into(),
            "second tools/list pass skipped: x".into(),
        ];
        assert_eq!(grading_for(&snapshot, &[]).grade, Grade::A);
    }

    #[test]
    fn other_probe_errors_do_not_cap() {
        let mut snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        snapshot.errors = vec!["server did not report its version".into()];
        assert_eq!(grading_for(&snapshot, &[]).grade, Grade::A);
    }

    #[test]
    fn a_sec008_error_caps_the_grade_with_its_own_label() {
        let snapshot = snapshot_with_tools(vec![good_tool("a")]);
        let findings = vec![finding("SEC008", Severity::Error, Category::Security)];
        let grading = grading_for(&snapshot, &findings);
        assert!(grading.grade >= Grade::C);
        assert_eq!(
            grading.caps,
            ["capped at C: SEC008 (tools changed since lockfile)"]
        );
    }
}
