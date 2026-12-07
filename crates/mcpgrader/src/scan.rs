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
/// Columns the table aims to stay within.
const TABLE_WIDTH: usize = 120;
/// Longest source and name cells of the table.
const SOURCE_WIDTH: usize = 38;
const NAME_CELL_WIDTH: usize = 30;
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

/// Where a server is configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    /// A client's own config in the home directory.
    User,
    /// A server in `~/.claude.json` that belongs to one project (Claude Code's "local" scope).
    Local,
    /// A file in the current directory: not started without `--project`.
    Project,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Local => "local",
            Self::Project => "project",
        }
    }
}

/// What is known about the file a server came from. Never holds an absolute path.
#[derive(Clone)]
struct Origin {
    /// The client (`claude-code`, `cursor`), or the file name given with `--source`.
    client: String,
    /// The file as shown: `~/.cursor/mcp.json` or `myproj/.mcp.json`.
    file: String,
    level: Level,
    /// The project folder name, for a local or project-level server.
    scope: Option<String>,
    /// Tells same-named servers apart in a directory name.
    short: String,
    /// The home directory, so a path in a command is never shown with it.
    home: PathBuf,
}

impl Origin {
    /// Where the server is configured, as listed next to its name.
    fn place(&self) -> String {
        match (self.level, &self.scope) {
            (Level::Local, Some(scope)) => format!("{} (local {scope})", self.client),
            (Level::Project, _) => self.file.clone(),
            _ => self.client.clone(),
        }
    }
}

/// A config file to read.
struct Source {
    origin: Origin,
    path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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
    origin: Origin,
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
    /// The name in the table: `name`, or `name (project)` when the scope matters.
    shown: String,
    /// For the server that stands for its target: every place it is configured.
    places: Vec<String>,
    /// For the same: how the summary names it.
    label: String,
}

/// What makes two entries the same target. Compared in memory, never printed.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct TargetKey<'a> {
    transport: Transport,
    command: &'a [String],
    url: Option<&'a str>,
    env: &'a BTreeMap<String, String>,
    env_file: bool,
    headers: &'a BTreeMap<String, String>,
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

    fn key(&self) -> TargetKey<'_> {
        TargetKey {
            transport: self.transport,
            command: &self.command,
            url: self.url.as_deref(),
            env: &self.env,
            env_file: self.env_file,
            headers: &self.headers,
        }
    }

    /// The command line as it may be shown: secrets redacted, and an absolute path
    /// shortened to `~/…` below the home directory or to its file name elsewhere, so
    /// the home directory and the user name stay out of every output.
    fn shown_command(&self) -> Vec<String> {
        let home = &self.origin.home;
        redact_args(&self.command)
            .iter()
            .map(|word| {
                let path = Path::new(word);
                if path.is_absolute() {
                    return home_relative(path, home).unwrap_or_else(|| {
                        path.file_name()
                            .map_or_else(|| "…".into(), |name| name.to_string_lossy().into_owned())
                    });
                }
                let home = home.to_string_lossy();
                if home.is_empty() {
                    word.clone()
                } else {
                    word.replace(home.as_ref(), "~")
                }
            })
            .collect()
    }

    /// What the listing shows, safe to print: a command line cut short, or the URL with its query redacted.
    fn display_target(&self, width: usize) -> String {
        match &self.url {
            Some(url) if self.transport != Transport::Stdio => truncate(&loggable_url(url), width),
            _ => truncate(&clean(&self.shown_command().join(" ")), width),
        }
    }

    fn index_target(&self) -> Target {
        match &self.url {
            Some(url) if self.transport != Transport::Stdio => Target::Http {
                url: loggable_url(url),
            },
            _ => Target::Stdio {
                command: self.shown_command(),
            },
        }
    }

    /// The name shown in the summary: the server, then every place it is configured.
    fn label(&self) -> String {
        if self.label.is_empty() {
            clean(&self.name)
        } else {
            self.label.clone()
        }
    }

    fn keys(&self) -> usize {
        self.env.len() + self.headers.len()
    }

    /// The probe job, or why the server is not graded.
    fn plan(&self, project: bool, warmup: bool) -> Result<Job, String> {
        if self.origin.level == Level::Project && !project {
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
                "grading {} ({})",
                self.label(),
                self.display_target(TARGET_WIDTH)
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
    let head: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{head}…")
}

/// Like `truncate`, but keeps the end, where a path says most.
fn truncate_start(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let tail: String = text.chars().skip(count - max.saturating_sub(1)).collect();
    format!("…{tail}")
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

/// Give each server in `reps` a directory name no other has: its name when that is
/// unique, otherwise `<name>-<source short>`.
fn assign_dirs(servers: &mut [Server], reps: &[usize]) {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for &i in reps {
        *counts.entry(slug(&servers[i].name)).or_default() += 1;
    }
    let mut used = BTreeSet::new();
    for &i in reps {
        let name = slug(&servers[i].name);
        let base = if counts[&name] == 1 {
            name
        } else {
            format!("{name}-{}", slug(&servers[i].origin.short))
        };
        let mut dir = base.clone();
        let mut n = 2;
        while !used.insert(dir.clone()) {
            dir = format!("{base}-{n}");
            n += 1;
        }
        servers[i].dir = dir;
    }
}

/// How each server is named in the table: scoped servers carry their project, user
/// servers only when another user-level server has the same name.
fn assign_shown(servers: &mut [Server]) {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for server in servers.iter().filter(|s| s.origin.level == Level::User) {
        *counts.entry(server.name.clone()).or_default() += 1;
    }
    for server in servers {
        server.shown = match (&server.origin.scope, server.origin.level) {
            (Some(scope), Level::Local | Level::Project) => format!("{} ({scope})", server.name),
            _ if counts.get(&server.name).copied().unwrap_or(0) > 1 => {
                format!("{} ({})", server.name, server.origin.client)
            }
            _ => server.name.clone(),
        };
    }
}

/// Collapse entries with the same transport and target into one. The first entry that
/// is not project-level stands for the group, so a project file that repeats a user
/// server adds no trust. Returns the indices of the standing entries, in order.
fn group_servers(servers: &mut [Server]) -> Vec<usize> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut index = BTreeMap::new();
    for (i, server) in servers.iter().enumerate() {
        let group = *index.entry(server.key()).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[group].push(i);
    }
    let mut reps = Vec::new();
    for members in groups {
        let rep = members
            .iter()
            .copied()
            .find(|&i| servers[i].origin.level != Level::Project)
            .unwrap_or(members[0]);
        let mut places: Vec<String> = Vec::new();
        for &i in &members {
            let place = clean(&servers[i].origin.place());
            if !places.contains(&place) {
                places.push(place);
            }
        }
        servers[rep].label = format!("{}: {}", clean(&servers[rep].name), places.join(", "));
        servers[rep].places = places;
        reps.push(rep);
    }
    reps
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
    origin: &Origin,
    servers: &Value,
    disabled: &[String],
    found: &mut Vec<Server>,
    warnings: &mut Vec<String>,
) {
    let Value::Object(map) = servers else {
        warnings.push(format!(
            "{}: the server list is not an object",
            clean(&origin.file)
        ));
        return;
    };
    for (name, entry) in map {
        let skip = |why: &str| format!("{}: server `{}` {why}", clean(&origin.file), clean(name));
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
            origin: origin.clone(),
            name: name.clone(),
            transport,
            command: line,
            url,
            env: string_map(entry.get("env")),
            env_file: entry.get("envFile").is_some_and(|file| !file.is_null()),
            headers: string_map(entry.get("headers")),
            dir: String::new(),
            shown: String::new(),
            places: Vec::new(),
            label: String::new(),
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
    let project = source.origin.level == Level::Project;
    if let Some(bytes) = read_config(&source.path, project, &source.origin.file, warnings) {
        parse_source(source, &bytes, found, warnings);
    }
}

fn parse_source(
    source: &Source,
    bytes: &[u8],
    found: &mut Vec<Server>,
    warnings: &mut Vec<String>,
) {
    let label = clean(&source.origin.file);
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
        read_entries(&source.origin, list, &[], found, warnings);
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
            let origin = Origin {
                level: Level::Local,
                scope: Some(clean(&folder_label(path, &source.origin.home))),
                short: folder_short(&folder_label(path, &source.origin.home)),
                ..source.origin.clone()
            };
            read_entries(&origin, list, &disabled, found, warnings);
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

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `path` below `home`, as `~/rest`. Nothing outside the home directory is shown with its folders.
fn home_relative(path: &Path, home: &Path) -> Option<String> {
    if home.as_os_str().is_empty() {
        return None;
    }
    let rest = path
        .strip_prefix(home)
        .map(Path::to_path_buf)
        .or_else(|_| {
            canonical(path)
                .strip_prefix(canonical(home))
                .map(Path::to_path_buf)
        })
        .ok()?;
    let rest: Vec<_> = rest.iter().map(|part| part.to_string_lossy()).collect();
    Some(format!("~/{}", rest.join("/")))
}

/// The last folder of a project path, or `~` for the home directory itself (its
/// folder name would be the user name).
fn folder_label(path: &str, home: &Path) -> String {
    let path = path.trim_end_matches(['/', '\\']);
    if !home.as_os_str().is_empty() && canonical(Path::new(path)) == canonical(home) {
        return "~".into();
    }
    match path.rsplit(['/', '\\']).next() {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => "project".into(),
    }
}

/// A folder label as part of a directory name.
fn folder_short(label: &str) -> String {
    if label == "~" {
        "home".into()
    } else {
        label.into()
    }
}

fn sources(args: &ScanArgs) -> Result<Vec<Source>, String> {
    let home = args
        .home
        .clone()
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from)
        })
        .unwrap_or_default();
    let file_name = |path: &Path| {
        path.file_name().map_or_else(
            || "source".into(),
            |name| name.to_string_lossy().into_owned(),
        )
    };
    if !args.source.is_empty() {
        return Ok(args
            .source
            .iter()
            .map(|path| {
                let client = file_name(path);
                Source {
                    origin: Origin {
                        file: client.clone(),
                        short: client.clone(),
                        client,
                        level: Level::User,
                        scope: None,
                        home: home.clone(),
                    },
                    path: path.clone(),
                }
            })
            .collect());
    }
    if home.as_os_str().is_empty() {
        return Err("cannot find the home directory (set HOME)".into());
    }
    let user = |client: &str, path: PathBuf| Source {
        origin: Origin {
            client: client.into(),
            file: home_relative(&path, &home).unwrap_or_else(|| file_name(&path)),
            level: Level::User,
            scope: None,
            short: client.into(),
            home: home.clone(),
        },
        path,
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
    let user_files: BTreeSet<PathBuf> = list.iter().map(|s| canonical(&s.path)).collect();
    let folder = std::env::current_dir()
        .map(|cwd| folder_label(&cwd.to_string_lossy(), &home))
        .unwrap_or_else(|_| "project".into());
    for (client, kind, path) in [
        (".mcp.json", "mcp", ".mcp.json"),
        (".cursor/mcp.json", "cursor", ".cursor/mcp.json"),
        (".vscode/mcp.json", "vscode", ".vscode/mcp.json"),
    ] {
        let path = PathBuf::from(path);
        // The file may be a user-level one reached from the home directory: keep that entry.
        if user_files.contains(&canonical(&path)) {
            continue;
        }
        list.push(Source {
            origin: Origin {
                client: client.into(),
                file: format!("{folder}/{client}"),
                level: Level::Project,
                scope: Some(folder.clone()),
                short: format!("{}-{kind}", folder_short(&folder)),
                home: home.clone(),
            },
            path,
        });
    }
    Ok(list)
}

fn print_table(servers: &[Server]) {
    let headers = ["source", "level", "name", "transport", "target", "keys"];
    let mut rows: Vec<[String; 6]> = servers
        .iter()
        .map(|server| {
            [
                truncate_start(&clean(&server.origin.file), SOURCE_WIDTH),
                server.origin.level.name().into(),
                truncate(&clean(&server.shown), NAME_CELL_WIDTH),
                server.transport.name().into(),
                String::new(),
                server.keys().to_string(),
            ]
        })
        .collect();
    let width = |rows: &[[String; 6]], i: usize| {
        rows.iter()
            .map(|row| row[i].chars().count())
            .chain([headers[i].len()])
            .max()
            .unwrap_or(0)
    };
    let others: usize = [0, 1, 2, 3, 5].iter().map(|&i| width(&rows, i)).sum();
    let target_width = TABLE_WIDTH
        .saturating_sub(others + 10)
        .clamp(20, TARGET_WIDTH);
    for (row, server) in rows.iter_mut().zip(servers) {
        row[4] = server.display_target(target_width);
    }
    let widths: Vec<usize> = (0..6).map(|i| width(&rows, i)).collect();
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
                "source": clean(&server.origin.file),
                "level": server.origin.level.name(),
                "scope": server.origin.scope.as_deref().map(clean),
                "name": clean(&server.name),
                "transport": server.transport.name(),
                "target": server.display_target(TARGET_WIDTH),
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
    assign_shown(&mut servers);

    if !args.grade {
        match args.format {
            ScanFormat::Table => print_table(&servers),
            ScanFormat::Json => print_json(&servers)?,
        }
        return Ok(EXIT_OK);
    }

    let reps = group_servers(&mut servers);
    assign_dirs(&mut servers, &reps);
    let mut entries = Vec::new();
    let mut skipped_labels = BTreeMap::new();
    let mut places = BTreeMap::new();
    let mut jobs = Vec::new();
    let mut held_back = 0;
    for &i in &reps {
        let server = &servers[i];
        places.insert(server.dir.clone(), server.places.clone());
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
    for entry in &mut entries {
        let name = entry["name"].as_str().unwrap_or_default().to_string();
        if let Some(places) = places.get(&name) {
            entry["sources"] = json!(places);
        }
    }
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
            origin: Origin {
                client: "t".into(),
                file: "t".into(),
                level: Level::User,
                scope: None,
                short: "t".into(),
                home: PathBuf::from("/home/me"),
            },
            path: PathBuf::new(),
        };
        parse_source(&source, text.as_bytes(), &mut found, &mut warnings);
        (found, warnings)
    }

    #[test]
    fn slugs_are_lowercase_ids() {
        assert_eq!(slug("Claude Code (local app)"), "claude-code-local-app");
        assert_eq!(slug("///"), "x");
        assert!(slug(&"a".repeat(100)).len() <= SLUG_WIDTH);
    }

    #[test]
    fn long_commands_are_cut() {
        assert_eq!(truncate("short", 60), "short");
        let cut = truncate(&"x".repeat(100), 60);
        assert_eq!(cut.chars().count(), 60);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn duplicate_names_get_unique_directories() {
        let (mut servers, _) =
            read(r#"{"mcpServers":{"A b":{"command":"x"},"a-b":{"command":"y"}}}"#);
        assign_dirs(&mut servers, &[0, 1]);
        let dirs: Vec<_> = servers.iter().map(|s| s.dir.as_str()).collect();
        assert_eq!(dirs, ["a-b-t", "a-b-t-2"]);
    }

    #[test]
    fn paths_are_cut_from_the_front() {
        assert_eq!(truncate_start("~/a/mcp.json", 40), "~/a/mcp.json");
        let cut = truncate_start("~/Library/Application Support/Code/User/mcp.json", 20);
        assert_eq!(cut.chars().count(), 20);
        assert!(
            cut.starts_with('…') && cut.ends_with("User/mcp.json"),
            "{cut}"
        );
    }

    #[test]
    fn home_paths_become_tilde_and_folders_never_show_the_home() {
        let home = Path::new("/nonexistent-home/me");
        assert_eq!(
            home_relative(&home.join(".cursor/mcp.json"), home).as_deref(),
            Some("~/.cursor/mcp.json")
        );
        assert_eq!(home_relative(Path::new("/elsewhere/x.json"), home), None);
        assert_eq!(folder_label("/nonexistent-home/me", home), "~");
        assert_eq!(folder_label("/work/medusa/", home), "medusa");
        assert_eq!(folder_label("C:\\work\\app", home), "app");
    }

    #[test]
    fn same_targets_group_and_list_every_place() {
        let (mut servers, _) = read(
            r#"{"mcpServers":{"a":{"command":"x","args":["1"],"env":{"K":"v"}},
                "b":{"command":"x","args":["1"],"env":{"K":"v"}},
                "c":{"command":"x","args":["1"],"env":{"K":"w"}}}}"#,
        );
        let reps = group_servers(&mut servers);
        assert_eq!(reps, [0, 2]);
        assert_eq!(servers[0].label, "a: t");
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
