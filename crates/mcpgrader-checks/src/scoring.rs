//! Turns quality findings into the 0 to 100 quality scores.

use mcpgrader_core::{Category, Finding, Snapshot};

use crate::rubric;
use crate::view::{tool_index, tools};

/// Quality score of one tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolScore {
    pub name: String,
    pub quality: u32,
}

/// Quality scores for a whole snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityScores {
    /// Mean tool score minus server-level deductions. `None` when the server has no tools.
    pub overall: Option<u32>,
    /// One entry per tool, in snapshot order.
    pub tools: Vec<ToolScore>,
}

/// Score `snapshot` from the quality `findings` produced for it.
///
/// A finding belongs to a tool when its pointer starts with `/tools/<index>/`, or when
/// it lists the tool in `affected_tools` (one finding for a group, such as QUAL013).
/// Quality findings with a deduction that belong to no tool (QUAL010, QUAL014)
/// are server-level and come off the mean.
pub fn score_quality(snapshot: &Snapshot, findings: &[Finding]) -> QualityScores {
    let quality: Vec<&Finding> = findings
        .iter()
        .filter(|finding| finding.category == Category::Quality)
        .collect();

    let tool_scores: Vec<ToolScore> = tools(snapshot)
        .map(|tool| {
            let lost: u32 = quality
                .iter()
                .filter(|f| {
                    f.json_pointer.as_deref().and_then(tool_index) == Some(tool.index)
                        || f.affected_tools.contains(&tool.index)
                })
                .filter_map(|f| f.deduction)
                .sum();
            ToolScore {
                name: tool.display_name(),
                quality: rubric::MAX_TOOL_SCORE.saturating_sub(lost),
            }
        })
        .collect();

    let server_deduction: u32 = quality
        .iter()
        .filter(|f| {
            f.json_pointer.as_deref().and_then(tool_index).is_none() && f.affected_tools.is_empty()
        })
        .filter_map(|f| f.deduction)
        .sum();

    let overall = (!tool_scores.is_empty()).then(|| {
        let total: u32 = tool_scores.iter().map(|tool| tool.quality).sum();
        let mean = f64::from(total) / tool_scores.len() as f64;
        // Floor at 0 before rounding so the result can never go negative.
        (mean - f64::from(server_deduction)).max(0.0).round() as u32
    });

    QualityScores {
        overall,
        tools: tool_scores,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::run_checks;
    use crate::testutil::{good_tool, snapshot_with_prompts, snapshot_with_tools};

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
    fn tool_scores_floor_at_zero_and_average() {
        // QUAL001 -40, QUAL011 -3, QUAL009 -2: 55. The second tool is clean.
        let snapshot = snapshot_with_tools(vec![
            json!({ "name": "bare", "inputSchema": { "type": "object" } }),
            good_tool("search_issues"),
        ]);
        let scores = score_quality(&snapshot, &run_checks(&snapshot, &[]));
        assert_eq!(scores.tools[0].quality, 55);
        assert_eq!(scores.tools[1].quality, 100);
        assert_eq!(scores.overall, Some(78));
    }

    #[test]
    fn a_grouped_finding_costs_each_affected_tool_its_deduction() {
        let snapshot = snapshot_with_tools(vec![good_tool("get_a"), good_tool("get_b")]);
        let findings = vec![
            Finding::new(
                "QUAL013",
                mcpgrader_core::Severity::Info,
                Category::Quality,
                "grouped",
            )
            .with_pointer("/tools")
            .with_deduction(3)
            .with_affected_tools(vec![1]),
        ];
        let scores = score_quality(&snapshot, &findings);
        assert_eq!(scores.tools[0].quality, 100);
        assert_eq!(scores.tools[1].quality, 97);
        // Mean 98.5 with nothing taken off for the server.
        assert_eq!(scores.overall, Some(99));
    }

    #[test]
    fn deductions_beyond_100_floor_at_zero() {
        let snapshot = snapshot_with_tools(vec![json!({ "name": "x" })]);
        let findings = vec![
            Finding::new(
                "QUAL001",
                mcpgrader_core::Severity::Error,
                Category::Quality,
                "a",
            )
            .with_pointer("/tools/0")
            .with_deduction(70),
            Finding::new(
                "QUAL002",
                mcpgrader_core::Severity::Warn,
                Category::Quality,
                "b",
            )
            .with_pointer("/tools/0/description")
            .with_deduction(70),
        ];
        let scores = score_quality(&snapshot, &findings);
        assert_eq!(scores.tools[0].quality, 0);
        assert_eq!(scores.overall, Some(0));
    }

    #[test]
    fn server_level_deductions_come_off_the_mean_and_floor_at_zero() {
        let snapshot = snapshot_with_tools(vec![good_tool("search_issues")]);
        let naming = Finding::new(
            "QUAL010",
            mcpgrader_core::Severity::Info,
            Category::Quality,
            "n",
        )
        .with_pointer("/tools")
        .with_deduction(5);
        let prompt = Finding::new(
            "QUAL014",
            mcpgrader_core::Severity::Info,
            Category::Quality,
            "p",
        )
        .with_pointer("/prompts/0/arguments")
        .with_deduction(10);
        let scores = score_quality(&snapshot, &[naming, prompt]);
        assert_eq!(scores.overall, Some(85));
        // Prompt findings never lower an individual tool.
        assert_eq!(scores.tools[0].quality, 100);

        let huge = Finding::new(
            "QUAL010",
            mcpgrader_core::Severity::Info,
            Category::Quality,
            "n",
        )
        .with_pointer("/tools")
        .with_deduction(500);
        assert_eq!(score_quality(&snapshot, &[huge]).overall, Some(0));
    }

    #[test]
    fn prompt_findings_flow_through_run_checks() {
        let mut snapshot = snapshot_with_prompts(vec![json!({
            "name": "p", "arguments": [{ "name": "a" }] })]);
        snapshot.tools = vec![good_tool("search_issues")];
        let findings = run_checks(&snapshot, &[]);
        assert_eq!(score_quality(&snapshot, &findings).overall, Some(98));
    }
}
