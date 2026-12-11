//! The report for `mcpgrader cli`: JSON, Markdown and SARIF. Experimental.
//!
//! Every string that comes from the graded tool is cleaned when the report is built, and
//! escaped when it goes into Markdown.

use std::fmt::Write as _;

use mcpgrader_checks::{
    CLI_RUBRIC_VERSION, CliGrading, Grade, TokenCounts as CheckTokens, cli_registry, cli_rule,
};
use mcpgrader_core::{
    CliSnapshot, Confidence, EXCERPT_CHARS, Finding, MAX_NOTE_BYTES, Severity, clean, excerpt,
    redact_args,
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::markdown::{MARKER, escape};
use crate::{MARKDOWN_MAX_CHARS, TokenCounts, severity_word};

/// Version of the JSON layout of a CLI report.
const SCHEMA_VERSION: &str = "1";
const INFORMATION_URI: &str = "https://github.com/mcpgrader/mcpgrader";
const SARIF_SCHEMA: &str = "https://json.schemastore.org/sarif-2.1.0.json";
/// Commands listed in the Markdown table.
const TOP_COMMANDS: usize = 20;
const MARKDOWN_FOOTER: &str = "CLI grading is experimental. It only runs help, version and unknown-flag invocations. See https://github.com/mcpgrader/mcpgrader/blob/main/docs/cli-grading.md";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliTarget {
    pub command: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliInfo {
    pub name: String,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliReportScores {
    pub conventions: u32,
    pub quality: u32,
    pub security: u32,
    pub performance: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliReportMetrics {
    pub root_help_tokens: TokenCounts,
    pub help_tree_tokens: TokenCounts,
    pub root_help_ms: Option<u64>,
    pub commands_probed: usize,
    pub commands_discovered: usize,
    pub commands_skipped: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliCommandReport {
    pub path: Vec<String>,
    pub description: String,
    pub tokens: usize,
    pub framework: Option<String>,
    pub confidence: Confidence,
    pub quality: u32,
}

/// A command that was listed in help but not run, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliSkippedCommand {
    pub path: Vec<String>,
    pub reason: String,
}

/// The graded result for one command-line tool, in the shape of the JSON report.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliReport {
    pub schema_version: String,
    /// Always `mcpgrader`.
    pub tool: String,
    /// Always `cli`.
    pub kind: String,
    /// CLI grading is not stable yet. Always true.
    pub experimental: bool,
    pub version: String,
    pub rubric: String,
    pub target: CliTarget,
    pub cli: CliInfo,
    pub grade: Grade,
    pub score: u32,
    pub score_exact: f64,
    pub caps: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub why_not_a: Vec<String>,
    pub scores: CliReportScores,
    pub metrics: CliReportMetrics,
    pub findings: Vec<Finding>,
    pub commands: Vec<CliCommandReport>,
    /// Commands listed in help that were not run, each with its reason.
    pub skipped: Vec<CliSkippedCommand>,
    pub probe_errors: Vec<String>,
    pub probe_notes: Vec<String>,
    /// The tool ran with the real home directory (`--keep-home`). Absent when it did not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep_home: bool,
    /// `snapshot` when the report was regraded offline from a saved snapshot. Absent for a live run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The layout version of the snapshot this report was regraded from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_version: Option<String>,
    /// The mcpgrader version that wrote that snapshot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_mcpgrader_version: Option<String>,
    /// Rule ids switched off for this run. Not part of the JSON.
    #[serde(skip)]
    pub disabled_rules: Vec<String>,
}

fn tokens(counts: &CheckTokens) -> TokenCounts {
    TokenCounts {
        o200k_base: counts.o200k_base,
        cl100k_base: counts.cl100k_base,
        claude_est: counts.claude_est,
        approximate: false,
    }
}

impl CliReport {
    pub fn new(snapshot: &CliSnapshot, grading: CliGrading, disabled: &[String]) -> Self {
        let findings = grading
            .findings
            .into_iter()
            .map(|finding| Finding {
                message: excerpt(&finding.message, EXCERPT_CHARS),
                tool: finding.tool.as_deref().map(clean),
                fix: finding.fix.as_deref().map(clean),
                json_pointer: None,
                ..finding
            })
            .collect();
        let mut probe_notes: Vec<String> = snapshot.notes.clone();
        let derived = snapshot
            .skipped_note()
            .into_iter()
            .chain(grading.notes.iter().cloned());
        for note in derived {
            if !probe_notes.contains(&note) {
                probe_notes.push(note);
            }
        }
        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            tool: "mcpgrader".to_string(),
            kind: "cli".to_string(),
            experimental: true,
            version: env!("CARGO_PKG_VERSION").to_string(),
            rubric: CLI_RUBRIC_VERSION.to_string(),
            target: CliTarget {
                command: redact_args(&snapshot.command)
                    .iter()
                    .map(|arg| clean(arg))
                    .collect(),
            },
            cli: CliInfo {
                name: clean(&snapshot.name),
                version: snapshot.version_text.as_deref().map(clean),
            },
            grade: grading.grade,
            score: grading.score,
            score_exact: grading.score_exact,
            caps: grading.caps.iter().map(|cap| clean(cap)).collect(),
            why_not_a: grading.why_not_a.iter().map(|text| clean(text)).collect(),
            scores: CliReportScores {
                conventions: grading.scores.conventions,
                quality: grading.scores.quality,
                security: grading.scores.security,
                performance: grading.scores.performance,
            },
            metrics: CliReportMetrics {
                root_help_tokens: tokens(&grading.metrics.root_help_tokens),
                help_tree_tokens: tokens(&grading.metrics.help_tree_tokens),
                root_help_ms: grading.metrics.root_help_ms,
                commands_probed: grading.metrics.commands_probed,
                commands_discovered: grading.metrics.commands_discovered,
                commands_skipped: grading.metrics.commands_skipped,
                truncated: grading.metrics.truncated,
            },
            findings,
            commands: grading
                .commands
                .into_iter()
                .map(|command| CliCommandReport {
                    path: command.path.iter().map(|part| clean(part)).collect(),
                    description: excerpt(&command.description, EXCERPT_CHARS),
                    tokens: command.tokens,
                    framework: command.framework.as_deref().map(clean),
                    confidence: command.confidence,
                    quality: command.quality,
                })
                .collect(),
            probe_errors: snapshot
                .errors
                .iter()
                .map(|text| excerpt(text, EXCERPT_CHARS))
                .collect(),
            skipped: snapshot
                .skipped_commands()
                .map(|(path, reason)| CliSkippedCommand {
                    path: path.iter().map(|part| clean(part)).collect(),
                    reason: excerpt(reason, EXCERPT_CHARS),
                })
                .collect(),
            probe_notes: probe_notes
                .iter()
                .map(|text| excerpt(text, MAX_NOTE_BYTES))
                .collect(),
            keep_home: snapshot.keep_home,
            source: None,
            snapshot_version: None,
            snapshot_mcpgrader_version: None,
            disabled_rules: disabled.to_vec(),
        }
    }

    /// Mark the report as regraded offline from `snapshot`.
    #[must_use]
    pub fn from_snapshot(mut self, snapshot: &CliSnapshot) -> Self {
        self.source = Some("snapshot".to_string());
        self.snapshot_version = Some(excerpt(&snapshot.snapshot_version, 64));
        self.snapshot_mcpgrader_version = Some(excerpt(&snapshot.mcpgrader_version, 64));
        self
    }

    /// The name the CLI is shown by, with its version when it printed one.
    pub fn title(&self) -> String {
        match &self.cli.version {
            Some(version)
                if version
                    .to_lowercase()
                    .starts_with(&self.cli.name.to_lowercase()) =>
            {
                version.clone()
            }
            Some(version) => format!("{} {}", self.cli.name, version),
            None => self.cli.name.clone(),
        }
    }

    /// Pretty-printed JSON with a trailing newline.
    pub fn to_json(&self) -> serde_json::Result<String> {
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        Ok(text)
    }

    /// Markdown, at most [`MARKDOWN_MAX_CHARS`] characters.
    pub fn to_markdown(&self) -> String {
        self.to_markdown_with_limit(MARKDOWN_MAX_CHARS)
    }

    pub fn to_markdown_with_limit(&self, max_chars: usize) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "{MARKER}");
        let _ = writeln!(
            out,
            "## mcpgrader cli: {} grade {} ({}/100)",
            escape(&self.title()),
            self.grade,
            self.score
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "| Category | Score |\n|---|---|");
        for (label, score) in [
            ("Conventions", self.scores.conventions),
            ("Quality", self.scores.quality),
            ("Security", self.scores.security),
            ("Performance", self.scores.performance),
        ] {
            let _ = writeln!(out, "| {label} | {score} |");
        }
        let _ = writeln!(out);
        for cap in &self.caps {
            let _ = writeln!(out, "- {}", escape(cap));
        }
        if !self.caps.is_empty() {
            let _ = writeln!(out);
        }
        if !self.why_not_a.is_empty() {
            let _ = writeln!(out, "**Why not A**\n");
            for reason in &self.why_not_a {
                let _ = writeln!(out, "- {}", escape(reason));
            }
            let _ = writeln!(out);
        }
        let _ = writeln!(
            out,
            "Root help {} tokens, help tree {} tokens (o200k). Commands probed: {}; subcommands listed in help: {}.",
            self.metrics.root_help_tokens.o200k_base,
            self.metrics.help_tree_tokens.o200k_base,
            self.metrics.commands_probed,
            self.metrics.commands_discovered
        );
        let _ = writeln!(out);
        if !self.probe_errors.is_empty() {
            let _ = writeln!(out, "**Probe errors**\n");
            for error in &self.probe_errors {
                let _ = writeln!(out, "- {}", escape(error));
            }
            let _ = writeln!(out);
        }

        out.push_str(&self.findings_markdown());
        out.push_str(&self.commands_markdown());
        out.push_str(&self.skipped_markdown());
        let _ = writeln!(out, "_{MARKDOWN_FOOTER}_");
        if out.chars().count() > max_chars {
            let mut cut: String = out.chars().take(max_chars.saturating_sub(40)).collect();
            cut.push_str("\n\n_(report cut to fit the size limit)_\n");
            return cut;
        }
        out
    }

    fn findings_markdown(&self) -> String {
        if self.findings.is_empty() {
            return "No findings.\n\n".to_string();
        }
        let mut out = String::from("### Findings\n\n");
        let mut ids: Vec<&str> = Vec::new();
        for finding in &self.findings {
            if !ids.contains(&finding.id.as_str()) {
                ids.push(&finding.id);
            }
        }
        for id in ids {
            let group: Vec<&Finding> = self.findings.iter().filter(|f| f.id == id).collect();
            let rule = cli_rule(id);
            let label = rule.map_or("", |rule| rule.group.label());
            let _ = writeln!(
                out,
                "#### {id} ({label}, {})",
                severity_word(group[0].severity)
            );
            for finding in &group {
                let place = finding
                    .tool
                    .as_deref()
                    .map(|tool| format!("`{}`: ", tool.replace('`', "'")))
                    .unwrap_or_default();
                let _ = writeln!(out, "- {place}{}", escape(&finding.message));
            }
            if let Some(fix) = group.iter().find_map(|finding| finding.fix.as_deref()) {
                let _ = writeln!(out, "\nFix: {}", escape(fix));
            }
            let _ = writeln!(out);
        }
        out
    }

    fn commands_markdown(&self) -> String {
        let mut commands: Vec<&CliCommandReport> = self.commands.iter().collect();
        commands.sort_by_key(|command| std::cmp::Reverse(command.tokens));
        let mut out = String::from("### Commands (most expensive first)\n\n");
        let _ = writeln!(
            out,
            "| Command | Tokens | Quality | Parsed |\n|---|---|---|---|"
        );
        for command in commands.into_iter().take(TOP_COMMANDS) {
            let name = if command.path.is_empty() {
                self.cli.name.clone()
            } else {
                command.path.join(" ")
            };
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} |",
                escape(&name),
                command.tokens,
                command.quality,
                match command.confidence {
                    Confidence::High => "high confidence",
                    Confidence::Low => "low confidence",
                }
            );
        }
        out.push('\n');
        out
    }

    fn skipped_markdown(&self) -> String {
        if self.skipped.is_empty() {
            return String::new();
        }
        let mut out = String::from("### Skipped commands\n\n");
        for command in self.skipped.iter().take(TOP_COMMANDS) {
            let _ = writeln!(
                out,
                "- `{}`: {}",
                command.path.join(" ").replace('`', "'"),
                escape(&command.reason)
            );
        }
        if self.skipped.len() > TOP_COMMANDS {
            let _ = writeln!(out, "- and {} more", self.skipped.len() - TOP_COMMANDS);
        }
        out.push('\n');
        out
    }

    /// SARIF 2.1.0, pretty-printed with a trailing newline. Every result points at `file`.
    pub fn to_sarif(&self, file: &str) -> serde_json::Result<String> {
        let mut text = serde_json::to_string_pretty(&self.sarif(file))?;
        text.push('\n');
        Ok(text)
    }

    fn sarif(&self, file: &str) -> Value {
        let rules: Vec<Value> = cli_registry()
            .iter()
            .map(|rule| {
                let mut value = json!({
                    "id": rule.id,
                    "shortDescription": { "text": rule.description },
                    "defaultConfiguration": { "level": sarif_level(rule.severity) },
                    "properties": { "group": rule.group.label() },
                });
                if let Some(url) = rule.help_uri {
                    value["helpUri"] = json!(url);
                }
                value
            })
            .collect();
        let results: Vec<Value> = self
            .findings
            .iter()
            .map(|finding| {
                let mut text = clean(&finding.message);
                if let Some(fix) = &finding.fix {
                    text.push_str(&format!(" Fix: {}", clean(fix)));
                }
                let name = finding.tool.clone().unwrap_or_else(|| self.cli.name.clone());
                let mut value = json!({
                    "ruleId": finding.id,
                    "level": sarif_level(finding.severity),
                    "message": { "text": text },
                    "locations": [{
                        "physicalLocation": {
                            "artifactLocation": { "uri": file },
                            "region": { "startLine": 1 },
                        },
                        "logicalLocations": [{ "fullyQualifiedName": format!("command/{name}"), "kind": "member" }]
                    }],
                });
                if let Some(index) = cli_registry().iter().position(|rule| rule.id == finding.id) {
                    value["ruleIndex"] = json!(index);
                }
                value
            })
            .collect();
        json!({
            "$schema": SARIF_SCHEMA,
            "version": "2.1.0",
            "runs": [{
                "tool": { "driver": {
                    "name": "mcpgrader",
                    "version": self.version,
                    "informationUri": INFORMATION_URI,
                    "rules": rules,
                }},
                "results": results,
                "properties": { "experimental": true, "kind": "cli" },
            }],
        })
    }
}

fn sarif_level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warning",
        Severity::Info => "note",
    }
}

#[cfg(test)]
mod tests {
    use mcpgrader_checks::grade_cli;
    use mcpgrader_core::{CliSnapshot, Invocation};

    use super::*;

    #[test]
    fn the_markdown_starts_with_the_marker_the_action_looks_for() {
        assert!(report().to_markdown().starts_with(MARKER));
        assert!(report().to_markdown_with_limit(300).starts_with(MARKER));
    }

    fn report() -> CliReport {
        let failed = Invocation {
            args: vec!["--help".into()],
            exit_code: Some(1),
            stderr: "\u{1b}]0;x\u{7} boom".into(),
            ..Invocation::default()
        };
        let snapshot = CliSnapshot {
            kind: "cli".into(),
            name: "tool\u{1b}[31m".into(),
            command: vec!["tool".into(), "--token".into(), "hunter2".into()],
            root_help: vec![failed.clone()],
            unknown_flag: failed,
            ..CliSnapshot::default()
        };
        CliReport::new(&snapshot, grade_cli(&snapshot, &[]), &[])
    }

    #[test]
    fn json_has_the_documented_shape_and_clean_text() {
        let value: Value = serde_json::from_str(&report().to_json().unwrap()).unwrap();
        for key in [
            "schemaVersion",
            "tool",
            "kind",
            "experimental",
            "version",
            "rubric",
            "target",
            "cli",
            "grade",
            "score",
            "scoreExact",
            "caps",
            "scores",
            "metrics",
            "findings",
            "commands",
            "skipped",
            "probeErrors",
            "probeNotes",
        ] {
            assert!(value.get(key).is_some(), "{key}");
        }
        assert_eq!(value["kind"], "cli");
        assert_eq!(value["rubric"], "cli-v1");
        assert_eq!(value["target"]["command"][2], "<redacted>");
        assert!(!value.to_string().contains("u001b"));
        assert!(
            value["metrics"]["rootHelpTokens"]
                .get("o200k_base")
                .is_some()
        );
    }

    #[test]
    fn markdown_respects_the_limit() {
        let report = report();
        assert!(report.to_markdown().contains("experimental"));
        assert!(report.to_markdown_with_limit(400).chars().count() <= 400);
    }
}
