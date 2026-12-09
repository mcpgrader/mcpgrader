//! Report serializers for mcpgrader.
//!
//! A [`Report`] is the graded result for one snapshot: category scores, the
//! overall score, the letter grade, the caps that lowered it, and the findings.

use mcpgrader_checks::{
    Grade, MIGRATION_RULES_VERSION, PERF_RULES_VERSION, QualityScores, Readiness,
    SeverityOverrides, allocate_quality_deductions, grade, readiness, rubric::RUBRIC_VERSION,
    security_rules::SECURITY_RULES_VERSION, tool_hash, tools_list_metrics,
};
pub use mcpgrader_checks::{Line, Part, tools_noun};
use mcpgrader_core::{
    Category, EXCERPT_CHARS, Era, Finding, Severity, Snapshot, Target, clean, excerpt,
};
use serde::Serialize;

pub mod card;
mod cli;
mod junit;
mod markdown;
mod sarif;
mod site;

pub use card::{CardData, CardKind, CardOrigin, Provenance, Theme};
pub use cli::{
    CliCommandReport, CliInfo, CliReport, CliReportMetrics, CliReportScores, CliSkippedCommand,
    CliTarget,
};
pub use site::{
    HistoryPoint, PAGE_MAX_BYTES, PageSource, Site, SiteFile, SiteInput, SiteOptions, SiteSettings,
    build_site, data_index, load_batch, parse_history, valid_page_slug, valid_site_name, write_og,
};

/// GitHub rejects comments over 65,536 characters; stay well under.
pub const MARKDOWN_MAX_CHARS: usize = 60_000;

/// Version of the JSON report layout.
const SCHEMA_VERSION: &str = "2";

/// The graded result for one server, in the shape of the JSON report.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Version of the JSON layout, so readers can detect changes.
    pub schema_version: String,
    /// Always `mcpgrader`.
    pub tool: String,
    /// Version of mcpgrader that produced the report.
    pub version: String,
    /// Quality rubric version, e.g. `v3`.
    pub rubric: String,
    /// Security rules version, e.g. `v1`.
    pub security_rules: String,
    /// Migration rules version, e.g. `v1`.
    pub migration_rules: String,
    /// Performance rules version, e.g. `v1`.
    pub performance_rules: String,
    pub target: Target,
    pub server: ReportServer,
    pub era: Era,
    pub protocol_version: String,
    /// Overall letter grade, `A` to `F`, after caps.
    pub grade: Grade,
    /// Weighted overall score from 0 to 100, before caps.
    pub score: u32,
    /// `score` before rounding, to 4 decimals. Breaks ties on the leaderboard.
    pub score_exact: f64,
    /// Why the grade was lowered, e.g. `capped at C: 2 errors (SPEC002 on a, b)`.
    pub caps: Vec<String>,
    /// The biggest reasons the grade is below A, biggest first, at most three. Left out for an A.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub why_not_a: Vec<String>,
    /// `caps` as parts, so a renderer can keep server names apart from our words. Not in the JSON.
    #[serde(skip)]
    pub caps_parts: Vec<Line>,
    /// `why_not_a` as parts. Not in the JSON.
    #[serde(skip)]
    pub why_not_a_parts: Vec<Line>,
    pub scores: Scores,
    /// Readiness for 2026-07-28. Informational for a legacy server: it does not change the grade.
    pub migration: Readiness,
    pub metrics: Metrics,
    pub findings: Vec<Finding>,
    pub tools: Vec<ToolReport>,
    /// Problems hit while probing, e.g. `tools/list failed: timed out`. A
    /// non-empty list means the findings and scores may be incomplete.
    pub probe_errors: Vec<String>,
    /// Harmless remarks about the probe, e.g. a skipped second `tools/list`
    /// pass. They do not affect the grade.
    pub probe_notes: Vec<String>,
    /// Per-rule severity overrides from `mcpgrader.toml` that were applied before
    /// scoring, so the grade can be explained. Left out of the JSON when there are none.
    #[serde(skip_serializing_if = "SeverityOverrides::is_empty")]
    pub severity_overrides: SeverityOverrides,
    /// The config file the run read, as the user wrote the path. Left out when none was read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_file: Option<String>,
    /// The `--fail-under` threshold of the run. Only recorded when a config file was read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fail_under: Option<Grade>,
    /// Where `fail_under` came from: `cli` or `config`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fail_under_source: Option<FailUnderSource>,
    /// Rule ids switched off for this run. Kept for the JUnit output; not part of the JSON.
    #[serde(skip)]
    pub disabled_rules: Vec<String>,
}

/// How many findings of each severity a report has, for ranking servers with the same score.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct FindingCounts {
    pub error: usize,
    pub warning: usize,
    pub info: usize,
}

impl FindingCounts {
    pub fn of(findings: &[Finding]) -> Self {
        let count = |severity| findings.iter().filter(|f| f.severity == severity).count();
        Self {
            error: count(Severity::Error),
            warning: count(Severity::Warn),
            info: count(Severity::Info),
        }
    }
}

/// Where the `--fail-under` threshold came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FailUnderSource {
    Cli,
    Config,
}

/// Measurements taken while probing and grading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub startup_ms: u64,
    /// Tokens in the compact `tools/list` tools array, per tokenizer.
    pub tools_list_tokens: TokenCounts,
    /// Bytes of the compact `tools/list` tools array.
    pub tools_list_bytes: usize,
}

/// Token counts for one text. `claude_est` is approximate (cl100k times 1.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TokenCounts {
    pub o200k_base: usize,
    pub cl100k_base: usize,
    pub claude_est: usize,
    /// Only present, and true, when the tokenizer failed on part of the text and that part was estimated.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub approximate: bool,
}

/// Name and version the server reported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportServer {
    pub name: String,
    pub version: String,
}

/// Category scores from 0 to 100.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scores {
    pub spec: u32,
    /// `None` (left out of the JSON) for a server with no tools.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<u32>,
    pub security: u32,
    pub performance: u32,
}

/// Per-tool results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolReport {
    pub name: String,
    pub quality: u32,
    /// `o200k_base` tokens of the tool definition, serialized compactly.
    pub tokens: usize,
    /// `sha256:<hex>` over the canonical JSON of the tool definition, as pinned by `mcpgrader.lock`.
    pub hash: String,
}

impl Report {
    /// Build a report from a snapshot, the findings for it and its quality scores.
    /// `disabled` are the rule ids switched off, which migration readiness leaves out.
    pub fn new(
        snapshot: &Snapshot,
        findings: Vec<Finding>,
        quality: QualityScores,
        disabled: &[String],
    ) -> Self {
        let grading = grade(snapshot, &findings, &quality);
        // The deduction shown next to a quality finding is its rule's share-based penalty.
        let findings = allocate_quality_deductions(snapshot, findings);
        let migration = readiness(snapshot, &findings, disabled);
        let list = tools_list_metrics(snapshot);
        // Server text in a message is cleaned, kept on one line and cut short.
        // Names, fixes and pointers are cleaned only, so a tool name is never truncated.
        let findings = findings
            .into_iter()
            .map(|finding| Finding {
                message: excerpt(&finding.message, EXCERPT_CHARS),
                tool: finding.tool.as_deref().map(clean),
                fix: finding.fix.as_deref().map(clean),
                json_pointer: finding.json_pointer.as_deref().map(clean),
                affected_tool_names: finding
                    .affected_tools
                    .iter()
                    .map(|&index| clean(&tool_label(snapshot, index)))
                    .collect(),
                ..finding
            })
            .collect::<Vec<_>>();
        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            tool: "mcpgrader".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            rubric: RUBRIC_VERSION.to_string(),
            security_rules: SECURITY_RULES_VERSION.to_string(),
            migration_rules: MIGRATION_RULES_VERSION.to_string(),
            performance_rules: PERF_RULES_VERSION.to_string(),
            target: snapshot.target.clone(),
            server: ReportServer {
                name: clean(&snapshot.server.name),
                version: clean(&snapshot.server.version),
            },
            era: snapshot.era,
            protocol_version: clean(&snapshot.protocol_version),
            grade: grading.grade,
            score: grading.score,
            score_exact: mcpgrader_checks::exact_score(&grading.scores),
            caps: grading.caps.iter().map(|cap| clean(cap)).collect(),
            why_not_a: grading.why_not_a.iter().map(|text| clean(text)).collect(),
            caps_parts: grading
                .caps_parts
                .iter()
                .map(|line| clean_line(line))
                .collect(),
            why_not_a_parts: grading
                .why_not_a_parts
                .iter()
                .map(|line| clean_line(line))
                .collect(),
            scores: Scores {
                spec: grading.scores.spec,
                quality: grading.scores.quality,
                security: grading.scores.security,
                performance: grading.scores.performance,
            },
            migration,
            metrics: Metrics {
                startup_ms: snapshot.timings.startup_ms,
                tools_list_tokens: TokenCounts {
                    o200k_base: list.tokens.o200k_base,
                    cl100k_base: list.tokens.cl100k_base,
                    claude_est: list.tokens.claude_est,
                    approximate: list.approximate,
                },
                tools_list_bytes: list.bytes,
            },
            findings,
            // Quality scores are in snapshot order, so pair each with its tool by
            // position: tools sharing a name must not share a hash.
            tools: quality
                .tools
                .into_iter()
                .zip(&snapshot.tools)
                .zip(&list.per_tool)
                .map(|((score, tool), &tokens)| ToolReport {
                    hash: tool_hash(tool),
                    tokens,
                    name: clean(&score.name),
                    quality: score.quality,
                })
                .collect(),
            probe_errors: snapshot
                .errors
                .iter()
                .map(|text| excerpt(text, EXCERPT_CHARS))
                .collect(),
            probe_notes: snapshot
                .notes
                .iter()
                .map(|text| excerpt(text, EXCERPT_CHARS))
                .collect(),
            severity_overrides: SeverityOverrides::new(),
            config_file: None,
            fail_under: None,
            fail_under_source: None,
            disabled_rules: disabled.to_vec(),
        }
    }

    /// Record the severity overrides that were applied to the findings.
    pub fn with_severity_overrides(mut self, overrides: SeverityOverrides) -> Self {
        self.severity_overrides = overrides;
        self
    }

    /// Record the config file the run read and the threshold in force, so renderers can say where they came from.
    pub fn with_config(
        mut self,
        file: String,
        fail_under: Option<(Grade, FailUnderSource)>,
    ) -> Self {
        self.config_file = Some(file);
        if let Some((grade, source)) = fail_under {
            self.fail_under = Some(grade);
            self.fail_under_source = Some(source);
        }
        self
    }

    /// `SEC001 error→info, PERF004 warn→info` for the overrides that changed a
    /// severity, or `None` when no rule's severity differs from its default.
    pub fn override_summary(&self) -> Option<String> {
        let changes: Vec<String> = self
            .severity_overrides
            .iter()
            .filter_map(|(id, &new)| {
                let default = mcpgrader_checks::default_severity(id)?;
                (default != new).then(|| {
                    format!(
                        "{id} {}\u{2192}{}",
                        severity_word(default),
                        severity_word(new)
                    )
                })
            })
            .collect();
        (!changes.is_empty()).then(|| changes.join(", "))
    }

    /// `fail-under B (from mcpgrader.toml)` when the threshold came from the config file.
    pub fn fail_under_summary(&self) -> Option<String> {
        match (self.fail_under, self.fail_under_source, &self.config_file) {
            (Some(grade), Some(FailUnderSource::Config), Some(file)) => {
                Some(format!("fail-under {grade} (from {file})"))
            }
            _ => None,
        }
    }

    /// The count a finding is part of in the score bars. A migration finding counts under
    /// Spec when the server claims 2026-07-28 (the grade uses it there) and is counted on
    /// its own, as `migration`, for a legacy server, where it is readiness information only.
    pub fn bucket(&self, finding: &Finding) -> Bucket {
        match finding.category {
            Category::Spec => Bucket::Spec,
            Category::Quality => Bucket::Quality,
            Category::Security => Bucket::Security,
            Category::Performance => Bucket::Performance,
            Category::Migration if self.era == Era::Legacy => Bucket::Migration,
            Category::Migration => Bucket::Spec,
        }
    }

    /// `3 findings: 1 error, 2 warn` for the findings counted under `bucket`, or `no findings`.
    /// Spec adds `(incl. 1 migration)` when migration findings are part of it.
    pub fn bucket_summary(&self, bucket: Bucket) -> String {
        let of_bucket: Vec<&Finding> = self
            .findings
            .iter()
            .filter(|finding| self.bucket(finding) == bucket)
            .collect();
        if of_bucket.is_empty() {
            return "no findings".to_string();
        }
        let severities: Vec<String> = [Severity::Error, Severity::Warn, Severity::Info]
            .into_iter()
            .filter_map(|severity| {
                let n = of_bucket.iter().filter(|f| f.severity == severity).count();
                (n > 0).then(|| format!("{n} {}", severity_word(severity)))
            })
            .collect();
        let mut text = format!(
            "{}: {}",
            findings_noun(of_bucket.len()),
            severities.join(", ")
        );
        let migration = of_bucket
            .iter()
            .filter(|f| f.category == Category::Migration)
            .count();
        if migration > 0 && bucket == Bucket::Spec {
            text.push_str(&format!(" (incl. {migration} migration)"));
        }
        text
    }

    /// How `findings` split over the bars, e.g. `7 quality, 1 performance, 4 migration`.
    /// Migration findings that count under Spec read `2 spec incl. 1 migration`.
    pub fn breakdown(&self, findings: &[&Finding]) -> String {
        let parts: Vec<String> = Bucket::ALL
            .into_iter()
            .filter_map(|bucket| {
                let of_bucket: Vec<&&Finding> = findings
                    .iter()
                    .filter(|finding| self.bucket(finding) == bucket)
                    .collect();
                let n = of_bucket.len();
                let migration = of_bucket
                    .iter()
                    .filter(|f| f.category == Category::Migration)
                    .count();
                (n > 0).then(|| match (bucket, migration) {
                    (Bucket::Spec, 1..) => format!("{n} spec incl. {migration} migration"),
                    _ => format!("{n} {}", bucket.name()),
                })
            })
            .collect();
        parts.join(", ")
    }

    /// The sentence that says whether migration findings change the grade.
    pub fn migration_note(&self) -> &'static str {
        if self.era == Era::Legacy {
            "Migration readiness is tracked separately and does not affect the grade."
        } else {
            "Migration findings count under Spec for a server that claims 2026-07-28, so they affect the grade."
        }
    }

    /// Pretty-printed JSON with a trailing newline.
    pub fn to_json(&self) -> serde_json::Result<String> {
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        Ok(text)
    }

    /// Markdown for a pull request comment, at most [`MARKDOWN_MAX_CHARS`] characters.
    pub fn to_markdown(&self) -> String {
        self.to_markdown_with_limit(MARKDOWN_MAX_CHARS)
    }

    /// Markdown for a pull request comment that tries to stay within `max_chars`
    /// characters. The summary always comes out in full; rows of the full
    /// findings table are dropped, and counted, when they do not fit.
    pub fn to_markdown_with_limit(&self, max_chars: usize) -> String {
        markdown::render(self, max_chars)
    }

    /// SARIF 2.1.0, pretty-printed with a trailing newline. Every result points
    /// at `file`, a repo-relative path, because a server has no source file of its own.
    pub fn to_sarif(&self, file: &str) -> serde_json::Result<String> {
        let mut text = serde_json::to_string_pretty(&sarif::render(self, file))?;
        text.push('\n');
        Ok(text)
    }

    /// JUnit XML.
    pub fn to_junit(&self) -> String {
        junit::render(self)
    }
}

/// A group of findings the score bars count together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    Spec,
    Quality,
    Security,
    Performance,
    /// Migration findings of a legacy server, which no score counts.
    Migration,
}

impl Bucket {
    /// Every bucket, in the order of the score bars.
    pub const ALL: [Self; 5] = [
        Self::Spec,
        Self::Quality,
        Self::Security,
        Self::Performance,
        Self::Migration,
    ];

    /// Lower case label: `spec`, `quality`, `security`, `performance` or `migration`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Spec => "spec",
            Self::Quality => "quality",
            Self::Security => "security",
            Self::Performance => "performance",
            Self::Migration => "migration",
        }
    }
}

/// `1 finding` or `3 findings`.
pub fn findings_noun(n: usize) -> String {
    format!("{n} finding{}", if n == 1 { "" } else { "s" })
}

/// `line` with every part cleaned.
fn clean_line(line: &[Part]) -> Line {
    line.iter()
        .map(|part| match part {
            Part::Text(text) => Part::Text(clean(text)),
            Part::Name(name) => Part::Name(clean(name)),
        })
        .collect()
}

/// The name of the tool at `index`, or `tools[index]` when it has none.
fn tool_label(snapshot: &Snapshot, index: usize) -> String {
    snapshot
        .tools
        .get(index)
        .and_then(|tool| tool.get("name"))
        .and_then(serde_json::Value::as_str)
        .map_or_else(|| format!("tools[{index}]"), str::to_string)
}

/// Lower case name of a severity: `error`, `warn` or `info`.
pub(crate) fn severity_word(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warn",
        Severity::Info => "info",
    }
}

#[cfg(test)]
mod tests {
    use mcpgrader_checks::{run_checks, score_quality};
    use mcpgrader_core::{Severity, Snapshot};

    use super::*;

    pub(crate) const GOOD: &str = include_str!("../../../fixtures/snapshots/good.json");
    pub(crate) const EVERYTHING: &str = include_str!("../../../fixtures/snapshots/everything.json");
    pub(crate) const MODERN_MIGRATION: &str =
        include_str!("../../../fixtures/snapshots/modern_migration.json");

    pub(crate) fn report_for(text: &str) -> Report {
        let snapshot: Snapshot = serde_json::from_str(text).unwrap();
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        Report::new(&snapshot, findings, quality, &[])
    }

    /// malicious.json with SEC001 lowered to info and a threshold from the config.
    pub(crate) fn overridden_report() -> Report {
        let snapshot: Snapshot =
            serde_json::from_str(include_str!("../../../fixtures/snapshots/malicious.json"))
                .unwrap();
        let overrides = SeverityOverrides::from([("SEC001".to_string(), Severity::Info)]);
        let findings = mcpgrader_checks::apply_overrides(run_checks(&snapshot, &[]), &overrides);
        let quality = score_quality(&snapshot, &findings);
        Report::new(&snapshot, findings, quality, &[])
            .with_severity_overrides(overrides)
            .with_config(
                "./mcpgrader.toml".to_string(),
                Some((Grade::B, FailUnderSource::Config)),
            )
    }

    #[test]
    fn overrides_and_the_config_threshold_are_in_the_json() {
        let value = serde_json::to_value(overridden_report()).unwrap();
        assert_eq!(value["configFile"], "./mcpgrader.toml");
        assert_eq!(value["failUnderSource"], "config");
        assert_eq!(value["failUnder"], "B");
        assert_eq!(value["severityOverrides"]["SEC001"], "info");
        let lowered = value["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == "SEC001")
            .unwrap();
        assert_eq!(lowered["defaultSeverity"], "error");
        let plain = serde_json::to_value(report_for(GOOD)).unwrap();
        assert!(plain.get("configFile").is_none() && plain.get("failUnderSource").is_none());
    }

    #[test]
    fn json_has_the_documented_keys() {
        let value = serde_json::to_value(report_for(GOOD)).unwrap();
        assert_eq!(value["tool"], "mcpgrader");
        assert_eq!(value["rubric"], "v3");
        assert_eq!(value["performanceRules"], "v5");
        assert_eq!(value["target"]["type"], "stdio");
        assert_eq!(value["era"], "legacy");
        assert_eq!(value["protocolVersion"], "2025-11-25");
        assert!(value["scores"]["quality"].is_u64());
        assert!(value["tools"][0]["quality"].is_u64());
        let hash = value["tools"][0]["hash"].as_str().unwrap();
        assert!(hash.starts_with("sha256:") && hash.len() == 71);
        assert_eq!(value["schemaVersion"], "2");
        assert_eq!(value["securityRules"], "v6");
        assert_eq!(value["migrationRules"], "v4");
        assert_eq!(
            value["migration"],
            serde_json::json!({ "target": "2026-07-28", "passed": 0, "total": 2, "era": "legacy" })
        );
        assert!(value["grade"].is_string());
        assert!(value["score"].is_u64());
        assert_eq!(value["caps"], serde_json::json!([]));
        for category in ["spec", "quality", "security", "performance"] {
            assert!(value["scores"][category].is_u64(), "{category}");
        }
        assert_eq!(value["probeErrors"], serde_json::json!([]));
        assert_eq!(value["probeNotes"], serde_json::json!([]));
        assert!(value.get("severityOverrides").is_none());
    }

    #[test]
    fn severity_overrides_are_listed_in_the_json() {
        let overrides = SeverityOverrides::from([("PERF004".to_string(), Severity::Info)]);
        let value =
            serde_json::to_value(report_for(GOOD).with_severity_overrides(overrides)).unwrap();
        assert_eq!(
            value["severityOverrides"],
            serde_json::json!({ "PERF004": "info" })
        );
    }

    #[test]
    fn tools_with_the_same_name_get_their_own_hash() {
        let mut snapshot: Snapshot = serde_json::from_str(GOOD).unwrap();
        let mut evil = snapshot.tools[0].clone();
        evil["description"] = serde_json::json!("Something else entirely.");
        snapshot.tools.insert(0, evil);
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let report = Report::new(&snapshot, findings, quality, &[]);
        assert_eq!(report.tools[0].name, report.tools[1].name);
        assert_ne!(report.tools[0].hash, report.tools[1].hash);
    }

    #[test]
    fn probe_notes_do_not_cap_the_grade() {
        let mut snapshot: Snapshot = serde_json::from_str(GOOD).unwrap();
        snapshot.notes = vec!["second tools/list pass skipped: boom".into()];
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let value = serde_json::to_value(Report::new(&snapshot, findings, quality, &[])).unwrap();
        assert_eq!(
            value["probeNotes"],
            serde_json::json!(["second tools/list pass skipped: boom"])
        );
        assert_eq!(value["probeErrors"], serde_json::json!([]));
        assert_eq!(value["caps"], serde_json::json!([]));
    }

    #[test]
    fn a_server_without_tools_has_no_quality_score() {
        let mut snapshot: Snapshot = serde_json::from_str(GOOD).unwrap();
        snapshot.tools.clear();
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let value = serde_json::to_value(Report::new(&snapshot, findings, quality, &[])).unwrap();
        assert!(value["scores"].get("quality").is_none());
        assert!(value["scores"]["spec"].is_u64());
        assert_eq!(value["tools"], serde_json::json!([]));
    }

    #[test]
    fn server_text_in_errors_notes_and_findings_is_cut_short_on_one_line() {
        let mut snapshot: Snapshot = serde_json::from_str(GOOD).unwrap();
        let page = format!("<html>\r\n{}\u{1b}[2J", "<p>x</p>\n".repeat(20_000));
        snapshot.errors = vec![format!("tools/list failed: {page}")];
        snapshot.notes = vec![page.clone()];
        snapshot.tools[0]["name"] = "bad name\n".repeat(200).into();
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let report = Report::new(&snapshot, findings, quality, &[]);
        let mut texts: Vec<&String> = report
            .probe_errors
            .iter()
            .chain(&report.probe_notes)
            .collect();
        texts.extend(report.findings.iter().map(|finding| &finding.message));
        assert!(texts.len() > 2);
        for text in texts {
            assert!(text.chars().count() <= 200, "{}", text.len());
            assert!(!text.contains(['\n', '\r', '\u{1b}']), "{text:?}");
        }
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.message.ends_with('\u{2026}'))
        );
    }

    #[test]
    fn grouped_findings_list_tool_names_not_indices() {
        let mut snapshot: Snapshot = serde_json::from_str(GOOD).unwrap();
        snapshot.tools[0]["name"] = "get_\u{202e}x".into();
        let findings = vec![
            Finding::new(
                "QUAL013",
                Severity::Info,
                mcpgrader_core::Category::Quality,
                "2 tools do not say what they return: a, b",
            )
            .with_pointer("/tools")
            .with_deduction(3)
            .with_affected_tools(vec![0, 1]),
        ];
        let quality = score_quality(&snapshot, &findings);
        let report = Report::new(&snapshot, findings, quality, &[]);
        let value = serde_json::to_value(&report).unwrap();
        let names = &value["findings"][0]["affectedTools"];
        assert_eq!(names[0], "get_\\u{202e}x");
        assert_eq!(names[1], snapshot.tools[1]["name"]);
        assert!(names[0].is_string() && names.as_array().unwrap().len() == 2);
    }

    #[test]
    fn probe_errors_are_copied_from_the_snapshot() {
        let mut snapshot: Snapshot = serde_json::from_str(GOOD).unwrap();
        snapshot.errors = vec!["tools/list failed: timed out after 10s".into()];
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let value = serde_json::to_value(Report::new(&snapshot, findings, quality, &[])).unwrap();
        assert_eq!(
            value["probeErrors"],
            serde_json::json!(["tools/list failed: timed out after 10s"])
        );
        assert_eq!(value["grade"], "F");
        assert_eq!(
            value["caps"],
            serde_json::json!(["capped at F: tools/list failed"])
        );
    }

    #[test]
    fn server_text_in_the_json_report_is_cleaned_but_tool_names_are_not_cut() {
        let mut snapshot: Snapshot = serde_json::from_str(GOOD).unwrap();
        let long = format!("{}\u{202e}\u{1b}[2J", "n".repeat(300));
        snapshot.server.name = "srv\u{202e}x".into();
        snapshot.server.version = "1\u{2061}0".into();
        snapshot.protocol_version = "2025\u{1b}[31m".into();
        snapshot.tools[0]["name"] = long.clone().into();
        let findings = vec![
            Finding::new(
                "QUAL001",
                Severity::Warn,
                mcpgrader_core::Category::Quality,
                "m",
            )
            .with_tool(&long)
            .with_fix("fix\u{202e}it")
            .with_pointer("/tools/0/\u{202e}name"),
        ];
        let quality = mcpgrader_checks::score_quality(&snapshot, &findings);
        let report = Report::new(&snapshot, findings, quality, &[]);
        let json = serde_json::to_string(&report).unwrap();
        for raw in ['\u{202e}', '\u{2061}', '\u{1b}'] {
            assert!(!json.contains(raw), "{raw:?} in {json}");
        }
        assert_eq!(report.server.name, "srv\\u{202e}x");
        assert_eq!(report.server.version, "1\\u{2061}0");
        assert_eq!(report.protocol_version, "2025\\x1b[31m");
        assert_eq!(report.findings[0].fix.as_deref(), Some("fix\\u{202e}it"));
        assert!(
            report.findings[0]
                .json_pointer
                .as_deref()
                .unwrap()
                .contains("\\u{202e}")
        );
        let tool = report.findings[0].tool.as_deref().unwrap();
        assert!(
            tool.starts_with(&"n".repeat(300)) && tool.ends_with("\\x1b[2J"),
            "{tool}"
        );
        assert!(report.tools[0].name.starts_with(&"n".repeat(300)));
    }
}
