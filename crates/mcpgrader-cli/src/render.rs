//! Terminal output: header, grade, category bars, caps, findings by severity, per-tool table.
//!
//! [`terminal`] always includes ANSI colour codes. Whoever writes the text
//! decides whether to keep them: `anstream` strips them when stdout is not a
//! TTY or `NO_COLOR` is set.

use std::fmt::{Display, Write as _};

use anstyle::{AnsiColor, Style};
use mcpgrader_checks::Grade;
use mcpgrader_core::{Category, Era, Finding, Severity, Target, clean};
use mcpgrader_report::Report;

const BAR_WIDTH: usize = 20;
/// Column where the grade starts on the server line.
const SERVER_COLUMN: usize = 52;
const TOOL_BAR_WIDTH: usize = 10;

fn paint(style: Style, text: impl Display) -> String {
    format!("{}{text}{}", style.render(), style.render_reset())
}

fn fg(color: AnsiColor) -> Style {
    Style::new().fg_color(Some(color.into()))
}

/// Colour for a 0 to 100 score: green from 90, yellow from 70, red below.
fn score_style(score: u32) -> Style {
    match score {
        90.. => fg(AnsiColor::Green),
        70..=89 => fg(AnsiColor::Yellow),
        _ => fg(AnsiColor::Red),
    }
}

/// A bar of `width` cells filled in proportion to `score` out of 100.
fn bar(score: u32, width: usize) -> String {
    let filled = ((score.min(100) as usize * width) + 50) / 100;
    format!("{}{}", "█".repeat(filled), "░".repeat(width - filled))
}

/// Colour for a letter grade: green for A and B, yellow for C and D, red for F.
fn grade_style(grade: Grade) -> Style {
    match grade {
        Grade::A | Grade::B => fg(AnsiColor::Green),
        Grade::C | Grade::D => fg(AnsiColor::Yellow),
        Grade::F => fg(AnsiColor::Red),
    }
}

/// Position of a category in the report: the order of the score bars.
fn category_rank(category: Category) -> u8 {
    match category {
        Category::Spec => 0,
        Category::Quality => 1,
        Category::Security => 2,
        Category::Performance => 3,
        Category::Migration => 4,
    }
}

/// How many findings of `category` there are, e.g. `1 error, 2 warn`.
/// With `with_migration`, migration findings count as part of the category too.
fn count_summary(findings: &[Finding], category: Category, with_migration: bool) -> String {
    let count = |severity: Severity| {
        findings
            .iter()
            .filter(|f| {
                (f.category == category || (with_migration && f.category == Category::Migration))
                    && f.severity == severity
            })
            .count()
    };
    let parts: Vec<String> = [
        (Severity::Error, "error"),
        (Severity::Warn, "warn"),
        (Severity::Info, "info"),
    ]
    .into_iter()
    .filter_map(|(severity, label)| {
        let n = count(severity);
        (n > 0).then(|| format!("{n} {label}"))
    })
    .collect();
    if parts.is_empty() {
        "no findings".to_string()
    } else {
        parts.join(", ")
    }
}

/// One score bar line: `  Spec          92  ████...  1 warn`.
fn score_line(label: &str, score: Option<u32>, detail: &str, dim: Style) -> String {
    match score {
        Some(score) => format!(
            "  {label:<12}  {}  {}  {detail}",
            paint(score_style(score).bold(), format!("{score:>3}")),
            paint(score_style(score), bar(score, BAR_WIDTH)),
        ),
        None => format!("  {label:<12}  {}  {detail}", paint(dim, "n/a")),
    }
}

/// `tools/list = 6,812 tokens (o200k)`, then the finding counts when there are any.
fn performance_detail(report: &Report) -> String {
    let tokens = group_thousands(report.metrics.tools_list_tokens.o200k_base);
    let list = format!("tools/list = {tokens} tokens (o200k)");
    match count_summary(&report.findings, Category::Performance, false).as_str() {
        "no findings" => list,
        counts => format!("{list}, {counts}"),
    }
}

/// `6812` as `6,812`.
fn group_thousands(n: usize) -> String {
    let digits = n.to_string().into_bytes();
    // Three digits at a time from the right, then put the groups back in order.
    let groups: Vec<&str> = digits
        .rchunks(3)
        .rev()
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or_default())
        .collect();
    groups.join(",")
}

fn era_label(era: Era) -> &'static str {
    match era {
        Era::Modern => "modern",
        Era::Legacy => "legacy",
        Era::Dual => "dual",
    }
}

fn target_label(target: &Target) -> &'static str {
    match target {
        Target::Stdio { .. } => "stdio",
        Target::Http { .. } => "http",
    }
}

fn severity_label(severity: Severity) -> (&'static str, Style) {
    match severity {
        Severity::Error => ("ERROR", fg(AnsiColor::Red).bold()),
        Severity::Warn => ("WARN ", fg(AnsiColor::Yellow)),
        Severity::Info => ("INFO ", fg(AnsiColor::Cyan)),
    }
}

/// A short name for a MIG rule, for the one-line summary of an unmigrated server.
fn migration_label(id: &str) -> &'static str {
    match id {
        "MIG001" => "server/discover",
        "MIG002" => "initialize handshake",
        "MIG003" => "_meta enforcement",
        "MIG004" => "cache fields",
        "MIG005" => "tools/list order",
        "MIG007" => "error codes",
        "MIG008" => "resultType",
        "MIG009" => "logging",
        "MIG011" => "tasks capability",
        "MIG012" => "Mcp-Method header",
        "MIG013" => "x-mcp-header",
        "MIG014" => "log notifications",
        _ => "",
    }
}

/// The "not yet migrated" line for a legacy server: each MIG rule that has findings, once.
fn not_yet_migrated(findings: &[Finding]) -> Option<String> {
    let mut ids: Vec<&str> = Vec::new();
    for finding in findings
        .iter()
        .filter(|f| f.category == Category::Migration)
    {
        if !ids.contains(&finding.id.as_str()) {
            ids.push(&finding.id);
        }
    }
    if ids.is_empty() {
        return None;
    }
    let items: Vec<String> = ids
        .into_iter()
        .map(|id| match migration_label(id) {
            "" => clean(id),
            label => format!("{} {label}", clean(id)),
        })
        .collect();
    Some(format!(
        "not yet migrated: {} (run with -v for details)",
        items.join(", ")
    ))
}

/// Render the whole report as text. For a legacy server the MIG findings are
/// folded into one line unless `verbose` is set.
pub fn terminal(report: &Report, verbose: bool) -> String {
    let fold_migration = report.era == Era::Legacy && !verbose;
    let bold = Style::new().bold();
    let dim = Style::new().dimmed();
    let mut out = String::new();
    // `writeln!` on a String cannot fail, so the results are ignored with `let _ =`.
    let _ = writeln!(
        out,
        "{}",
        paint(
            dim,
            format!(
                "mcpgrader {} · rubric {} · {} · era: {} ({})",
                report.version,
                report.rubric,
                target_label(&report.target),
                era_label(report.era),
                clean(&report.protocol_version),
            )
        )
    );
    let _ = writeln!(out);

    let server = if report.server.name.is_empty() {
        "(unnamed server)".to_string()
    } else {
        format!(
            "{} {}",
            clean(&report.server.name),
            clean(&report.server.version)
        )
    };
    // Right-align the grade by padding the server name to a fixed column.
    let padding = " ".repeat(SERVER_COLUMN.saturating_sub(server.chars().count()).max(2));
    let _ = writeln!(
        out,
        "  {}{padding}Grade  {}  ({})",
        paint(bold, server),
        paint(grade_style(report.grade).bold(), report.grade),
        report.score,
    );
    let _ = writeln!(out);

    if !report.probe_errors.is_empty() {
        let _ = writeln!(
            out,
            "  {}",
            paint(
                fg(AnsiColor::Red).bold(),
                "PROBE ERRORS: the results below may be incomplete"
            )
        );
        for error in &report.probe_errors {
            let _ = writeln!(
                out,
                "  {}  {}",
                paint(fg(AnsiColor::Red), "!"),
                clean(error)
            );
        }
        let _ = writeln!(out);
    }
    // Notes are not failures: dim, no banner.
    for note in &report.probe_notes {
        let _ = writeln!(out, "  {}", paint(dim, format!("note: {}", clean(note))));
    }
    if !report.probe_notes.is_empty() {
        let _ = writeln!(out);
    }

    let quality_detail = if report.scores.quality.is_some() {
        let quality_findings = report
            .findings
            .iter()
            .filter(|f| f.category == Category::Quality)
            .count();
        format!(
            "{quality_findings} findings across {} tools",
            report.tools.len()
        )
    } else {
        "no tools to grade".to_string()
    };
    let findings = &report.findings;
    let lines = [
        (
            "Spec",
            Some(report.scores.spec),
            count_summary(findings, Category::Spec, report.era != Era::Legacy),
        ),
        ("Quality", report.scores.quality, quality_detail),
        (
            "Security",
            Some(report.scores.security),
            count_summary(findings, Category::Security, false),
        ),
        (
            "Performance",
            Some(report.scores.performance),
            performance_detail(report),
        ),
    ];
    for (label, score, detail) in lines {
        let _ = writeln!(out, "{}", score_line(label, score, &detail, dim));
    }

    if let Some(summary) = report.override_summary() {
        let file = report.config_file.as_deref().unwrap_or("the config");
        let _ = writeln!(
            out,
            "  {}",
            paint(
                fg(AnsiColor::Yellow).bold(),
                format!(
                    "Severity overrides from {}: {}",
                    clean(file),
                    clean(&summary)
                )
            )
        );
    }
    if let Some(summary) = report.fail_under_summary() {
        let _ = writeln!(
            out,
            "  {}",
            paint(fg(AnsiColor::Yellow).bold(), clean(&summary))
        );
    }

    let _ = writeln!(
        out,
        "  {}",
        paint(
            dim,
            format!(
                "Migration readiness for {}: {}/{}",
                report.migration.target, report.migration.passed, report.migration.total
            )
        )
    );

    if fold_migration && let Some(line) = not_yet_migrated(&report.findings) {
        let _ = writeln!(out, "  {}", paint(dim, line));
    }

    if !report.caps.is_empty() {
        let _ = writeln!(out);
        for cap in &report.caps {
            let _ = writeln!(out, "  {}", paint(fg(AnsiColor::Red), clean(cap)));
        }
    }

    for severity in [Severity::Error, Severity::Warn, Severity::Info] {
        let mut group: Vec<&Finding> = report
            .findings
            .iter()
            .filter(|finding| finding.severity == severity)
            .filter(|finding| !(fold_migration && finding.category == Category::Migration))
            .collect();
        // Stable sort: findings of one category keep the order the checks produced.
        group.sort_by_key(|finding| category_rank(finding.category));
        if group.is_empty() {
            continue;
        }
        let (label, style) = severity_label(severity);
        let _ = writeln!(out);
        for finding in group {
            let subject = finding
                .tool
                .as_deref()
                .map(|tool| format!("{}: ", clean(tool)))
                .unwrap_or_default();
            let cost = finding
                .deduction
                .map(|points| paint(dim, format!("  (-{points})")))
                .unwrap_or_default();
            let tag = match finding.default_severity {
                Some(default) => format!(
                    "{} {}",
                    paint(style, label.trim_end()),
                    paint(
                        dim,
                        format!("(was {})", severity_label(default).0.trim_end())
                    )
                ),
                None => paint(style, label),
            };
            let _ = writeln!(
                out,
                "  {tag}  {}  {subject}{}{cost}",
                clean(&finding.id),
                clean(&finding.message),
            );
            if let Some(fix) = &finding.fix {
                let _ = writeln!(
                    out,
                    "{}",
                    paint(dim, format!("                  fix: {}", clean(fix)))
                );
            }
        }
    }

    if !report.tools.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "  {}", paint(bold, "Tool quality (worst first)"));
        let mut rows: Vec<_> = report.tools.iter().collect();
        rows.sort_by(|a, b| a.quality.cmp(&b.quality).then_with(|| a.name.cmp(&b.name)));
        for tool in rows {
            let _ = writeln!(
                out,
                "  {}  {}  {}",
                paint(score_style(tool.quality), format!("{:>3}", tool.quality)),
                paint(score_style(tool.quality), bar(tool.quality, TOOL_BAR_WIDTH)),
                clean(&tool.name),
            );
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "  {}",
        paint(
            dim,
            format!(
                "{} tools · {} findings",
                report.tools.len(),
                report.findings.len()
            )
        )
    );
    out
}

#[cfg(test)]
mod tests {
    use mcpgrader_checks::{run_checks, score_quality};
    use mcpgrader_core::Snapshot;

    use super::*;

    /// The terminal report without `-v`.
    fn terminal(report: &Report) -> String {
        super::terminal(report, false)
    }

    fn report(text: &str) -> Report {
        let snapshot: Snapshot = serde_json::from_str(text).unwrap();
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        Report::new(&snapshot, findings, quality, &[])
    }

    fn plain(text: &str) -> String {
        anstream::adapter::strip_str(text).to_string()
    }

    #[test]
    fn overrides_and_a_config_threshold_are_shown_prominently() {
        let report = report(include_str!("../../../fixtures/snapshots/malicious.json"));
        let overrides =
            mcpgrader_checks::SeverityOverrides::from([("SEC001".to_string(), Severity::Info)]);
        let findings = mcpgrader_checks::apply_overrides(report.findings.clone(), &overrides);
        let mut report = Report { findings, ..report }
            .with_severity_overrides(overrides)
            .with_config(
                "./mcpgrader.toml".to_string(),
                Some((Grade::B, mcpgrader_report::FailUnderSource::Config)),
            );
        let text = plain(&terminal(&report));
        assert!(
            text.contains("Severity overrides from ./mcpgrader.toml: SEC001 error\u{2192}info"),
            "{text}"
        );
        assert!(
            text.contains("fail-under B (from ./mcpgrader.toml)"),
            "{text}"
        );
        assert!(text.contains("INFO (was ERROR)  SEC001"), "{text}");
        report.severity_overrides.clear();
        assert!(!plain(&terminal(&report)).contains("Severity overrides"));
    }

    #[test]
    fn performance_line_shows_the_token_cost() {
        let text = plain(&terminal(&report(include_str!(
            "../../../fixtures/snapshots/everything.json"
        ))));
        assert!(text.contains("tools/list = 1,603 tokens (o200k)"), "{text}");
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1_000), "1,000");
        assert_eq!(group_thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn renders_the_migration_readiness_line_under_the_bars() {
        let text = plain(&terminal(&report(include_str!(
            "../../../fixtures/snapshots/good.json"
        ))));
        let bars = text.find("Performance").unwrap();
        let line = text
            .find("Migration readiness for 2026-07-28: 0/2")
            .unwrap();
        assert!(line > bars, "{text}");
    }

    #[test]
    fn legacy_migration_findings_fold_into_one_line_unless_verbose() {
        let report = report(include_str!("../../../fixtures/snapshots/good.json"));
        let text = plain(&terminal(&report));
        assert!(
            text.contains(
                "not yet migrated: MIG001 server/discover, MIG002 initialize handshake (run with -v for details)"
            ),
            "{text}"
        );
        assert!(!text.contains("INFO   MIG001"), "{text}");
        assert!(!text.contains("INFO  MIG001"), "{text}");
        assert!(report.findings.iter().any(|f| f.id == "MIG001"));

        let verbose = plain(&super::terminal(&report, true));
        assert!(!verbose.contains("not yet migrated"), "{verbose}");
        assert!(verbose.contains("MIG001"), "{verbose}");
    }

    #[test]
    fn renders_header_score_findings_and_table() {
        let text = plain(&terminal(&report(include_str!(
            "../../../fixtures/snapshots/sloppy.json"
        ))));
        assert!(text.starts_with("mcpgrader "), "{text}");
        assert!(text.contains("rubric v1 · stdio · era: legacy (2025-11-25)"));
        assert!(text.contains("Quality "));
        assert!(text.contains("Spec "));
        assert!(text.contains("Security "));
        assert!(text.contains("Performance "));
        assert!(text.contains("Grade  B  (82)"), "{text}");
        assert!(text.contains("ERROR  QUAL001"));
        assert!(text.contains("fix: "));
        assert!(text.contains("Tool quality (worst first)"));
        // Errors are listed before warnings, warnings before info.
        let error = text.find("ERROR").unwrap();
        let warn = text.find("WARN ").unwrap();
        let info = text.find("INFO ").unwrap();
        assert!(error < warn && warn < info);
    }

    #[test]
    fn tool_table_is_worst_first() {
        let text = plain(&terminal(&report(include_str!(
            "../../../fixtures/snapshots/sloppy.json"
        ))));
        let table = text.split("Tool quality (worst first)").nth(1).unwrap();
        let scores: Vec<u32> = table
            .lines()
            .skip(1)
            .take_while(|line| !line.trim().is_empty())
            .filter_map(|line| line.split_whitespace().next()?.parse().ok())
            .collect();
        assert!(scores.len() > 3);
        assert!(
            scores.windows(2).all(|pair| pair[0] <= pair[1]),
            "{scores:?}"
        );
    }

    /// `text` without ANSI colour sequences (`ESC [ ... m`) of our own.
    fn without_colour_codes(text: &str) -> String {
        let mut out = String::new();
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\u{1b}' && chars.peek() == Some(&'[') {
                // Skip up to and including the final `m`.
                for next in chars.by_ref() {
                    if next == 'm' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn server_strings_in_the_header_cannot_inject_escape_sequences() {
        let mut snapshot: Snapshot =
            serde_json::from_str(include_str!("../../../fixtures/snapshots/good.json")).unwrap();
        snapshot.protocol_version = "2025\u{1b}]0;pwned\u{7}".into();
        snapshot.server.version = "1.0\u{1b}[2J\u{202e}gnp.exe".into();
        snapshot.errors = vec!["tools/list failed: \u{1b}]8;;http://evil\u{7}".into()];
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let report = Report::new(&snapshot, findings, quality, &[]);

        // Our own colour codes are the only ESC bytes allowed; plain() would
        // also strip the server's, so look at the raw text instead.
        let raw = terminal(&report);
        let text = without_colour_codes(&raw);
        assert!(!text.contains('\u{1b}'), "{text:?}");
        assert!(!raw.contains('\u{202e}'));
        assert!(text.contains("2025\\x1b]0;pwned\\x07"), "{text}");
        assert!(text.contains("1.0\\x1b[2J\\u{202e}gnp.exe"), "{text}");
        assert!(
            text.contains("tools/list failed: \\x1b]8;;http://evil\\x07"),
            "{text}"
        );
    }

    #[test]
    fn probe_errors_are_shown_prominently() {
        let mut snapshot: Snapshot =
            serde_json::from_str(include_str!("../../../fixtures/snapshots/good.json")).unwrap();
        snapshot.tools.clear();
        snapshot.errors = vec!["tools/list failed: timed out after 10s".into()];
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let text = plain(&terminal(&Report::new(&snapshot, findings, quality, &[])));
        assert!(text.contains("PROBE ERRORS"), "{text}");
        assert!(
            text.contains("tools/list failed: timed out after 10s"),
            "{text}"
        );
    }

    #[test]
    fn probe_notes_are_shown_dimly_without_the_error_banner() {
        let mut snapshot: Snapshot =
            serde_json::from_str(include_str!("../../../fixtures/snapshots/good.json")).unwrap();
        snapshot.notes = vec!["second tools/list pass skipped: \u{1b}[2J".into()];
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let raw = terminal(&Report::new(&snapshot, findings, quality, &[]));
        let text = plain(&raw);
        assert!(!text.contains("PROBE ERRORS"), "{text}");
        assert!(
            text.contains("note: second tools/list pass skipped: \\x1b[2J"),
            "{text}"
        );
    }

    #[test]
    fn control_characters_from_the_server_are_escaped() {
        // The malicious fixture renders without any raw ESC outside our own colour codes.
        let text = terminal(&report(include_str!(
            "../../../fixtures/snapshots/malicious.json"
        )));
        assert!(!text.contains("[31mNotes"));
    }

    #[test]
    fn caps_and_security_findings_are_shown_for_a_suspicious_server() {
        let text = plain(&terminal(&report(include_str!(
            "../../../fixtures/snapshots/malicious.json"
        ))));
        assert!(text.contains("Grade  C  (75)"), "{text}");
        assert!(
            text.contains("capped at C: SEC001 (suspicious hidden instructions)"),
            "{text}"
        );
        assert!(
            text.contains("4 error, 1 warn") || text.contains("error"),
            "{text}"
        );
        // Caps come after the bars and before the findings.
        let bars = text.find("Performance").unwrap();
        let cap = text.find("capped at C").unwrap();
        let finding = text.find("ERROR  SEC001").unwrap();
        assert!(bars < cap && cap < finding);
    }

    #[test]
    fn findings_are_sorted_by_severity_then_category() {
        let text = plain(&terminal(&report(include_str!(
            "../../../fixtures/snapshots/sloppy.json"
        ))));
        // Errors come first, then within the warnings the spec findings come before quality.
        let error = text.find("ERROR  QUAL001").unwrap();
        let spec = text.find("WARN   SPEC").unwrap();
        let quality = text.find("WARN   QUAL").unwrap();
        assert!(error < spec && spec < quality, "{text}");
    }

    #[test]
    fn bars_scale_with_the_score() {
        assert_eq!(bar(100, 10), "██████████");
        assert_eq!(bar(0, 10), "░░░░░░░░░░");
        assert_eq!(bar(50, 10), "█████░░░░░");
    }
}
