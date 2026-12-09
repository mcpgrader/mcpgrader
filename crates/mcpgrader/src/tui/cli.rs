//! The header and tree of a `mcpgrader cli` report, in the same model as the MCP view.
//!
//! Categories are at depth 0, the command paths that have findings under them, and the
//! findings under those. A last node lists every probed command with its help cost.

use mcpgrader_checks::{CliGroup, cli_rule};
use mcpgrader_core::{Confidence, Finding, Severity, clean, excerpt};
use mcpgrader_report::{CliCommandReport, CliReport};

use super::model::{Kind, Node, Seg, Tone, Tree};
use super::{BAR_WIDTH, FilterKind, SERVER_CHARS, grade_tone, plain};
use crate::render::{Glyphs, bar, group_thousands};

/// Characters of a command path in a row.
const PATH_CHARS: usize = 60;
/// Characters of a finding message or fix.
const MESSAGE_CHARS: usize = 240;

const CATEGORIES: [(CliGroup, &str); 5] = [
    (CliGroup::Conventions, "Conventions"),
    (CliGroup::Quality, "Quality"),
    (CliGroup::Security, "Security"),
    (CliGroup::Performance, "Performance"),
    (CliGroup::Agent, "Agent hints"),
];

fn group_of(finding: &Finding) -> CliGroup {
    cli_rule(&finding.id).map_or(CliGroup::Quality, |rule| rule.group)
}

fn in_group(report: &CliReport, group: CliGroup) -> Vec<&Finding> {
    report
        .findings
        .iter()
        .filter(|finding| group_of(finding) == group)
        .collect()
}

/// `4 findings: 2 error, 2 warn`, or `no findings`.
fn summary(findings: &[&Finding]) -> String {
    if findings.is_empty() {
        return "no findings".to_string();
    }
    let parts: Vec<String> = [
        (Severity::Error, "error"),
        (Severity::Warn, "warn"),
        (Severity::Info, "info"),
    ]
    .into_iter()
    .filter_map(|(severity, word)| {
        let n = findings.iter().filter(|f| f.severity == severity).count();
        (n > 0).then(|| format!("{n} {word}"))
    })
    .collect();
    let n = findings.len();
    format!(
        "{n} finding{}: {}",
        if n == 1 { "" } else { "s" },
        parts.join(", ")
    )
}

fn severity_word(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warn",
        Severity::Info => "info",
    }
}

/// The key a command path is known by in findings: the path, or the CLI's name for the root.
fn command_key(report: &CliReport, path: &[String]) -> String {
    if path.is_empty() {
        report.cli.name.clone()
    } else {
        path.join(" ")
    }
}

/// The name a command is shown by: the CLI's name, then the path.
fn display_name(report: &CliReport, key: &str) -> String {
    if key == report.cli.name {
        excerpt(key, PATH_CHARS)
    } else {
        excerpt(&format!("{} {key}", report.cli.name), PATH_CHARS)
    }
}

fn tokens_text(tokens: usize) -> String {
    format!("{} tokens", group_thousands(tokens))
}

/// The lines above the tree: name and grade, the score bars, why not A, caps and probe notes.
pub fn cli_header(report: &CliReport, glyphs: Glyphs) -> Vec<Vec<Seg>> {
    let mut lines: Vec<Vec<Seg>> = Vec::new();
    lines.push(vec![
        plain("  "),
        Seg::new(excerpt(&report.title(), SERVER_CHARS), Tone::Bold),
        plain("   CLI grade  "),
        Seg::new(report.grade.to_string(), grade_tone(report.grade)),
        plain(format!("  ({})  ", report.score)),
        Seg::new("(experimental)", Tone::Dim),
    ]);
    lines.push(Vec::new());
    for error in &report.probe_errors {
        lines.push(vec![
            Seg::new("  ! ", Tone::Bad),
            Seg::new(clean(error), Tone::Bad),
        ]);
    }
    let scores = [
        (CliGroup::Conventions, report.scores.conventions),
        (CliGroup::Quality, report.scores.quality),
        (CliGroup::Security, report.scores.security),
        (CliGroup::Performance, report.scores.performance),
    ];
    for (group, score) in scores {
        let counts = summary(&in_group(report, group));
        let detail = if group == CliGroup::Performance {
            format!(
                "root help = {} (o200k), {counts}",
                tokens_text(report.metrics.root_help_tokens.o200k_base)
            )
        } else {
            counts
        };
        let tone = Tone::of_score(score);
        lines.push(vec![
            plain(format!("  {:<12}  ", group.label())),
            Seg::new(format!("{score:>3}"), tone),
            plain("  "),
            Seg::new(bar(score, BAR_WIDTH, glyphs), tone),
            plain(format!("  {detail}")),
        ]);
    }
    lines.push(Vec::new());
    if !report.why_not_a.is_empty() {
        lines.push(vec![Seg::new("  Why not A", Tone::Bold)]);
        for reason in &report.why_not_a {
            lines.push(vec![plain(format!("  - {}", clean(reason)))]);
        }
    }
    if !report.caps.is_empty() {
        lines.push(vec![Seg::new("  Caps", Tone::Bold)]);
        for cap in &report.caps {
            lines.push(vec![Seg::new(format!("  - {}", clean(cap)), Tone::Bad)]);
        }
    }
    for note in &report.probe_notes {
        lines.push(vec![Seg::new(
            format!("  note: {}", clean(note)),
            Tone::Dim,
        )]);
    }
    lines
}

impl Tree {
    /// The tree of one CLI report: its categories and the commands node, collapsed.
    pub fn for_cli_report(report: &CliReport, glyphs: Glyphs) -> Self {
        let mut tree = Self::new(FilterKind::ErrorsAndWarnings, glyphs);
        tree.extend(cli_nodes(report, glyphs));
        tree
    }
}

fn cli_nodes(report: &CliReport, glyphs: Glyphs) -> Vec<Node> {
    let mut nodes = Vec::new();
    for (group, label) in CATEGORIES {
        let findings = in_group(report, group);
        nodes.push(category_node(report, group, label, &findings));
        for (path, group_findings) in by_command(report, &findings) {
            nodes.push(path_node(report, &path, &group_findings, glyphs));
            nodes.extend(group_findings.into_iter().map(finding_node));
        }
    }
    nodes.extend(commands_nodes(report, glyphs));
    nodes
}

fn category_node(report: &CliReport, group: CliGroup, label: &str, findings: &[&Finding]) -> Node {
    let score = match group {
        CliGroup::Conventions => Some(report.scores.conventions),
        CliGroup::Quality => Some(report.scores.quality),
        CliGroup::Security => Some(report.scores.security),
        CliGroup::Performance => Some(report.scores.performance),
        CliGroup::Agent => None,
    };
    let score_seg = match score {
        Some(score) => Seg::new(format!("{score:>3}"), Tone::of_score(score)),
        None => Seg::new("n/a", Tone::Dim),
    };
    let detail = if group == CliGroup::Agent && !findings.is_empty() {
        format!("{}, not scored", summary(findings))
    } else {
        summary(findings)
    };
    Node::new(
        0,
        Kind::Category,
        vec![
            Seg::new(format!("{label:<12}"), Tone::Bold),
            score_seg,
            Seg::new(format!("  {detail}"), Tone::Dim),
        ],
        Vec::new(),
    )
}

/// The findings of one category grouped by command path, in the order the paths first appear.
fn by_command<'a>(report: &CliReport, findings: &[&'a Finding]) -> Vec<(String, Vec<&'a Finding>)> {
    let mut groups: Vec<(String, Vec<&Finding>)> = Vec::new();
    for finding in findings {
        let path = finding
            .tool
            .clone()
            .unwrap_or_else(|| report.cli.name.clone());
        match groups.iter_mut().find(|(name, _)| *name == path) {
            Some((_, group)) => group.push(finding),
            None => groups.push((path, vec![finding])),
        }
    }
    groups
}

/// `gh issue  · 612 tokens`, coloured by the worst severity under it.
fn path_node(report: &CliReport, key: &str, findings: &[&Finding], glyphs: Glyphs) -> Node {
    let has = |severity| findings.iter().any(|finding| finding.severity == severity);
    let worst = if has(Severity::Error) {
        Severity::Error
    } else if has(Severity::Warn) {
        Severity::Warn
    } else {
        Severity::Info
    };
    let mut segs = vec![Seg::new(
        display_name(report, key),
        Tone::of_severity(worst),
    )];
    let cost = report
        .commands
        .iter()
        .find(|command| command_key(report, &command.path) == key)
        .map(|command| command.tokens);
    if let Some(tokens) = cost {
        segs.push(Seg::new(
            format!("  {} {}", glyphs.separator, tokens_text(tokens)),
            Tone::Dim,
        ));
    }
    let mut node = Node::new(1, Kind::Rule, segs, Vec::new());
    node.severity = Some(worst);
    node
}

/// `warn CLI103 message`, with the fix under it.
fn finding_node(finding: &Finding) -> Node {
    let tone = Tone::of_severity(finding.severity);
    let segs = vec![
        Seg::new(format!("{:<5} ", severity_word(finding.severity)), tone),
        Seg::new(format!("{} ", clean(&finding.id)), Tone::Bold),
        Seg::new(excerpt(&finding.message, MESSAGE_CHARS), tone),
    ];
    let body = finding
        .fix
        .as_deref()
        .map(|fix| {
            vec![Seg::new(
                format!("fix: {}", excerpt(fix, MESSAGE_CHARS)),
                Tone::Dim,
            )]
        })
        .unwrap_or_default();
    let mut node = Node::new(2, Kind::Finding, segs, body);
    node.severity = Some(finding.severity);
    node
}

/// "Commands (N probed)" with every probed command under it, most tokens first.
fn commands_nodes(report: &CliReport, glyphs: Glyphs) -> Vec<Node> {
    let mut commands: Vec<&CliCommandReport> = report.commands.iter().collect();
    commands.sort_by_key(|command| std::cmp::Reverse(command.tokens));
    let mut nodes = vec![Node::new(
        0,
        Kind::Category,
        vec![
            Seg::new(format!("Commands ({} probed)", commands.len()), Tone::Bold),
            Seg::new("  most help tokens first", Tone::Dim),
        ],
        Vec::new(),
    )];
    let sep = glyphs.separator;
    let skipped = report.skipped.iter().map(|command| {
        Node::new(
            1,
            Kind::Command,
            vec![
                Seg::new(
                    display_name(report, &command_key(report, &command.path)),
                    Tone::Plain,
                ),
                Seg::new(
                    format!(
                        "  {sep} skipped: {}",
                        excerpt(&command.reason, MESSAGE_CHARS)
                    ),
                    Tone::Dim,
                ),
            ],
            Vec::new(),
        )
    });
    for command in commands {
        let parsed = match (&command.framework, command.confidence) {
            (Some(framework), Confidence::High) => {
                format!("{} (high confidence)", clean(framework))
            }
            (Some(framework), Confidence::Low) => format!("{} (low confidence)", clean(framework)),
            (None, Confidence::High) => "high confidence".to_string(),
            (None, Confidence::Low) => "low confidence".to_string(),
        };
        nodes.push(Node::new(
            1,
            Kind::Command,
            vec![
                Seg::new(
                    display_name(report, &command_key(report, &command.path)),
                    Tone::Plain,
                ),
                Seg::new(
                    format!(
                        "  {sep} {} {sep} {parsed} {sep} quality {}",
                        tokens_text(command.tokens),
                        command.quality
                    ),
                    Tone::Dim,
                ),
            ],
            Vec::new(),
        ));
    }
    nodes.extend(skipped);
    nodes
}
