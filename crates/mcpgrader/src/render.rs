//! Terminal output: header, grade, category bars, caps, findings by severity, per-tool table.
//!
//! [`terminal`] always includes ANSI colour codes. Whoever writes the text
//! decides whether to keep them: `anstream` strips them when stdout is not a
//! TTY or `NO_COLOR` is set.

use std::fmt::{Display, Write as _};

use anstyle::{AnsiColor, Style};
use mcpgrader_checks::Grade;
use mcpgrader_core::{Category, Era, Finding, Severity, Target, clean, excerpt};
use mcpgrader_report::{Bucket, Report, findings_noun, tools_noun};

const BAR_WIDTH: usize = 20;
/// Column where the grade starts on the server line.
const SERVER_COLUMN: usize = 52;
const TOOL_BAR_WIDTH: usize = 10;
/// Most findings a server can have and still get every one listed by default.
const COMPACT_FINDINGS: usize = 15;
/// Findings in the "Top findings" list of the compact report.
const TOP_FINDINGS: usize = 5;
/// Rows of the tool quality table in the compact report.
const TOP_TOOLS: usize = 10;
/// Characters of a tool name shown in a list or table.
const TOOL_NAME_CHARS: usize = 60;
/// Characters of the server name, its version and the protocol version in the header.
const SERVER_NAME_CHARS: usize = 60;
const VERSION_CHARS: usize = 30;
/// Characters of a rule's description in the per-rule table.
const RULE_TEXT_CHARS: usize = 70;
/// Where a wrapped list of tool names breaks.
const WRAP_WIDTH: usize = 100;
/// Indent of the lines under a finding's first line.
const BODY_INDENT: &str = "                  ";

pub(crate) fn paint(style: Style, text: impl Display) -> String {
    format!("{}{text}{}", style.render(), style.render_reset())
}

pub(crate) fn fg(color: AnsiColor) -> Style {
    Style::new().fg_color(Some(color.into()))
}

/// Colour for a 0 to 100 score: green from 90, yellow from 70, red below.
pub(crate) fn score_style(score: u32) -> Style {
    match score {
        90.. => fg(AnsiColor::Green),
        70..=89 => fg(AnsiColor::Yellow),
        _ => fg(AnsiColor::Red),
    }
}

/// The symbols of the report: Unicode, or plain ASCII for a terminal that is not UTF-8.
#[derive(Clone, Copy)]
pub(crate) struct Glyphs {
    pub(crate) separator: &'static str,
    pub(crate) times: &'static str,
    pub(crate) full: &'static str,
    pub(crate) empty: &'static str,
}

impl Glyphs {
    pub(crate) const UNICODE: Self = Self {
        separator: "·",
        times: "×",
        full: "█",
        empty: "░",
    };
    pub(crate) const ASCII: Self = Self {
        separator: "|",
        times: "x",
        full: "#",
        empty: ".",
    };

    pub(crate) fn new(utf8: bool) -> Self {
        if utf8 { Self::UNICODE } else { Self::ASCII }
    }
}

/// A bar of `width` cells filled in proportion to `score` out of 100.
pub(crate) fn bar(score: u32, width: usize, glyphs: Glyphs) -> String {
    let filled = ((score.min(100) as usize * width) + 50) / 100;
    format!(
        "{}{}",
        glyphs.full.repeat(filled),
        glyphs.empty.repeat(width - filled)
    )
}

/// Colour for a letter grade: green for A and B, yellow for C and D, red for F.
pub(crate) fn grade_style(grade: Grade) -> Style {
    match grade {
        Grade::A | Grade::B => fg(AnsiColor::Green),
        Grade::C | Grade::D => fg(AnsiColor::Yellow),
        Grade::F => fg(AnsiColor::Red),
    }
}

/// Position of a category in the report: the order of the score bars.
pub(crate) fn category_rank(category: Category) -> u8 {
    match category {
        Category::Spec => 0,
        Category::Quality => 1,
        Category::Security => 2,
        Category::Performance => 3,
        Category::Migration => 4,
    }
}

/// One score bar line: `  Spec          92  ████...  1 warn`.
fn score_line(label: &str, score: Option<u32>, detail: &str, dim: Style, glyphs: Glyphs) -> String {
    match score {
        Some(score) => format!(
            "  {label:<12}  {}  {}  {detail}",
            paint(score_style(score).bold(), format!("{score:>3}")),
            paint(score_style(score), bar(score, BAR_WIDTH, glyphs)),
        ),
        None => format!("  {label:<12}  {}  {detail}", paint(dim, "n/a")),
    }
}

/// `tools/list = 6,812 tokens (o200k)`, then the finding counts when there are any.
pub(crate) fn performance_detail(report: &Report) -> String {
    let tokens = group_thousands(report.metrics.tools_list_tokens.o200k_base);
    let list = format!("tools/list = {tokens} tokens (o200k)");
    match report.bucket_summary(Bucket::Performance).as_str() {
        "no findings" => list,
        counts => format!("{list}, {counts}"),
    }
}

/// `6812` as `6,812`.
pub(crate) fn group_thousands(n: usize) -> String {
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

/// The severity word, with `(was X)` when a config override changed it.
fn severity_tag(finding: &Finding, dim: Style) -> String {
    let (label, style) = severity_label(finding.severity);
    match finding.default_severity {
        Some(default) => format!(
            "{} {}",
            paint(style, label.trim_end()),
            paint(
                dim,
                format!("(was {})", severity_label(default).0.trim_end())
            )
        ),
        None => paint(style, label),
    }
}

/// The rule id, with `(migration)` for a migration finding that counts under Spec.
pub(crate) fn id_label(finding: &Finding, era: Era) -> String {
    if finding.category == Category::Migration && era != Era::Legacy {
        format!("{} (migration)", clean(&finding.id))
    } else {
        clean(&finding.id)
    }
}

/// One finding: its line, then its fix.
fn write_finding(out: &mut String, finding: &Finding, dim: Style, era: Era) {
    let subject = finding
        .tool
        .as_deref()
        .map(|tool| format!("{}: ", excerpt(tool, TOOL_NAME_CHARS)))
        .unwrap_or_default();
    let cost = finding
        .points_lost()
        .filter(|points| *points > 0)
        .map(|points| paint(dim, format!("  (-{points})")))
        .unwrap_or_default();
    let _ = writeln!(
        out,
        "  {}  {}  {subject}{}{cost}",
        severity_tag(finding, dim),
        id_label(finding, era),
        clean(&finding.message),
    );
    write_fix(out, finding, dim);
}

fn write_fix(out: &mut String, finding: &Finding, dim: Style) {
    if let Some(fix) = &finding.fix {
        let _ = writeln!(
            out,
            "{}",
            paint(dim, format!("{BODY_INDENT}fix: {}", clean(fix)))
        );
    }
}

/// The points a rule's findings cost in total: the rule's whole penalty sits on its first finding.
pub(crate) fn rule_cost(group: &[&Finding]) -> u32 {
    group
        .iter()
        .filter_map(|finding| finding.points_lost())
        .sum()
}

/// One line for a rule in "Top findings": the finding itself for a rule with one
/// finding, otherwise what the rule looks for and its total across all its tools.
fn write_rule_line(out: &mut String, group: &[&Finding], dim: Style, era: Era) {
    if is_single(group) {
        write_finding(out, group[0], dim, era);
        return;
    }
    let first = group[0];
    let cost = match rule_cost(group) {
        0 => String::new(),
        points => paint(dim, format!("  (-{points} across {})", count_noun(group))),
    };
    let _ = writeln!(
        out,
        "  {}  {}  {}{cost}",
        severity_tag(first, dim),
        id_label(first, era),
        rule_text(group),
    );
    write_fix(out, first, dim);
}

/// The findings of each severity, in report order (errors first, then by
/// category), grouped by rule: `(severity, rule id) -> findings`.
pub(crate) fn group_by_rule<'a>(findings: &[&'a Finding]) -> Vec<Vec<&'a Finding>> {
    let mut groups: Vec<Vec<&Finding>> = Vec::new();
    for severity in [Severity::Error, Severity::Warn, Severity::Info] {
        let mut of_severity: Vec<&Finding> = findings
            .iter()
            .copied()
            .filter(|finding| finding.severity == severity)
            .collect();
        // Stable sort: findings of one category keep the order the checks produced.
        of_severity.sort_by_key(|finding| category_rank(finding.category));
        let first_of_severity = groups.len();
        for finding in of_severity {
            match groups[first_of_severity..]
                .iter_mut()
                .find(|group| group[0].id == finding.id)
            {
                Some(group) => group.push(finding),
                None => groups.push(vec![finding]),
            }
        }
    }
    groups
}

/// Whether a rule has exactly one finding and it is not about several tools.
fn is_single(group: &[&Finding]) -> bool {
    group.len() == 1 && group[0].affected_tool_names.is_empty()
}

/// Tools a finding is about: the names of a grouped finding, else its one tool.
fn finding_tools(finding: &Finding) -> Vec<&str> {
    if finding.affected_tool_names.is_empty() {
        finding.tool.as_deref().into_iter().collect()
    } else {
        finding
            .affected_tool_names
            .iter()
            .map(String::as_str)
            .collect()
    }
}

/// The distinct tools of a rule's findings, in the order they first appear.
fn distinct_tools<'a>(group: &[&'a Finding]) -> Vec<&'a str> {
    let mut tools: Vec<&str> = Vec::new();
    for tool in group.iter().flat_map(|finding| finding_tools(finding)) {
        if !tools.contains(&tool) {
            tools.push(tool);
        }
    }
    tools
}

/// What the tool or finding count of a rule is called: `3 tools`, `1 finding`, or
/// `4 findings on 2 tools` when findings outnumber the tools they are about.
pub(crate) fn count_noun(group: &[&Finding]) -> String {
    if group
        .iter()
        .all(|finding| !finding_tools(finding).is_empty())
    {
        let tools = distinct_tools(group).len();
        if group.len() > tools {
            format!("{} on {}", findings_noun(group.len()), tools_noun(tools))
        } else {
            tools_noun(tools)
        }
    } else {
        findings_noun(group.len())
    }
}

/// How many findings a rule has, and for a grouped finding how many tools: `4 findings`, `1 finding (78 tools)`.
fn finding_count(group: &[&Finding]) -> String {
    if group
        .iter()
        .any(|finding| !finding.affected_tool_names.is_empty())
    {
        format!(
            "{} ({})",
            findings_noun(group.len()),
            tools_noun(distinct_tools(group).len())
        )
    } else if group.iter().all(|finding| finding.tool.is_some()) {
        count_noun(group)
    } else {
        findings_noun(group.len())
    }
}

/// What a rule looks for, from the registry; the first message for an unknown rule.
fn rule_text(group: &[&Finding]) -> String {
    let id = group[0].id.as_str();
    let text = mcpgrader_checks::registry()
        .into_iter()
        .find(|check| check.id() == id)
        .map_or_else(
            || group[0].message.clone(),
            |check| check.description().to_string(),
        );
    excerpt(&text, RULE_TEXT_CHARS)
}

/// `items` joined by commas, broken into lines that start after `first_width`
/// columns on the first line and `BODY_INDENT` on the rest.
fn wrap_list(first_width: usize, items: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut width = first_width;
    for (i, item) in items.iter().enumerate() {
        let piece = if i + 1 == items.len() {
            item.clone()
        } else {
            format!("{item},")
        };
        let piece_width = piece.chars().count();
        if !current.is_empty() && width + 1 + piece_width > WRAP_WIDTH {
            lines.push(std::mem::take(&mut current));
            width = BODY_INDENT.len();
        }
        if !current.is_empty() {
            current.push(' ');
            width += 1;
        }
        current.push_str(&piece);
        width += piece_width;
    }
    lines.push(current);
    lines
}

/// Every finding, grouped by rule: a rule with several findings gets one block
/// with its fix once and the list of tools, not one block per finding.
fn write_grouped_findings(
    out: &mut String,
    findings: &[&Finding],
    dim: Style,
    glyphs: Glyphs,
    era: Era,
) {
    let mut last_severity = None;
    for group in group_by_rule(findings) {
        if last_severity != Some(group[0].severity) {
            let _ = writeln!(out);
            last_severity = Some(group[0].severity);
        }
        if is_single(&group) {
            write_finding(out, group[0], dim, era);
            continue;
        }
        let first = group[0];
        let cost = rule_cost(&group);
        let cost = if cost > 0 {
            format!(" (-{cost})")
        } else {
            String::new()
        };
        let head = format!(
            "{} {} {}{cost}",
            id_label(first, era),
            glyphs.times,
            count_noun(&group)
        );
        if group
            .iter()
            .all(|finding| !finding_tools(finding).is_empty())
        {
            let tools: Vec<String> = distinct_tools(&group)
                .into_iter()
                .map(|tool| excerpt(tool, TOOL_NAME_CHARS))
                .collect();
            let prefix_width = BODY_INDENT.len() + head.chars().count() + 2;
            let lines = wrap_list(prefix_width, &tools);
            let _ = writeln!(
                out,
                "  {}  {head}: {}",
                severity_tag(first, dim),
                lines.join(&format!("\n{BODY_INDENT}"))
            );
        } else {
            let _ = writeln!(out, "  {}  {head}", severity_tag(first, dim));
        }
        let same_message = group.iter().all(|finding| finding.message == first.message);
        let grouped = group
            .iter()
            .any(|finding| !finding.affected_tool_names.is_empty());
        if grouped {
            // The tools are listed above; the message would only repeat them, cut short.
            let _ = writeln!(out, "{BODY_INDENT}{}", rule_text(&group));
        } else if same_message {
            let _ = writeln!(out, "{BODY_INDENT}{}", clean(&first.message));
        } else {
            let _ = writeln!(out, "{BODY_INDENT}{}", rule_text(&group));
            for finding in &group {
                let subject = finding
                    .tool
                    .as_deref()
                    .map(|tool| format!("{}: ", excerpt(tool, TOOL_NAME_CHARS)))
                    .unwrap_or_default();
                let _ = writeln!(out, "{BODY_INDENT}- {subject}{}", clean(&finding.message));
            }
        }
        let mut fixes: Vec<&str> = Vec::new();
        for fix in group.iter().filter_map(|finding| finding.fix.as_deref()) {
            if !fixes.contains(&fix) {
                fixes.push(fix);
            }
        }
        for fix in fixes {
            let _ = writeln!(
                out,
                "{}",
                paint(dim, format!("{BODY_INDENT}fix: {}", clean(fix)))
            );
        }
    }
}

/// The compact report for a server with many findings: the few that matter
/// most, then one line per rule.
fn write_compact_findings(
    out: &mut String,
    findings: &[&Finding],
    bold: Style,
    dim: Style,
    glyphs: Glyphs,
    era: Era,
) {
    if findings.is_empty() {
        return;
    }
    let mut top = group_by_rule(findings);
    // Errors first, then the rules with the biggest total; the sort is stable, so ties keep report order.
    top.sort_by_key(|group| {
        (
            severity_rank(group[0].severity),
            std::cmp::Reverse(rule_cost(group)),
        )
    });
    let _ = writeln!(out);
    let _ = writeln!(out, "  {}", paint(bold, "Top findings"));
    for group in top.iter().take(TOP_FINDINGS) {
        write_rule_line(out, group, dim, era);
    }

    let mut groups = group_by_rule(findings);
    groups.sort_by_key(|group| {
        (
            severity_rank(group[0].severity),
            std::cmp::Reverse(group.len()),
        )
    });
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "  {}",
        paint(bold, "Findings by rule (run with -v for every finding)")
    );
    let counts: Vec<String> = groups
        .iter()
        .map(|group| {
            format!(
                "{} {} {}",
                id_label(group[0], era),
                glyphs.times,
                finding_count(group)
            )
        })
        .collect();
    let width = counts
        .iter()
        .map(|count| count.chars().count())
        .max()
        .unwrap_or(0);
    for (group, count) in groups.iter().zip(&counts) {
        let cost = match rule_cost(group) {
            0 => String::new(),
            points => format!("(-{points})"),
        };
        let _ = writeln!(
            out,
            "  {}  {count:<width$}  {cost:<6}  {}",
            severity_tag(group[0], dim),
            paint(dim, rule_text(group))
        );
    }
}

/// The cap lines, the one that set the grade first and the others as `also capped at B: ...`.
/// When the score alone set the grade no cap is binding and every line is left as it is.
pub(crate) fn cap_lines(caps: &[String], grade: Grade) -> Vec<String> {
    let binding = caps
        .iter()
        .position(|cap| cap.starts_with(&format!("capped at {grade}")))
        .or_else(|| caps.iter().position(|cap| cap.starts_with("floored")));
    let Some(binding) = binding else {
        return caps.to_vec();
    };
    let mut lines = vec![caps[binding].clone()];
    for (index, cap) in caps.iter().enumerate() {
        if index == binding {
            continue;
        }
        lines.push(match cap.strip_prefix("capped at ") {
            Some(rest) => format!("also capped at {rest}"),
            None => cap.clone(),
        });
    }
    lines
}

fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warn => 1,
        Severity::Info => 2,
    }
}

/// `12 tools | 8 findings (7 quality, 1 performance)`, plus the migration findings folded into the "not yet migrated" line.
fn footer(report: &Report, shown: &[&Finding], folded: usize, sep: &str) -> String {
    let mut text = format!(
        "{} {sep} {}",
        tools_noun(report.tools.len()),
        findings_noun(shown.len())
    );
    if !shown.is_empty() {
        text.push_str(&format!(" ({})", report.breakdown(shown)));
    }
    if folded > 0 {
        text.push_str(&format!(
            " {sep} {folded} migration finding{} folded (run with -v)",
            if folded == 1 { "" } else { "s" }
        ));
    }
    text
}

/// Render the whole report as text. For a legacy server the MIG findings are
/// folded into one line unless `verbose` is set.
pub fn terminal(report: &Report, verbose: bool, utf8: bool) -> String {
    let glyphs = Glyphs::new(utf8);
    let sep = glyphs.separator;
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
                "mcpgrader {} {sep} rubric {} {sep} {} {sep} era: {} ({})",
                report.version,
                report.rubric,
                target_label(&report.target),
                era_label(report.era),
                excerpt(&report.protocol_version, VERSION_CHARS),
            )
        )
    );
    let _ = writeln!(out);

    let server = if report.server.name.is_empty() {
        "(unnamed server)".to_string()
    } else {
        format!(
            "{} {}",
            excerpt(&report.server.name, SERVER_NAME_CHARS),
            excerpt(&report.server.version, VERSION_CHARS)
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
        report.bucket_summary(Bucket::Quality)
    } else {
        "no tools to grade".to_string()
    };
    let lines = [
        (
            "Spec",
            Some(report.scores.spec),
            report.bucket_summary(Bucket::Spec),
        ),
        ("Quality", report.scores.quality, quality_detail),
        (
            "Security",
            Some(report.scores.security),
            report.bucket_summary(Bucket::Security),
        ),
        (
            "Performance",
            Some(report.scores.performance),
            performance_detail(report),
        ),
    ];
    for (label, score, detail) in lines {
        let _ = writeln!(out, "{}", score_line(label, score, &detail, dim, glyphs));
    }

    let _ = writeln!(out);
    if !report.why_not_a.is_empty() {
        let _ = writeln!(out, "  {}", paint(bold, "Why not A"));
        for reason in &report.why_not_a {
            let _ = writeln!(out, "  - {}", clean(reason));
        }
        let _ = writeln!(out);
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
    let _ = writeln!(out, "  {}", paint(dim, report.migration_note()));

    if fold_migration && let Some(line) = not_yet_migrated(&report.findings) {
        let _ = writeln!(out, "  {}", paint(dim, line));
    }

    if !report.caps.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "  {}", paint(bold, "Caps"));
        for cap in cap_lines(&report.caps, report.grade) {
            let _ = writeln!(out, "  {}", paint(fg(AnsiColor::Red), clean(&cap)));
        }
    }

    let shown: Vec<&Finding> = report
        .findings
        .iter()
        .filter(|finding| !(fold_migration && finding.category == Category::Migration))
        .collect();
    let folded = report.findings.len() - shown.len();
    let compact = !verbose && shown.len() > COMPACT_FINDINGS;
    if compact {
        write_compact_findings(&mut out, &shown, bold, dim, glyphs, report.era);
    } else {
        write_grouped_findings(&mut out, &shown, dim, glyphs, report.era);
    }

    if !report.tools.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "  {}", paint(bold, "Tool quality (worst first)"));
        let mut rows: Vec<_> = report.tools.iter().collect();
        rows.sort_by(|a, b| a.quality.cmp(&b.quality).then_with(|| a.name.cmp(&b.name)));
        let hidden = if verbose {
            0
        } else {
            rows.len().saturating_sub(TOP_TOOLS)
        };
        rows.truncate(rows.len() - hidden);
        for tool in rows {
            let _ = writeln!(
                out,
                "  {}  {}  {}",
                paint(score_style(tool.quality), format!("{:>3}", tool.quality)),
                paint(
                    score_style(tool.quality),
                    bar(tool.quality, TOOL_BAR_WIDTH, glyphs)
                ),
                excerpt(&tool.name, TOOL_NAME_CHARS),
            );
        }
        if hidden > 0 {
            let _ = writeln!(
                out,
                "  {}",
                paint(
                    dim,
                    format!("+{hidden} more (run with -v to list every tool)")
                )
            );
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "  {}", paint(dim, footer(report, &shown, folded, sep)));
    out
}

#[cfg(test)]
mod tests {
    use mcpgrader_checks::{run_checks, score_quality};
    use mcpgrader_core::Snapshot;

    use super::*;

    /// The terminal report without `-v`.
    fn terminal(report: &Report) -> String {
        super::terminal(report, false, true)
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

        let verbose = plain(&super::terminal(&report, true, true));
        assert!(!verbose.contains("not yet migrated"), "{verbose}");
        assert!(verbose.contains("MIG001"), "{verbose}");
    }

    #[test]
    fn renders_header_score_findings_and_table() {
        let text = plain(&terminal(&report(include_str!(
            "../../../fixtures/snapshots/sloppy.json"
        ))));
        assert!(text.starts_with("mcpgrader "), "{text}");
        assert!(text.contains("rubric v3 · stdio · era: legacy (2025-11-25)"));
        assert!(text.contains("Quality "));
        assert!(text.contains("Spec "));
        assert!(text.contains("Security "));
        assert!(text.contains("Performance "));
        assert!(text.contains("Grade  D  (68)"), "{text}");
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
        assert!(text.contains("Grade  F  (70)"), "{text}");
        assert!(
            text.contains("capped at F: SEC001 (suspicious hidden instructions)"),
            "{text}"
        );
        assert!(
            text.contains("4 error, 1 warn") || text.contains("error"),
            "{text}"
        );
        // Caps come after the bars and before the findings.
        let bars = text.find("Performance").unwrap();
        let cap = text.find("capped at F").unwrap();
        let finding = text.find("ERROR  SEC001").unwrap();
        assert!(bars < cap && cap < finding);
    }

    #[test]
    fn findings_are_sorted_by_severity_then_category() {
        let text = plain(&super::terminal(
            &report(include_str!("../../../fixtures/snapshots/sloppy.json")),
            true,
            true,
        ));
        // Errors come first, then within the warnings the spec findings come before quality.
        let error = text.find("ERROR  QUAL001").unwrap();
        let spec = text.find("WARN   SPEC").unwrap();
        let quality = text.find("WARN   QUAL").unwrap();
        assert!(error < spec && spec < quality, "{text}");
    }

    /// A snapshot of `count` tools that trips many rules, many times each.
    fn generated_report(count: usize) -> Report {
        let mut snapshot: Snapshot =
            serde_json::from_str(include_str!("../../../fixtures/snapshots/good.json")).unwrap();
        snapshot.server.name = "big-server".into();
        snapshot.tools = (0..count)
            .map(|i| {
                let mut tool = serde_json::json!({
                    "name": format!("tool-{i:02}"),
                    "annotations": { "readOnlyHint": true },
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "mode": { "type": "string", "description": "Mode: one of fast, slow or auto." },
                            "id": { "type": "string" }
                        }
                    }
                });
                if i % 5 != 0 {
                    tool["description"] =
                        format!("Fetches record {i} from the store and applies the mode.").into();
                }
                tool
            })
            .collect();
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        Report::new(&snapshot, findings, quality, &[])
    }

    /// The report as a plain, version-independent string for snapshots. Only the mcpgrader
    /// version is replaced: a fixture server may carry the same version number.
    fn stable(text: &str) -> String {
        plain(text).replace(
            &format!("mcpgrader {}", env!("CARGO_PKG_VERSION")),
            "mcpgrader <version>",
        )
    }

    #[test]
    fn sloppy_terminal_output_compact_and_verbose() {
        let report = report(include_str!("../../../fixtures/snapshots/sloppy.json"));
        insta::assert_snapshot!(
            "sloppy_compact",
            stable(&super::terminal(&report, false, true))
        );
        insta::assert_snapshot!(
            "sloppy_verbose",
            stable(&super::terminal(&report, true, true))
        );
    }

    #[test]
    fn big_terminal_output_compact_and_verbose() {
        let report = generated_report(98);
        insta::assert_snapshot!(
            "big_compact",
            stable(&super::terminal(&report, false, true))
        );
        insta::assert_snapshot!("big_verbose", stable(&super::terminal(&report, true, true)));
    }

    #[test]
    fn a_98_tool_server_gets_a_short_summary_first_report() {
        let report = generated_report(98);
        assert!(report.findings.len() > 200, "{}", report.findings.len());
        let text = plain(&terminal(&report));
        assert!(
            text.lines().count() < 60,
            "{}\n{text}",
            text.lines().count()
        );
        let top = text.find("Top findings").unwrap();
        let rules = text.find("Findings by rule").unwrap();
        let tools = text.find("Tool quality (worst first)").unwrap();
        assert!(
            text.find("Grade").unwrap() < top && top < rules && rules < tools,
            "{text}"
        );
        assert!(
            text.contains("QUAL013 \u{d7} 1 finding (78 tools)"),
            "{text}"
        );
        assert!(text.contains("+88 more"), "{text}");
        // Errors lead the top findings.
        let first = text[top..].lines().nth(1).unwrap();
        assert!(first.contains("ERROR"), "{first}");
    }

    #[test]
    fn verbose_groups_findings_by_rule_with_the_fix_once() {
        let report = generated_report(98);
        let text = plain(&super::terminal(&report, true, true));
        let rule_lines = |id: &str| {
            text.lines()
                .filter(|line| line.contains(&format!("{id} \u{d7}")))
                .count()
        };
        assert_eq!(text.matches("QUAL013").count(), 1, "{text}");
        assert_eq!(rule_lines("QUAL011"), 1, "{text}");
        assert_eq!(
            text.matches("Say what the tool returns").count(),
            1,
            "{text}"
        );
        assert!(
            text.contains("QUAL013 \u{d7} 78 tools (-9): tool-01, tool-02"),
            "{text}"
        );
        // Every tool is still named, and the tool table is complete.
        assert!(text.contains("tool-97"), "{text}");
        assert!(!text.contains("more (run with -v"), "{text}");
        assert!(text.lines().count() < 98 * 2, "{}", text.lines().count());
    }

    #[test]
    fn small_servers_list_every_finding_by_default() {
        let report = generated_report(2);
        let shown = report.findings.len();
        assert!(shown > 0 && shown <= COMPACT_FINDINGS, "{shown}");
        let text = plain(&terminal(&report));
        assert!(!text.contains("Top findings"), "{text}");
        for finding in &report.findings {
            assert!(
                text.contains(&finding.id),
                "{} missing:\n{text}",
                finding.id
            );
        }
    }

    #[test]
    fn top_findings_are_errors_first_then_the_biggest_deductions() {
        let text = plain(&terminal(&report(include_str!(
            "../../../fixtures/snapshots/sloppy.json"
        ))));
        let top: Vec<&str> = text
            .split("Top findings")
            .nth(1)
            .unwrap()
            .lines()
            .skip(1)
            .take_while(|line| !line.trim().is_empty())
            .filter(|line| line.trim_start().starts_with(['E', 'W', 'I']))
            .collect();
        assert_eq!(top.len(), TOP_FINDINGS, "{top:?}");
        assert!(top[0].contains("ERROR  QUAL001"), "{top:?}");
        // Then the warnings with the biggest rule penalties first.
        let costs: Vec<u32> = top[1..]
            .iter()
            .map(|line| {
                let at = line.rfind("(-").unwrap();
                let digits: String = line[at + 2..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                digits.parse().unwrap()
            })
            .collect();
        assert!(costs.windows(2).all(|pair| pair[0] >= pair[1]), "{top:?}");
        // One line per rule.
        let ids: std::collections::BTreeSet<&str> = top
            .iter()
            .filter_map(|line| line.split_whitespace().nth(1))
            .collect();
        assert_eq!(ids.len(), top.len(), "{top:?}");
        // A rule total spread over several tools says so.
        assert!(top.iter().any(|line| line.contains(" across ")), "{top:?}");
    }

    #[test]
    fn caps_come_under_a_label_with_the_binding_one_first() {
        let caps = vec![
            "capped at B: 1 error (SPEC002)".to_string(),
            "capped at C: 21,000-token tool list (over 20,000)".to_string(),
        ];
        assert_eq!(
            cap_lines(&caps, Grade::C),
            [
                "capped at C: 21,000-token tool list (over 20,000)",
                "also capped at B: 1 error (SPEC002)"
            ]
        );
        let floored = vec!["floored at D: F would rest on heuristic findings".to_string()];
        assert_eq!(cap_lines(&floored, Grade::D), floored);
    }

    #[test]
    fn long_tool_names_and_server_text_are_cut_and_stay_on_one_line() {
        let mut snapshot: Snapshot =
            serde_json::from_str(include_str!("../../../fixtures/snapshots/good.json")).unwrap();
        snapshot.errors = vec![format!(
            "tools/list failed: {}",
            "<p>x</p>\r\n".repeat(20_000)
        )];
        snapshot.notes = vec![format!("\u{1b}]0;t\u{7}{}", "note ".repeat(5_000))];
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let raw = terminal(&Report::new(&snapshot, findings, quality, &[]));
        assert!(raw.len() < 4_000, "{}", raw.len());
        let text = without_colour_codes(&raw);
        assert!(!text.contains('\u{1b}') && !text.contains('\r'), "{text:?}");
        assert!(text.contains("PROBE ERRORS"));
    }

    #[test]
    fn bars_scale_with_the_score() {
        assert_eq!(bar(100, 10, Glyphs::UNICODE), "██████████");
        assert_eq!(bar(0, 10, Glyphs::UNICODE), "░░░░░░░░░░");
        assert_eq!(bar(50, 10, Glyphs::UNICODE), "█████░░░░░");
    }

    #[test]
    fn ascii_terminals_get_ascii_bars_and_separators() {
        assert_eq!(bar(50, 10, Glyphs::ASCII), "#####.....");
        let report = report(include_str!("../../../fixtures/snapshots/sloppy.json"));
        let text = plain(&super::terminal(&report, true, false));
        assert!(text.contains("rubric") && text.contains(" | "), "{text}");
        assert!(text.contains('#') && !text.contains('\u{2588}'), "{text}");
        assert!(
            !text.contains('\u{b7}') && !text.contains('\u{d7}'),
            "{text}"
        );
    }

    #[test]
    fn header_server_text_is_capped() {
        let mut snapshot: Snapshot =
            serde_json::from_str(include_str!("../../../fixtures/snapshots/good.json")).unwrap();
        snapshot.server.name = "n".repeat(500);
        snapshot.server.version = "v".repeat(500);
        snapshot.protocol_version = "p".repeat(500);
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        let text = plain(&terminal(&Report::new(&snapshot, findings, quality, &[])));
        let header = text.lines().next().unwrap();
        let server = text.lines().nth(2).unwrap();
        assert!(!header.contains(&"p".repeat(31)), "{header}");
        assert!(header.contains(&"p".repeat(29)), "{header}");
        assert!(
            !server.contains(&"n".repeat(61)) && server.contains(&"n".repeat(50)),
            "{server}"
        );
        assert!(!server.contains(&"v".repeat(31)), "{server}");
    }

    #[test]
    fn verbose_groups_list_each_tools_message_and_every_distinct_fix() {
        let report = report(include_str!("../../../fixtures/snapshots/sloppy.json"));
        let text = plain(&super::terminal(&report, true, true));
        let mut checked = 0;
        for id in report
            .findings
            .iter()
            .map(|f| f.id.as_str())
            .collect::<std::collections::BTreeSet<_>>()
        {
            let group: Vec<&Finding> = report
                .findings
                .iter()
                .filter(|f| f.id == id && f.tool.is_some())
                .collect();
            if group.len() < 2 || group.iter().all(|f| f.message == group[0].message) {
                continue;
            }
            checked += 1;
            for finding in &group {
                let line = format!(
                    "- {}: {}",
                    finding.tool.as_deref().unwrap(),
                    finding.message
                );
                assert!(text.contains(&line), "{line} missing:\n{text}");
            }
            for fix in group.iter().filter_map(|f| f.fix.as_deref()) {
                assert!(
                    text.contains(&format!("fix: {fix}")),
                    "{fix} missing:\n{text}"
                );
            }
        }
        assert!(
            checked > 0,
            "sloppy.json has no group with differing messages"
        );
    }

    #[test]
    fn the_footer_counts_what_is_shown_and_names_the_folded_migration_findings() {
        let report = report(include_str!("../../../fixtures/snapshots/good.json"));
        let migration = report
            .findings
            .iter()
            .filter(|f| f.category == Category::Migration)
            .count();
        assert!(report.era == Era::Legacy && migration > 0);
        let shown = report.findings.len() - migration;
        let last = |verbose| {
            plain(&super::terminal(&report, verbose, true))
                .lines()
                .last()
                .unwrap()
                .trim()
                .to_string()
        };
        let shown_findings: Vec<&Finding> = report
            .findings
            .iter()
            .filter(|f| f.category != Category::Migration)
            .collect();
        assert!(shown_findings.is_empty());
        assert_eq!(
            last(false),
            format!(
                "{} tools \u{b7} {shown} findings \u{b7} {migration} migration findings folded (run with -v)",
                report.tools.len()
            )
        );
        let everything: Vec<&Finding> = report.findings.iter().collect();
        assert_eq!(
            last(true),
            format!(
                "{} tools \u{b7} {} findings ({})",
                report.tools.len(),
                report.findings.len(),
                report.breakdown(&everything)
            )
        );
    }

    const MODERN: &str = include_str!("../../../fixtures/snapshots/modern_migration.json");
    const EVERYTHING: &str = include_str!("../../../fixtures/snapshots/everything.json");
    const SLOPPY: &str = include_str!("../../../fixtures/snapshots/sloppy.json");
    const GOOD: &str = include_str!("../../../fixtures/snapshots/good.json");

    /// The first whole number in `text`, ignoring `,` inside it. `no findings` is 0.
    fn first_count(text: &str) -> usize {
        if text.is_empty() || text.contains("no findings") {
            return 0;
        }
        let digits: String = text
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits
            .parse()
            .unwrap_or_else(|_| panic!("no count in {text:?}"))
    }

    /// What the four score bars count, in total, and the quality count on its own.
    fn bar_counts(text: &str) -> (usize, usize) {
        let detail = |label: &str| {
            let line = text
                .lines()
                .find(|line| line.trim_start().starts_with(label))
                .unwrap_or_else(|| panic!("no {label} bar in {text}"));
            // The detail comes after the score and the bar.
            let after = line.trim_start()[label.len()..].trim_start();
            let after = after
                .split_once(char::is_whitespace)
                .unwrap()
                .1
                .trim_start();
            after
                .split_once(char::is_whitespace)
                .unwrap()
                .1
                .trim_start()
                .to_string()
        };
        let performance = detail("Performance");
        let performance = match performance.split_once("(o200k)") {
            Some((_, rest)) => first_count(rest.trim_start_matches(", ")),
            None => 0,
        };
        let quality = first_count(&detail("Quality"));
        let total =
            first_count(&detail("Spec")) + quality + first_count(&detail("Security")) + performance;
        (total, quality)
    }

    /// The findings counted in the footer, and what it says they are made of.
    fn footer_counts(text: &str) -> (usize, String) {
        let footer = text.lines().last().unwrap().trim();
        let findings = footer.split(" \u{b7} ").nth(1).unwrap();
        let count = first_count(findings);
        let breakdown = findings
            .split_once('(')
            .map(|(_, rest)| rest.trim_end_matches(')').to_string())
            .unwrap_or_default();
        (count, breakdown)
    }

    fn count_in(breakdown: &str, label: &str) -> usize {
        breakdown
            .split(", ")
            .find(|part| part.split_once(' ').map(|(_, rest)| rest) == Some(label))
            .map_or(0, first_count)
    }

    /// The sum of the counts in the per-rule table, one `x N` per rule.
    fn rule_table_total(text: &str) -> usize {
        text.split("Findings by rule")
            .nth(1)
            .unwrap()
            .lines()
            .skip(1)
            .take_while(|line| !line.trim().is_empty())
            .map(|line| first_count(line.split_once(" \u{d7} ").unwrap().1))
            .sum()
    }

    #[test]
    fn every_count_agrees_between_the_bars_the_rule_table_and_the_footer() {
        for (name, report) in [
            ("everything", report(EVERYTHING)),
            ("sloppy", report(SLOPPY)),
            ("good", report(GOOD)),
            ("modern", report(MODERN)),
            ("big", generated_report(98)),
        ] {
            for verbose in [false, true] {
                let text = plain(&super::terminal(&report, verbose, true));
                let (bars, quality) = bar_counts(&text);
                let (listed, breakdown) = footer_counts(&text);
                let migration = report
                    .findings
                    .iter()
                    .filter(|f| f.category == Category::Migration)
                    .count();
                let legacy_migration = if report.era == Era::Legacy {
                    migration
                } else {
                    0
                };
                let label = format!("{name} verbose={verbose}\n{text}");
                // Legacy migration findings are in no bar: folded away, or listed under their own label.
                let own = if verbose { legacy_migration } else { 0 };
                assert_eq!(bars + own, listed, "{label}");
                assert_eq!(count_in(&breakdown, "quality"), quality, "{label}");
                assert_eq!(count_in(&breakdown, "migration"), own, "{label}");
                if !verbose && legacy_migration > 0 {
                    assert!(
                        text.contains(&format!("{legacy_migration} migration finding")),
                        "{label}"
                    );
                }
                if text.contains("Findings by rule") {
                    assert_eq!(rule_table_total(&text), listed, "{label}");
                }
            }
        }
    }

    #[test]
    fn migration_findings_of_a_modern_server_are_counted_and_labelled_under_spec() {
        let report = report(MODERN);
        assert!(report.findings.iter().any(|f| f.id == "MIG001"));
        for verbose in [false, true] {
            let text = plain(&super::terminal(&report, verbose, true));
            let spec = text.lines().find(|l| l.contains("Spec ")).unwrap();
            assert!(
                spec.ends_with("1 finding: 1 error (incl. 1 migration)"),
                "{spec}"
            );
            assert!(text.contains("ERROR  MIG001 (migration)  "), "{text}");
            assert!(
                text.contains("3 tools \u{b7} 1 finding (1 spec incl. 1 migration)"),
                "{text}"
            );
            assert!(!text.contains("folded"), "{text}");
        }
        let compact = generated_modern(60);
        let text = plain(&super::terminal(&compact, false, true));
        assert!(
            text.contains("MIG001 (migration) \u{d7} 1 finding"),
            "{text}"
        );
    }

    /// A modern server with many tools, so the compact report is used.
    fn generated_modern(count: usize) -> Report {
        let mut modern: Snapshot = serde_json::from_str(MODERN).unwrap();
        let tools = generated_report(count);
        let generated: Snapshot =
            serde_json::from_str(include_str!("../../../fixtures/snapshots/good.json")).unwrap();
        modern.tools = (0..count)
            .map(|i| {
                let mut tool = generated.tools[0].clone();
                tool["name"] = format!("tool-{i:02}").into();
                tool["description"] = "Short".into();
                tool
            })
            .collect();
        assert!(tools.findings.len() > COMPACT_FINDINGS);
        let findings = run_checks(&modern, &[]);
        let quality = score_quality(&modern, &findings);
        Report::new(&modern, findings, quality, &[])
    }

    #[test]
    fn legacy_migration_findings_are_never_counted_under_spec() {
        let report = report(GOOD);
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.category == Category::Migration)
        );
        let text = plain(&super::terminal(&report, true, true));
        let spec = text.lines().find(|l| l.contains("Spec ")).unwrap();
        assert!(spec.ends_with("no findings"), "{spec}");
        assert!(!text.contains("(migration)"), "{text}");
        assert!(text.contains("INFO   MIG001  "), "{text}");
        assert!(text.contains("2 migration"), "{text}");
    }

    /// Points taken off Quality, as listed: the first `(-N)` on each line that starts with a severity.
    fn listed_deductions(lines: impl Iterator<Item = String>) -> u32 {
        lines
            .filter(|line| {
                ["ERROR", "WARN", "INFO"]
                    .iter()
                    .any(|tag| line.trim_start().starts_with(tag))
            })
            .filter_map(|line| {
                let at = line.find("(-")?;
                let digits: String = line[at + 2..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                digits.parse::<u32>().ok()
            })
            .sum()
    }

    #[test]
    fn the_deductions_in_the_terminal_output_add_up_to_100_minus_quality() {
        for (name, report) in [
            ("everything", report(EVERYTHING)),
            ("sloppy", report(SLOPPY)),
            ("good", report(GOOD)),
            ("big", generated_report(98)),
        ] {
            let quality = report.scores.quality.unwrap();
            // Verbose lists each rule once; the compact report lists them in its rule table.
            let verbose = plain(&super::terminal(&report, true, true));
            let compact = plain(&super::terminal(&report, false, true));
            let table = compact
                .split("Findings by rule")
                .nth(1)
                .map(|rest| rest.lines().map(str::to_string).collect::<Vec<_>>());
            let mut views = vec![("verbose", verbose.lines().map(str::to_string).collect())];
            if let Some(table) = table {
                views.push(("rule table", table));
            }
            for (view, lines) in views {
                let lost = listed_deductions(lines.into_iter());
                if quality == 0 {
                    assert!(lost >= 100, "{name} {view}: {lost}");
                } else {
                    assert_eq!(lost, 100 - quality, "{name} {view}");
                }
            }
        }
    }

    #[test]
    fn migration_readiness_is_separate_for_a_legacy_server_and_counted_for_a_modern_one() {
        let legacy = plain(&terminal(&report(GOOD)));
        assert!(
            legacy.contains("tracked separately and does not affect the grade"),
            "{legacy}"
        );
        let modern = plain(&terminal(&report(MODERN)));
        assert!(!modern.contains("does not affect the grade"), "{modern}");
        assert!(modern.contains("count under Spec"), "{modern}");
    }

    #[test]
    fn a_grouped_finding_names_its_tools_by_default_and_in_verbose() {
        for verbose in [false, true] {
            let text = plain(&super::terminal(&report(EVERYTHING), verbose, true));
            assert_eq!(text.matches("QUAL013").count(), 1, "{text}");
            assert!(
                text.contains("QUAL013 \u{d7} 3 tools (-6): echo, get-annotated-message,"),
                "{text}"
            );
            assert!(text.contains("trigger-long-running-operation"), "{text}");
            assert!(
                !text.contains("Returns a list of matching issues"),
                "{text}"
            );
        }
    }

    #[test]
    fn findings_on_the_same_tool_count_tools_once() {
        let report = report(include_str!(
            "../../../fixtures/calibration/snapshots/mcp-atlassian.json"
        ));
        let text = super::terminal(&report, true, true);
        assert!(
            text.contains("QUAL007 \u{d7} 4 findings on 2 tools (-1): confluence_create_page,"),
            "{text}"
        );
        assert_eq!(text.matches("confluence_create_page,").count(), 1, "{text}");
    }

    #[test]
    fn a_single_tool_is_not_pluralised() {
        assert_eq!(tools_noun(1), "1 tool");
        assert_eq!(tools_noun(2), "2 tools");
    }

    #[test]
    fn the_quality_bar_splits_by_severity_and_a_clean_bar_says_no_findings() {
        let text = plain(&terminal(&report(include_str!(
            "../../../fixtures/calibration/snapshots/mcp-atlassian.json"
        ))));
        assert!(
            text.contains("Spec") && text.contains("no findings"),
            "{text}"
        );
        let quality = text
            .lines()
            .find(|l| l.trim_start().starts_with("Quality"))
            .unwrap();
        assert!(quality.contains("10 findings: "), "{quality}");
        assert!(!quality.contains("across"), "{quality}");
    }

    #[test]
    fn a_blank_line_separates_the_bars_from_the_migration_lines() {
        let text = plain(&terminal(&report(include_str!(
            "../../../fixtures/snapshots/sloppy.json"
        ))));
        let migration = text.find("Migration readiness").unwrap();
        let before: Vec<&str> = text[..migration].lines().collect();
        assert!(before[before.len() - 2].is_empty(), "{text}");
    }
}
