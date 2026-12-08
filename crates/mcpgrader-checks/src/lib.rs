//! Offline checks for mcpgrader.
//!
//! Every check is a pure, synchronous function from a [`Snapshot`] to a list of
//! [`Finding`]s. Nothing here does I/O, so checks can be tested from small
//! inline snapshots and a saved snapshot can be graded again at any time.

mod cli;
mod grading;
mod lockfile;
mod metrics;
mod migration;
mod overrides;
mod performance;
mod quality;
pub mod rubric;
mod scoring;
mod security;
pub mod security_rules;
mod spec;
mod text;
mod view;

#[cfg(test)]
mod testutil;

pub use cli::{
    CLI_RUBRIC_VERSION, CliCommandSummary, CliGrading, CliGroup, CliMetrics, CliRule, CliScores,
    cli_metrics, cli_registry, cli_rule, grade_cli, is_known_cli_rule, quality_weights,
    run_cli_checks,
};
pub use grading::{
    CategoryScores, Grade, Grading, Line, Part, exact_score, grade, plain, tools_noun,
};
pub use lockfile::{
    HASH_INPUT, LOCKFILE_VERSION, LockServer, LockTool, Lockfile, canonical_json,
    lockfile_findings, tool_hash,
};
pub use metrics::{ByteSplit, TokenCounts, ToolsListMetrics, byte_split, tools_list_metrics};
pub use migration::{MIGRATION_RULES_VERSION, MIGRATION_TARGET, Readiness, readiness};
pub use overrides::{SeverityOverrides, apply_overrides};
pub use performance::PERF_RULES_VERSION;
pub use scoring::{QualityScores, ToolScore, allocate_quality_deductions, score_quality};

use mcpgrader_core::{Category, Finding, Severity, Snapshot};

/// One rule that can be run against a [`Snapshot`].
///
/// A trait is Rust's version of a TypeScript interface. Callers hold checks as
/// `&dyn Check` (a "trait object"), so the registry can mix different kinds.
pub trait Check: Sync {
    /// Stable rule id, e.g. `QUAL001`.
    fn id(&self) -> &'static str;
    fn category(&self) -> Category;
    /// Severity of the findings this check emits (a check may lower it for special cases).
    fn default_severity(&self) -> Severity;
    /// One line describing what the check looks for.
    fn description(&self) -> &'static str;
    /// Spec page that explains the rule, when one applies. Not set for SEC and PERF rules.
    fn help_uri(&self) -> Option<&'static str>;
    /// Look at the snapshot and report problems. Must not do I/O.
    ///
    /// SEC008 is the one special case: its registry entry returns nothing,
    /// because it needs a lockfile. The real check is [`lockfile_findings`],
    /// called by [`run_checks_locked`]. The entry stays so `--disable SEC008`
    /// validates and the rule's metadata is listed.
    fn run(&self, snapshot: &Snapshot) -> Vec<Finding>;
}

/// A [`Check`] defined by plain data plus a function pointer.
///
/// This avoids writing one struct and one `impl` block per rule: each rule is a
/// `const Rule` whose `run` is an ordinary function.
pub struct Rule {
    pub id: &'static str,
    pub category: Category,
    pub severity: Severity,
    pub description: &'static str,
    /// Spec page that explains the rule, when one applies.
    pub help_uri: Option<&'static str>,
    /// Gets the rule itself so it can build findings with the right id and severity.
    pub run: fn(&Rule, &Snapshot) -> Vec<Finding>,
}

impl Rule {
    /// A finding for this rule, with id, category and severity filled in.
    pub fn finding(&self, message: impl Into<String>) -> Finding {
        Finding::new(self.id, self.severity, self.category, message)
    }
}

impl Check for Rule {
    fn id(&self) -> &'static str {
        self.id
    }

    fn category(&self) -> Category {
        self.category
    }

    fn default_severity(&self) -> Severity {
        self.severity
    }

    fn description(&self) -> &'static str {
        self.description
    }

    fn help_uri(&self) -> Option<&'static str> {
        self.help_uri
    }

    fn run(&self, snapshot: &Snapshot) -> Vec<Finding> {
        (self.run)(self, snapshot)
    }
}

/// Every rule, in the order their findings are reported.
///
/// `SEC008` is a no-op here (see [`Check::run`]): it only produces findings
/// through [`run_checks_locked`] when a lockfile is given.
static RULES: &[&Rule] = &[
    &spec::SPEC002,
    &spec::SPEC003,
    &spec::SPEC004,
    &spec::SPEC005,
    &spec::SPEC006,
    &quality::description::QUAL001,
    &quality::description::QUAL002,
    &quality::description::QUAL003,
    &quality::description::QUAL004,
    &quality::params::QUAL005,
    &quality::params::QUAL006,
    &quality::params::QUAL007,
    &quality::params::QUAL008,
    &quality::params::QUAL009,
    &quality::server::QUAL010,
    &quality::server::QUAL011,
    &quality::server::QUAL012,
    &quality::description::QUAL013,
    &quality::server::QUAL014,
    &quality::params::QUAL015,
    &security::SEC001,
    &security::SEC002,
    &security::SEC003,
    &security::SEC004,
    &security::SEC005,
    &security::SEC006,
    &security::SEC007,
    &lockfile::SEC008,
    &lockfile::SEC009,
    &security::SEC010,
    &security::SEC011,
    &performance::PERF001,
    &performance::PERF002,
    &performance::PERF003,
    &performance::PERF004,
    &performance::PERF005,
    &performance::PERF006,
    &migration::MIG001,
    &migration::MIG002,
    &migration::MIG003,
    &migration::MIG004,
    &migration::MIG005,
    &migration::MIG007,
    &migration::MIG008,
    &migration::MIG009,
    &migration::MIG011,
    &migration::MIG012,
    &migration::MIG013,
    &migration::MIG014,
];

/// All checks mcpgrader knows about.
pub fn registry() -> Vec<&'static dyn Check> {
    // `as &dyn Check` turns the concrete `&Rule` into a trait object.
    RULES.iter().map(|rule| *rule as &dyn Check).collect()
}

/// Whether `id` names a known rule (case-insensitive).
pub fn is_known_rule(id: &str) -> bool {
    RULES.iter().any(|rule| rule.id.eq_ignore_ascii_case(id))
}

/// The severity a rule's findings have by default, by id (case-insensitive).
pub fn default_severity(id: &str) -> Option<Severity> {
    RULES
        .iter()
        .find(|rule| rule.id.eq_ignore_ascii_case(id))
        .map(|rule| rule.severity)
}

/// Run every check except the ones whose id is in `disabled` (case-insensitive).
pub fn run_checks(snapshot: &Snapshot, disabled: &[String]) -> Vec<Finding> {
    run_checks_locked(snapshot, disabled, None)
}

/// Like [`run_checks`], and with a `lockfile` also compare the tools against it (SEC008).
pub fn run_checks_locked(
    snapshot: &Snapshot,
    disabled: &[String],
    lockfile: Option<&Lockfile>,
) -> Vec<Finding> {
    let mut findings: Vec<Finding> = registry()
        .into_iter()
        .filter(|check| {
            !disabled
                .iter()
                .any(|id| id.eq_ignore_ascii_case(check.id()))
        })
        .flat_map(|check| check.run(snapshot))
        .collect();
    let sec008_disabled = disabled
        .iter()
        .any(|id| id.eq_ignore_ascii_case(lockfile::SEC008.id));
    if let (Some(lockfile), false) = (lockfile, sec008_disabled) {
        findings.extend(lockfile_findings(snapshot, lockfile));
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_ids_are_unique_and_known() {
        let checks = registry();
        assert_eq!(checks.len(), 49);
        let mut ids: Vec<_> = checks.iter().map(|check| check.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 49);
        assert!(is_known_rule("qual001"));
        assert!(!is_known_rule("NOPE"));
    }

    #[test]
    fn disabled_rules_do_not_run() {
        let snapshot = testutil::snapshot_with_tools(vec![serde_json::json!({
            "name": "x",
            "inputSchema": { "type": "object" }
        })]);
        let all = run_checks(&snapshot, &[]);
        assert!(all.iter().any(|f| f.id == "QUAL001"));
        let filtered = run_checks(&snapshot, &["qual001".to_string()]);
        assert!(filtered.iter().all(|f| f.id != "QUAL001"));
    }

    #[test]
    fn thousands_of_tools_finish_quickly() {
        let tools = (0..3000)
            .map(|i| {
                serde_json::json!({
                    "name": format!("tool_with_a_long_name_{i:04}"),
                    "description": format!("Searches the issue tracker for matching issues and returns titles {i}"),
                    "inputSchema": { "type": "object" }
                })
            })
            .collect();
        let snapshot = testutil::snapshot_with_tools(tools);
        let started = std::time::Instant::now();
        let findings = run_checks(&snapshot, &[]);
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        // Both pairwise checks bowed out with one note each.
        assert_eq!(
            findings
                .iter()
                .filter(|f| f.message.starts_with("Skipped"))
                .count(),
            2
        );
    }
}
