//! `mcpgrader scan`: find the MCP servers installed in the user's AI clients and
//! optionally grade them.
//!
//! Trust levels. User-level sources (the clients' own config files in the home
//! directory, and any file named with `--source`) are the user's own, so `--grade`
//! starts their servers. Project-level sources (`./.mcp.json`, `./.cursor/mcp.json`,
//! `./.vscode/mcp.json`) can come from a repository someone else controls, so they
//! are listed but only started with `--grade --project`.
//!
//! Secrets. Env and header values are never printed, logged or written to the index:
//! listings show only how many there are. A `${...}` placeholder in a command, an
//! argument, an env value, a header value or a URL is never expanded (the
//! environment is not read for it): that server is skipped.
//!
//! Tests point the scan at a fake home with the hidden `--home <dir>` flag (kept
//! instead of an environment variable so a stray variable cannot redirect a real
//! scan). Without it the home is `$HOME` (`%USERPROFILE%` on Windows).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use mcpgrader_core::{Target, clean, redact_args};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::batch::{Finished, Job, conclude, run_jobs, skipped_entry};
use crate::config::ServerSpec;
use crate::{CallPolicy, DEFAULT_TIMEOUT, EXIT_OK, EXIT_USAGE, ProbeRequest, loggable_url};

/// Characters of a stdio command line shown in a listing.
const TARGET_WIDTH: usize = 60;
/// Largest config file read. ~/.claude.json grows with use but stays far below this.
const MAX_CONFIG_BYTES: u64 = 16 * 1024 * 1024;
/// Characters of a source or server name kept in an output directory name.
const SLUG_WIDTH: usize = 40;

const NOTE_INPUT: &str = "needs input the client provides interactively";
const NOTE_SSE: &str = "legacy HTTP+SSE transport is not supported (deprecated); MIG009";
const NOTE_ENV_FILE: &str = "uses envFile; values come from a file the client loads";
const NOTE_PROJECT: &str = "project-level server not graded without --project";

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ScanFormat {
    Table,
    Json,
}

#[derive(Debug, clap::Args)]
pub struct ScanArgs {
    /// Grade the servers found, one after another (or `--jobs` at a time).
    #[arg(long)]
    grade: bool,

    /// With `--grade`, also start the project-level servers found in the current
    /// directory. They may come from a repository you do not trust.
    #[arg(long, requires = "grade")]
    project: bool,

    /// How many servers to grade at the same time.
    #[arg(long, value_name = "N", default_value_t = 1, value_parser = clap::value_parser!(u64).range(1..), requires = "grade")]
    jobs: u64,

    /// With `--grade`, write the results to this directory: one subdirectory per
    /// server, and index.json.
    #[arg(long, value_name = "DIR", requires = "grade")]
    out: Option<PathBuf>,

    /// Scan only this config file (repeatable). It is treated as your own config and
    /// `--grade` starts its servers, so do not pass a file from a repository you
    /// have not read.
    #[arg(long, value_name = "PATH")]
    source: Vec<PathBuf>,

    /// How to list the servers.
    #[arg(long, value_enum, default_value_t = ScanFormat::Table, conflicts_with = "grade")]
    format: ScanFormat,

    /// With `--grade`, do not start package-manager commands (npx, uvx, pipx run, bunx, pnpm dlx,
    /// yarn dlx) once before measuring. By default they are started twice: a warm-up, then the
    /// measured start, so startup side effects happen twice. Commands with an `mcp-remote`
    /// argument are never warmed up.
    #[arg(long, requires = "grade")]
    no_warmup: bool,

    /// Treat DIR as the home directory (for tests).
    #[arg(long, value_name = "DIR", hide = true)]
    home: Option<PathBuf>,
}

/// A config file to read.
struct Source {
    label: String,
    path: PathBuf,
    /// Found in the current directory: not started without `--project`.
    project: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transport {
    Stdio,
    Http,
    Sse,
}

impl Transport {
    fn name(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
            Self::Http => "http",
            Self::Sse => "sse",
        }
    }
}

/// One server entry of a config file.
struct Server {
    source: String,
    project: bool,
    name: String,
    transport: Transport,
    /// The command and its arguments, for a stdio server.
    command: Vec<String>,
    url: Option<String>,
    /// Values are secrets.
    env: BTreeMap<String, String>,
    /// The entry has an `envFile`, whose variables the client would load.
    env_file: bool,
    /// Values are secrets.
    headers: BTreeMap<String, String>,
    /// Name of the output directory, unique within the scan.
    dir: String,
}

impl Server {
    /// Contains a `${...}` placeholder somewhere: the client would fill it in.
    fn needs_input(&self) -> bool {
        let has = |text: &String| text.contains("${");
        self.command.iter().any(has)
            || self.url.iter().any(has)
            || self.env.values().any(has)
            || self.headers.values().any(has)
    }

    /// What the listing shows, safe to print: a command line cut short, or the URL with its query redacted.
    fn display_target(&self) -> String {
        match &self.url {
            Some(url) if self.transport != Transport::Stdio => loggable_url(url),
            _ => truncate(&clean(&redact_args(&self.command).join(" ")), TARGET_WIDTH),
        }
    }

    fn index_target(&self) -> Target {
        match &self.url {
            Some(url) if self.transport != Transport::Stdio => Target::Http {
                url: loggable_url(url),
            },
            _ => Target::Stdio {
                command: redact_args(&self.command),
            },
        }
    }

    /// The name shown in the summary: where the server came from, then its name.
    fn label(&self) -> String {
        format!("{}/{}", clean(&self.source), clean(&self.name))
    }

    fn keys(&self) -> usize {
        self.env.len() + self.headers.len()
    }

    /// The probe job, or why the server is not graded.
    fn plan(&self, project: bool, warmup: bool) -> Result<Job, String> {
        if self.project && !project {
            return Err(NOTE_PROJECT.into());
        }
        if self.env_file {
            return Err(NOTE_ENV_FILE.into());
        }
        if self.needs_input() {
            return Err(NOTE_INPUT.into());
        }
        let mut legacy_note = None;
        if self.transport == Transport::Sse {
            let sse_path = self
                .url
                .as_deref()
                .and_then(|url| Url::parse(url).ok())
                .is_none_or(|url| has_sse_path(&url));
            if sse_path {
                return Err(NOTE_SSE.into());
            }
            // The URL might also serve Streamable HTTP: try it once.
            legacy_note = Some(NOTE_SSE);
        }
        let stdio = self.transport == Transport::Stdio;
        let spec = ServerSpec {
            command: stdio.then(|| self.command.clone()),
            url: self.url.clone().filter(|_| !stdio),
            env: if stdio {
                self.env.clone()
            } else {
                BTreeMap::new()
            },
            headers: if stdio {
                BTreeMap::new()
            } else {
                self.headers.clone()
            },
            timeout: None,
        };
        if let Some(url) = self.url.as_deref().filter(|_| !stdio)
            && Url::parse(url)
                .is_ok_and(|url| !url.username().is_empty() || url.password().is_some())
        {
            return Err("invalid server entry: credentials in the URL are not supported".into());
        }
        spec.validate()
            .map_err(|message| format!("invalid server entry: {message}"))?;
        Ok(Job {
            name: self.dir.clone(),
            request: ProbeRequest {
                target: spec.target(),
                env: spec.env_pairs(),
                headers: spec.header_lines(),
                timeout: DEFAULT_TIMEOUT,
                raw: true,
                warmup,
                calls: CallPolicy::default(),
            },
            target: self.index_target(),
            label: self.label(),
            announce: Some(format!(
                "grading {}/{}: {}",
                clean(&self.source),
                clean(&self.name),
                self.display_target()
            )),
            legacy_note,
        })
    }
}

/// The path of a URL ends in `/sse`, the usual place of a legacy HTTP+SSE endpoint.
fn has_sse_path(url: &Url) -> bool {
    url.path().trim_end_matches('/').ends_with("/sse")
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max.saturating_sub(3)).collect();
    format!("{head}...")
}

/// Lower case `[a-z0-9-]`, runs of anything else becoming one `-`.
fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(SLUG_WIDTH).collect();
    let out = out.trim_matches('-');
    if out.is_empty() {
        "x".into()
    } else {
        out.into()
    }
}

/// Give each server a directory name `<source>-<name>` that no other has.
fn assign_dirs(servers: &mut [Server]) {
    let mut used = BTreeSet::new();
    for server in servers {
        let base = format!("{}-{}", slug(&server.source), slug(&server.name));
        let mut dir = base.clone();
        let mut n = 2;
        while !used.insert(dir.clone()) {
            dir = format!("{base}-{n}");
            n += 1;
        }
        server.dir = dir;
    }
}

#[derive(Deserialize, Default)]
struct RawFile {
    #[serde(rename = "mcpServers", default)]
    mcp_servers: Option<Value>,
    /// VS Code's name for `mcpServers`.
    #[serde(default)]
    servers: Option<Value>,
    /// `~/.claude.json`: per-project servers.
    #[serde(default)]
    projects: Option<BTreeMap<String, Option<RawProject>>>,
}

#[derive(Deserialize, Default)]
struct RawProject {
    #[serde(rename = "mcpServers", default)]
    mcp_servers: Option<Value>,
    /// Names of servers the user switched off for this project.
    #[serde(rename = "disabledMcpServers", default)]
    disabled_mcp_servers: Option<Value>,
}

/// A map of strings. Numbers and booleans become their text, anything else is dropped.
fn string_map(value: Option<&Value>) -> BTreeMap<String, String> {
    let Some(Value::Object(map)) = value else {
        return BTreeMap::new();
    };
    map.iter()
        .filter_map(|(key, value)| {
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                Value::Bool(flag) => flag.to_string(),
                _ => return None,
            };
            Some((key.clone(), text))
        })
        .collect()
}

/// Read the entries of one `mcpServers`-style object. Problems become warnings that never carry a value.
fn read_entries(
    source: &str,
    project: bool,
    servers: &Value,
    disabled: &[String],
    found: &mut Vec<Server>,
    warnings: &mut Vec<String>,
) {
    let Value::Object(map) = servers else {
        warnings.push(format!(
            "{}: the server list is not an object",
            clean(source)
        ));
        return;
    };
    for (name, entry) in map {
        let skip = |why: &str| format!("{}: server `{}` {why}", clean(source), clean(name));
        let Value::Object(entry) = entry else {
            warnings.push(skip("is not an object, skipped"));
            continue;
        };
        if entry.get("disabled").and_then(Value::as_bool) == Some(true)
            || entry.get("enabled").and_then(Value::as_bool) == Some(false)
            || disabled.contains(name)
        {
            continue;
        }
        let text = |key: &str| entry.get(key).and_then(Value::as_str).map(str::to_string);
        let command = text("command");
        let url = text("url").or_else(|| text("serverUrl"));
        let kind = match entry.get("type") {
            None | Some(Value::Null) => None,
            Some(kind) => Some(kind.as_str().unwrap_or_default().to_ascii_lowercase()),
        };
        let transport = match kind.as_deref() {
            Some("sse") => Transport::Sse,
            Some("http" | "streamable-http" | "streamablehttp" | "streamable_http") => {
                Transport::Http
            }
            Some("stdio") => Transport::Stdio,
            Some(_) => {
                warnings.push(skip("has an unknown transport type, skipped"));
                continue;
            }
            None if command.is_some() => Transport::Stdio,
            None if url
                .as_deref()
                .and_then(|url| Url::parse(url).ok())
                .is_some_and(|url| has_sse_path(&url)) =>
            {
                Transport::Sse
            }
            None => Transport::Http,
        };
        let mut line = Vec::new();
        if transport == Transport::Stdio {
            let Some(command) = command.filter(|command| !command.is_empty()) else {
                warnings.push(skip("has no command, skipped"));
                continue;
            };
            line.push(command);
            match entry.get("args") {
                None | Some(Value::Null) => {}
                Some(Value::Array(args)) => {
                    let args: Option<Vec<String>> = args
                        .iter()
                        .map(|arg| arg.as_str().map(str::to_string))
                        .collect();
                    let Some(args) = args else {
                        warnings.push(skip("has arguments that are not text, skipped"));
                        continue;
                    };
                    line.extend(args);
                }
                Some(_) => {
                    warnings.push(skip("has arguments that are not a list, skipped"));
                    continue;
                }
            }
        } else if url.is_none() {
            warnings.push(skip("has no url, skipped"));
            continue;
        }
        found.push(Server {
            source: source.to_string(),
            project,
            name: name.clone(),
            transport,
            command: line,
            url,
            env: string_map(entry.get("env")),
            env_file: entry.get("envFile").is_some_and(|file| !file.is_null()),
            headers: string_map(entry.get("headers")),
            dir: String::new(),
        });
    }
}

/// The bytes of a config file, or `None` when it is missing (a client that is not
/// installed) or not safe to read; the second case leaves a warning.
///
/// Only regular files up to `MAX_CONFIG_BYTES` are read, so a FIFO, a device or a
/// huge file cannot hang or exhaust the scan. A project-level file may come from a
/// repository someone else controls, so it must not be a symlink (it could point at
/// a file elsewhere on the disk); user-level symlinks are fine, dotfile managers
/// make them.
fn read_config(
    path: &Path,
    project: bool,
    label: &str,
    warnings: &mut Vec<String>,
) -> Option<Vec<u8>> {
    let label = clean(label);
    let cannot =
        |error: std::io::Error| format!("{label}: cannot read the file ({})", error.kind());
    let link = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            warnings.push(cannot(error));
            return None;
        }
    };
    if project && link.file_type().is_symlink() {
        warnings.push(format!("{label}: is a symbolic link, skipped"));
        return None;
    }
    // Checked before opening: opening a FIFO waits for a writer.
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => {
            warnings.push(format!("{label}: not a regular file, skipped"));
            return None;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            warnings.push(cannot(error));
            return None;
        }
    }
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) => {
            warnings.push(cannot(error));
            return None;
        }
    };
    if !file.metadata().is_ok_and(|meta| meta.is_file()) {
        warnings.push(format!("{label}: not a regular file, skipped"));
        return None;
    }
    let mut bytes = Vec::new();
    if let Err(error) = file.take(MAX_CONFIG_BYTES + 1).read_to_end(&mut bytes) {
        warnings.push(cannot(error));
        return None;
    }
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        warnings.push(format!("{label}: larger than 16 MiB, skipped"));
        return None;
    }
    Some(bytes)
}

/// Read one config file.
fn read_source(source: &Source, found: &mut Vec<Server>, warnings: &mut Vec<String>) {
    if let Some(bytes) = read_config(&source.path, source.project, &source.label, warnings) {
        parse_source(source, &bytes, found, warnings);
    }
}

fn parse_source(
    source: &Source,
    bytes: &[u8],
    found: &mut Vec<Server>,
    warnings: &mut Vec<String>,
) {
    let label = clean(&source.label);
    // Typed, so the rest of a large ~/.claude.json is skipped without being kept.
    let raw: RawFile = match serde_json::from_slice(bytes) {
        Ok(raw) => raw,
        Err(error) => {
            // The error text can quote file content, so say only where it went wrong.
            warnings.push(format!(
                "{label}: not usable JSON at line {}, column {}, skipped",
                error.line(),
                error.column()
            ));
            return;
        }
    };
    for list in [&raw.mcp_servers, &raw.servers].into_iter().flatten() {
        read_entries(&source.label, source.project, list, &[], found, warnings);
    }
    for (path, project) in raw.projects.iter().flatten() {
        let Some(project) = project else { continue };
        // Unclear whether `disabledMcpServers` also covers servers from the project's
        // `.mcp.json` (which Claude Code tracks as `disabledMcpjsonServers`), so it
        // is applied to the project's own `mcpServers` only.
        let disabled: Vec<String> = match &project.disabled_mcp_servers {
            Some(Value::Array(names)) => names
                .iter()
                .filter_map(|name| name.as_str().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        };
        if let Some(list) = &project.mcp_servers {
            let label = format!("{} (project {path})", source.label);
            read_entries(&label, source.project, list, &disabled, found, warnings);
        }
    }
}

/// Where a desktop app keeps its per-user files, below `home`: `<app>/<file>` inside
/// Application Support, `%APPDATA%` or `~/.config`.
fn app_config_path(home: &Path, home_given: bool, file: &str) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support").join(file)
    } else if cfg!(windows) {
        let base = std::env::var_os("APPDATA")
            .filter(|_| !home_given)
            .map_or_else(|| home.join("AppData/Roaming"), PathBuf::from);
        base.join(file)
    } else {
        home.join(".config").join(file)
    }
}

fn sources(args: &ScanArgs) -> Result<Vec<Source>, String> {
    if !args.source.is_empty() {
        return Ok(args
            .source
            .iter()
            .map(|path| Source {
                label: path.file_name().map_or_else(
                    || "source".into(),
                    |name| name.to_string_lossy().into_owned(),
                ),
                path: path.clone(),
                project: false,
            })
            .collect());
    }
    let home = match &args.home {
        Some(home) => home.clone(),
        None => std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .ok_or("cannot find the home directory (set HOME)")?,
    };
    let user = |label: &str, path: PathBuf| Source {
        label: label.into(),
        path,
        project: false,
    };
    let mut list = vec![
        user(
            "claude-desktop",
            app_config_path(
                &home,
                args.home.is_some(),
                "Claude/claude_desktop_config.json",
            ),
        ),
        user("claude-code", home.join(".claude.json")),
        user("cursor", home.join(".cursor/mcp.json")),
        user("windsurf", home.join(".codeium/windsurf/mcp_config.json")),
        user(
            "vscode",
            app_config_path(&home, args.home.is_some(), "Code/User/mcp.json"),
        ),
    ];
    for (label, path) in [
        ("project .mcp.json", ".mcp.json"),
        ("project .cursor/mcp.json", ".cursor/mcp.json"),
        ("project .vscode/mcp.json", ".vscode/mcp.json"),
    ] {
        list.push(Source {
            label: label.into(),
            path: PathBuf::from(path),
            project: true,
        });
    }
    Ok(list)
}

fn print_table(servers: &[Server]) {
    let headers = ["source", "level", "name", "transport", "target", "keys"];
    let rows: Vec<[String; 6]> = servers
        .iter()
        .map(|server| {
            [
                clean(&server.source),
                if server.project { "project" } else { "user" }.into(),
                clean(&server.name),
                server.transport.name().into(),
                server.display_target(),
                server.keys().to_string(),
            ]
        })
        .collect();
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
}

/// The listing as JSON: counts of env vars and headers, never their names or values.
fn print_json(servers: &[Server]) -> anyhow::Result<()> {
    let list: Vec<Value> = servers
        .iter()
        .map(|server| {
            json!({
                "source": clean(&server.source),
                "level": if server.project { "project" } else { "user" },
                "name": clean(&server.name),
                "transport": server.transport.name(),
                "target": server.display_target(),
                "envCount": server.env.len(),
                "headerCount": server.headers.len(),
            })
        })
        .collect();
    println!("{}", serde_json::to_string_pretty(&list)?);
    Ok(())
}

pub async fn run(args: ScanArgs, verbose: bool) -> anyhow::Result<u8> {
    let list = match sources(&args) {
        Ok(list) => list,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    if let Some(missing) = args.source.iter().find(|path| !path.is_file()) {
        eprintln!("error: cannot read {}", missing.display());
        return Ok(EXIT_USAGE);
    }
    let mut servers = Vec::new();
    let mut warnings = Vec::new();
    for source in &list {
        read_source(source, &mut servers, &mut warnings);
    }
    for warning in &warnings {
        eprintln!("warning: {warning}");
    }
    assign_dirs(&mut servers);

    if !args.grade {
        match args.format {
            ScanFormat::Table => print_table(&servers),
            ScanFormat::Json => print_json(&servers)?,
        }
        return Ok(EXIT_OK);
    }

    let mut entries = Vec::new();
    let mut skipped_labels = BTreeMap::new();
    let mut jobs = Vec::new();
    let mut held_back = 0;
    for server in &servers {
        match server.plan(args.project, !args.no_warmup) {
            Ok(job) => jobs.push(job),
            Err(note) => {
                held_back += usize::from(note == NOTE_PROJECT);
                skipped_labels.insert(server.dir.clone(), server.label());
                entries.push(skipped_entry(&server.dir, server.index_target(), note));
            }
        }
    }
    if held_back > 0 {
        eprintln!(
            "note: {held_back} project-level server(s) from the current directory were listed but not started; add --project to grade them"
        );
    }
    if let Some(out) = &args.out {
        std::fs::create_dir_all(out)?;
    }
    let mut finished = run_jobs(jobs, args.out.clone(), args.jobs, verbose).await?;
    entries.append(&mut finished.entries);
    let mut labels = std::mem::take(&mut finished.labels);
    labels.extend(skipped_labels);
    let finished = Finished {
        entries,
        labels,
        ..finished
    };
    conclude(args.out.as_deref(), finished, verbose)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> (Vec<Server>, Vec<String>) {
        let (mut found, mut warnings) = (Vec::new(), Vec::new());
        let source = Source {
            label: "t".into(),
            path: PathBuf::new(),
            project: false,
        };
        parse_source(&source, text.as_bytes(), &mut found, &mut warnings);
        (found, warnings)
    }

    #[test]
    fn slugs_are_lowercase_ids() {
        assert_eq!(
            slug("Claude Code (project /a/b)"),
            "claude-code-project-a-b"
        );
        assert_eq!(slug("///"), "x");
        assert!(slug(&"a".repeat(100)).len() <= SLUG_WIDTH);
    }

    #[test]
    fn long_commands_are_cut() {
        assert_eq!(truncate("short", 60), "short");
        let cut = truncate(&"x".repeat(100), 60);
        assert_eq!(cut.chars().count(), 60);
        assert!(cut.ends_with("..."));
    }

    #[test]
    fn duplicate_names_get_unique_directories() {
        let (mut servers, _) =
            read(r#"{"mcpServers":{"A b":{"command":"x"},"a-b":{"command":"y"}}}"#);
        assign_dirs(&mut servers);
        let dirs: Vec<_> = servers.iter().map(|s| s.dir.as_str()).collect();
        assert_eq!(dirs, ["t-a-b", "t-a-b-2"]);
    }

    #[test]
    fn warnings_never_quote_the_file() {
        let (found, warnings) = read(r#"{"mcpServers": {"s": SECRETVALUE}}"#);
        assert!(found.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(!warnings[0].contains("SECRETVALUE"), "{warnings:?}");
    }

    #[test]
    fn placeholders_and_sse_are_not_run() {
        let (servers, _) = read(
            r#"{"mcpServers":{
                "a":{"command":"x","env":{"K":"${input:token}"}},
                "b":{"type":"sse","url":"https://h.test/sse"},
                "c":{"type":"sse","url":"https://h.test/mcp"},
                "d":{"command":"x","disabled":true}}}"#,
        );
        assert_eq!(servers.len(), 3);
        assert_eq!(
            servers[0].plan(false, true).err().as_deref(),
            Some(NOTE_INPUT)
        );
        assert_eq!(
            servers[1].plan(false, true).err().as_deref(),
            Some(NOTE_SSE)
        );
        assert!(servers[2].plan(false, true).is_ok());
    }

    #[test]
    fn no_warmup_reaches_the_probe_request() {
        let (servers, _) = read(r#"{"mcpServers":{"a":{"command":"npx","args":["pkg"]}}}"#);
        assert!(servers[0].plan(false, true).unwrap().request.warmup);
        assert!(!servers[0].plan(false, false).unwrap().request.warmup);
    }
}
