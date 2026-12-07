//! Turns quality findings into the 0 to 100 quality scores.
//!
//! Quality is share-based. Each rule costs `1.45 * weight * sqrt(share)`, where
//! `share` is the fraction of tools the rule affects, so one bad tool in fifty
//! costs little and a rule that hits every tool costs its full weight times 1.45.
//! A finding about no tool (naming, prompt arguments) costs half its rule weight.
//! Quality is 100 minus the sum, floored at 0.

use std::collections::BTreeSet;

use mcpgrader_core::{Category, Finding, Severity, Snapshot};

use crate::rubric;
use crate::view::{tool_index, tools};

/// Quality score of one tool, for the per-tool table. It starts at 100 and loses the
/// weight of every rule that affects the tool. It does not feed the category score.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolScore {
    pub name: String,
    pub quality: u32,
}

/// Quality scores for a whole snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityScores {
    /// 100 minus the rule penalties. `None` when the server has no tools.
    pub overall: Option<u32>,
    /// One entry per tool, in snapshot order.
    pub tools: Vec<ToolScore>,
}

/// What one quality rule costs a server.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RulePenalty {
    pub id: String,
    /// Points lost, before rounding.
    pub points: f64,
    /// Positions of the distinct tools the rule affects.
    pub tools: BTreeSet<usize>,
    /// Findings of the rule that are about no tool.
    pub server_findings: usize,
}

/// Whether a finding takes part in the quality score. The checks mark scored findings
/// with a deduction; notes (a skipped pairwise check) have none. A rule overridden to
/// `info` in the config stops counting.
fn is_scored(finding: &Finding) -> bool {
    finding.category == Category::Quality
        && finding.deduction.is_some()
        && !(finding.severity == Severity::Info && finding.default_severity.is_some())
}

/// The tools a finding is about: the one in its pointer and its `affected_tools`.
fn finding_tools(finding: &Finding) -> BTreeSet<usize> {
    finding
        .json_pointer
        .as_deref()
        .and_then(tool_index)
        .into_iter()
        .chain(finding.affected_tools.iter().copied())
        .collect()
}

/// The penalty of every rule that has scored findings, in the order the rules first appear.
/// Empty when the server has no tools.
pub(crate) fn rule_penalties(snapshot: &Snapshot, findings: &[Finding]) -> Vec<RulePenalty> {
    let tool_count = snapshot.tools.len();
    if tool_count == 0 {
        return Vec::new();
    }
    let mut penalties: Vec<RulePenalty> = Vec::new();
    for finding in findings.iter().filter(|f| is_scored(f)) {
        let index = match penalties.iter().position(|p| p.id == finding.id) {
            Some(index) => index,
            None => {
                penalties.push(RulePenalty {
                    id: finding.id.clone(),
                    points: 0.0,
                    tools: BTreeSet::new(),
                    server_findings: 0,
                });
                penalties.len() - 1
            }
        };
        let affected = finding_tools(finding);
        if affected.is_empty() {
            penalties[index].server_findings += 1;
        } else {
            penalties[index].tools.extend(affected);
        }
    }
    for penalty in &mut penalties {
        let weight = rubric::quality_weight(&penalty.id);
        let share = (penalty.tools.len() as f64 / tool_count as f64).min(1.0);
        penalty.points = rubric::PENALTY_SCALE * weight * share.sqrt()
            + rubric::SERVER_LEVEL_FACTOR * weight * penalty.server_findings as f64;
    }
    penalties
}

/// Whole points per rule that add up to exactly the whole points Quality lost.
///
/// The rule penalties are rounded together (largest remainder), so the numbers
/// shown next to the findings add up to `100 - Quality`. Penalties beyond 100 in
/// all are scaled down to fit, because Quality cannot go below 0.
pub(crate) fn whole_points(penalties: &[RulePenalty]) -> Vec<u32> {
    let sum: f64 = penalties.iter().map(|p| p.points).sum();
    let scale = if sum > 100.0 { 100.0 / sum } else { 1.0 };
    let exact: Vec<f64> = penalties.iter().map(|p| p.points * scale).collect();
    let target = exact.iter().sum::<f64>().round() as u32;
    let mut whole: Vec<u32> = exact.iter().map(|p| p.floor() as u32).collect();
    let mut by_remainder: Vec<usize> = (0..exact.len()).collect();
    // Stable sort: equal remainders keep the order the rules first appear in.
    by_remainder.sort_by(|&a, &b| {
        let (ra, rb) = (exact[a].fract(), exact[b].fract());
        rb.total_cmp(&ra)
    });
    let missing = target.saturating_sub(whole.iter().sum());
    for &index in by_remainder.iter().take(missing as usize) {
        whole[index] += 1;
    }
    whole
}

/// Score `snapshot` from the quality `findings` produced for it.
///
/// A finding belongs to a tool when its pointer starts with `/tools/<index>/`, or when
/// it lists the tool in `affected_tools` (one finding for a group, such as QUAL013).
/// Quality findings that belong to no tool (QUAL010, QUAL014) are server-level.
pub fn score_quality(snapshot: &Snapshot, findings: &[Finding]) -> QualityScores {
    let penalties = rule_penalties(snapshot, findings);
    let lost: u32 = whole_points(&penalties).iter().sum();
    let tool_scores: Vec<ToolScore> = tools(snapshot)
        .map(|tool| {
            let weights: f64 = penalties
                .iter()
                .filter(|p| p.tools.contains(&tool.index))
                .map(|p| rubric::quality_weight(&p.id))
                .sum();
            ToolScore {
                name: tool.display_name(),
                quality: rubric::MAX_TOOL_SCORE.saturating_sub(weights.round() as u32),
            }
        })
        .collect();
    QualityScores {
        overall: (!tool_scores.is_empty()).then(|| 100 - lost.min(100)),
        tools: tool_scores,
    }
}

/// Set each scored quality finding's `deduction` to the points its rule costs, so the
/// `(-N)` numbers add up to `100 - Quality`. The rule's whole penalty goes on the first
/// finding of the rule and the rest get 0. Grouped by rule, as the reports are, the
/// group shows the rule's penalty once.
pub fn allocate_quality_deductions(
    snapshot: &Snapshot,
    mut findings: Vec<Finding>,
) -> Vec<Finding> {
    let penalties = rule_penalties(snapshot, &findings);
    let whole = whole_points(&penalties);
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for finding in findings.iter_mut() {
        if finding.category != Category::Quality || finding.deduction.is_none() {
            continue;
        }
        let points = penalties
            .iter()
            .position(|p| p.id == finding.id)
            .filter(|_| is_scored(finding) && seen.insert(finding.id.clone()))
            .map_or(0, |index| whole[index]);
        finding.deduction = Some(points);
    }
    findings
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::run_checks;
    use crate::testutil::{good_tool, snapshot_with_prompts, snapshot_with_tools};

    fn scored(id: &str, pointer: &str) -> Finding {
        Finding::new(id, Severity::Warn, Category::Quality, "m")
            .with_pointer(pointer)
            .with_deduction(0)
    }

    #[test]
    fn no_tools_means_no_score() {
        let scores = score_quality(&snapshot_with_tools(vec![]), &[]);
        assert_eq!(scores.overall, None);
        assert!(scores.tools.is_empty());
    }

    #[test]
    fn a_clean_tool_scores_100() {
        let snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        let findings = run_checks(&snapshot, &[]);
        // A legacy server always gets the MIG001 and MIG002 readiness notes.
        assert!(
            findings.iter().all(|f| f.category == Category::Migration),
            "{findings:#?}"
        );
        let scores = score_quality(&snapshot, &findings);
        assert_eq!(scores.overall, Some(100));
        assert_eq!(scores.tools[0].quality, 100);
    }

    #[test]
    fn a_rule_costs_its_weight_times_1_45_times_the_root_of_its_share() {
        let tools: Vec<_> = (0..4).map(|i| good_tool(&format!("t{i}"))).collect();
        let snapshot = snapshot_with_tools(tools);
        // QUAL005 (weight 25) on 1 of 4 tools: 1.45 * 25 * 0.5 = 18.125, so 18 points.
        let one = [scored("QUAL005", "/tools/0/inputSchema/properties")];
        assert_eq!(score_quality(&snapshot, &one).overall, Some(82));
        // On all four: 1.45 * 25 = 36.25, so 36.
        let all: Vec<Finding> = (0..4)
            .map(|i| scored("QUAL005", &format!("/tools/{i}/inputSchema/properties")))
            .collect();
        assert_eq!(score_quality(&snapshot, &all).overall, Some(64));
        // Two findings about the same tool count once.
        let twice = [
            scored("QUAL005", "/tools/0/inputSchema/properties"),
            scored("QUAL005", "/tools/0/inputSchema/properties"),
        ];
        assert_eq!(score_quality(&snapshot, &twice).overall, Some(82));
    }

    #[test]
    fn a_grouped_finding_counts_every_affected_tool_once() {
        let snapshot = snapshot_with_tools(vec![good_tool("get_a"), good_tool("get_b")]);
        let grouped = scored("QUAL013", "/tools").with_affected_tools(vec![1]);
        // 1.45 * 8 * sqrt(1/2) = 8.2.
        let scores = score_quality(&snapshot, &[grouped]);
        assert_eq!(scores.overall, Some(92));
        assert_eq!(scores.tools[0].quality, 100);
        assert_eq!(scores.tools[1].quality, 92);
    }

    #[test]
    fn penalties_beyond_100_floor_at_zero() {
        let snapshot = snapshot_with_tools(vec![json!({ "name": "x" })]);
        let findings = [
            scored("QUAL001", "/tools/0"),
            scored("QUAL002", "/tools/0/description"),
            scored("QUAL005", "/tools/0/inputSchema/properties"),
        ];
        let scores = score_quality(&snapshot, &findings);
        assert_eq!(scores.overall, Some(0));
        assert_eq!(scores.tools[0].quality, 2);
        let allocated = allocate_quality_deductions(&snapshot, findings.to_vec());
        let shown: u32 = allocated.iter().filter_map(|f| f.deduction).sum();
        assert_eq!(shown, 100);
    }

    #[test]
    fn server_level_findings_cost_half_their_weight_each() {
        let snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        let naming = scored("QUAL010", "/tools");
        let prompt = scored("QUAL014", "/prompts/0/arguments");
        // 0.5 * 8 + 0.5 * 4 = 6.
        let scores = score_quality(&snapshot, &[naming.clone(), prompt]);
        assert_eq!(scores.overall, Some(94));
        // They never lower an individual tool.
        assert_eq!(scores.tools[0].quality, 100);
        // A note without a deduction (a skipped check) costs nothing.
        let mut note = naming;
        note.deduction = None;
        assert_eq!(score_quality(&snapshot, &[note]).overall, Some(100));
    }

    #[test]
    fn a_rule_overridden_to_info_stops_counting() {
        let snapshot = snapshot_with_tools(vec![good_tool("a")]);
        let mut finding = scored("QUAL001", "/tools/0");
        assert_eq!(
            score_quality(&snapshot, &[finding.clone()]).overall,
            Some(35)
        );
        finding.severity = Severity::Info;
        finding.default_severity = Some(Severity::Error);
        assert_eq!(score_quality(&snapshot, &[finding]).overall, Some(100));
    }

    #[test]
    fn displayed_deductions_add_up_to_what_quality_lost() {
        let tools: Vec<_> = (0..7)
            .map(|i| json!({ "name": format!("tool_{i}"), "inputSchema": { "type": "object" } }))
            .collect();
        let snapshot = snapshot_with_tools(tools);
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let allocated = allocate_quality_deductions(&snapshot, findings);
        let shown: u32 = allocated
            .iter()
            .filter(|f| f.category == Category::Quality)
            .filter_map(|f| f.deduction)
            .sum();
        assert_eq!(100 - shown, quality.overall.unwrap());
        // The penalty sits on the first finding of each rule and the rest show 0.
        let qual001: Vec<_> = allocated.iter().filter(|f| f.id == "QUAL001").collect();
        assert_eq!(qual001.len(), 7);
        assert_eq!(qual001[0].deduction, Some(65));
        assert!(qual001[1..].iter().all(|f| f.deduction == Some(0)));
        // Allocating again changes nothing.
        let again = allocate_quality_deductions(&snapshot, allocated.clone());
        assert_eq!(again, allocated);
    }

    #[test]
    fn prompt_findings_flow_through_run_checks() {
        let mut snapshot = snapshot_with_prompts(vec![json!({
            "name": "p", "arguments": [{ "name": "a" }] })]);
        snapshot.tools = vec![good_tool("search_issues")];
        let findings = run_checks(&snapshot, &[]);
        // QUAL014 is server-level: 0.5 * 4 = 2.
        assert_eq!(score_quality(&snapshot, &findings).overall, Some(98));
    }
}
