//! `mcpgrader cli`: grade a command-line tool from its help, version and error behaviour.
//! Experimental. The interactive view opens under the same rules as for an MCP grade.

use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anstyle::{AnsiColor, Style};
use mcpgrader_checks::{CliGroup, cli_rule, grade_cli, is_known_cli_rule};
use mcpgrader_core::{
    CliSnapshot, Finding, MAX_SNAPSHOT_BYTES, MAX_SNAPSHOT_COMMANDS, Severity, clean, excerpt,
    json_error_text, precheck_json,
};
use mcpgrader_probe::{CliProbeError, CliProbeOptions, Phase, probe_cli, rebuild_cli_snapshot};
use mcpgrader_report::CliReport;

use crate::progress::{self, Spinner, Status};
use crate::render::{Glyphs, bar, fg, grade_style, group_thousands, paint, score_style};
use crate::{
    ColorMode, EXIT_BELOW_THRESHOLD, EXIT_INTERNAL, EXIT_INTERRUPTED, EXIT_OK, EXIT_PROBE_FAILED,
    EXIT_USAGE, Format, LINE_CHARS, OutputArgs, batch, create_parent_dirs, parse_env, sarif_file,
    tui, write_report_file,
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
Example: mcpgrader cli -- gh\nExample: mcpgrader cli -- python3 -m pip\nExample: mcpgrader cli snapshot --out snapshot.json -- gh";

/// What to run and how far to crawl it: shared by `cli` and `cli snapshot`.
#[derive(Debug, clap::Args)]
pub struct ProbeArgs {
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
}

#[derive(Debug, clap::Args)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub struct CliArgs {
    #[command(flatten)]
    probe: ProbeArgs,

    #[command(flatten)]
    output: OutputArgs,

    /// Also write the raw snapshot (JSON, ungraded) to this file, for `mcpgrader check --snapshot`.
    #[arg(long, value_name = "FILE")]
    snapshot_out: Option<PathBuf>,

    /// The command to grade, after `--`. Arguments are a fixed prefix: `-- python3 -m pip`
    /// grades `python3 -m pip`.
    #[arg(last = true, required = true, value_name = "COMMAND")]
    command: Vec<String>,

    #[command(subcommand)]
    sub: Option<CliSub>,
}

#[derive(Debug, clap::Subcommand)]
pub enum CliSub {
    /// Probe a command-line tool and write the raw snapshot as JSON, without grading it.
    /// Grade it later, offline, with `mcpgrader check --snapshot FILE`.
    Snapshot(SnapshotArgs),
}

#[derive(Debug, clap::Args)]
pub struct SnapshotArgs {
    #[command(flatten)]
    probe: ProbeArgs,

    /// Write the snapshot to this file instead of stdout.
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,

    /// The command to probe, after `--`.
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

/// Check the output flags and decide whether the interactive view opens. The error is the exit code.
fn prepare(mode: tui::Mode, output: &OutputArgs, verbose: bool) -> Result<bool, u8> {
    if let Some(id) = output.disable.iter().find(|id| !is_known_cli_rule(id)) {
        eprintln!("error: unknown CLI rule id `{id}` for --disable");
        return Err(EXIT_USAGE);
    }
    if output.format == Format::Junit || output.report.iter().any(|(f, _)| *f == Format::Junit) {
        eprintln!("error: the junit format is not supported by `mcpgrader cli`");
        return Err(EXIT_USAGE);
    }
    if let Err(message) = crate::card::prepare(&output.card) {
        eprintln!("error: {message}");
        return Err(EXIT_USAGE);
    }
    let interactive =
        decide_interactive(mode, &tui::Env::current(), output, verbose).map_err(|message| {
            eprintln!("error: {message}");
            EXIT_USAGE
        })?;
    if let Err(message) = crate::card::check_theme(&output.card, interactive) {
        eprintln!("error: {message}");
        return Err(EXIT_USAGE);
    }
    Ok(interactive)
}

/// Probe the tool. The error is the exit code, already reported.
/// With `for_snapshot` the crawl stops at the most commands a snapshot may list.
async fn probe(
    args: ProbeArgs,
    command: Vec<String>,
    for_snapshot: bool,
    spinner: &mut Option<Spinner>,
) -> Result<CliSnapshot, u8> {
    let cancel = Arc::new(AtomicBool::new(false));
    let options = CliProbeOptions {
        max_depth: args.max_depth,
        max_commands: usize::try_from(args.max_commands)
            .unwrap_or(usize::MAX)
            .min(if for_snapshot {
                MAX_SNAPSHOT_COMMANDS
            } else {
                usize::MAX
            }),
        invocation_timeout: Duration::from_secs(args.invocation_timeout),
        total_timeout: Duration::from_secs(args.timeout),
        env: args.env,
        cancel: Some(Arc::clone(&cancel)),
        progress: spinner.as_ref().map(Spinner::progress),
    };
    let mut task = tokio::task::spawn_blocking(move || probe_cli(command, &options));
    let probed = tokio::select! {
        joined = &mut task => joined,
        () = shutdown_signal() => {
            cancel.store(true, Ordering::Relaxed);
            task.await
        }
    };
    if !matches!(probed, Ok(Ok(_))) {
        spinner.take();
    }
    match probed {
        Ok(Ok(snapshot)) => Ok(snapshot),
        Ok(Err(CliProbeError::Interrupted)) => {
            eprintln!("interrupted");
            Err(EXIT_INTERRUPTED)
        }
        Ok(Err(error)) => {
            eprintln!("error: {}", excerpt(&error.to_string(), LINE_CHARS));
            Err(EXIT_PROBE_FAILED)
        }
        Err(error) => {
            eprintln!("error: the probe task failed: {error}");
            Err(EXIT_INTERNAL)
        }
    }
}

/// The raw snapshot as pretty JSON with a trailing newline.
fn snapshot_json(snapshot: &CliSnapshot) -> anyhow::Result<String> {
    use anyhow::Context;
    let mut json = serde_json::to_string_pretty(snapshot).context("serializing snapshot")?;
    json.push('\n');
    Ok(json)
}

fn write_snapshot(path: &Path, snapshot: &CliSnapshot) -> anyhow::Result<()> {
    use anyhow::Context;
    create_parent_dirs(path)?;
    std::fs::write(path, snapshot_json(snapshot)?)
        .with_context(|| format!("writing {}", path.display()))?;
    let separator = if batch::utf8_locale(|key| std::env::var(key).ok()) {
        "·"
    } else {
        "|"
    };
    eprintln!(
        "wrote {} {separator} {} probed",
        clean(&path.display().to_string()),
        pluralize(snapshot.commands.len(), "command"),
    );
    Ok(())
}

fn pluralize(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// The help forms the probe appends itself, so a command must not end with one.
const HELP_FORMS: [&str; 3] = ["--help", "-h", "help"];

/// A word as it would be typed in a POSIX shell: bare when safe, else in single quotes.
fn shell_word(word: &str) -> String {
    let safe = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c));
    if safe {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// The usage error for a command that ends with a help form, which the probe would double
/// (`tool --help --help`). `subcommand` is how the user called mcpgrader, such as `cli`.
fn trailing_help_form(command: &[String], subcommand: &str) -> Option<String> {
    let [prefix @ .., last] = command else {
        return None;
    };
    if prefix.is_empty() || !HELP_FORMS.contains(&last.as_str()) {
        return None;
    }
    let suggested: Vec<String> = prefix.iter().map(|word| shell_word(word)).collect();
    Some(format!(
        "the command ends with `{last}`, but the probe adds `--help`, `-h` and `help` itself; \
         leave it out: mcpgrader {subcommand} -- {}",
        clean(&suggested.join(" "))
    ))
}

pub async fn run(
    args: CliArgs,
    color: ColorMode,
    mode: tui::Mode,
    verbose: bool,
) -> anyhow::Result<u8> {
    if let Some(CliSub::Snapshot(args)) = args.sub {
        return snapshot(args, mode).await;
    }
    if let Some(message) = trailing_help_form(&args.command, "cli") {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    let output = args.output;
    let interactive = match prepare(mode, &output, verbose) {
        Ok(interactive) => interactive,
        Err(code) => return Ok(code),
    };
    let tool = args.command.first().map_or_else(String::new, |program| {
        Path::new(program).file_name().map_or_else(
            || program.clone(),
            |name| name.to_string_lossy().into_owned(),
        )
    });
    let mut spinner = progress::start(
        progress::terminal_report(&output),
        verbose,
        false,
        color,
        &tool,
        Phase::CliCommand { index: 1, total: 1 },
    );
    let snapshot = match probe(
        args.probe,
        args.command,
        args.snapshot_out.is_some(),
        &mut spinner,
    )
    .await
    {
        Ok(snapshot) => snapshot,
        Err(code) => return Ok(code),
    };
    if let Some(path) = &args.snapshot_out {
        // Its "wrote" line goes to stderr, which the spinner would overwrite.
        spinner = None;
        write_snapshot(path, &snapshot)?;
    }
    if let Some(spinner) = &mut spinner {
        spinner.exit_on_ctrl_c();
        spinner.set(Status::Grading);
    }
    let report = CliReport::new(
        &snapshot,
        grade_cli(&snapshot, &output.disable),
        &output.disable,
    );
    drop(spinner);
    finish(&report, &snapshot, &output, color, interactive)
}

/// `mcpgrader cli snapshot`: probe and write the raw snapshot, ungraded.
async fn snapshot(args: SnapshotArgs, mode: tui::Mode) -> anyhow::Result<u8> {
    if mode == tui::Mode::On {
        eprintln!("error: --interactive does not apply to this command");
        return Ok(EXIT_USAGE);
    }
    if let Some(message) = trailing_help_form(&args.command, "cli snapshot") {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    let snapshot = match probe(args.probe, args.command, true, &mut None).await {
        Ok(snapshot) => snapshot,
        Err(code) => return Ok(code),
    };
    match &args.out {
        Some(path) => write_snapshot(path, &snapshot)?,
        None => print!("{}", snapshot_json(&snapshot)?),
    }
    Ok(EXIT_OK)
}

/// Print the report, then the exit code for `--fail-under`.
fn finish(
    report: &CliReport,
    snapshot: &CliSnapshot,
    output: &OutputArgs,
    color: ColorMode,
    interactive: bool,
) -> anyhow::Result<u8> {
    emit(report, snapshot, output, color, interactive)?;
    crate::card::write_cli(&output.card, report, snapshot)?;
    Ok(match output.fail_under {
        Some(threshold) if report.grade.is_below(threshold) => EXIT_BELOW_THRESHOLD,
        _ => EXIT_OK,
    })
}

/// Whether the snapshot file text is a CLI snapshot: it has `"kind": "cli"`.
pub fn is_cli_snapshot(text: &str) -> bool {
    #[derive(serde::Deserialize)]
    struct Kind {
        kind: Option<String>,
    }
    serde_json::from_str::<Kind>(text).is_ok_and(|probe| probe.kind.as_deref() == Some("cli"))
}

/// Whether the file is over [`MAX_SNAPSHOT_BYTES`] and declares `"kind": "cli"`, found by
/// streaming it, so such a file is refused without being read into memory.
pub fn oversize_cli(path: &Path) -> bool {
    #[derive(serde::Deserialize)]
    struct Kind {
        kind: Option<String>,
    }
    use std::io::Read;
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(metadata) = file.metadata() else {
        return false;
    };
    if metadata.len() <= MAX_SNAPSHOT_BYTES as u64 {
        return false;
    }
    let reader = std::io::BufReader::new(file.take(crate::MAX_SNAPSHOT_BYTES));
    serde_json::from_reader::<_, Kind>(reader)
        .is_ok_and(|probe| probe.kind.as_deref() == Some("cli"))
}

/// The message for a CLI snapshot file over [`MAX_SNAPSHOT_BYTES`].
pub fn oversize_message(path: &Path) -> String {
    format!(
        "{} is larger than 5 MiB, too big to be a CLI snapshot",
        clean(&path.display().to_string())
    )
}

/// Parse and harden the text of a CLI snapshot file from an untrusted job. The error is a
/// message for the user, shown with exit code 3.
pub fn parse_snapshot(text: &str, path: &Path) -> Result<CliSnapshot, String> {
    let shown = clean(&path.display().to_string());
    if text.len() > MAX_SNAPSHOT_BYTES {
        return Err(format!(
            "{shown} is larger than 5 MiB, too big to be a CLI snapshot"
        ));
    }
    precheck_json(text).map_err(|message| format!("{shown}: {message}"))?;
    let mut snapshot: CliSnapshot = serde_json::from_str(text).map_err(|error| {
        format!(
            "{shown} is not a valid CLI snapshot: {}",
            json_error_text(&error)
        )
    })?;
    if snapshot.kind != "cli" {
        return Err(format!(
            "{shown} has kind `{}`, expected `cli`",
            excerpt(&snapshot.kind, 40)
        ));
    }
    rebuild_cli_snapshot(&mut snapshot).map_err(|message| format!("{shown}: {message}"))?;
    Ok(snapshot)
}

/// Grade a snapshot again with this binary's rules.
pub fn regrade(snapshot: &CliSnapshot, disabled: &[String]) -> CliReport {
    CliReport::new(snapshot, grade_cli(snapshot, disabled), disabled).from_snapshot(snapshot)
}

/// `mcpgrader check --snapshot <file>` for a CLI snapshot: the report of a live `mcpgrader cli`.
pub fn check(
    text: &str,
    path: &Path,
    output: OutputArgs,
    color: ColorMode,
    mode: tui::Mode,
    verbose: bool,
) -> anyhow::Result<u8> {
    let interactive = match prepare(mode, &output, verbose) {
        Ok(interactive) => interactive,
        Err(code) => return Ok(code),
    };
    let snapshot = match parse_snapshot(text, path) {
        Ok(snapshot) => snapshot,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    let report = regrade(&snapshot, &output.disable);
    finish(&report, &snapshot, &output, color, interactive)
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
    snapshot: &CliSnapshot,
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
        if let Err(error) = tui::view_cli_report(report, snapshot, output.card.theme(), utf8) {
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

    if !report.skipped.is_empty() {
        let _ = writeln!(out, "  {}", paint(bold, "Skipped commands"));
        for command in report.skipped.iter().take(LISTED_FINDINGS) {
            let _ = writeln!(
                out,
                "      {}: {}",
                excerpt(&command.path.join(" "), 40),
                excerpt(&command.reason, MESSAGE_CHARS)
            );
        }
        if report.skipped.len() > LISTED_FINDINGS {
            let _ = writeln!(
                out,
                "      {}",
                paint(
                    dim,
                    format!("+{} more", report.skipped.len() - LISTED_FINDINGS)
                )
            );
        }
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

    fn words(parts: &[&str]) -> Vec<String> {
        parts.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_command_ending_with_a_help_form_is_refused_with_the_command_to_run_instead() {
        for form in HELP_FORMS {
            let message = trailing_help_form(&words(&["atlas", "ads", form]), "cli")
                .unwrap_or_else(|| panic!("{form} should be refused"));
            assert!(message.contains(&format!("`{form}`")), "{message}");
            assert!(message.ends_with("mcpgrader cli -- atlas ads"), "{message}");
        }
        let message =
            trailing_help_form(&words(&["my tool", "it's", "--help"]), "cli snapshot").unwrap();
        assert!(
            message.ends_with(r"mcpgrader cli snapshot -- 'my tool' 'it'\''s'"),
            "{message}"
        );
    }

    #[test]
    fn a_help_form_elsewhere_or_as_the_program_is_left_alone() {
        for command in [
            words(&["atlas", "ads"]),
            words(&["atlas", "--help", "ads"]),
            words(&["help"]),
            words(&["--help"]),
            words(&["tool", "--helpful"]),
            words(&["tool", "HELP"]),
            Vec::new(),
        ] {
            assert_eq!(trailing_help_form(&command, "cli"), None, "{command:?}");
        }
    }

    fn output(format: Format, out: Option<&str>) -> OutputArgs {
        OutputArgs {
            format,
            out: out.map(Into::into),
            sarif_file: None,
            report: Vec::new(),
            card: crate::card::CardFlags::default(),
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
