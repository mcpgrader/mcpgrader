//! `mcpgrader batch`: grade many servers listed in a TOML file, or grade the
//! saved snapshots of an earlier batch again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use mcpgrader_checks::{Grade, Readiness, SeverityOverrides};
use mcpgrader_core::{CliSnapshot, Era, Snapshot, Target, clean, excerpt, redact_args, redact_url};
use mcpgrader_probe::ProbeError;
use mcpgrader_report::{FindingCounts, Report, Scores, TokenCounts, tools_noun};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
use url::Url;

use crate::config::{ServerSpec, parse_toml};
use crate::render::group_thousands;
use crate::{
    CallPolicy, DEFAULT_TIMEOUT, EXIT_INTERRUPTED, EXIT_OK, EXIT_PROBE_FAILED, EXIT_USAGE,
    LINE_CHARS, MAX_SNAPSHOT_BYTES, ProbeFailure, ProbeRequest, grade, parse_snapshot_text,
    read_snapshot_text, try_probe, write_report_file,
};
use crate::{cli, tui};

/// Characters of a server's name shown in the one-line-per-server summary.
pub const NAME_WIDTH: usize = 64;
/// Characters of an error reason or skip note shown on a summary row.
const REASON_CHARS: usize = 110;

#[derive(Debug, clap::Args)]
pub struct BatchArgs {
    /// TOML file with one [[server]] table per server.
    #[arg(
        value_name = "SERVERS_TOML",
        required_unless_present = "regrade",
        conflicts_with = "regrade"
    )]
    file: Option<PathBuf>,

    /// Directory to write the results to: one subdirectory per server, and index.json.
    #[arg(
        long,
        value_name = "DIR",
        required_unless_present = "regrade",
        conflicts_with = "regrade"
    )]
    out: Option<PathBuf>,

    /// How many servers to grade at the same time.
    #[arg(long, value_name = "N", default_value_t = 1, value_parser = clap::value_parser!(u64).range(1..), conflicts_with = "regrade")]
    jobs: u64,

    /// Accepted and ignored: a batch exits 2 when a probe failed and 0 otherwise.
    #[arg(long, value_name = "GRADE", hide = true)]
    #[allow(dead_code)]
    fail_under: Option<Grade>,

    /// Grade the snapshot.json of every server in DIR again, offline with the current rules.
    /// Rewrites report.json, report.md and index.json; nothing is probed. A snapshot with
    /// `"kind": "cli"` (from `mcpgrader cli snapshot`) is graded with the CLI rules.
    #[arg(long, value_name = "DIR")]
    regrade: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchFile {
    server: Vec<BatchServer>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchServer {
    /// Unique id, used for the directory name: `[a-z0-9-]+`.
    name: String,
    command: Option<Vec<String>>,
    url: Option<String>,
    #[serde(default)]
    env: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    headers: std::collections::BTreeMap<String, String>,
    user_agent: Option<String>,
    timeout: Option<u64>,
    #[serde(default)]
    args: ProbeArgs,
}

/// Extra probe options for one server.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeArgs {
    #[serde(default)]
    no_raw: bool,
    #[serde(default)]
    no_warmup: bool,
}

impl BatchServer {
    fn spec(&self) -> ServerSpec {
        ServerSpec {
            command: self.command.clone(),
            url: self.url.clone(),
            env: self.env.clone(),
            headers: self.headers.clone(),
            user_agent: self.user_agent.clone(),
            timeout: self.timeout,
        }
    }

    fn job(&self) -> Job {
        let spec = self.spec();
        Job {
            name: self.name.clone(),
            request: ProbeRequest {
                target: spec.target(),
                env: spec.env_pairs(),
                headers: spec.header_lines(),
                user_agent: spec.user_agent.clone(),
                timeout: spec.timeout.unwrap_or(DEFAULT_TIMEOUT),
                raw: !self.args.no_raw,
                warmup: !self.args.no_warmup,
                calls: CallPolicy::default(),
            },
            target: self.index_target(),
            label: self.name.clone(),
            announce: None,
            legacy_note: None,
        }
    }

    /// The target as it may appear in the index: URL queries redacted.
    fn index_target(&self) -> Target {
        match (&self.command, &self.url) {
            (_, Some(url)) => Target::Http {
                url: Url::parse(url)
                    .map_or_else(|_| "<invalid url>".into(), |url| redact_url(&url)),
            },
            (command, None) => Target::Stdio {
                command: redact_args(command.as_deref().unwrap_or_default()),
            },
        }
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// One row of `index.json`. A server that could not be probed at all has no grade.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct IndexEntry {
    name: String,
    /// What was graded: `mcp` here, `cli` for the rows of a CLI snapshot.
    kind: &'static str,
    target: Target,
    grade: Option<Grade>,
    score: Option<u32>,
    /// `score` before rounding, and the findings by severity: the keys that rank servers
    /// with the same score.
    #[serde(skip_serializing_if = "Option::is_none")]
    score_exact: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    finding_counts: Option<FindingCounts>,
    scores: Option<Scores>,
    era: Option<Era>,
    migration: Option<Readiness>,
    tools_count: Option<usize>,
    tokens: Option<TokenCounts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// The class of a probe failure, such as `auth_required` or `connection_refused`.
    #[serde(skip_serializing_if = "Option::is_none")]
    error_kind: Option<String>,
    /// Why the server was not graded. A skipped server is not a failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

/// The index row of a server that was not graded, for a reason that is not a failure.
pub(crate) fn skipped_entry(name: &str, target: Target, note: String) -> Value {
    let entry = IndexEntry {
        name: name.to_string(),
        kind: "mcp",
        target,
        grade: None,
        score: None,
        score_exact: None,
        finding_counts: None,
        scores: None,
        era: None,
        migration: None,
        tools_count: None,
        tokens: None,
        error: None,
        error_kind: None,
        note: Some(note),
    };
    serde_json::to_value(entry).unwrap_or(Value::Null)
}

/// The index row for a result, and whether the server counts as failed.
struct Graded {
    entry: Value,
    failed: bool,
    /// How the server is named in the summary.
    label: String,
    /// The raw cause of a failure, shown with `-v` only.
    detail: Option<String>,
    /// The graded report, for the interactive view.
    report: Option<Box<Report>>,
}

fn graded(entry: IndexEntry, detail: Option<String>) -> anyhow::Result<Graded> {
    Ok(Graded {
        failed: entry.error.is_some(),
        label: entry.name.clone(),
        detail,
        report: None,
        entry: serde_json::to_value(entry).context("serializing index entry")?,
    })
}

fn write_text(path: &Path, text: &str) -> anyhow::Result<()> {
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}

/// Grade `snapshot`, write report.json and report.md (and snapshot.json when
/// `save_snapshot`) into `dir` if there is one, and build its index row. Probe
/// errors that still left a snapshot go to error.txt too.
fn grade_and_write(
    dir: Option<&Path>,
    name: &str,
    snapshot: &Snapshot,
    save_snapshot: bool,
) -> anyhow::Result<Graded> {
    let report = grade(snapshot, &[], None, &SeverityOverrides::new(), None);
    let lines: Vec<String> = snapshot
        .errors
        .iter()
        .map(|e| excerpt(e, LINE_CHARS))
        .collect();
    if let Some(dir) = dir {
        if save_snapshot {
            let json = serde_json::to_string_pretty(snapshot).context("serializing snapshot")?;
            write_text(&dir.join("snapshot.json"), &format!("{json}\n"))?;
        }
        write_text(
            &dir.join("report.json"),
            &report.to_json().context("serializing report")?,
        )?;
        write_report_file(&dir.join("report.md"), &report.to_markdown())?;
        if save_snapshot && !lines.is_empty() {
            write_text(&dir.join("error.txt"), &format!("{}\n", lines.join("\n")))?;
        }
    }
    let error = (!lines.is_empty()).then(|| lines.join("; "));
    let graded = graded(
        IndexEntry {
            name: name.to_string(),
            kind: "mcp",
            target: report.target.clone(),
            grade: Some(report.grade),
            score: Some(report.score),
            score_exact: Some(report.score_exact),
            finding_counts: Some(FindingCounts::of(&report.findings)),
            scores: Some(report.scores.clone()),
            era: Some(report.era),
            migration: Some(report.migration.clone()),
            tools_count: Some(report.tools.len()),
            tokens: Some(report.metrics.tools_list_tokens.clone()),
            error,
            error_kind: None,
            note: None,
        },
        None,
    )?;
    Ok(Graded {
        report: Some(Box::new(report)),
        ..graded
    })
}

enum Outcome {
    Done(Graded),
    Interrupted,
}

/// What a run writes into a server's directory.
const STALE_FILES: [&str; 4] = ["snapshot.json", "report.json", "report.md", "error.txt"];

/// One server to probe: what to run, and how it shows up in the index.
pub(crate) struct Job {
    /// Unique id, used for the directory name: `[a-z0-9-]+`.
    pub name: String,
    pub request: ProbeRequest,
    /// The target as it may appear in the index: URL queries redacted.
    pub target: Target,
    /// How the server is named in the summary, when the id is not readable enough.
    pub label: String,
    /// A line for stderr before the server starts.
    pub announce: Option<String>,
    /// For a server that may only speak a legacy transport: when its probe fails,
    /// the failure becomes a note after this text instead of an error.
    pub legacy_note: Option<&'static str>,
}

/// Probe one server and write its files into `<out>/<name>`, when there is an `out`.
async fn grade_job(
    job: Job,
    out: Option<&Path>,
    verbose: bool,
    quiet: bool,
) -> anyhow::Result<Outcome> {
    if !quiet && let Some(line) = &job.announce {
        eprintln!("{}", excerpt(line, LINE_CHARS));
    }
    let dir = match out {
        Some(out) => {
            let dir = out.join(&job.name);
            std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
            // Files from an earlier run must not outlive a run that fails or writes fewer files.
            for stale in STALE_FILES {
                let path = dir.join(stale);
                match std::fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(error).with_context(|| format!("removing {}", path.display()));
                    }
                }
            }
            Some(dir)
        }
        None => None,
    };
    let Job {
        name,
        request,
        target,
        label,
        legacy_note,
        ..
    } = job;
    match try_probe(request).await {
        Ok(snapshot) => {
            let graded = grade_and_write(dir.as_deref(), &name, &snapshot, true)?;
            Ok(Outcome::Done(Graded { label, ..graded }))
        }
        Err(ProbeFailure::Probe(ProbeError::Interrupted)) => {
            // Leave no empty directory for a server that never finished.
            if let Some(dir) = &dir {
                let _ = std::fs::remove_dir(dir);
            }
            Ok(Outcome::Interrupted)
        }
        Err(failure) => {
            let message = failure.message();
            if let Some(note) = legacy_note {
                if let Some(dir) = &dir {
                    let _ = std::fs::remove_dir(dir);
                }
                return Ok(Outcome::Done(Graded {
                    entry: skipped_entry(
                        &name,
                        target,
                        format!("{note}. Tried Streamable HTTP once: {message}"),
                    ),
                    failed: false,
                    label,
                    detail: None,
                    report: None,
                }));
            }
            let detail = failure.detail();
            if let Some(dir) = &dir {
                let mut text = format!("{message}\n");
                if verbose && let Some(detail) = &detail {
                    text.push_str(&format!("detail: {detail}\n"));
                }
                write_text(&dir.join("error.txt"), &text)?;
            }
            let graded = graded(
                IndexEntry {
                    name,
                    kind: "mcp",
                    target,
                    grade: None,
                    score: None,
                    score_exact: None,
                    finding_counts: None,
                    scores: None,
                    era: None,
                    migration: None,
                    tools_count: None,
                    tokens: None,
                    error: Some(message),
                    error_kind: failure.kind().map(|kind| kind.as_str().to_string()),
                    note: None,
                },
                detail,
            )?;
            Ok(Outcome::Done(Graded { label, ..graded }))
        }
    }
}

/// What the jobs produced.
pub(crate) struct Finished {
    pub entries: Vec<Value>,
    /// Server id to the name shown in the summary.
    pub labels: BTreeMap<String, String>,
    /// Server id to the raw cause of its failure, shown with `-v` only.
    pub details: BTreeMap<String, String>,
    pub failed: bool,
    pub stopped: bool,
}

/// Run the jobs, `parallel` at a time. Each probe also listens for Ctrl-C itself
/// and kills its server's process group. This listener stops new servers from starting.
pub(crate) async fn run_jobs(
    jobs: Vec<Job>,
    out: Option<PathBuf>,
    parallel: u64,
    verbose: bool,
    ui: Option<tokio::sync::mpsc::UnboundedSender<tui::Event>>,
) -> anyhow::Result<Finished> {
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);
    let semaphore = Arc::new(Semaphore::new(parallel as usize));
    let stop = Arc::new(AtomicBool::new(false));
    let mut tasks = JoinSet::new();
    for job in jobs {
        let permit = tokio::select! {
            permit = semaphore.clone().acquire_owned() => permit.context("batch semaphore closed")?,
            _ = &mut ctrl_c => {
                stop.store(true, Ordering::SeqCst);
                break;
            }
        };
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let (out, stop) = (out.clone(), stop.clone());
        let quiet = ui.is_some();
        tasks.spawn(async move {
            let _permit = permit;
            let outcome = grade_job(job, out.as_deref(), verbose, quiet).await;
            if matches!(outcome, Ok(Outcome::Interrupted)) {
                stop.store(true, Ordering::SeqCst);
            }
            outcome
        });
    }

    let mut entries = Vec::new();
    let (mut labels, mut details) = (BTreeMap::new(), BTreeMap::new());
    let mut failed = false;
    while let Some(joined) = tasks.join_next().await {
        match joined.context("a grading task panicked")?? {
            Outcome::Done(graded) => {
                failed |= graded.failed;
                let name = graded.entry["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                if let Some(ui) = &ui {
                    // The view may already be closed; the grading carries on without it.
                    let _ = ui.send(tui::Event::Row(Box::new(tui::RowUpdate {
                        label: graded.label.clone(),
                        entry: graded.entry.clone(),
                        report: graded.report,
                        detail: graded.detail.clone(),
                    })));
                }
                if let Some(detail) = graded.detail {
                    details.insert(name.clone(), detail);
                }
                labels.insert(name, graded.label);
                entries.push(graded.entry);
            }
            Outcome::Interrupted => {}
        }
    }
    Ok(Finished {
        entries,
        labels,
        details,
        failed,
        stopped: stop.load(Ordering::SeqCst),
    })
}

/// Sort the rows, write index.json into `out` when there is one, print the summary
/// and return the exit code.
pub(crate) fn conclude(
    out: Option<&Path>,
    finished: Finished,
    verbose: bool,
) -> anyhow::Result<u8> {
    let Finished {
        mut entries,
        labels,
        details,
        failed,
        stopped,
    } = finished;
    sort_entries(&mut entries);
    if let Some(out) = out {
        write_index(out, &entries)?;
    }
    print_summary(&entries, &labels, &details, out, verbose);
    if stopped {
        if out.is_some() {
            eprintln!("interrupted: index.json lists the servers that finished");
        } else {
            eprintln!("interrupted");
        }
        return Ok(EXIT_INTERRUPTED);
    }
    Ok(if failed { EXIT_PROBE_FAILED } else { EXIT_OK })
}

/// Sort by score, best first, then by name. A server without a score goes last.
fn sort_entries(entries: &mut [Value]) {
    entries.sort_by(|a, b| {
        b["score"]
            .as_u64()
            .cmp(&a["score"].as_u64())
            .then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
    });
}

fn write_index(out: &Path, entries: &[Value]) -> anyhow::Result<()> {
    let mut json = serde_json::to_string_pretty(entries).context("serializing index")?;
    json.push('\n');
    write_text(&out.join("index.json"), &json)
}

/// What happened to one server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Graded,
    Failed,
    Skipped,
}

impl Status {
    pub(crate) fn of(entry: &Value) -> Self {
        if !entry["error"].is_null() {
            Self::Failed
        } else if entry["grade"].is_null() {
            Self::Skipped
        } else {
            Self::Graded
        }
    }

    pub(crate) fn icon(self, utf8: bool) -> &'static str {
        match (self, utf8) {
            (Self::Graded, true) => "✓",
            (Self::Failed, true) => "✗",
            (Self::Graded, false) => "+",
            (Self::Failed, false) => "x",
            (Self::Skipped, _) => "-",
        }
    }
}

/// Whether the locale says the terminal speaks UTF-8, from the first of
/// `LC_ALL`, `LC_CTYPE` and `LANG` that is set. Windows terminals are assumed to.
pub(crate) fn utf8_locale(lookup: impl Fn(&str) -> Option<String>) -> bool {
    if cfg!(windows) {
        return true;
    }
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .filter_map(lookup)
        .find(|value| !value.is_empty())
        .is_some_and(|value| {
            let value = value.to_ascii_lowercase();
            value.contains("utf-8") || value.contains("utf8")
        })
}

/// Columns the text takes on a terminal.
pub fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// `text` cut to at most `max` columns, ending in `…` when it was cut.
pub fn truncate(text: &str, max: usize) -> String {
    if display_width(text) <= max {
        return text.to_string();
    }
    let mut head = String::new();
    let mut used = 0;
    for c in text.chars() {
        let width = c.width().unwrap_or(0);
        if used + width > max.saturating_sub(1) {
            break;
        }
        used += width;
        head.push(c);
    }
    format!("{head}…")
}

/// Like `truncate`, but keeps the end, where a path says most.
pub fn truncate_start(text: &str, max: usize) -> String {
    if display_width(text) <= max {
        return text.to_string();
    }
    let mut tail = Vec::new();
    let mut used = 0;
    for c in text.chars().rev() {
        let width = c.width().unwrap_or(0);
        if used + width > max.saturating_sub(1) {
            break;
        }
        used += width;
        tail.push(c);
    }
    tail.reverse();
    format!("…{}", tail.into_iter().collect::<String>())
}

/// What a server's row says after its name: the grade and figures, the error reason or the skip note.
pub(crate) fn row_text(entry: &Value, status: Status) -> String {
    let text = |key: &str| {
        entry[key]
            .as_str()
            .map(|text| truncate(&excerpt(text, REASON_CHARS), REASON_CHARS))
    };
    let figures = match (entry["grade"].as_str(), entry["score"].as_u64()) {
        (Some(grade), Some(score)) => {
            let tools =
                tools_noun(usize::try_from(entry["toolsCount"].as_u64().unwrap_or(0)).unwrap_or(0));
            let tokens = entry["tokens"]["o200k_base"].as_u64().unwrap_or(0);
            let tokens = group_thousands(usize::try_from(tokens).unwrap_or(0));
            Some(format!(
                "{} ({score})  {tools}  {tokens} tokens",
                excerpt(grade, 4)
            ))
        }
        _ => None,
    };
    let reason = text("error").or_else(|| text("note"));
    match (status, figures, reason) {
        (Status::Graded, Some(figures), _) => figures,
        (Status::Failed, Some(figures), Some(reason)) => format!("{figures}  {reason}"),
        (_, _, Some(reason)) => reason,
        (_, Some(figures), None) => figures,
        (_, None, None) => String::new(),
    }
}

/// One line per server, then the totals line. No multi-line detail.
fn summary_lines(
    entries: &[Value],
    labels: &BTreeMap<String, String>,
    out: Option<&Path>,
    verbose: bool,
    utf8: bool,
) -> Vec<String> {
    let label = |entry: &Value| {
        let name = entry["name"].as_str().unwrap_or_default();
        truncate(
            &excerpt(labels.get(name).map_or(name, String::as_str), NAME_WIDTH),
            NAME_WIDTH,
        )
    };
    let width = entries
        .iter()
        .map(|entry| display_width(&label(entry)))
        .max()
        .unwrap_or(0);
    let mut lines = Vec::new();
    let (mut graded, mut failed, mut skipped) = (0, 0, 0);
    for entry in entries {
        let status = Status::of(entry);
        match status {
            Status::Graded => graded += 1,
            Status::Failed => failed += 1,
            Status::Skipped => skipped += 1,
        }
        let rest = row_text(entry, status);
        let name = label(entry);
        let padding = " ".repeat(width.saturating_sub(display_width(&name)));
        lines.push(
            format!("{} {name}{padding}  {rest}", status.icon(utf8))
                .trim_end()
                .to_string(),
        );
    }
    let mut counts = vec![format!("{graded} graded")];
    if failed > 0 {
        counts.push(format!("{failed} failed"));
    }
    if skipped > 0 {
        counts.push(format!("{skipped} skipped"));
    }
    let hint = match (verbose, out) {
        (true, _) => String::new(),
        (false, Some(dir)) => format!(" (details in {})", clean(&dir.display().to_string())),
        (false, None) => " (run with -v or --out DIR for details)".to_string(),
    };
    let separator = if utf8 { " · " } else { " | " };
    lines.push(format!("{}{hint}", counts.join(separator)));
    lines
}

fn print_summary(
    entries: &[Value],
    labels: &BTreeMap<String, String>,
    details: &BTreeMap<String, String>,
    out: Option<&Path>,
    verbose: bool,
) {
    let utf8 = utf8_locale(|key| std::env::var(key).ok());
    for line in summary_lines(entries, labels, out, verbose, utf8) {
        println!("{line}");
    }
    if !verbose {
        return;
    }
    // The full reason and the raw cause, only on request.
    for entry in entries {
        let name = entry["name"].as_str().unwrap_or_default();
        let shown = labels.get(name).map_or(name, String::as_str);
        let reason = entry["error"].as_str().or_else(|| entry["note"].as_str());
        if let Some(reason) = reason {
            eprintln!(
                "{}: {}",
                truncate(&excerpt(shown, NAME_WIDTH), NAME_WIDTH),
                excerpt(reason, LINE_CHARS)
            );
        }
        if let Some(detail) = details.get(name) {
            eprintln!("  detail: {detail}");
        }
    }
}

fn usage(message: &str) -> anyhow::Result<u8> {
    eprintln!("error: {message}");
    Ok(EXIT_USAGE)
}

pub async fn run(
    args: BatchArgs,
    user_agent: Option<String>,
    verbose: bool,
    interactive: bool,
) -> anyhow::Result<u8> {
    if let Some(dir) = args.regrade {
        return regrade(&dir, verbose);
    }
    let (Some(file), Some(out)) = (args.file, args.out) else {
        return usage("batch needs a servers file and --out <dir>");
    };
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) => return usage(&format!("cannot read {}: {error}", file.display())),
    };
    let batch: BatchFile = match parse_toml(&text) {
        Ok(batch) => batch,
        Err(message) => return usage(&format!("{}: {message}", file.display())),
    };
    if batch.server.is_empty() {
        return usage(&format!("{} lists no [[server]] entries", file.display()));
    }
    let mut seen = BTreeSet::new();
    for server in &batch.server {
        if !valid_name(&server.name) {
            return usage(&format!(
                "server name `{}` must be non-empty and only use a-z, 0-9 and -",
                clean(&server.name)
            ));
        }
        if !seen.insert(server.name.clone()) {
            return usage(&format!("server name `{}` is used twice", server.name));
        }
        if let Err(message) = server.spec().validate() {
            return usage(&format!("server `{}`: {message}", server.name));
        }
    }
    std::fs::create_dir_all(&out).with_context(|| format!("creating {}", out.display()))?;

    let mut jobs: Vec<Job> = batch.server.iter().map(BatchServer::job).collect();
    apply_default_user_agent(&mut jobs, user_agent.as_deref());
    let finished = if interactive {
        tui::run_jobs(jobs, Some(out.clone()), args.jobs, verbose, Vec::new()).await?
    } else {
        run_jobs(jobs, Some(out.clone()), args.jobs, verbose, None).await?
    };
    conclude(Some(&out), finished, verbose)
}

/// Give every HTTP job the `--user-agent` flag, over its own `user_agent`: a flag always wins. Commands never get one.
pub(crate) fn apply_default_user_agent(jobs: &mut [Job], user_agent: Option<&str>) {
    let Some(user_agent) = user_agent else {
        return;
    };
    for job in jobs {
        if matches!(job.request.target, crate::ProbeTarget::Http(_)) {
            job.request.user_agent = Some(user_agent.to_string());
        }
    }
}

/// A snapshot read back by `--regrade`.
enum Loaded {
    Mcp(Box<Snapshot>),
    Cli(Box<CliSnapshot>),
    /// A snapshot that was refused or could not be read: the kind it declared, if any, and a
    /// short reason.
    Refused(Option<&'static str>, String),
}

/// The failed row and `error.txt` of a snapshot that was refused or could not be read.
fn refused(dir: &Path, name: &str, kind: Option<&str>, message: &str) -> anyhow::Result<Graded> {
    clear_outputs(dir);
    for stale in ["report.json", "report.md"] {
        let _ = std::fs::remove_file(dir.join(stale));
    }
    write_text(&dir.join("error.txt"), &format!("{message}\n"))?;
    let mut entry = serde_json::json!({
        "name": name,
        "target": Target::Stdio { command: Vec::new() },
        "grade": null,
        "score": null,
        "error": message,
        "errorKind": "invalid_snapshot",
    });
    if let Some(kind) = kind {
        entry["kind"] = kind.into();
    }
    Ok(Graded {
        entry,
        failed: true,
        label: name.to_string(),
        detail: None,
        report: None,
    })
}

/// Remove what an earlier grade or a job left where this grade writes: a symlink (the link, never
/// its target) or anything that is not a regular file. Directories come from untrusted jobs.
fn clear_outputs(dir: &Path) {
    for name in ["report.json", "report.md", "error.txt"] {
        let path = dir.join(name);
        let Ok(metadata) = path.symlink_metadata() else {
            continue;
        };
        if metadata.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else if !metadata.is_file() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Read and parse `<dir>/snapshot.json` for `--regrade`. Anything wrong with it is a `Refused`.
fn load_for_regrade(path: &Path) -> Loaded {
    let shown = clean(&path.display().to_string());
    let short = |message: String| excerpt(&message.replace(&shown, "snapshot.json"), LINE_CHARS);
    let (display, label) = (Path::new("snapshot.json"), Some("cli"));
    if cli::oversize_cli(path) {
        return Loaded::Refused(label, short(cli::oversize_message(path)));
    }
    let text = match read_snapshot_text(path, MAX_SNAPSHOT_BYTES) {
        Ok(text) => text,
        Err(message) => return Loaded::Refused(None, short(message)),
    };
    if cli::is_cli_snapshot(&text) {
        return match cli::parse_snapshot(&text, display) {
            Ok(snapshot) => Loaded::Cli(Box::new(snapshot)),
            Err(message) => Loaded::Refused(label, short(message)),
        };
    }
    match parse_snapshot_text(&text, display) {
        Ok(snapshot) => Loaded::Mcp(Box::new(snapshot)),
        Err(message) => Loaded::Refused(None, short(message)),
    }
}

/// Grade a CLI snapshot again, write report.json and report.md into `dir`, and build its index
/// row: the keys of an MCP row, with `toolsCount` the commands probed and `tokens` the root help.
fn regrade_cli(dir: &Path, name: &str, snapshot: &CliSnapshot) -> anyhow::Result<Graded> {
    let report = cli::regrade(snapshot, &[]);
    write_text(
        &dir.join("report.json"),
        &report.to_json().context("serializing report")?,
    )?;
    write_report_file(&dir.join("report.md"), &report.to_markdown())?;
    let entry = serde_json::json!({
        "name": name,
        "kind": "cli",
        "target": Target::Stdio { command: report.target.command.clone() },
        "grade": report.grade,
        "score": report.score,
        "scoreExact": report.score_exact,
        "findingCounts": FindingCounts::of(&report.findings),
        "scores": report.scores,
        "toolsCount": report.metrics.commands_probed,
        "tokens": report.metrics.root_help_tokens,
    });
    Ok(Graded {
        entry,
        failed: false,
        label: name.to_string(),
        detail: None,
        report: None,
    })
}

/// Grade every `<dir>/*/snapshot.json` again and rewrite the reports and the
/// index. Servers that could not be probed at all (no snapshot, only error.txt)
/// keep their row from the old index.json.
fn regrade(dir: &Path, verbose: bool) -> anyhow::Result<u8> {
    let listing = match std::fs::read_dir(dir) {
        Ok(listing) => listing,
        Err(error) => return usage(&format!("cannot read {}: {error}", dir.display())),
    };
    // A directory that is a symlink is not followed.
    let mut subdirs: Vec<PathBuf> = listing
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    subdirs.sort();

    let mut snapshots = Vec::new();
    for subdir in &subdirs {
        let path = subdir.join("snapshot.json");
        let loaded = match path.symlink_metadata() {
            Err(_) => continue,
            Ok(metadata) if metadata.file_type().is_symlink() => Loaded::Refused(
                None,
                "snapshot.json is a symbolic link, which is not followed".to_string(),
            ),
            Ok(metadata) if !metadata.is_file() => continue,
            Ok(_) => load_for_regrade(&path),
        };
        snapshots.push((subdir, loaded));
    }
    if snapshots.is_empty() {
        return usage(&format!(
            "no <server>/snapshot.json found in {}",
            clean(&dir.display().to_string())
        ));
    }

    let mut entries = Vec::new();
    let mut failed = false;
    for (subdir, snapshot) in &snapshots {
        let name = clean(
            &subdir
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        if !matches!(snapshot, Loaded::Refused(..)) {
            clear_outputs(subdir);
        }
        let graded = match snapshot {
            Loaded::Mcp(snapshot) => grade_and_write(Some(subdir), &name, snapshot, false)?,
            Loaded::Cli(snapshot) => regrade_cli(subdir, &name, snapshot)?,
            Loaded::Refused(kind, message) => refused(subdir, &name, *kind, message)?,
        };
        failed |= graded.failed;
        entries.push(graded.entry);
    }

    // Rows for servers that never produced a snapshot.
    let old: Vec<Value> = std::fs::read_to_string(dir.join("index.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    for row in old {
        let name = row["name"].as_str().unwrap_or_default();
        let has_snapshot = dir.join(name).join("snapshot.json").is_file();
        if valid_name(name) && !has_snapshot && dir.join(name).join("error.txt").is_file() {
            failed = true;
            entries.push(row);
        }
    }

    sort_entries(&mut entries);
    write_index(dir, &entries)?;
    print_summary(
        &entries,
        &BTreeMap::new(),
        &BTreeMap::new(),
        Some(dir),
        verbose,
    );
    Ok(if failed { EXIT_PROBE_FAILED } else { EXIT_OK })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_user_agent_flag_overrides_an_entry_and_skips_commands() {
        let entries: BatchFile = toml::from_str(
            r#"
            [[server]]
            name = "own"
            url = "https://h/mcp"
            user_agent = "entry/1"
            [[server]]
            name = "plain"
            url = "https://h/mcp"
            [[server]]
            name = "cmd"
            command = ["x"]
            "#,
        )
        .unwrap();
        let mut jobs: Vec<Job> = entries.server.iter().map(BatchServer::job).collect();
        apply_default_user_agent(&mut jobs, None);
        assert_eq!(jobs[0].request.user_agent.as_deref(), Some("entry/1"));
        assert_eq!(jobs[1].request.user_agent, None);
        apply_default_user_agent(&mut jobs, Some("flag/2"));
        assert_eq!(jobs[0].request.user_agent.as_deref(), Some("flag/2"));
        assert_eq!(jobs[1].request.user_agent.as_deref(), Some("flag/2"));
        assert_eq!(jobs[2].request.user_agent, None);
    }

    #[test]
    fn names_are_lowercase_ids() {
        assert!(valid_name("everything"));
        assert!(valid_name("a-1"));
        assert!(!valid_name(""));
        assert!(!valid_name("Everything"));
        assert!(!valid_name("a/b"));
        assert!(!valid_name("a_b"));
        assert!(!valid_name(".."));
    }

    #[test]
    fn entries_sort_by_score_then_name_with_failures_last() {
        let mut entries = vec![
            json!({ "name": "b", "score": 80 }),
            json!({ "name": "z", "score": null }),
            json!({ "name": "a", "score": 80 }),
            json!({ "name": "top", "score": 95 }),
        ];
        sort_entries(&mut entries);
        let names: Vec<_> = entries
            .iter()
            .map(|e| e["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["top", "a", "b", "z"]);
    }

    #[test]
    fn the_batch_file_rejects_unknown_keys_and_reads_args() {
        let ok: BatchFile =
            parse_toml("[[server]]\nname = \"a\"\ncommand = [\"x\"]\nargs = { no_raw = true }\n")
                .unwrap();
        assert!(ok.server[0].args.no_raw);
        let err =
            parse_toml::<BatchFile>("[[server]]\nname = \"a\"\ncommand = [\"x\"]\nbogus = 1\n")
                .unwrap_err();
        assert!(err.contains("bogus"), "{err}");
        let err = parse_toml::<BatchFile>(
            "[[server]]\nname = \"a\"\ncommand = [\"x\"]\nargs = { no_rawr = true }\n",
        )
        .unwrap_err();
        assert!(err.contains("no_rawr"), "{err}");
    }

    #[test]
    fn the_locale_decides_whether_icons_are_unicode() {
        let env = |pairs: &'static [(&str, &str)]| {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| value.to_string())
            }
        };
        assert!(utf8_locale(env(&[("LANG", "en_US.UTF-8")])));
        assert!(utf8_locale(env(&[("LC_ALL", "C.utf8")])));
        // LC_ALL wins over LANG.
        assert!(!utf8_locale(env(&[
            ("LC_ALL", "C"),
            ("LANG", "en_US.UTF-8")
        ])));
        assert!(!utf8_locale(env(&[])));
    }

    fn rows() -> (Vec<Value>, BTreeMap<String, String>) {
        let entries = vec![
            json!({ "name": "good", "grade": "A", "score": 99, "toolsCount": 13,
                    "tokens": { "o200k_base": 1603 } }),
            json!({ "name": "down", "grade": null, "score": null,
                    "error": format!("connection refused at 127.0.0.1:1 {}", "x".repeat(300)) }),
            json!({ "name": "later", "grade": null, "note": "needs input\nthe client provides" }),
        ];
        let labels = BTreeMap::from([("good".to_string(), "claude-code/good".to_string())]);
        (entries, labels)
    }

    #[test]
    fn the_summary_is_one_line_per_server_then_the_totals() {
        let (entries, labels) = rows();
        let lines = summary_lines(&entries, &labels, None, false, true);
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!(
            lines[0],
            "\u{2713} claude-code/good  A (99)  13 tools  1,603 tokens"
        );
        assert!(
            lines[1].starts_with("\u{2717} down              connection refused at"),
            "{lines:?}"
        );
        assert!(
            lines[1].chars().count() < 160 && lines[1].ends_with('\u{2026}'),
            "{lines:?}"
        );
        assert_eq!(
            lines[2],
            "- later             needs input the client provides"
        );
        assert_eq!(
            lines[3],
            "1 graded \u{b7} 1 failed \u{b7} 1 skipped (run with -v or --out DIR for details)"
        );
        assert!(lines.iter().all(|line| !line.contains('\n')));
    }

    #[test]
    fn the_summary_falls_back_to_ascii_and_adapts_its_hint() {
        let (entries, labels) = rows();
        let lines = summary_lines(&entries, &labels, Some(Path::new("out")), false, false);
        assert!(lines[0].starts_with("+ "), "{lines:?}");
        assert!(lines[1].starts_with("x "), "{lines:?}");
        assert!(lines[3].ends_with("(details in out)"), "{lines:?}");
        let lines = summary_lines(&entries, &labels, None, true, false);
        assert!(lines[3].ends_with("1 skipped"), "{lines:?}");
        assert!(
            lines[3].starts_with("1 graded | 1 failed | 1 skipped"),
            "{lines:?}"
        );
        assert!(!lines[3].contains('\u{b7}'), "{lines:?}");
    }

    #[test]
    fn the_index_target_hides_url_queries() {
        let server: BatchServer =
            parse_toml("name = \"a\"\nurl = \"https://h.test/mcp?token=SECRET\"\n").unwrap();
        assert_eq!(
            server.index_target(),
            Target::Http {
                url: "https://h.test/mcp?<redacted>".into()
            }
        );
    }

    #[test]
    fn wide_names_stay_within_120_columns() {
        let names = ["\u{1F980}".repeat(60), "\u{65E5}\u{672C}".repeat(60)];
        let entries: Vec<Value> = names
            .iter()
            .map(|name| {
                serde_json::json!({
                    "name": name, "grade": "A", "score": 99, "toolsCount": 13,
                    "tokens": {"o200k_base": 1603}
                })
            })
            .collect();
        let labels = names
            .iter()
            .map(|name| (name.clone(), name.clone()))
            .collect();
        for line in summary_lines(&entries, &labels, None, false, true) {
            assert!(
                display_width(&line) <= 120,
                "{} wide: {line}",
                display_width(&line)
            );
        }
        assert_eq!(display_width(&truncate(&names[0], 10)), 9);
        assert_eq!(
            truncate_start("\u{65E5}\u{672C}\u{8A9E}", 4),
            "\u{2026}\u{8A9E}"
        );
    }
}
