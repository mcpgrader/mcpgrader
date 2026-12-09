//! Scoring and grading for `mcpgrader cli`, rubric `cli-v1`.
//!
//! - Conventions: 100 minus 20 per error and 6 per warn, at most 3 findings per rule counted.
//! - Quality: share-based, like the MCP rubric: per rule `1.45 x W x sqrt(share of probed
//!   commands affected)`, with W = 25, 15, 20 and 12 for CLI101 to CLI104.
//! - Security: 100 minus 40 per error.
//! - Performance: a band on the root help token count, minus 8 when the mean help is over 1,500
//!   tokens per command, minus 10 or 25 for CLI303.
//! - Overall = 0.35 Conventions + 0.30 Quality + 0.20 Performance + 0.15 Security. Conventions
//!   weigh most because they are what a CLI is measured against; help text rarely trips Security.

use std::collections::BTreeSet;

use mcpgrader_core::{CliSnapshot, Confidence, Finding, Severity};

use super::rules::{CliGroup, cli_rule, run_cli_checks, version_not_checked_note};
use super::{CliMetrics, cli_metrics};
use crate::Grade;

/// Printed in every CLI report so results stay comparable over time.
pub const CLI_RUBRIC_VERSION: &str = "cli-v1";

const CONVENTION_DEDUCTIONS: (u32, u32) = (20, 6);
/// Findings of one rule that count towards Conventions.
const CONVENTION_RULE_CAP: usize = 3;
const QUALITY_FACTOR: f64 = 1.45;
const QUALITY_WEIGHTS: [(&str, f64); 4] = [
    ("CLI101", 25.0),
    ("CLI102", 15.0),
    ("CLI103", 20.0),
    ("CLI104", 12.0),
];
const SECURITY_ERROR: u32 = 40;
/// Performance band: the first whose limit the root help o200k tokens do not exceed.
const ROOT_TOKEN_BANDS: [(usize, u32); 4] = [(1_500, 100), (3_000, 94), (5_000, 86), (10_000, 72)];
const ROOT_TOKENS_OVER: u32 = 52;
const HEAVY_MEAN_TOKENS: usize = 1_500;
const HEAVY_MEAN_PENALTY: u32 = 8;
const SLOW_ROOT_PENALTY: (u32, u32) = (25, 10);
/// Weights in percent: Security, Quality, Performance, Conventions.
const WEIGHTS: (u32, u32, u32, u32) = (15, 30, 20, 35);
const WHY_NOT_A_MAX: usize = 3;
const LISTED_COMMANDS: usize = 3;

/// The CLI quality rules and their weights, for documentation.
pub fn quality_weights() -> &'static [(&'static str, f64)] {
    &QUALITY_WEIGHTS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliScores {
    pub conventions: u32,
    pub quality: u32,
    pub security: u32,
    pub performance: u32,
}

/// One probed command as the report lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliCommandSummary {
    pub path: Vec<String>,
    pub description: String,
    /// `o200k_base` tokens of its help.
    pub tokens: usize,
    pub framework: Option<String>,
    pub confidence: Confidence,
    /// 100 minus the weight of each quality rule that found something in this command.
    pub quality: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CliGrading {
    pub findings: Vec<Finding>,
    pub scores: CliScores,
    pub score: u32,
    pub score_exact: f64,
    pub grade: Grade,
    pub caps: Vec<String>,
    pub why_not_a: Vec<String>,
    pub metrics: CliMetrics,
    pub commands: Vec<CliCommandSummary>,
    /// Remarks about what grading did not check. They cost nothing.
    pub notes: Vec<String>,
}

fn by_rule(findings: &[&Finding]) -> Vec<Vec<Finding>> {
    let mut groups: Vec<Vec<Finding>> = Vec::new();
    for finding in findings {
        match groups.iter_mut().find(|group| group[0].id == finding.id) {
            Some(group) => group.push((*finding).clone()),
            None => groups.push(vec![(*finding).clone()]),
        }
    }
    groups
}

fn in_group(findings: &[Finding], group: CliGroup) -> Vec<&Finding> {
    findings
        .iter()
        .filter(|f| cli_rule(&f.id).is_some_and(|rule| rule.group == group))
        .collect()
}

fn conventions_points(findings: &[Finding]) -> Vec<(String, u32)> {
    let (error, warn) = CONVENTION_DEDUCTIONS;
    by_rule(&in_group(findings, CliGroup::Conventions))
        .into_iter()
        .map(|group| {
            let points = group
                .iter()
                .take(CONVENTION_RULE_CAP)
                .map(|f| match f.severity {
                    Severity::Error => error,
                    Severity::Warn => warn,
                    Severity::Info => 0,
                })
                .sum();
            (group[0].id.clone(), points)
        })
        .collect()
}

/// Per quality rule: (id, commands affected, penalty in points). Info findings (low-confidence
/// parses) do not count.
fn quality_penalties(findings: &[Finding], probed: usize) -> Vec<(&'static str, usize, f64)> {
    QUALITY_WEIGHTS
        .iter()
        .map(|(id, weight)| {
            let affected: BTreeSet<usize> = findings
                .iter()
                .filter(|f| f.id == *id && f.severity != Severity::Info)
                .flat_map(|f| f.affected_tools.iter().copied())
                .collect();
            let share = if probed == 0 {
                0.0
            } else {
                affected.len() as f64 / probed as f64
            };
            (*id, affected.len(), QUALITY_FACTOR * weight * share.sqrt())
        })
        .collect()
}

fn security_points(findings: &[Finding]) -> Vec<(String, u32)> {
    by_rule(&in_group(findings, CliGroup::Security))
        .into_iter()
        .map(|group| {
            let errors = group
                .iter()
                .filter(|f| f.severity == Severity::Error)
                .count();
            (group[0].id.clone(), SECURITY_ERROR * errors as u32)
        })
        .collect()
}

/// (score, points lost to the root help size, to its mean size, to CLI303).
fn performance(findings: &[Finding], metrics: &CliMetrics) -> (u32, u32, u32, u32) {
    let tokens = metrics.root_help_tokens.o200k_base;
    let band = ROOT_TOKEN_BANDS
        .iter()
        .find(|(limit, _)| tokens <= *limit)
        .map_or(ROOT_TOKENS_OVER, |(_, score)| *score);
    let mean = metrics
        .help_tree_tokens
        .o200k_base
        .checked_div(metrics.commands_probed)
        .unwrap_or(0);
    let heavy = if mean > HEAVY_MEAN_TOKENS {
        HEAVY_MEAN_PENALTY
    } else {
        0
    };
    let slow = findings
        .iter()
        .filter(|f| f.id == "CLI303")
        .map(|f| match f.severity {
            Severity::Error => SLOW_ROOT_PENALTY.0,
            Severity::Warn => SLOW_ROOT_PENALTY.1,
            Severity::Info => 0,
        })
        .max()
        .unwrap_or(0);
    ((band.saturating_sub(heavy + slow)), 100 - band, heavy, slow)
}

fn overall(scores: &CliScores) -> u32 {
    let weighted = weighted(scores);
    (weighted + 50) / 100
}

fn weighted(scores: &CliScores) -> u32 {
    let (security, quality, performance, conventions) = WEIGHTS;
    security * scores.security
        + quality * scores.quality
        + performance * scores.performance
        + conventions * scores.conventions
}

fn thousands(n: usize) -> String {
    let digits = n.to_string().into_bytes();
    let groups: Vec<&str> = digits
        .rchunks(3)
        .rev()
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or_default())
        .collect();
    groups.join(",")
}

/// `CLI007 on a, b +2 more`, or just the id when it is about the CLI as a whole.
fn describe(snapshot: &CliSnapshot, group: &[Finding]) -> String {
    let id = &group[0].id;
    let mut labels: Vec<&str> = Vec::new();
    for finding in group {
        if let Some(tool) = finding.tool.as_deref()
            && tool != snapshot.name
            && !labels.contains(&tool)
        {
            labels.push(tool);
        }
    }
    if labels.is_empty() {
        return id.clone();
    }
    let shown: Vec<String> = labels
        .iter()
        .take(LISTED_COMMANDS)
        .map(|label| mcpgrader_core::excerpt(label, 40))
        .collect();
    let more = labels.len().saturating_sub(LISTED_COMMANDS);
    let tail = if more > 0 {
        format!(" +{more} more")
    } else {
        String::new()
    };
    format!("{id} on {}{tail}", shown.join(", "))
}

fn score_all(
    findings: &[Finding],
    metrics: &CliMetrics,
) -> (CliScores, Vec<(&'static str, usize, f64)>) {
    let conventions: u32 = conventions_points(findings).iter().map(|(_, p)| p).sum();
    let penalties = quality_penalties(findings, metrics.commands_probed);
    let quality_lost: f64 = penalties.iter().map(|(_, _, p)| p).sum();
    let security: u32 = security_points(findings).iter().map(|(_, p)| p).sum();
    let (performance, ..) = performance(findings, metrics);
    (
        CliScores {
            conventions: 100u32.saturating_sub(conventions),
            quality: (100.0 - quality_lost).max(0.0).round() as u32,
            security: 100u32.saturating_sub(security),
            performance,
        },
        penalties,
    )
}

/// Run every CLI check except those in `disabled`, then score and grade the result.
pub fn grade_cli(snapshot: &CliSnapshot, disabled: &[String]) -> CliGrading {
    let metrics = cli_metrics(snapshot);
    let mut findings = run_cli_checks(snapshot, &metrics, disabled);
    let (scores, penalties) = score_all(&findings, &metrics);

    // A quality rule's penalty is shown once, on its first finding; the rest show 0.
    for (id, _, penalty) in &penalties {
        let mut first = true;
        for finding in findings.iter_mut().filter(|f| f.id == *id) {
            finding.deduction = Some(if first { penalty.round() as u32 } else { 0 });
            first = false;
        }
    }

    let score = overall(&scores);
    let by_score = Grade::from_score(score);
    let mut caps: Vec<(Grade, String)> = Vec::new();
    let errors: Vec<&Finding> = findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .collect();
    if !errors.is_empty() {
        let ids: Vec<String> = by_rule(&errors)
            .iter()
            .map(|group| describe(snapshot, group))
            .collect();
        let grade = if errors.len() == 1 {
            Grade::B
        } else {
            Grade::C
        };
        caps.push((
            grade,
            format!(
                "capped at {grade}: {} error{} ({})",
                errors.len(),
                if errors.len() == 1 { "" } else { "s" },
                ids.join("; ")
            ),
        ));
    }
    let error_ids: BTreeSet<&str> = errors.iter().map(|f| f.id.as_str()).collect();
    for id in ["CLI201", "CLI202", "CLI203"] {
        if error_ids.contains(id) {
            let (grade, what) = match id {
                "CLI201" => (Grade::D, "hidden instructions in help text"),
                "CLI202" => (Grade::D, "suspicious Unicode in help text"),
                _ => (Grade::D, "control characters in help text"),
            };
            caps.push((grade, format!("capped at {grade}: {id} ({what})")));
        }
    }
    let no_help = error_ids.contains("CLI001");
    if no_help {
        caps.push((
            Grade::F,
            "capped at F: CLI001 (no help form works)".to_string(),
        ));
    }
    let root_timeout = snapshot.root_help.iter().any(|run| run.timed_out);
    if root_timeout {
        caps.push((Grade::F, "capped at F: root help timed out".to_string()));
    }
    let mut grade = caps
        .iter()
        .fold(by_score, |grade, (cap, _)| grade.max(*cap));
    let mut cap_lines: Vec<String> = caps.iter().map(|(_, line)| line.clone()).collect();

    // F must not rest on heuristics alone.
    let forced =
        no_help || root_timeout || ["CLI202", "CLI203"].iter().any(|id| error_ids.contains(id));
    if grade == Grade::F && !forced {
        let measured: Vec<Finding> = findings
            .iter()
            .filter(|f| {
                f.severity == Severity::Error || cli_rule(&f.id).is_none_or(|rule| !rule.heuristic)
            })
            .cloned()
            .collect();
        let (rescored, _) = score_all(&measured, &metrics);
        if Grade::from_score(overall(&rescored)) != Grade::F {
            grade = Grade::D;
            cap_lines.push("floored at D: F would rest on heuristic findings".to_string());
        }
    }

    let why_not_a = why_not_a(
        snapshot, &findings, &scores, &penalties, &metrics, score, grade, &cap_lines,
    );
    let commands = summaries(snapshot, &metrics, &findings);
    let notes = if disabled.iter().any(|id| id.eq_ignore_ascii_case("CLI003")) {
        Vec::new()
    } else {
        version_not_checked_note(snapshot).into_iter().collect()
    };
    CliGrading {
        findings,
        scores,
        score,
        score_exact: (f64::from(weighted(&scores)) / 100.0 * 10_000.0).round() / 10_000.0,
        grade,
        caps: cap_lines,
        why_not_a,
        metrics,
        commands,
        notes,
    }
}

fn summaries(
    snapshot: &CliSnapshot,
    metrics: &CliMetrics,
    findings: &[Finding],
) -> Vec<CliCommandSummary> {
    snapshot
        .commands
        .iter()
        .enumerate()
        .filter(|(_, command)| command.probed())
        .map(|(index, command)| {
            let lost: f64 = QUALITY_WEIGHTS
                .iter()
                .filter(|(id, _)| {
                    findings.iter().any(|f| {
                        f.id == *id
                            && f.severity != Severity::Info
                            && f.affected_tools.contains(&index)
                    })
                })
                .map(|(_, weight)| weight)
                .sum();
            CliCommandSummary {
                path: command.path.clone(),
                description: command.parsed.description.clone().unwrap_or_default(),
                tokens: metrics.per_command.get(index).copied().unwrap_or(0),
                framework: command.parsed.framework.clone(),
                confidence: command.parsed.confidence,
                quality: (100.0 - lost).max(0.0).round() as u32,
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn why_not_a(
    snapshot: &CliSnapshot,
    findings: &[Finding],
    scores: &CliScores,
    penalties: &[(&'static str, usize, f64)],
    metrics: &CliMetrics,
    score: u32,
    grade: Grade,
    caps: &[String],
) -> Vec<String> {
    if grade == Grade::A {
        return Vec::new();
    }
    let (w_security, w_quality, w_performance, w_conventions) = WEIGHTS;
    let mut reasons: Vec<(f64, String)> = Vec::new();
    let loss = |weight: u32, score: u32| f64::from(weight) * f64::from(100 - score);

    if scores.security < 100 {
        let mut parts: Vec<(u32, String)> = by_rule(&in_group(findings, CliGroup::Security))
            .iter()
            .filter_map(|group| {
                let points = SECURITY_ERROR
                    * group
                        .iter()
                        .filter(|f| f.severity == Severity::Error)
                        .count() as u32;
                (points > 0).then(|| (points, format!("{} (-{points})", describe(snapshot, group))))
            })
            .collect();
        parts.sort_by_key(|(points, _)| std::cmp::Reverse(*points));
        let text: Vec<String> = parts.into_iter().take(2).map(|(_, text)| text).collect();
        reasons.push((
            loss(w_security, scores.security),
            format!("Security {}: {}", scores.security, text.join(", ")),
        ));
    }
    if scores.quality < 100 {
        let mut parts: Vec<(f64, String)> = penalties
            .iter()
            .filter(|(_, _, penalty)| penalty.round() >= 1.0)
            .map(|(id, affected, penalty)| {
                (
                    *penalty,
                    format!(
                        "{id} on {affected} of {} commands (-{})",
                        metrics.commands_probed,
                        penalty.round() as u32
                    ),
                )
            })
            .collect();
        parts.sort_by(|a, b| b.0.total_cmp(&a.0));
        let text: Vec<String> = parts.into_iter().take(2).map(|(_, text)| text).collect();
        reasons.push((
            loss(w_quality, scores.quality),
            format!("Quality {}: {}", scores.quality, text.join(", ")),
        ));
    }
    if scores.performance < 100 {
        let (_, size, heavy, slow) = performance(findings, metrics);
        let mut parts: Vec<String> = Vec::new();
        if size > 0 {
            parts.push(format!(
                "root help is {} tokens (-{size})",
                thousands(metrics.root_help_tokens.o200k_base)
            ));
        }
        if heavy > 0 {
            parts.push(format!(
                "{} tokens per command on average (-{heavy})",
                thousands(
                    metrics
                        .help_tree_tokens
                        .o200k_base
                        .checked_div(metrics.commands_probed)
                        .unwrap_or(0)
                )
            ));
        }
        if slow > 0 {
            parts.push(format!("CLI303 slow root help (-{slow})"));
        }
        reasons.push((
            loss(w_performance, scores.performance),
            format!("Performance {}: {}", scores.performance, parts.join(", ")),
        ));
    }
    if scores.conventions < 100 {
        let mut parts: Vec<(u32, String)> = conventions_points(findings)
            .into_iter()
            .filter(|(_, points)| *points > 0)
            .map(|(id, points)| {
                let group: Vec<Finding> = findings.iter().filter(|f| f.id == id).cloned().collect();
                (
                    points,
                    format!("{} (-{points})", describe(snapshot, &group)),
                )
            })
            .collect();
        parts.sort_by_key(|(points, _)| std::cmp::Reverse(*points));
        let text: Vec<String> = parts.into_iter().take(2).map(|(_, text)| text).collect();
        reasons.push((
            loss(w_conventions, scores.conventions),
            format!("Conventions {}: {}", scores.conventions, text.join(", ")),
        ));
    }
    reasons.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut out: Vec<String> = Vec::new();
    if grade.is_below(Grade::from_score(score))
        && let Some(cap) = caps.first_binding(grade)
    {
        out.push(format!("Grade held at {grade}: {cap}"));
    }
    out.extend(reasons.into_iter().map(|(_, text)| text));
    out.truncate(WHY_NOT_A_MAX);
    out
}

/// The cap or floor line that holds the grade at `grade`.
trait FirstBinding {
    fn first_binding(&self, grade: Grade) -> Option<&str>;
}

impl FirstBinding for [String] {
    fn first_binding(&self, grade: Grade) -> Option<&str> {
        self.iter().map(String::as_str).find(|line| {
            line.starts_with(&format!("capped at {grade}")) || line.starts_with("floored")
        })
    }
}
