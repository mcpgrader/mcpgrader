//! `mcpgrader cli`: grade a command-line tool from its help, version and error behaviour.
//! Experimental. The interactive view opens under the same rules as for an MCP grade.

use std::fmt::Write as _;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anstyle::{AnsiColor, Style};
use mcpgrader_checks::{CliGroup, cli_rule, grade_cli, is_known_cli_rule};
use mcpgrader_core::{Finding, Severity, clean, excerpt};
use mcpgrader_probe::{CliProbeError, CliProbeOptions, probe_cli};
use mcpgrader_report::CliReport;

use crate::render::{Glyphs, bar, fg, grade_style, group_thousands, paint, score_style};
use crate::{
    ColorMode, EXIT_BELOW_THRESHOLD, EXIT_INTERRUPTED, EXIT_OK, EXIT_PROBE_FAILED, EXIT_USAGE,
    Format, LINE_CHARS, OutputArgs, batch, create_parent_dirs, parse_env, sarif_file, tui,
    write_report_file,
};

const BAR_WIDTH: usize = 20;
/// Findings of one rule listed in the terminal report before "+N more".
const LISTED_FINDINGS: usize = 5;
/// Characters of a finding's message in the terminal report.
const MESSAGE_CHARS: usize = 300;
const SANDBOX_NOTE: &str = "Only help, version and unknown-flag invocations were run, with stdin closed, a scrubbed environment and a throwaway HOME.";

/// The `--help` text of the subcommand.
pub const LONG_ABOUT: &str = "Grade a command-line tool A to F for use by people and coding agents. EXPERIMENTAL: rules, \
scores and the report layout may change.\n\n\
Only parser-level invocations are run: the help forms, a version form, one unknown flag and, for a tool \
with subcommands, no arguments. Subcommands are read through `help <name>` or `<name> --help`; a command \
with a risky-sounding name (delete, install, push, ...) is only read through a `help` command. Every run \
has stdin closed, a scrubbed environment, a throwaway HOME and working directory, capped output and a \
timeout. This is not a sandbox: a tool that ignores `--help` and acts anyway still acts. Run untrusted \
tools in a container without network access.\n\n\
Example: mcpgrader cli -- gh\nExample: mcpgrader cli -- python3 -m pip";

#[derive(Debug, clap::Args)]
pub struct CliArgs {
    /// Deepest subcommand path to probe. The root is 0.
    #[arg(long, value_name = "N", default_value_t = 2)]
    max_depth: usize,

    /// Most commands to probe, the root included.
    #[arg(long, value_name = "N", default_value_t = 50, value_parser = clap::value_parser!(u64).range(1..))]
    max_commands: u64,

    /// Time limit for each run of the tool, in seconds.
    #[arg(long, value_name = "SECS", default_value_t = 5, value_parser = clap::value_parser!(u64).range(1..))]
    invocation_timeout: u64,

    /// Overall time limit for the probe, in seconds. Commands left when it passes are skipped.
    #[arg(long, value_name = "SECS", default_value_t = 120, value_parser = clap::value_parser!(u64).range(1..))]
    timeout: u64,

    /// Environment variable for the tool (repeatable), added to the scrubbed environment.
    #[arg(long = "env", value_name = "KEY=VALUE", value_parser = parse_env)]
    env: Vec<(String, String)>,

    #[command(flatten)]
    output: OutputArgs,

    /// The command to grade, after `--`. Arguments are a fixed prefix: `-- python3 -m pip`
    /// grades `python3 -m pip`.
    #[arg(last = true, required = true, value_name = "COMMAND")]
    command: Vec<String>,
}

/// Wait for Ctrl-C or, on unix, SIGTERM.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// Whether the report opens in the interactive view: the rules of an MCP grade.
fn decide_interactive(
    mode: tui::Mode,
    env: &tui::Env,
    output: &OutputArgs,
    verbose: bool,
) -> Result<bool, String> {
    let plain_output = output.format == Format::Terminal && output.out.is_none();
    tui::decide(mode, env, plain_output, verbose)
}

pub async fn run(
    args: CliArgs,
    color: ColorMode,
    mode: tui::Mode,
    verbose: bool,
) -> anyhow::Result<u8> {
    let output = args.output;
    if let Some(id) = output.disable.iter().find(|id| !is_known_cli_rule(id)) {
        eprintln!("error: unknown CLI rule id `{id}` for --disable");
        return Ok(EXIT_USAGE);
    }
    if output.format == Format::Junit || output.report.iter().any(|(f, _)| *f == Format::Junit) {
        eprintln!("error: the junit format is not supported by `mcpgrader cli`");
        return Ok(EXIT_USAGE);
    }
    let interactive = match decide_interactive(mode, &tui::Env::current(), &output, verbose) {
        Ok(interactive) => interactive,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };

    let cancel = Arc::new(AtomicBool::new(false));
    let options = CliProbeOptions {
        max_depth: args.max_depth,
        max_commands: usize::try_from(args.max_commands).unwrap_or(usize::MAX),
        invocation_timeout: Duration::from_secs(args.invocation_timeout),
        total_timeout: Duration::from_secs(args.timeout),
        env: args.env,
        cancel: Some(Arc::clone(&cancel)),
    };
    let command = args.command;
    let mut task = tokio::task::spawn_blocking(move || probe_cli(command, &options));
    let probed = tokio::select! {
        joined = &mut task => joined,
        () = shutdown_signal() => {
            cancel.store(true, Ordering::Relaxed);
            task.await
        }
    };
    let snapshot = match probed? {
        Ok(snapshot) => snapshot,
        Err(CliProbeError::Interrupted) => {
            eprintln!("interrupted");
            return Ok(EXIT_INTERRUPTED);
        }
        Err(error) => {
            eprintln!("error: {}", excerpt(&error.to_string(), LINE_CHARS));
            return Ok(EXIT_PROBE_FAILED);
        }
    };

    let grading = grade_cli(&snapshot, &output.disable);
    let report = CliReport::new(&snapshot, grading, &output.disable);
    emit(&report, &output, color, interactive)?;
    Ok(match output.fail_under {
        Some(threshold) if report.grade.is_below(threshold) => EXIT_BELOW_THRESHOLD,
        _ => EXIT_OK,
    })
}

fn render(report: &CliReport, format: Format, output: &OutputArgs) -> anyhow::Result<String> {
    use anyhow::Context;
    Ok(match format {
        Format::Json => report.to_json().context("serializing report")?,
        Format::Markdown => report.to_markdown(),
        Format::Sarif => report
            .to_sarif(&sarif_file(output))
            .context("serializing report")?,
        Format::Junit => unreachable!("rejected before probing"),
        Format::Terminal => terminal(report, batch::utf8_locale(|key| std::env::var(key).ok())),
    })
}

fn confirm_written(path: &std::path::Path, report: &CliReport) {
    let separator = if batch::utf8_locale(|key| std::env::var(key).ok()) {
        "·"
    } else {
        "|"
    };
    eprintln!(
        "wrote {} {separator} grade {} ({})",
        clean(&path.display().to_string()),
        report.grade,
        report.score
    );
}

fn emit(
    report: &CliReport,
    output: &OutputArgs,
    color: ColorMode,
    interactive: bool,
) -> anyhow::Result<()> {
    for (format, path) in &output.report {
        write_report_file(path, &render(report, *format, output)?)?;
        confirm_written(path, report);
    }
    if interactive {
        // The normal report is printed below, once the view is closed.
        let utf8 = batch::utf8_locale(|key| std::env::var(key).ok());
        if let Err(error) = tui::view_cli_report(report, utf8) {
            eprintln!("warning: interactive view failed: {error}");
        }
    }
    let text = render(report, output.format, output)?;
    match &output.out {
        Some(path) => {
            create_parent_dirs(path)?;
            write_report_file(path, &text)?;
            confirm_written(path, report);
        }
        None => {
            let mut stdout = anstream::AutoStream::new(std::io::stdout(), color.choice());
            let _ = write!(stdout, "{text}");
            let _ = stdout.flush();
        }
    }
    Ok(())
}

fn severity_tag(severity: Severity) -> String {
    match severity {
        Severity::Error => paint(fg(AnsiColor::Red).bold(), "error"),
        Severity::Warn => paint(fg(AnsiColor::Yellow).bold(), "warn "),
        Severity::Info => paint(Style::new().dimmed(), "info "),
    }
}

fn group_of(finding: &Finding) -> &'static str {
    cli_rule(&finding.id).map_or("", |rule| rule.group.label())
}

fn finding_counts(report: &CliReport, group: CliGroup) -> String {
    let in_group: Vec<&Finding> = report
        .findings
        .iter()
        .filter(|f| cli_rule(&f.id).is_some_and(|rule| rule.group == group))
        .collect();
    let count = |severity| in_group.iter().filter(|f| f.severity == severity).count();
    let parts: Vec<String> = [
        (count(Severity::Error), "error"),
        (count(Severity::Warn), "warn"),
        (count(Severity::Info), "info"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, word)| format!("{n} {word}"))
    .collect();
    if parts.is_empty() {
        "no findings".to_string()
    } else {
        parts.join(", ")
    }
}

/// The report as text, with ANSI colour. Whoever writes it decides whether to keep the colour.
pub fn terminal(report: &CliReport, utf8: bool) -> String {
    let glyphs = Glyphs::new(utf8);
    let sep = glyphs.separator;
    let bold = Style::new().bold();
    let dim = Style::new().dimmed();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}",
        paint(
            dim,
            format!(
                "mcpgrader {} {sep} rubric {} {sep} CLI grading is experimental",
                report.version, report.rubric
            )
        )
    );
    let _ = writeln!(out);
    let title = excerpt(&report.title(), 60);
    let _ = writeln!(
        out,
        "  {} {sep} CLI grade {}  ({})  {}",
        paint(bold, title),
        paint(grade_style(report.grade).bold(), report.grade),
        report.score,
        paint(dim, "(experimental)"),
    );
    let _ = writeln!(out);

    for error in &report.probe_errors {
        let _ = writeln!(
            out,
            "  {}  {}",
            paint(fg(AnsiColor::Red), "!"),
            clean(error)
        );
    }
    for note in &report.probe_notes {
        let _ = writeln!(out, "  {}", paint(dim, format!("note: {}", clean(note))));
    }
    if !report.probe_errors.is_empty() || !report.probe_notes.is_empty() {
        let _ = writeln!(out);
    }

    let tokens = group_thousands(report.metrics.root_help_tokens.o200k_base);
    let rows = [
        (
            "Conventions",
            report.scores.conventions,
            CliGroup::Conventions,
            String::new(),
        ),
        (
            "Quality",
            report.scores.quality,
            CliGroup::Quality,
            String::new(),
        ),
        (
            "Security",
            report.scores.security,
            CliGroup::Security,
            String::new(),
        ),
        (
            "Performance",
            report.scores.performance,
            CliGroup::Performance,
            format!("root help = {tokens} tokens (o200k)"),
        ),
    ];
    for (label, score, group, extra) in rows {
        let counts = finding_counts(report, group);
        let detail = if extra.is_empty() {
            counts
        } else {
            format!("{extra}, {counts}")
        };
        let _ = writeln!(
            out,
            "  {label:<12}  {}  {}  {detail}",
            paint(score_style(score).bold(), format!("{score:>3}")),
            paint(score_style(score), bar(score, BAR_WIDTH, glyphs)),
        );
    }
    let _ = writeln!(out);

    if !report.caps.is_empty() {
        let _ = writeln!(out, "  {}", paint(bold, "Caps"));
        for cap in &report.caps {
            let _ = writeln!(out, "  - {}", clean(cap));
        }
        let _ = writeln!(out);
    }
    if !report.why_not_a.is_empty() {
        let _ = writeln!(out, "  {}", paint(bold, "Why not A"));
        for reason in &report.why_not_a {
            let _ = writeln!(out, "  - {}", clean(reason));
        }
        let _ = writeln!(out);
    }

    let mut ids: Vec<&str> = Vec::new();
    for finding in &report.findings {
        if !ids.contains(&finding.id.as_str()) {
            ids.push(&finding.id);
        }
    }
    if !ids.is_empty() {
        let _ = writeln!(out, "  {}", paint(bold, "Findings"));
    }
    for id in ids {
        let group: Vec<&Finding> = report.findings.iter().filter(|f| f.id == id).collect();
        let first = group[0];
        let _ = writeln!(
            out,
            "  {} {} {}",
            severity_tag(first.severity),
            paint(bold, id),
            paint(dim, group_of(first)),
        );
        for finding in group.iter().take(LISTED_FINDINGS) {
            let place = finding
                .tool
                .as_deref()
                .map(|tool| format!("{}: ", excerpt(tool, 40)))
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "      {place}{}",
                excerpt(&finding.message, MESSAGE_CHARS)
            );
        }
        if group.len() > LISTED_FINDINGS {
            let _ = writeln!(
                out,
                "      {}",
                paint(dim, format!("+{} more", group.len() - LISTED_FINDINGS))
            );
        }
        if let Some(fix) = group.iter().find_map(|f| f.fix.as_deref()) {
            let _ = writeln!(out, "      {}", paint(dim, format!("fix: {}", clean(fix))));
        }
    }
    if !report.findings.is_empty() {
        let _ = writeln!(out);
    }

    let _ = writeln!(
        out,
        "  {}",
        paint(
            dim,
            format!(
                "root help {} tokens {sep} help tree {} tokens {sep} {} commands probed, {} found{}{}",
                tokens,
                group_thousands(report.metrics.help_tree_tokens.o200k_base),
                report.metrics.commands_probed,
                report.metrics.commands_discovered,
                if report.metrics.truncated {
                    " (truncated)"
                } else {
                    ""
                },
                report
                    .metrics
                    .root_help_ms
                    .map_or_else(String::new, |ms| format!(" {sep} root help {ms} ms")),
            )
        )
    );
    let _ = writeln!(out, "  {}", paint(dim, SANDBOX_NOTE));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(format: Format, out: Option<&str>) -> OutputArgs {
        OutputArgs {
            format,
            out: out.map(Into::into),
            sarif_file: None,
            report: Vec::new(),
            disable: Vec::new(),
            fail_under: None,
        }
    }

    const TTY: tui::Env = tui::Env {
        stdout_tty: true,
        stdin_tty: true,
        ci: false,
        term_dumb: false,
    };

    fn decide(mode: tui::Mode, env: &tui::Env, output: &OutputArgs, verbose: bool) -> bool {
        decide_interactive(mode, env, output, verbose).unwrap()
    }

    #[test]
    fn the_view_opens_on_a_terminal_with_the_terminal_report() {
        let plain = output(Format::Terminal, None);
        assert!(decide(tui::Mode::Auto, &TTY, &plain, false));
    }

    #[test]
    fn the_view_does_not_open_for_another_format_or_a_file() {
        for format in [Format::Json, Format::Markdown, Format::Sarif] {
            assert!(!decide(tui::Mode::Auto, &TTY, &output(format, None), false));
        }
        let to_file = output(Format::Terminal, Some("report.txt"));
        assert!(!decide(tui::Mode::Auto, &TTY, &to_file, false));
    }

    #[test]
    fn the_view_does_not_open_without_a_terminal_or_in_ci_or_with_verbose() {
        let plain = output(Format::Terminal, None);
        for env in [
            tui::Env {
                stdout_tty: false,
                ..TTY
            },
            tui::Env {
                stdin_tty: false,
                ..TTY
            },
            tui::Env { ci: true, ..TTY },
            tui::Env {
                term_dumb: true,
                ..TTY
            },
        ] {
            assert!(!decide(tui::Mode::Auto, &env, &plain, false));
        }
        assert!(!decide(tui::Mode::Auto, &TTY, &plain, true));
    }

    #[test]
    fn the_flags_force_the_view_on_or_off() {
        let plain = output(Format::Terminal, None);
        let no_tty = tui::Env {
            stdout_tty: false,
            ..TTY
        };
        assert!(!decide(tui::Mode::Off, &TTY, &plain, false));
        assert!(decide(tui::Mode::On, &TTY, &plain, false));
        assert!(decide_interactive(tui::Mode::On, &no_tty, &plain, false).is_err());
        assert!(
            decide_interactive(tui::Mode::On, &TTY, &output(Format::Json, None), false).is_err()
        );
        assert!(decide_interactive(tui::Mode::On, &TTY, &plain, true).is_err());
    }
}
