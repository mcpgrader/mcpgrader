//! Category scores, the overall score, the letter grade and the caps on it.
//!
//! The formula is in docs/rubric.md. Quality comes from [`crate::score_quality`];
//! Security, Spec and Performance are 100 minus the points their findings and the
//! token size of the tool list cost.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use mcpgrader_core::{Category, Era, Finding, Severity, Snapshot, excerpt, failed_list_method};
use serde::Serialize;

use crate::QualityScores;
use crate::metrics::tools_list_metrics;
use crate::rubric::HEURISTIC_RULES;
use crate::scoring::{rule_penalties, whole_points};

/// Points taken off per Spec finding, by severity: (error, warn, info).
const SPEC_DEDUCTIONS: (u32, u32, u32) = (20, 6, 1);
/// Points taken off per Security finding, by severity: (error, warn, info).
const SECURITY_DEDUCTIONS: (u32, u32, u32) = (40, 15, 3);
/// The most one security rule can take off through its warnings, and through its infos.
/// Without it one noisy rule (say, 12 parameters that all trip SEC006) would drag the
/// score to zero. Errors are not capped.
const SECURITY_WARN_CAP: u32 = 30;
const SECURITY_INFO_CAP: u32 = 6;
/// Points taken off per PERF001/PERF002/PERF003 finding: (error, warn).
const PERFORMANCE_DEDUCTIONS: (u32, u32) = (25, 10);

/// Performance starts from the first band whose limit the `tools/list` o200k token
/// count does not exceed. Above the last limit the score is [`TOKENS_OVER_SCORE`].
const TOKEN_BANDS: [(usize, u32); 5] = [
    (1_500, 100),
    (3_000, 94),
    (5_000, 86),
    (10_000, 72),
    (20_000, 52),
];
const TOKENS_OVER_SCORE: u32 = 30;
/// More tokens per tool than this takes off [`HEAVY_TOOL_PENALTY`]; more than the
/// lower limit takes off [`MEDIUM_TOOL_PENALTY`].
const HEAVY_TOOL_TOKENS: usize = 600;
const MEDIUM_TOOL_TOKENS: usize = 300;
const HEAVY_TOOL_PENALTY: u32 = 16;
const MEDIUM_TOOL_PENALTY: u32 = 8;
/// A tool list over this many tokens caps the grade at C.
const TOKEN_CAP_TOKENS: usize = 20_000;

/// Overall = 0.30 Security + 0.30 Quality + 0.25 Performance + 0.15 Spec, in percent so the
/// arithmetic stays in integers. They add up to [`WEIGHT_TOTAL`].
const SECURITY_WEIGHT: u32 = 30;
const QUALITY_WEIGHT: u32 = 30;
const PERFORMANCE_WEIGHT: u32 = 25;
const SPEC_WEIGHT: u32 = 15;
const WEIGHT_TOTAL: u32 = SECURITY_WEIGHT + QUALITY_WEIGHT + PERFORMANCE_WEIGHT + SPEC_WEIGHT;

/// Most tool or parameter names a reason lists before it says "+N more".
const LISTED_NAMES: usize = 3;
/// Characters of one listed name.
const LISTED_NAME_CHARS: usize = 40;
/// Characters of a finding's message in a reason.
const LISTED_MESSAGE_CHARS: usize = 80;
/// Most reasons in `why_not_a`.
const WHY_NOT_A_MAX: usize = 3;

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

/// A piece of a cap or reason line: our own words, or a name that came from the server
/// (a tool, or a tool and parameter), which a renderer must treat as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Name(String),
}

/// A cap or reason line as parts, so a renderer can tell our words from server names.
pub type Line = Vec<Part>;

/// A line as plain text, the form the JSON report and the terminal use.
pub fn plain(line: &[Part]) -> String {
    line.iter()
        .map(|part| match part {
            Part::Text(text) | Part::Name(text) => text.as_str(),
        })
        .collect()
}

fn text(text: impl Into<String>) -> Part {
    Part::Text(text.into())
}

/// `lines` joined by `separator`.
fn join(lines: Vec<Line>, separator: &str) -> Line {
    let mut out = Line::new();
    for (i, line) in lines.into_iter().enumerate() {
        if i > 0 {
            out.push(text(separator));
        }
        out.extend(line);
    }
    out
}

/// The overall result for one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grading {
    pub scores: CategoryScores,
    /// Weighted overall score, 0 to 100, before any cap.
    pub score: u32,
    /// The letter after caps are applied.
    pub grade: Grade,
    /// Why the grade was lowered, e.g. `capped at C: 2 errors (SPEC002 on a, b)`.
    pub caps: Vec<String>,
    /// The biggest reasons the grade is below A, at most three, biggest first. Empty for an A.
    pub why_not_a: Vec<String>,
    /// `caps` as parts, with server names kept apart from our words.
    pub caps_parts: Vec<Line>,
    /// `why_not_a` as parts.
    pub why_not_a_parts: Vec<Line>,
}

/// The score a server gets at most for each grade: the top of its band.
fn ceiling(grade: Grade) -> u32 {
    match grade {
        Grade::A => 100,
        Grade::B => 89,
        Grade::C => 79,
        Grade::D => 69,
        Grade::F => 59,
    }
}

/// `1 tool` or `3 tools`.
pub fn tools_noun(n: usize) -> String {
    format!("{n} tool{}", if n == 1 { "" } else { "s" })
}

/// `6812` as `6,812`.
fn thousands(n: usize) -> String {
    let digits = n.to_string().into_bytes();
    let groups: Vec<&str> = digits
        .rchunks(3)
        .rev()
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or_default())
        .collect();
    groups.join(",")
}

/// The part of a pointer after `/properties/`, e.g. `url` in `/tools/2/inputSchema/properties/url`.
fn pointer_param(pointer: &str) -> Option<String> {
    let rest = pointer.split("/properties/").nth(1)?;
    let segment = rest.split('/').next()?;
    Some(segment.replace("~1", "/").replace("~0", "~"))
}

fn tool_name(snapshot: &Snapshot, index: usize) -> String {
    snapshot
        .tools
        .get(index)
        .and_then(|tool| tool.get("name"))
        .and_then(serde_json::Value::as_str)
        .map_or_else(
            || format!("tools[{index}]"),
            |name| excerpt(name, LISTED_NAME_CHARS),
        )
}

/// `a, b, c +2 more`, each name a [`Part::Name`].
fn list_names(names: &[String]) -> Line {
    let shown: Vec<Line> = names
        .iter()
        .take(LISTED_NAMES)
        .map(|name| vec![Part::Name(name.clone())])
        .collect();
    let mut line = join(shown, ", ");
    let more = names.len().saturating_sub(LISTED_NAMES);
    if more > 0 {
        line.push(text(format!(" +{more} more")));
    }
    line
}

/// A rule's findings in a sentence a reader can check: `SEC006 on a.url, b.url`,
/// `SPEC002 x3` when no finding names a tool, or the id and message of a single one.
fn describe(snapshot: &Snapshot, group: &[&Finding], with_message: bool) -> Line {
    let id = &group[0].id;
    let mut labels: Vec<String> = Vec::new();
    for finding in group {
        let mut found: Vec<String> = finding
            .affected_tools
            .iter()
            .map(|&index| tool_name(snapshot, index))
            .collect();
        if found.is_empty()
            && let Some(tool) = finding.tool.as_deref()
        {
            let tool = excerpt(tool, LISTED_NAME_CHARS);
            found.push(
                match finding.json_pointer.as_deref().and_then(pointer_param) {
                    Some(param) => format!("{tool}.{}", excerpt(&param, LISTED_NAME_CHARS)),
                    None => tool,
                },
            );
        }
        for label in found {
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
    }
    if !labels.is_empty() {
        let mut line = vec![text(format!("{id} on "))];
        line.extend(list_names(&labels));
        line
    } else if group.len() > 1 {
        vec![text(format!("{id} x{}", group.len()))]
    } else if with_message {
        vec![text(format!(
            "{id}: {}",
            excerpt(&group[0].message, LISTED_MESSAGE_CHARS)
        ))]
    } else {
        vec![text(id.clone())]
    }
}

/// The findings of `findings` grouped by rule id, in the order the rules first appear.
fn by_rule<'a>(findings: &[&'a Finding]) -> Vec<Vec<&'a Finding>> {
    let mut groups: Vec<Vec<&Finding>> = Vec::new();
    for finding in findings {
        match groups.iter_mut().find(|group| group[0].id == finding.id) {
            Some(group) => group.push(finding),
            None => groups.push(vec![finding]),
        }
    }
    groups
}

fn count_severity(group: &[&Finding], severity: Severity) -> u32 {
    group.iter().filter(|f| f.severity == severity).count() as u32
}

/// Points one rule's findings take off Security.
fn security_points(group: &[&Finding]) -> u32 {
    let (error, warn, info) = SECURITY_DEDUCTIONS;
    count_severity(group, Severity::Error) * error
        + (count_severity(group, Severity::Warn) * warn).min(SECURITY_WARN_CAP)
        + (count_severity(group, Severity::Info) * info).min(SECURITY_INFO_CAP)
}

/// Points one rule's findings take off Spec.
fn spec_points(group: &[&Finding]) -> u32 {
    let (error, warn, info) = SPEC_DEDUCTIONS;
    count_severity(group, Severity::Error) * error
        + count_severity(group, Severity::Warn) * warn
        + count_severity(group, Severity::Info) * info
}

/// Points one rule's findings take off Performance, for the rules other than PERF004 and PERF005.
fn performance_points(group: &[&Finding]) -> u32 {
    let (error, warn) = PERFORMANCE_DEDUCTIONS;
    count_severity(group, Severity::Error) * error + count_severity(group, Severity::Warn) * warn
}

/// What the size of the tool list costs Performance: the token band and the per-tool average.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TokenScore {
    tokens: usize,
    tools: usize,
    band: u32,
    heavy_tools: u32,
}

impl TokenScore {
    fn new(tokens: usize, tools: usize) -> Self {
        let band = TOKEN_BANDS
            .iter()
            .find(|(limit, _)| tokens <= *limit)
            .map_or(TOKENS_OVER_SCORE, |(_, score)| *score);
        let average = tokens.checked_div(tools).unwrap_or(0);
        let heavy_tools = if average > HEAVY_TOOL_TOKENS {
            HEAVY_TOOL_PENALTY
        } else if average > MEDIUM_TOOL_TOKENS {
            MEDIUM_TOOL_PENALTY
        } else {
            0
        };
        Self {
            tokens,
            tools,
            band,
            heavy_tools,
        }
    }

    fn score(self) -> u32 {
        self.band.saturating_sub(self.heavy_tools)
    }

    /// Points lost to size, against a perfect 100.
    fn lost(self) -> u32 {
        100 - self.score()
    }
}

/// The weighted sum of the category scores and the weights it is divided by. Without a
/// quality score the other weights are renormalised to add up to 100.
fn weighted_sum(scores: &CategoryScores) -> (u32, u32) {
    let mut weighted = SPEC_WEIGHT * scores.spec
        + SECURITY_WEIGHT * scores.security
        + PERFORMANCE_WEIGHT * scores.performance;
    let mut total = WEIGHT_TOTAL - QUALITY_WEIGHT;
    if let Some(quality) = scores.quality {
        weighted += QUALITY_WEIGHT * quality;
        total += QUALITY_WEIGHT;
    }
    (weighted, total)
}

/// Weighted mean of the category scores, rounded half up, in integers.
fn overall(scores: &CategoryScores) -> u32 {
    let (weighted, total) = weighted_sum(scores);
    (weighted + total / 2) / total
}

/// The overall score before rounding, to 4 decimals: what `overall` rounds. The
/// leaderboard uses it to break ties between servers with the same score.
pub fn exact_score(scores: &CategoryScores) -> f64 {
    let (weighted, total) = weighted_sum(scores);
    (f64::from(weighted) / f64::from(total) * 10_000.0).round() / 10_000.0
}

/// The share of the overall score a category carries, with the weights scaled to add to 1.
fn weight_share(scores: &CategoryScores, weight: u32) -> f64 {
    let total = if scores.quality.is_some() {
        WEIGHT_TOTAL
    } else {
        WEIGHT_TOTAL - QUALITY_WEIGHT
    };
    f64::from(weight) / f64::from(total)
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

/// Whether the tools/list call failed, from probe errors built by
/// [`mcpgrader_core::list_failure`], e.g. `tools/list failed: timed out`.
fn tools_list_failed(errors: &[String]) -> bool {
    errors
        .iter()
        .any(|error| failed_list_method(error) == Some("tools/list"))
}

/// The findings that count towards Spec: Migration findings count as Spec findings for
/// a server that claims 2026-07-28, and are readiness information only for a legacy one.
fn spec_findings(snapshot: &Snapshot, findings: &[Finding]) -> Vec<Finding> {
    findings
        .iter()
        .filter_map(|finding| match finding.category {
            Category::Spec => Some(finding.clone()),
            Category::Migration if snapshot.era != Era::Legacy => Some(Finding {
                category: Category::Spec,
                ..finding.clone()
            }),
            _ => None,
        })
        .collect()
}

fn score_categories(
    snapshot: &Snapshot,
    findings: &[Finding],
    quality: Option<u32>,
    tokens: TokenScore,
) -> CategoryScores {
    let spec = spec_findings(snapshot, findings);
    let spec_refs: Vec<&Finding> = spec.iter().collect();
    let spec_lost: u32 = by_rule(&spec_refs).iter().map(|g| spec_points(g)).sum();
    let in_category = |category: Category| -> Vec<&Finding> {
        findings.iter().filter(|f| f.category == category).collect()
    };
    let security_lost: u32 = by_rule(&in_category(Category::Security))
        .iter()
        .map(|g| security_points(g))
        .sum();
    let perf: Vec<&Finding> = in_category(Category::Performance)
        .into_iter()
        .filter(|f| f.id != "PERF004" && f.id != "PERF005")
        .collect();
    let perf_lost: u32 = by_rule(&perf).iter().map(|g| performance_points(g)).sum();
    CategoryScores {
        spec: 100u32.saturating_sub(spec_lost),
        quality,
        security: 100u32.saturating_sub(security_lost),
        performance: tokens.score().saturating_sub(perf_lost),
    }
}

/// Score and grade a snapshot from its findings and quality scores.
pub fn grade(snapshot: &Snapshot, findings: &[Finding], quality: &QualityScores) -> Grading {
    let tokens = TokenScore::new(
        tools_list_metrics(snapshot).tokens.o200k_base,
        snapshot.tools.len(),
    );
    let scores = score_categories(snapshot, findings, quality.overall, tokens);
    let score = overall(&scores);
    let by_score = Grade::from_score(score);

    // Every cap that applies is listed; the worst one sets the grade.
    let mut caps: Vec<(Grade, Line)> = Vec::new();
    let errors: Vec<&Finding> = findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .collect();
    let error_text = |grade: Grade, count: usize| {
        let ids: Vec<Line> = by_rule(&errors)
            .iter()
            .map(|group| describe(snapshot, group, false))
            .collect();
        let mut line = vec![text(format!(
            "capped at {grade}: {count} error{} (",
            if count == 1 { "" } else { "s" },
        ))];
        line.extend(join(ids, "; "));
        line.push(text(")"));
        line
    };
    match errors.len() {
        0 => {}
        1 => caps.push((Grade::B, error_text(Grade::B, 1))),
        n => caps.push((Grade::C, error_text(Grade::C, n))),
    }
    let security_errors: BTreeSet<&str> = findings
        .iter()
        .filter(|f| f.category == Category::Security && f.severity == Severity::Error)
        .map(|f| f.id.as_str())
        .collect();
    for id in &security_errors {
        let cap = if *id == "SEC001" { Grade::F } else { Grade::D };
        caps.push((
            cap,
            vec![text(format!(
                "capped at {cap}: {id} ({})",
                security_label(id)
            ))],
        ));
    }
    if tokens.tokens > TOKEN_CAP_TOKENS {
        caps.push((
            Grade::C,
            vec![text(format!(
                "capped at C: {}-token tool list (over {})",
                thousands(tokens.tokens),
                thousands(TOKEN_CAP_TOKENS)
            ))],
        ));
    }
    let list_failed = tools_list_failed(&snapshot.errors);
    if list_failed {
        caps.push((Grade::F, vec![text("capped at F: tools/list failed")]));
    }

    let mut grade = caps
        .iter()
        .fold(by_score, |grade, (cap, _)| grade.max(*cap));
    let mut caps: Vec<Line> = caps.into_iter().map(|(_, line)| line).collect();

    // F must not rest on heuristics alone. A server that would fall to F on its score,
    // and would not without the warn and info findings of the heuristic rules, gets D.
    let forced = list_failed
        || ["SEC001", "SEC002", "SEC003"]
            .iter()
            .any(|id| security_errors.contains(id));
    if grade == Grade::F && !forced {
        let measured: Vec<Finding> = findings
            .iter()
            .filter(|f| f.severity == Severity::Error || !HEURISTIC_RULES.contains(&f.id.as_str()))
            .cloned()
            .collect();
        let quality = crate::score_quality(snapshot, &measured);
        let rescored = score_categories(snapshot, &measured, quality.overall, tokens);
        if Grade::from_score(overall(&rescored)) != Grade::F {
            grade = Grade::D;
            caps.push(vec![text(
                "floored at D: F would rest on heuristic findings",
            )]);
        }
    }

    let why_not_a_parts = why_not_a(snapshot, findings, &scores, tokens, score, grade, &caps);
    Grading {
        scores,
        score,
        grade,
        caps: caps.iter().map(|line| plain(line)).collect(),
        why_not_a: why_not_a_parts.iter().map(|line| plain(line)).collect(),
        caps_parts: caps,
        why_not_a_parts,
    }
}

/// The biggest reasons the grade is below A: each category that lost points, weighted
/// by its share of the overall score, and the cap or floor that held the grade down.
/// Biggest first, at most [`WHY_NOT_A_MAX`].
fn why_not_a(
    snapshot: &Snapshot,
    findings: &[Finding],
    scores: &CategoryScores,
    tokens: TokenScore,
    score: u32,
    grade: Grade,
    caps: &[Line],
) -> Vec<Line> {
    if grade == Grade::A {
        return Vec::new();
    }
    let mut reasons: Vec<(f64, Line)> = Vec::new();
    let weighted = |weight: u32, category_score: u32| {
        weight_share(scores, weight) * f64::from(100 - category_score)
    };
    let in_category = |category: Category| -> Vec<&Finding> {
        findings.iter().filter(|f| f.category == category).collect()
    };

    if let Some(quality) = scores.quality.filter(|q| *q < 100) {
        let penalties = rule_penalties(snapshot, findings);
        let whole = whole_points(&penalties);
        let mut ranked: Vec<(u32, Line)> = penalties
            .iter()
            .zip(&whole)
            .filter(|(_, points)| **points > 0)
            .map(|(penalty, points)| {
                let names: Vec<String> = penalty
                    .tools
                    .iter()
                    .map(|&index| tool_name(snapshot, index))
                    .collect();
                let mut place = if penalty.tools.is_empty() {
                    vec![text(penalty.id.clone())]
                } else if names.len() <= LISTED_NAMES {
                    let mut place = vec![text(format!("{} on ", penalty.id))];
                    place.extend(list_names(&names));
                    place
                } else {
                    vec![text(format!(
                        "{} on {} of {}",
                        penalty.id,
                        names.len(),
                        tools_noun(snapshot.tools.len())
                    ))]
                };
                place.push(text(format!(" (-{points})")));
                (*points, place)
            })
            .collect();
        ranked.sort_by_key(|r| std::cmp::Reverse(r.0));
        let top: Vec<Line> = ranked.into_iter().take(2).map(|(_, line)| line).collect();
        let mut line = vec![text(format!("Quality {quality}: "))];
        line.extend(join(top, ", "));
        reasons.push((weighted(QUALITY_WEIGHT, quality), line));
    }

    if scores.security < 100 {
        let security = in_category(Category::Security);
        let ranked = ranked_rules(&by_rule(&security), security_points, snapshot);
        let mut line = vec![text(format!("Security {}: ", scores.security))];
        line.extend(ranked);
        reasons.push((weighted(SECURITY_WEIGHT, scores.security), line));
    }

    if tokens.lost() > 0 {
        let mut note = format!("tools/list is {} tokens", thousands(tokens.tokens));
        if tokens.heavy_tools > 0 {
            note.push_str(&format!(
                ", {} per tool",
                thousands(tokens.tokens / tokens.tools.max(1))
            ));
        }
        reasons.push((
            weighted(PERFORMANCE_WEIGHT, tokens.score()),
            vec![text(format!("Tokens: {note} (-{})", tokens.lost()))],
        ));
    }

    let perf: Vec<&Finding> = in_category(Category::Performance)
        .into_iter()
        .filter(|f| f.id != "PERF004" && f.id != "PERF005")
        .collect();
    let perf_lost: u32 = by_rule(&perf).iter().map(|g| performance_points(g)).sum();
    if perf_lost > 0 {
        let ranked = ranked_rules(&by_rule(&perf), performance_points, snapshot);
        let mut line = vec![text(format!("Performance {}: ", scores.performance))];
        line.extend(ranked);
        reasons.push((weighted(PERFORMANCE_WEIGHT, 100 - perf_lost.min(100)), line));
    }

    if scores.spec < 100 {
        let spec = spec_findings(snapshot, findings);
        let refs: Vec<&Finding> = spec.iter().collect();
        let ranked = ranked_rules(&by_rule(&refs), spec_points, snapshot);
        let mut line = vec![text(format!("Spec {}: ", scores.spec))];
        line.extend(ranked);
        reasons.push((weighted(SPEC_WEIGHT, scores.spec), line));
    }

    // The categories fill what the binding cap or floor leaves of the slots.
    reasons.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut chosen: Vec<(f64, Line)> = Vec::new();

    // The cap or floor that holds the grade below what the score earned is pointed to,
    // not repeated: its full text is under Caps.
    if grade.is_below(Grade::from_score(score)) {
        let held_by = caps
            .iter()
            .map(|cap| plain(cap))
            .find(|cap| cap.starts_with(&format!("capped at {grade}")))
            .or_else(|| {
                caps.iter()
                    .map(|cap| plain(cap))
                    .find(|cap| cap.starts_with("floored"))
            });
        if let Some(held_by) = held_by {
            let kind = if held_by.starts_with("floored") {
                "floored"
            } else {
                "capped"
            };
            chosen.push((
                f64::from(score.saturating_sub(ceiling(grade))),
                vec![text(format!("{kind} at {grade} (see Caps)"))],
            ));
        }
    }
    let room = WHY_NOT_A_MAX.saturating_sub(chosen.len());
    chosen.extend(reasons.into_iter().take(room));
    chosen.sort_by(|a, b| b.0.total_cmp(&a.0));
    chosen.into_iter().map(|(_, line)| line).collect()
}

/// The two rules that cost the most points, biggest first, as `SEC006 on a.url (-30), SEC005 x2 (-30)`.
fn ranked_rules(
    groups: &[Vec<&Finding>],
    points: impl Fn(&[&Finding]) -> u32,
    snapshot: &Snapshot,
) -> Line {
    let mut ranked: Vec<(u32, Line)> = groups
        .iter()
        .map(|group| (points(group), describe(snapshot, group, true)))
        .filter(|(points, _)| *points > 0)
        .collect();
    ranked.sort_by_key(|r| std::cmp::Reverse(r.0));
    let top: Vec<Line> = ranked
        .into_iter()
        .take(2)
        .map(|(points, mut line)| {
            line.push(text(format!(" (-{points})")));
            line
        })
        .collect();
    join(top, ", ")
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

    fn security_score(findings: &[Finding]) -> u32 {
        grading_for(&snapshot_with_tools(vec![good_tool("a")]), findings)
            .scores
            .security
    }

    fn spec_score(findings: &[Finding]) -> u32 {
        grading_for(&snapshot_with_tools(vec![good_tool("a")]), findings)
            .scores
            .spec
    }

    /// A tool whose description is `words` unique words long.
    fn wordy_tool(name: &str, words: usize) -> serde_json::Value {
        serde_json::json!({
            "name": name,
            "description": (0..words).map(|w| format!("word{w}x{name}")).collect::<Vec<_>>().join(" "),
            "inputSchema": { "type": "object" }
        })
    }

    #[test]
    fn token_bands_and_the_per_tool_average() {
        let bands = [
            (1_500, 100),
            (1_501, 94),
            (3_000, 94),
            (3_001, 86),
            (5_000, 86),
            (5_001, 72),
            (10_000, 72),
            (10_001, 52),
            (20_000, 52),
            (20_001, 30),
        ];
        // One tool per 100_000 tokens keeps the average penalty out of the way.
        for (tokens, score) in bands {
            assert_eq!(TokenScore::new(tokens, 1_000).score(), score, "{tokens}");
        }
        // Average over 300 tokens per tool: -8. Over 600: -16.
        assert_eq!(TokenScore::new(900, 3).score(), 100);
        assert_eq!(TokenScore::new(903, 3).score(), 92);
        assert_eq!(TokenScore::new(1_800, 3).score(), 94 - 8);
        assert_eq!(TokenScore::new(1_803, 3).score(), 94 - 16);
        assert_eq!(TokenScore::new(32_182, 34).score(), 30 - 16);
        assert_eq!(TokenScore::new(0, 0).score(), 100);
    }

    #[test]
    fn performance_findings_cost_ten_and_twenty_five_and_perf004_costs_nothing_extra() {
        let small = snapshot_with_tools(vec![good_tool("a")]);
        let perf = |severity| [finding("PERF001", severity, Category::Performance)];
        assert_eq!(grading_for(&small, &[]).scores.performance, 100);
        assert_eq!(
            grading_for(&small, &perf(Severity::Warn))
                .scores
                .performance,
            90
        );
        assert_eq!(
            grading_for(&small, &perf(Severity::Error))
                .scores
                .performance,
            75
        );
        assert_eq!(
            grading_for(&small, &perf(Severity::Info))
                .scores
                .performance,
            100
        );
        // PERF004 and PERF005 describe the band: the score comes from the token count.
        let described = [
            finding("PERF004", Severity::Error, Category::Performance),
            finding("PERF005", Severity::Warn, Category::Performance),
        ];
        assert_eq!(grading_for(&small, &described).scores.performance, 100);
        let many: Vec<Finding> = (0..10)
            .map(|_| finding("PERF002", Severity::Error, Category::Performance))
            .collect();
        assert_eq!(grading_for(&small, &many).scores.performance, 0);
    }

    #[test]
    fn a_big_tool_list_sets_the_performance_band() {
        let tools: Vec<_> = (0..4)
            .map(|i| wordy_tool(&format!("t{i}"), 1_000))
            .collect();
        let snapshot = snapshot_with_tools(tools);
        let tokens = tools_list_metrics(&snapshot).tokens.o200k_base;
        assert!(tokens > 10_000 && tokens <= 20_000, "{tokens}");
        assert_eq!(grading_for(&snapshot, &[]).scores.performance, 52 - 16);
    }

    #[test]
    fn security_errors_are_uncapped_and_warns_and_infos_are_capped_per_rule() {
        let security = Category::Security;
        assert_eq!(
            security_score(&[finding("S", Severity::Error, security)]),
            60
        );
        assert_eq!(
            security_score(&vec![finding("S", Severity::Error, security); 3]),
            0
        );
        assert_eq!(
            security_score(&[finding("S", Severity::Warn, security)]),
            85
        );
        // Ten warns would cost 150; one rule stops at 30.
        assert_eq!(
            security_score(&vec![finding("SEC006", Severity::Warn, security); 10]),
            70
        );
        assert_eq!(
            security_score(&[finding("S", Severity::Info, security)]),
            97
        );
        assert_eq!(
            security_score(&vec![finding("SEC007", Severity::Info, security); 10]),
            94
        );
        // Another rule has its own cap.
        let mut two = vec![finding("SEC006", Severity::Warn, security); 10];
        two.extend(vec![finding("SEC007", Severity::Info, security); 10]);
        assert_eq!(security_score(&two), 64);
        // An error on the same rule still counts in full.
        let mut with_error = vec![finding("SEC006", Severity::Warn, security); 10];
        with_error.push(finding("SEC006", Severity::Error, security));
        assert_eq!(security_score(&with_error), 30);
    }

    #[test]
    fn spec_findings_cost_twenty_six_and_one() {
        let spec = Category::Spec;
        let all = [
            finding("S", Severity::Error, spec),
            finding("S", Severity::Warn, spec),
            finding("S", Severity::Info, spec),
        ];
        assert_eq!(spec_score(&all), 73);
        assert_eq!(spec_score(&vec![finding("S", Severity::Error, spec); 6]), 0);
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
        assert_eq!(grading_for(&snapshot, &findings).scores.spec, 74);
        // A legacy server's migration findings are info: they never cost points either way.
        let notes = vec![finding("MIG001", Severity::Info, Category::Migration)];
        snapshot.era = Era::Legacy;
        assert_eq!(grading_for(&snapshot, &notes).scores.spec, 100);
    }

    #[test]
    fn a_failed_resources_list_costs_a_spec_warning_not_the_grade() {
        let mut snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        snapshot.errors = vec!["resources/list failed: -32601 method not found".into()];
        let findings = run_checks(&snapshot, &[]);
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.scores.spec, 94);
        assert_eq!(grading.grade, Grade::A);
        assert!(grading.caps.is_empty());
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
        // 12 + 18 + 30 + 12.5 = 72.5, rounded to 73.
        assert_eq!(overall(&scores), 73);
        let no_quality = CategoryScores {
            quality: None,
            ..scores
        };
        // (12 + 30 + 12.5) / 0.7 = 77.9.
        assert_eq!(overall(&no_quality), 78);
    }

    #[test]
    fn exact_score_is_the_unrounded_overall() {
        let scores = CategoryScores {
            spec: 80,
            quality: Some(60),
            security: 100,
            performance: 50,
        };
        assert_eq!(exact_score(&scores), 72.5);
        let no_quality = CategoryScores {
            quality: None,
            ..scores
        };
        assert_eq!(exact_score(&no_quality), 77.8571);
    }

    #[test]
    fn overall_rounds_a_tie_up_in_integers() {
        let tie = CategoryScores {
            spec: 100,
            quality: Some(100),
            security: 100,
            performance: 58,
        };
        // 15 + 30 + 30 + 14.5 = 89.5.
        assert_eq!(overall(&tie), 90);
        let renormalised = CategoryScores {
            spec: 58,
            quality: None,
            security: 99,
            performance: 97,
        };
        // (8.7 + 29.7 + 24.25) / 0.7 = 89.5.
        assert_eq!(overall(&renormalised), 90);
    }

    #[test]
    fn a_clean_server_gets_an_a_and_no_reasons() {
        let snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        let findings = run_checks(&snapshot, &[]);
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.score, 100);
        assert_eq!(grading.grade, Grade::A);
        assert!(grading.caps.is_empty());
        assert!(grading.why_not_a.is_empty());
    }

    #[test]
    fn one_error_caps_at_b_and_two_at_c() {
        let snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        let one = [finding("SPEC002", Severity::Error, Category::Spec)];
        let grading = grading_for(&snapshot, &one);
        assert!(grading.score >= 90);
        assert_eq!(grading.grade, Grade::B);
        assert_eq!(grading.caps, ["capped at B: 1 error (SPEC002)"]);
        assert_eq!(
            grading.why_not_a,
            ["capped at B (see Caps)", "Spec 80: SPEC002: m (-20)"]
        );
        let two = [
            finding("SPEC002", Severity::Error, Category::Spec),
            finding("PERF001", Severity::Error, Category::Performance),
        ];
        let grading = grading_for(&snapshot, &two);
        assert_eq!(grading.grade, Grade::C);
        assert_eq!(grading.caps, ["capped at C: 2 errors (SPEC002; PERF001)"]);
    }

    #[test]
    fn legacy_migration_notes_are_not_errors() {
        let snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        let notes = [finding("MIG001", Severity::Info, Category::Migration)];
        assert_eq!(grading_for(&snapshot, &notes).grade, Grade::A);
    }

    #[test]
    fn a_security_error_caps_at_d_and_sec001_at_f() {
        let snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        let findings = vec![finding("SEC002", Severity::Error, Category::Security)];
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.grade, Grade::D);
        assert!(
            grading
                .caps
                .contains(&"capped at D: SEC002 (suspicious unicode)".to_string())
        );
        let findings = vec![finding("SEC001", Severity::Error, Category::Security)];
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.grade, Grade::F);
        assert!(
            grading
                .caps
                .contains(&"capped at F: SEC001 (suspicious hidden instructions)".to_string())
        );
    }

    #[test]
    fn a_token_list_over_20k_caps_at_c() {
        let tools: Vec<_> = (0..4)
            .map(|i| wordy_tool(&format!("t{i}"), 2_500))
            .collect();
        let snapshot = snapshot_with_tools(tools);
        let findings = run_checks(&snapshot, &[]);
        let grading = grading_for(&snapshot, &findings);
        assert!(grading.grade >= Grade::C);
        assert!(
            grading
                .caps
                .iter()
                .any(|cap| cap.starts_with("capped at C: ") && cap.contains("-token tool list")),
            "{:?}",
            grading.caps
        );
        assert!(
            grading
                .why_not_a
                .iter()
                .any(|why| why.starts_with("Tokens: tools/list is ")),
            "{:?}",
            grading.why_not_a
        );
    }

    #[test]
    fn the_worst_cap_wins_and_never_raises_a_grade() {
        let snapshot = snapshot_with_tools(vec![]);
        let mut findings = vec![finding("SEC001", Severity::Error, Category::Security)];
        findings.extend(vec![finding("SPEC002", Severity::Error, Category::Spec); 7]);
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.grade, Grade::F);
        assert_eq!(grading.caps.len(), 2);
    }

    #[test]
    fn a_failed_tools_list_gives_f_but_other_failed_lists_do_not() {
        let mut snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        snapshot.errors = vec!["tools/list failed: timed out after 10s".into()];
        let grading = grading_for(&snapshot, &[]);
        assert_eq!(grading.grade, Grade::F);
        assert_eq!(grading.caps, ["capped at F: tools/list failed"]);

        snapshot.errors = vec!["resources/templates/list failed: boom".into()];
        assert_eq!(grading_for(&snapshot, &[]).grade, Grade::A);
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
        assert_eq!(grading.grade, Grade::D);
        assert!(
            grading
                .caps
                .contains(&"capped at D: SEC008 (tools changed since lockfile)".to_string())
        );
    }

    #[test]
    fn heuristic_floor_applies_when_the_score_alone_would_be_f() {
        let snapshot = snapshot_with_tools(vec![good_tool("a")]);
        // Security 0 (heuristics), Spec 0 (a warn per 6 points), Performance 25.
        let mut findings = Vec::new();
        for rule in ["SEC004", "SEC005", "SEC006", "SEC007"] {
            findings.extend(vec![finding(rule, Severity::Warn, Category::Security); 2]);
        }
        findings.extend(vec![finding("SPEC005", Severity::Warn, Category::Spec); 17]);
        findings.extend(vec![
            finding(
                "PERF001",
                Severity::Warn,
                Category::Performance
            );
            8
        ]);
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.scores.spec, 0);
        assert_eq!(grading.scores.performance, 20);
        assert_eq!(grading.scores.security, 0);
        assert!(grading.score < 60, "{}", grading.score);
        // Without the four heuristic rules Security is 100 and the score recovers to 60 or more.
        assert_eq!(grading.grade, Grade::D);
        assert!(
            grading
                .caps
                .contains(&"floored at D: F would rest on heuristic findings".to_string()),
            "{:?}",
            grading.caps
        );
    }

    #[test]
    fn f_stands_when_measured_facts_drive_it() {
        let snapshot = snapshot_with_tools(vec![good_tool("a")]);
        let mut findings = vec![];
        findings.extend(vec![finding("SPEC005", Severity::Warn, Category::Spec); 17]);
        findings.extend(vec![
            finding(
                "PERF001",
                Severity::Warn,
                Category::Performance
            );
            10
        ]);
        findings.extend(vec![
            finding("SEC009", Severity::Warn, Category::Security);
            10
        ]);
        findings.extend(vec![
            finding("SEC010", Severity::Warn, Category::Security);
            10
        ]);
        findings.extend(vec![
            finding("SEC011", Severity::Warn, Category::Security);
            10
        ]);
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.grade, Grade::F, "{grading:?}");
        assert!(grading.caps.iter().all(|cap| !cap.starts_with("floored")));
    }

    #[test]
    fn why_not_a_names_rules_tools_and_params_and_is_ranked() {
        let snapshot = snapshot_with_tools(vec![good_tool("scrape"), good_tool("map")]);
        let findings = vec![
            finding("SEC006", Severity::Warn, Category::Security)
                .with_tool("scrape")
                .with_pointer("/tools/0/inputSchema/properties/url"),
            finding("SEC006", Severity::Warn, Category::Security)
                .with_tool("map")
                .with_pointer("/tools/1/inputSchema/properties/url"),
            finding("SEC006", Severity::Warn, Category::Security)
                .with_tool("map")
                .with_pointer("/tools/1/inputSchema/properties/q"),
            finding("SEC005", Severity::Warn, Category::Security),
            finding("SEC005", Severity::Warn, Category::Security),
        ];
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.scores.security, 40);
        assert_eq!(
            grading.why_not_a,
            ["Security 40: SEC006 on scrape.url, map.url, map.q (-30), SEC005 x2 (-30)"]
        );
    }

    #[test]
    fn why_not_a_points_to_the_binding_cap_without_repeating_it() {
        let snapshot = snapshot_with_tools(vec![good_tool("a")]);
        let findings = vec![
            finding("SPEC002", Severity::Error, Category::Spec),
            finding("SEC009", Severity::Info, Category::Security),
            finding("SEC010", Severity::Info, Category::Security),
            finding("SEC011", Severity::Info, Category::Security),
            finding("PERF001", Severity::Warn, Category::Performance),
        ];
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(grading.score, 92);
        assert_eq!(grading.grade, Grade::B);
        assert_eq!(grading.why_not_a.len(), 3, "{:?}", grading.why_not_a);
        assert!(
            grading
                .why_not_a
                .contains(&"capped at B (see Caps)".to_string()),
            "{:?}",
            grading.why_not_a
        );
        assert!(
            grading.why_not_a.iter().all(|why| !why.contains("1 error")),
            "{:?}",
            grading.why_not_a
        );
    }

    #[test]
    fn why_not_a_shows_points_and_keeps_performance_findings_out_of_tokens() {
        let tools: Vec<_> = (0..4)
            .map(|i| wordy_tool(&format!("t{i}"), 1_000))
            .collect();
        let snapshot = snapshot_with_tools(tools);
        let findings = vec![finding("PERF001", Severity::Warn, Category::Performance)];
        let grading = grading_for(&snapshot, &findings);
        let tokens = grading
            .why_not_a
            .iter()
            .find(|why| why.starts_with("Tokens: "))
            .unwrap_or_else(|| panic!("{:?}", grading.why_not_a));
        assert!(
            tokens.ends_with("(-64)") && !tokens.contains("PERF001"),
            "{tokens}"
        );
        assert!(
            grading
                .why_not_a
                .iter()
                .any(|why| why.starts_with("Performance ") && why.ends_with("PERF001: m (-10)")),
            "{:?}",
            grading.why_not_a
        );
    }

    #[test]
    fn server_names_are_kept_apart_from_our_words_in_the_parts() {
        let snapshot = snapshot_with_tools(vec![good_tool("a`b")]);
        let findings = vec![finding("SPEC002", Severity::Error, Category::Spec).with_tool("a`b")];
        let grading = grading_for(&snapshot, &findings);
        assert_eq!(
            grading.caps_parts[0],
            [
                Part::Text("capped at B: 1 error (".into()),
                Part::Text("SPEC002 on ".into()),
                Part::Name("a`b".into()),
                Part::Text(")".into()),
            ]
        );
        assert_eq!(grading.caps[0], "capped at B: 1 error (SPEC002 on a`b)");
    }

    #[test]
    fn why_not_a_caps_at_three_reasons() {
        let snapshot = snapshot_with_tools(vec![json_bare()]);
        let findings = run_checks(&snapshot, &[]);
        let mut all = findings;
        all.push(finding("SEC006", Severity::Warn, Category::Security));
        all.push(finding("SPEC005", Severity::Warn, Category::Spec));
        all.push(finding("PERF001", Severity::Warn, Category::Performance));
        let grading = grading_for(&snapshot, &all);
        assert_eq!(grading.why_not_a.len(), 3, "{:?}", grading.why_not_a);
    }

    fn json_bare() -> serde_json::Value {
        serde_json::json!({ "name": "bare", "inputSchema": { "type": "object" } })
    }
}
