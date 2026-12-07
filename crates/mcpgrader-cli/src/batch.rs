//! `mcpgrader batch`: grade many servers listed in a TOML file, or grade the
//! saved snapshots of an earlier batch again.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use mcpgrader_checks::{Grade, Readiness, SeverityOverrides};
use mcpgrader_core::{Era, Snapshot, Target, clean, redact_args, redact_url};
use mcpgrader_probe::ProbeError;
use mcpgrader_report::{Scores, TokenCounts};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use url::Url;

use crate::config::{ServerSpec, parse_toml};
use crate::{
    CallPolicy, DEFAULT_TIMEOUT, EXIT_INTERRUPTED, EXIT_OK, EXIT_PROBE_FAILED, EXIT_USAGE,
    ProbeFailure, ProbeRequest, grade, load_snapshot, try_probe, write_report_file,
};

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
    /// Rewrites report.json, report.md and index.json; nothing is probed.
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
}

impl BatchServer {
    fn spec(&self) -> ServerSpec {
        ServerSpec {
            command: self.command.clone(),
            url: self.url.clone(),
            env: self.env.clone(),
            headers: self.headers.clone(),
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
                timeout: spec.timeout.unwrap_or(DEFAULT_TIMEOUT),
                raw: !self.args.no_raw,
                calls: CallPolicy::default(),
            },
            target: self.index_target(),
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
    target: Target,
    grade: Option<Grade>,
    score: Option<u32>,
    scores: Option<Scores>,
    era: Option<Era>,
    migration: Option<Readiness>,
    tools_count: Option<usize>,
    tokens: Option<TokenCounts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// Why the server was not graded. A skipped server is not a failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

/// The index row of a server that was not graded, for a reason that is not a failure.
pub(crate) fn skipped_entry(name: &str, target: Target, note: String) -> Value {
    let entry = IndexEntry {
        name: name.to_string(),
        target,
        grade: None,
        score: None,
        scores: None,
        era: None,
        migration: None,
        tools_count: None,
        tokens: None,
        error: None,
        note: Some(note),
    };
    serde_json::to_value(entry).unwrap_or(Value::Null)
}

/// The index row for a result, and whether the server counts as failed.
struct Graded {
    entry: Value,
    failed: bool,
}

fn graded(entry: IndexEntry) -> anyhow::Result<Graded> {
    Ok(Graded {
        failed: entry.error.is_some(),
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
    let lines: Vec<String> = snapshot.errors.iter().map(|e| clean(e)).collect();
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
    graded(IndexEntry {
        name: name.to_string(),
        target: report.target.clone(),
        grade: Some(report.grade),
        score: Some(report.score),
        scores: Some(report.scores.clone()),
        era: Some(report.era),
        migration: Some(report.migration.clone()),
        tools_count: Some(report.tools.len()),
        tokens: Some(report.metrics.tools_list_tokens.clone()),
        error,
        note: None,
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
    /// A line for stderr before the server starts.
    pub announce: Option<String>,
    /// For a server that may only speak a legacy transport: when its probe fails,
    /// the failure becomes a note after this text instead of an error.
    pub legacy_note: Option<&'static str>,
}

/// Probe one server and write its files into `<out>/<name>`, when there is an `out`.
async fn grade_job(job: Job, out: Option<&Path>) -> anyhow::Result<Outcome> {
    if let Some(line) = &job.announce {
        eprintln!("{line}");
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
        legacy_note,
        ..
    } = job;
    match try_probe(request).await {
        Ok(snapshot) => Ok(Outcome::Done(grade_and_write(
            dir.as_deref(),
            &name,
            &snapshot,
            true,
        )?)),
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
                }));
            }
            if let Some(dir) = &dir {
                write_text(&dir.join("error.txt"), &format!("{message}\n"))?;
            }
            Ok(Outcome::Done(graded(IndexEntry {
                name,
                target,
                grade: None,
                score: None,
                scores: None,
                era: None,
                migration: None,
                tools_count: None,
                tokens: None,
                error: Some(message),
                note: None,
            })?))
        }
    }
}

/// What the jobs produced.
pub(crate) struct Finished {
    pub entries: Vec<Value>,
    pub failed: bool,
    pub stopped: bool,
}

/// Run the jobs, `parallel` at a time. Each probe also listens for Ctrl-C itself
/// and kills its server's process group. This listener stops new servers from starting.
pub(crate) async fn run_jobs(
    jobs: Vec<Job>,
    out: Option<PathBuf>,
    parallel: u64,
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
        tasks.spawn(async move {
            let _permit = permit;
            let outcome = grade_job(job, out.as_deref()).await;
            if matches!(outcome, Ok(Outcome::Interrupted)) {
                stop.store(true, Ordering::SeqCst);
            }
            outcome
        });
    }

    let mut entries = Vec::new();
    let mut failed = false;
    while let Some(joined) = tasks.join_next().await {
        match joined.context("a grading task panicked")?? {
            Outcome::Done(graded) => {
                failed |= graded.failed;
                entries.push(graded.entry);
            }
            Outcome::Interrupted => {}
        }
    }
    Ok(Finished {
        entries,
        failed,
        stopped: stop.load(Ordering::SeqCst),
    })
}

/// Sort the rows, write index.json into `out` when there is one, print the summary
/// and return the exit code.
pub(crate) fn conclude(out: Option<&Path>, finished: Finished) -> anyhow::Result<u8> {
    let Finished {
        mut entries,
        failed,
        stopped,
    } = finished;
    sort_entries(&mut entries);
    if let Some(out) = out {
        write_index(out, &entries)?;
    }
    print_summary(&entries);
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

fn print_summary(entries: &[Value]) {
    let text = |entry: &Value, key: &str| entry[key].as_str().map(clean);
    let number = |value: &Value| value.as_u64().map_or("-".to_string(), |n| n.to_string());
    let rows: Vec<[String; 6]> = entries
        .iter()
        .map(|entry| {
            [
                text(entry, "name").unwrap_or_default(),
                text(entry, "grade").unwrap_or_else(|| "-".into()),
                number(&entry["score"]),
                number(&entry["toolsCount"]),
                number(&entry["tokens"]["o200k_base"]),
                text(entry, "era").unwrap_or_else(|| {
                    if entry["note"].is_null() {
                        "error"
                    } else {
                        "skipped"
                    }
                    .into()
                }),
            ]
        })
        .collect();
    let headers = ["name", "grade", "score", "tools", "tokens", "era"];
    let widths: Vec<usize> = (0..6)
        .map(|i| {
            rows.iter()
                .map(|row| row[i].chars().count())
                .chain([headers[i].len()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: [&str; 6]| {
        let padded: Vec<String> = cells
            .iter()
            .enumerate()
            .map(|(i, cell)| format!("{cell:<width$}", width = widths[i]))
            .collect();
        println!("{}", padded.join("  ").trim_end());
    };
    line(headers);
    for row in &rows {
        line(row.each_ref().map(String::as_str));
    }
    for entry in entries {
        if let (Some(name), Some(message)) = (
            text(entry, "name"),
            text(entry, "error").or_else(|| text(entry, "note")),
        ) {
            eprintln!("{name}: {message}");
        }
    }
}

fn usage(message: &str) -> anyhow::Result<u8> {
    eprintln!("error: {message}");
    Ok(EXIT_USAGE)
}

pub async fn run(args: BatchArgs) -> anyhow::Result<u8> {
    if let Some(dir) = args.regrade {
        return regrade(&dir);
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

    let jobs = batch.server.iter().map(BatchServer::job).collect();
    let finished = run_jobs(jobs, Some(out.clone()), args.jobs).await?;
    conclude(Some(&out), finished)
}

/// Grade every `<dir>/*/snapshot.json` again and rewrite the reports and the
/// index. Servers that could not be probed at all (no snapshot, only error.txt)
/// keep their row from the old index.json.
fn regrade(dir: &Path) -> anyhow::Result<u8> {
    let listing = match std::fs::read_dir(dir) {
        Ok(listing) => listing,
        Err(error) => return usage(&format!("cannot read {}: {error}", dir.display())),
    };
    let mut subdirs: Vec<PathBuf> = listing
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    subdirs.sort();

    let mut snapshots = Vec::new();
    for subdir in &subdirs {
        let path = subdir.join("snapshot.json");
        if !path.is_file() {
            continue;
        }
        match load_snapshot(&path) {
            Ok(snapshot) => snapshots.push((subdir, snapshot)),
            Err(message) => return usage(&message),
        }
    }
    if snapshots.is_empty() {
        return usage(&format!(
            "no <server>/snapshot.json found in {}",
            dir.display()
        ));
    }

    let mut entries = Vec::new();
    let mut failed = false;
    for (subdir, snapshot) in &snapshots {
        let name = subdir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let graded = grade_and_write(Some(subdir), &name, snapshot, false)?;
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
    print_summary(&entries);
    Ok(if failed { EXIT_PROBE_FAILED } else { EXIT_OK })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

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
}
