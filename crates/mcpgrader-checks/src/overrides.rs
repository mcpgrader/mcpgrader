//! Per-rule severity overrides from `mcpgrader.toml`.

use std::collections::BTreeMap;

use mcpgrader_core::{Category, Finding, Severity};

/// Rule id (upper case) to the severity its findings get instead of the default.
pub type SeverityOverrides = BTreeMap<String, Severity>;

/// Give every finding whose rule has an override that severity.
///
/// Run this before scoring, so deductions and grade caps follow the new
/// severity: SEC001 overridden to `warn` no longer caps the grade at F. Quality
/// rules are weighted by the rubric rather than by severity, so an override to
/// `info` takes the rule out of the Quality score, and `warn` or `error` leave
/// it as it is. Pure: no I/O.
pub fn apply_overrides(findings: Vec<Finding>, overrides: &SeverityOverrides) -> Vec<Finding> {
    if overrides.is_empty() {
        return findings;
    }
    findings
        .into_iter()
        .map(|mut finding| {
            if let Some(&severity) = overrides.get(&finding.id.to_ascii_uppercase()) {
                if severity != finding.severity {
                    finding.default_severity = Some(finding.severity);
                }
                finding.severity = severity;
                if finding.category == Category::Quality
                    && severity == Severity::Info
                    && finding.deduction.is_some()
                {
                    finding.deduction = Some(0);
                }
            }
            finding
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::snapshot_with_tools;
    use crate::{grade, score_quality};

    fn overrides(pairs: &[(&str, Severity)]) -> SeverityOverrides {
        pairs
            .iter()
            .map(|(id, severity)| (id.to_string(), *severity))
            .collect()
    }

    #[test]
    fn changes_only_the_named_rules() {
        let findings = vec![
            Finding::new("PERF004", Severity::Warn, Category::Performance, "a"),
            Finding::new("SEC001", Severity::Error, Category::Security, "b"),
        ];
        let out = apply_overrides(findings, &overrides(&[("PERF004", Severity::Info)]));
        assert_eq!(out[0].severity, Severity::Info);
        assert_eq!(out[1].severity, Severity::Error);
        assert_eq!(out[0].default_severity, Some(Severity::Warn));
        assert_eq!(out[1].default_severity, None);
    }

    #[test]
    fn info_removes_a_quality_deduction_but_warn_keeps_it() {
        let finding = Finding::new("QUAL001", Severity::Error, Category::Quality, "a")
            .with_pointer("/tools/0")
            .with_deduction(40);
        let info = apply_overrides(
            vec![finding.clone()],
            &overrides(&[("QUAL001", Severity::Info)]),
        );
        assert_eq!(info[0].deduction, Some(0));
        let warn = apply_overrides(vec![finding], &overrides(&[("QUAL001", Severity::Warn)]));
        assert_eq!(warn[0].deduction, Some(40));
    }

    #[test]
    fn a_security_override_lifts_the_grade_cap() {
        let snapshot = snapshot_with_tools(vec![]);
        let findings = vec![Finding::new(
            "SEC001",
            Severity::Error,
            Category::Security,
            "x",
        )];
        let before = grade(&snapshot, &findings, &score_quality(&snapshot, &findings));
        assert!(!before.caps.is_empty());
        let lowered = apply_overrides(findings, &overrides(&[("SEC001", Severity::Warn)]));
        let after = grade(&snapshot, &lowered, &score_quality(&snapshot, &lowered));
        assert!(after.caps.is_empty());
        assert!(after.scores.security > before.scores.security);
    }
}
