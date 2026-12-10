//! The `mcpgrader` command line tool.

mod batch;
mod card;
mod cli;
mod config;
mod progress;
mod render;
mod scan;
mod site;
mod tui;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::Context;
use clap::parser::ValueSource;
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use mcpgrader_checks::{
    Grade, HASH_INPUT, LOCKFILE_VERSION, Lockfile, SeverityOverrides, apply_overrides,
    is_known_rule, run_checks_locked, score_quality, tools_list_metrics,
};
use mcpgrader_core::{Snapshot, clean, excerpt, failed_list_method, redact_args, redact_url};
use mcpgrader_probe::{
    CallFixture, FailureKind, Phase, ProbeError, ProbeOptions, Progress, probe_http, probe_stdio,
};
use mcpgrader_report::Report;
use tracing::debug;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::prelude::*;
use url::Url;

use crate::config::{
    Config, ConfigArgs, ConfigSource, ConfigUse, merge_env, merge_headers, valid_user_agent,
};
use crate::progress::{Spinner, Status};

// Exit codes. When more than one could apply, the most serious wins:
// a failed probe (2) beats a grade below `--fail-under` (1), because a probe
// that failed means the report is incomplete (it is graded F), so a script
// should see "the server could not be probed" rather than "the grade was low".
// Interruption (130) and usage errors (3) happen before any grade exists.

/// Exit code for a successful run.
const EXIT_OK: u8 = 0;
/// Exit code when the grade is below `--fail-under`. Live runs use `EXIT_PROBE_FAILED` instead when probing hit errors
/// (`Snapshot::errors`: fatal or important failures such as a list that failed). Probe notes
/// (`Snapshot::notes`, e.g. a skipped second `tools/list` pass) never change the exit code.
const EXIT_BELOW_THRESHOLD: u8 = 1;
/// Exit code when the server could not be started, connected to or probed.
const EXIT_PROBE_FAILED: u8 = 2;
/// Exit code for usage errors and features that are not built yet.
const EXIT_USAGE: u8 = 3;
/// Exit code for unexpected failures such as an unwritable output file.
const EXIT_INTERNAL: u8 = 4;
/// Exit code after Ctrl-C or SIGTERM (128 + SIGINT), the shell convention.
const EXIT_INTERRUPTED: u8 = 130;

/// Test, lint and grade MCP servers.
#[derive(Debug, Parser)]
#[command(name = "mcpgrader", version)]
struct Cli {
    /// Log more detail to stderr (-v debug, -vv trace, -vvv also rmcp internals,
    /// which may print full server URLs including query strings).
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    verbose: u8,

    /// When to colour terminal output: auto (a TTY and NO_COLOR unset), always (even
    /// when piped, and over NO_COLOR) or never. Files are never coloured.
    #[arg(long, value_enum, default_value_t = ColorMode::Auto, global = true)]
    color: ColorMode,

    /// Open the interactive view: a collapsible report (also for `cli`), or a live list for
    /// `scan --grade` and `batch`. By default it opens when stdin and stdout are terminals, `CI` is unset, `TERM` is
    /// not `dumb`, `-v` is not given, and the report goes to the terminal (no other `--format`, no `--out`).
    /// Errors when there is no terminal.
    #[arg(long, global = true, conflicts_with = "no_interactive")]
    interactive: bool,

    /// Never open the interactive view: print the report.
    #[arg(long, global = true)]
    no_interactive: bool,

    /// Do not capture the mouse in the interactive view, so the terminal selects text as usual.
    /// The environment variable `MCPGRADER_NO_MOUSE` (anything but empty, 0, false, no or off) does
    /// the same.
    #[arg(long, global = true)]
    no_mouse: bool,

    /// Do not show the progress spinner on stderr. The environment variable
    /// `MCPGRADER_NO_PROGRESS` (anything but empty, 0, false, no or off) does the same. The spinner
    /// shows only when stderr is a terminal, `CI` is unset, `-v` is not given and the report goes to
    /// the terminal.
    #[arg(long, global = true)]
    no_progress: bool,

    #[command(flatten)]
    output: OutputArgs,

    #[command(flatten)]
    locked: LockedArgs,

    #[command(flatten)]
    config: ConfigArgs,

    /// Environment variable for the server (repeatable). The server otherwise
    /// only gets PATH and HOME. Not for HTTP targets.
    #[arg(long = "env", value_name = "KEY=VALUE", value_parser = parse_env)]
    env: Vec<(String, String)>,

    /// HTTP header for an HTTP target (repeatable), e.g. "Authorization: Bearer ${MCP_TOKEN}".
    /// `${VAR}` is replaced with the environment variable. The value is never printed.
    #[arg(long = "header", value_name = "NAME: VALUE")]
    header: Vec<String>,

    /// User-Agent for HTTP targets (default: mcpgrader/<version> (+https://github.com/mcpgrader/mcpgrader),
    /// or `user_agent` in mcpgrader.toml). A `--header 'User-Agent: ...'` wins over it. Not for commands.
    #[arg(long, value_name = "TEXT", global = true)]
    user_agent: Option<String>,

    /// Overall time limit for the probe, in seconds (default: 120, or `timeout` in mcpgrader.toml).
    #[arg(long, value_name = "SECS", value_parser = clap::value_parser!(u64).range(1..))]
    timeout: Option<u64>,

    /// Skip the raw JSON-RPC probes (a second short session that checks 2026-07-28 migration readiness).
    /// For a command (stdio) target the raw probes start the server a second time, so any
    /// startup side effects happen twice. `--no-raw` avoids that.
    #[arg(long)]
    no_raw: bool,

    /// Do not start package-manager commands (npx, uvx, pipx run, bunx, pnpm dlx, yarn dlx)
    /// once before measuring. By default they are started twice, a warm-up and then the
    /// measured start, so PERF001 leaves out download time but startup side effects happen
    /// twice. Commands with an `mcp-remote` argument and other commands are never warmed up.
    /// `lock` never warms up. The warm-up counts toward `--timeout`.
    #[arg(long)]
    no_warmup: bool,

    /// Let `[[probe.fixture]]` calls reach tools that may be destructive: `destructiveHint` is not
    /// `false` (the MCP default) and not `readOnlyHint: true`, or both hints are `true`.
    /// Annotations are claims by the server. Only with fixtures in --config.
    #[arg(long)]
    allow_destructive: bool,

    /// Let `[[probe.fixture]]` calls reach tools that are not `readOnlyHint: true` and not
    /// `idempotentHint: true` with `destructiveHint: false`, so calls may have side effects.
    /// Annotations are claims by the server. Only with fixtures in --config.
    #[arg(long)]
    allow_side_effects: bool,

    #[command(subcommand)]
    command: Option<Command>,

    /// URL of a Streamable HTTP server to grade (http:// or https://).
    #[arg(value_name = "URL", value_parser = parse_url, conflicts_with = "server")]
    url: Option<String>,

    /// Server command to grade, after `--`.
    #[arg(last = true, value_name = "COMMAND")]
    server: Vec<String>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Connect to a server and print what it advertises as JSON.
    Snapshot(SnapshotArgs),
    /// Grade a saved snapshot offline: no server, no network.
    Check(CheckArgs),
    /// Write mcpgrader.lock, pinning a hash of every tool, so later runs with `--locked` can spot changed tools.
    Lock(LockArgs),
    /// Grade many servers listed in a TOML file and write the results to a directory.
    Batch(batch::BatchArgs),
    /// List the MCP servers installed in your AI clients, and optionally grade them.
    Scan(scan::ScanArgs),
    /// Build a static leaderboard site from the results of `batch`.
    Site(site::SiteArgs),
    /// Grade a command-line tool A to F from its help and error behaviour (experimental).
    #[command(long_about = cli::LONG_ABOUT)]
    Cli(cli::CliArgs),
    /// Work with report cards written by `--card`.
    Card(card::CardArgs),
}

/// Probe time limit in seconds when neither a flag nor the config sets one.
const DEFAULT_TIMEOUT: u64 = 120;

/// Characters of one error line shown on the terminal or written to a file: the
/// message itself is short, this bounds whatever server text it carries.
const LINE_CHARS: usize = 400;

/// Characters of the raw error detail shown with `-v`.
const DETAIL_CHARS: usize = 1000;

/// Default lockfile location.
const DEFAULT_LOCKFILE: &str = "mcpgrader.lock";

/// Compare the tools with a lockfile. Shared by grading and `check`.
#[derive(Debug, clap::Args)]
struct LockedArgs {
    /// Compare the tools with the lockfile and report changes as SEC008 errors.
    #[arg(long, conflicts_with = "no_locked")]
    locked: bool,

    /// Do not compare with a lockfile, even when mcpgrader.toml sets `lock.locked = true`.
    #[arg(long)]
    no_locked: bool,

    /// Lockfile to compare with (default: mcpgrader.lock). Only with `--locked`.
    #[arg(long, value_name = "FILE")]
    lockfile: Option<PathBuf>,
}

/// How a report is printed and which rules run. Shared by grading and `check`.
#[derive(Debug, clap::Args)]
struct OutputArgs {
    /// Report format.
    #[arg(long, value_enum, default_value_t = Format::Terminal)]
    format: Format,

    /// Write the report to this file instead of stdout.
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,

    /// Repo-relative file that SARIF results point at. Without it: the first of
    /// mcpgrader.toml, mcpgrader.lock and README.md that exists in the current
    /// directory, else mcpgrader.toml.
    #[arg(long, value_name = "PATH")]
    sarif_file: Option<String>,

    /// Also write a report to a file, as FORMAT=PATH (repeatable), e.g.
    /// `--report markdown=report.md --report sarif=results.sarif`. Written in
    /// addition to the normal output, even when the grade is below `--fail-under`.
    #[arg(long = "report", value_name = "FORMAT=PATH", value_parser = parse_report)]
    report: Vec<(Format, PathBuf)>,

    #[command(flatten)]
    card: card::CardFlags,

    /// Rule id to skip, e.g. QUAL011 (repeatable).
    #[arg(long = "disable", value_name = "ID")]
    disable: Vec<String>,

    /// Exit with code 1 if the grade is below this letter (A, B, C, D or F).
    #[arg(long, value_name = "GRADE")]
    fail_under: Option<Grade>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ColorMode {
    Auto,
    Always,
    Never,
}

impl ColorMode {
    fn choice(self) -> anstream::ColorChoice {
        match self {
            Self::Auto => anstream::ColorChoice::Auto,
            Self::Always => anstream::ColorChoice::Always,
            Self::Never => anstream::ColorChoice::Never,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Terminal,
    Json,
    Markdown,
    Sarif,
    Junit,
}

#[derive(Debug, clap::Args)]
struct CheckArgs {
    /// Snapshot JSON file, as written by `mcpgrader snapshot` or `mcpgrader cli snapshot`.
    #[arg(long, value_name = "FILE")]
    snapshot: PathBuf,

    #[command(flatten)]
    output: OutputArgs,

    #[command(flatten)]
    locked: LockedArgs,

    #[command(flatten)]
    config: ConfigArgs,
}

#[derive(Debug, clap::Args)]
struct LockArgs {
    /// Lockfile to write.
    #[arg(long, value_name = "FILE", default_value = DEFAULT_LOCKFILE)]
    lockfile: PathBuf,

    /// Write the lockfile from a saved snapshot instead of probing a server.
    #[arg(long, value_name = "FILE", conflicts_with_all = ["env", "header", "timeout"])]
    snapshot: Option<PathBuf>,

    /// Environment variable for the server (repeatable). The server otherwise
    /// only gets PATH and HOME. Not for HTTP targets.
    #[arg(long = "env", value_name = "KEY=VALUE", value_parser = parse_env)]
    env: Vec<(String, String)>,

    /// HTTP header for an HTTP target (repeatable), e.g. "Authorization: Bearer ${MCP_TOKEN}".
    /// `${VAR}` is replaced with the environment variable. The value is never printed.
    #[arg(long = "header", value_name = "NAME: VALUE")]
    header: Vec<String>,

    /// Overall time limit for the probe, in seconds.
    #[arg(long, value_name = "SECS", default_value_t = 120, value_parser = clap::value_parser!(u64).range(1..))]
    timeout: u64,

    /// Also send the raw JSON-RPC probes. Off by default: the lockfile does not use them.
    /// For a command (stdio) target they start the server a second time, so any startup
    /// side effects happen twice.
    #[arg(long)]
    raw: bool,

    /// URL of a Streamable HTTP server (http:// or https://).
    #[arg(value_name = "URL", value_parser = parse_url, conflicts_with_all = ["snapshot", "target"])]
    url: Option<String>,

    /// Server command and arguments, after `--`.
    #[arg(
        last = true,
        required_unless_present_any = ["snapshot", "url"],
        conflicts_with = "snapshot",
        value_name = "COMMAND"
    )]
    target: Vec<String>,
}

#[derive(Debug, clap::Args)]
struct SnapshotArgs {
    /// Environment variable for the server (repeatable). The server otherwise
    /// only gets PATH and HOME. Not for HTTP targets.
    #[arg(long = "env", value_name = "KEY=VALUE", value_parser = parse_env)]
    env: Vec<(String, String)>,

    /// HTTP header for an HTTP target (repeatable), e.g. "Authorization: Bearer ${MCP_TOKEN}".
    /// `${VAR}` is replaced with the environment variable. The value is never printed.
    #[arg(long = "header", value_name = "NAME: VALUE")]
    header: Vec<String>,

    /// Overall time limit for the probe, in seconds.
    #[arg(long, value_name = "SECS", default_value_t = 120, value_parser = clap::value_parser!(u64).range(1..))]
    timeout: u64,

    /// Skip the raw JSON-RPC probes (a second short session that checks 2026-07-28 migration readiness).
    /// For a command (stdio) target the raw probes start the server a second time, so any
    /// startup side effects happen twice. `--no-raw` avoids that.
    #[arg(long)]
    no_raw: bool,

    /// Do not start package-manager commands (npx, uvx, pipx run, bunx, pnpm dlx, yarn dlx)
    /// once before measuring. By default they are started twice, a warm-up and then the
    /// measured start, so PERF001 leaves out download time but startup side effects happen
    /// twice. Commands with an `mcp-remote` argument and other commands are never warmed up.
    /// `lock` never warms up. The warm-up counts toward `--timeout`.
    #[arg(long)]
    no_warmup: bool,

    /// Write the snapshot to this file instead of stdout.
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,

    /// Server command and arguments (after `--`), or an http(s) URL.
    #[arg(required = true, value_name = "COMMAND")]
    target: Vec<String>,
}

/// Accept only http(s) URLs. The message does not repeat the value: a URL can carry a token.
fn parse_url(raw: &str) -> Result<String, String> {
    if is_http_url(raw) {
        Ok(raw.to_string())
    } else {
        Err("expected an http:// or https:// URL".to_string())
    }
}

/// Userinfo is rejected here rather than in `parse_url`, because clap echoes a rejected value.
fn reject_userinfo(raw: &str) -> Result<(), String> {
    match Url::parse(raw) {
        Ok(url) if !url.username().is_empty() || url.password().is_some() => Err(
            "credentials in the URL are not supported; pass them with --header (e.g. --header \"Authorization: Basic ${MCP_BASIC}\")"
                .to_string(),
        ),
        _ => Ok(()),
    }
}

/// Parse `--report FORMAT=PATH`.
fn parse_report(raw: &str) -> Result<(Format, PathBuf), String> {
    let (format, path) = raw
        .split_once('=')
        .filter(|(_, path)| !path.is_empty())
        .ok_or("expected FORMAT=PATH, e.g. markdown=report.md")?;
    let format = Format::from_str(format, true).map_err(|_| {
        format!("unknown report format `{format}` (terminal, json, markdown, sarif or junit)")
    })?;
    Ok((format, PathBuf::from(path)))
}

fn parse_env(raw: &str) -> Result<(String, String), String> {
    match raw.split_once('=') {
        Some((key, value)) if !key.is_empty() => Ok((key.to_string(), value.to_string())),
        _ => Err("expected KEY=VALUE".to_string()),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = match parse_cli() {
        Ok(cli) => cli,
        Err(error) => {
            // clap would exit with 2 on usage errors, but 2 means "probe failed" here.
            let code = if error.use_stderr() {
                EXIT_USAGE
            } else {
                EXIT_OK
            };
            let _ = error.print();
            return ExitCode::from(code);
        }
    };
    init_tracing(cli.verbose);

    match run(cli).await {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            // `{:#}` prints the whole anyhow context chain on one line.
            eprintln!("error: {error:#}");
            ExitCode::from(EXIT_INTERNAL)
        }
    }
}

/// Flags that only mean something for grading live (`mcpgrader -- <cmd>`). Each
/// subcommand takes its own copy after its name, so one given before the
/// subcommand would be silently ignored. These are clap argument ids.
const TOP_LEVEL_ONLY_FLAGS: &[&str] = &[
    "format",
    "out",
    "report",
    "card",
    "card_theme",
    "disable",
    "fail_under",
    "env",
    "header",
    "timeout",
    "locked",
    "lockfile",
    "config",
    "no_config",
];

/// Parse the command line, rejecting flags that were given before a subcommand
/// and would be ignored there.
fn parse_cli() -> Result<Cli, clap::Error> {
    // Go through `ArgMatches` (instead of `Cli::try_parse`) to ask whether a
    // flag was typed or only has its default value.
    let matches = Cli::command().try_get_matches()?;
    let cli = Cli::from_arg_matches(&matches)?;
    if let Some(command) = &cli.command {
        let name = match command {
            Command::Snapshot(_) => "snapshot",
            Command::Check(_) => "check",
            Command::Lock(_) => "lock",
            Command::Batch(_) => "batch",
            Command::Scan(_) => "scan",
            Command::Site(_) => "site",
            Command::Cli(_) => "cli",
            Command::Card(_) => "card",
        };
        for flag in TOP_LEVEL_ONLY_FLAGS {
            if matches.value_source(flag) == Some(ValueSource::CommandLine) {
                return Err(Cli::command().error(
                    clap::error::ErrorKind::ArgumentConflict,
                    format!(
                        "`--{}` before `{name}` would be ignored; put it after `{name}`",
                        flag.replace('_', "-")
                    ),
                ));
            }
        }
    }
    Ok(cli)
}

fn init_tracing(verbose: u8) {
    let level = match verbose {
        0 => LevelFilter::WARN,
        1 => LevelFilter::DEBUG,
        _ => LevelFilter::TRACE,
    };
    // rmcp logs transport errors with the full URL, query included, which we cannot
    // scrub. It stays silent unless `-vvv`, an explicit "show me everything" level.
    let rmcp = if verbose >= 3 {
        LevelFilter::DEBUG
    } else {
        LevelFilter::OFF
    };
    let filter = Targets::new().with_default(level).with_target("rmcp", rmcp);
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(false)
                .with_filter(filter),
        )
        .init();
}

/// Run the chosen command and return its exit code.
async fn run(cli: Cli) -> anyhow::Result<u8> {
    let mode = tui::Mode::from_flags(cli.interactive, cli.no_interactive);
    tui::set_mouse(tui::mouse_enabled(
        cli.no_mouse,
        std::env::var("MCPGRADER_NO_MOUSE").ok().as_deref(),
    ));
    progress::set_allowed(progress::allowed(
        cli.no_progress,
        std::env::var("MCPGRADER_NO_PROGRESS").ok().as_deref(),
    ));
    let live_list = |mode| match tui::decide(mode, &tui::Env::current(), true, cli.verbose > 0) {
        Ok(interactive) => Ok(interactive),
        Err(message) => {
            eprintln!("error: {message}");
            Err(EXIT_USAGE)
        }
    };
    if let Some(user_agent) = &cli.user_agent
        && !valid_user_agent(user_agent)
    {
        eprintln!(
            "error: --user-agent must be a non-empty single-line text (ASCII, no control characters)"
        );
        return Ok(EXIT_USAGE);
    }
    if cli.user_agent.is_some()
        && matches!(
            cli.command,
            Some(Command::Check(_) | Command::Site(_) | Command::Card(_))
        )
    {
        eprintln!("error: --user-agent does not apply to this command: nothing is probed");
        return Ok(EXIT_USAGE);
    }
    if cli.user_agent.is_some() && matches!(cli.command, Some(Command::Cli(_))) {
        eprintln!("error: --user-agent does not apply to `cli`: it is for HTTP targets");
        return Ok(EXIT_USAGE);
    }
    match cli.command {
        Some(Command::Snapshot(_) | Command::Lock(_) | Command::Site(_) | Command::Card(_))
            if cli.interactive =>
        {
            eprintln!("error: --interactive does not apply to this command");
            Ok(EXIT_USAGE)
        }
        Some(Command::Snapshot(args)) => snapshot(args, cli.user_agent, cli.verbose > 0).await,
        Some(Command::Check(args)) => check(args, cli.verbose > 0, cli.color, mode),
        Some(Command::Lock(args)) => lock(args, cli.user_agent, cli.verbose > 0).await,
        Some(Command::Batch(args)) => match live_list(mode) {
            Ok(interactive) => batch::run(args, cli.user_agent, cli.verbose > 0, interactive).await,
            Err(code) => Ok(code),
        },
        Some(Command::Scan(args)) => match live_list(mode) {
            Ok(interactive) => scan::run(args, cli.user_agent, cli.verbose > 0, interactive).await,
            Err(code) => Ok(code),
        },
        Some(Command::Site(args)) => site::run(args),
        Some(Command::Cli(args)) => cli::run(args, cli.color, mode, cli.verbose > 0).await,
        Some(Command::Card(args)) => card::run(args),
        None => grade_top(cli, mode).await,
    }
}

/// `mcpgrader [URL | -- <cmd>]`: grade the target from the command line, or the
/// `[server]` of mcpgrader.toml when there is none. A target on the command line
/// replaces `[server]` completely.
async fn grade_top(cli: Cli, mode: tui::Mode) -> anyhow::Result<u8> {
    let config = match Config::load(&cli.config) {
        Ok(config) => config,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    let cli_target = match cli.url {
        Some(url) => Some(ProbeTarget::Http(url)),
        None if !cli.server.is_empty() => Some(ProbeTarget::from_args(cli.server)),
        None => None,
    };
    let raw = !cli.no_raw;
    let warmup = !cli.no_warmup;
    // Fixtures come only from the `[server]` of a config file named with --config,
    // never from a flag and never against a target from the command line.
    let fixtures = match config
        .as_ref()
        .map(|config| config.fixtures_for_probe(cli_target.is_some()))
        .transpose()
    {
        Ok(fixtures) => fixtures.unwrap_or_default(),
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    let calls = CallPolicy {
        fixtures,
        allow_destructive: cli.allow_destructive,
        allow_side_effects: cli.allow_side_effects,
    };
    let request = match (cli_target, config.as_ref().and_then(|c| c.server.as_ref())) {
        (Some(target), _) => ProbeRequest {
            target,
            env: cli.env,
            headers: cli.header,
            user_agent: cli.user_agent,
            timeout: cli.timeout.unwrap_or(DEFAULT_TIMEOUT),
            raw,
            warmup,
            calls,
        },
        (None, Some(spec)) => {
            if let Some(config) = config
                .as_ref()
                .filter(|config| config.source == ConfigSource::Implicit)
            {
                let what = match spec.target() {
                    ProbeTarget::Stdio(command) => clean(&redact_args(&command).join(" ")),
                    ProbeTarget::Http(url) => loggable_url(&url),
                };
                eprintln!("mcpgrader: grading the server from {}: {what}", config.path);
            }
            ProbeRequest {
                target: spec.target(),
                env: merge_env(spec.env_pairs(), cli.env),
                headers: merge_headers(spec.header_lines(), cli.header),
                user_agent: cli.user_agent.or(spec.user_agent.clone()),
                timeout: cli.timeout.or(spec.timeout).unwrap_or(DEFAULT_TIMEOUT),
                raw,
                warmup,
                calls,
            }
        }
        (None, None) => {
            eprintln!(
                "usage: mcpgrader [OPTIONS] <URL> | -- <command> [args...] (see --help), or set [server] in mcpgrader.toml"
            );
            return Ok(EXIT_USAGE);
        }
    };
    let (mut output, mut locked) = (cli.output, cli.locked);
    let mut overrides = SeverityOverrides::new();
    let mut config_use = None;
    if let Some(config) = &config {
        config_use = Some(config.usage(output.fail_under));
        config.apply(&mut output, &mut locked);
        overrides.clone_from(&config.severity);
    }
    grade_live(
        request,
        output,
        locked,
        overrides,
        config_use,
        cli.verbose > 0,
        Display {
            color: cli.color,
            mode,
        },
    )
    .await
}

/// Reject `--disable` ids that are not real rules, so a typo does not silently do nothing.
fn validate_disabled(disabled: &[String]) -> Result<(), String> {
    match disabled.iter().find(|id| !is_known_rule(id)) {
        Some(id) => Err(format!("unknown rule id `{id}` for --disable")),
        None => Ok(()),
    }
}

/// Run the checks over `snapshot` and build the report. With a lockfile, tools
/// that differ from it are reported as SEC008 errors. Severity overrides apply to
/// the findings before they are scored.
fn grade(
    snapshot: &Snapshot,
    disabled: &[String],
    lockfile: Option<&Lockfile>,
    overrides: &SeverityOverrides,
    config: Option<ConfigUse>,
) -> Report {
    let findings = apply_overrides(run_checks_locked(snapshot, disabled, lockfile), overrides);
    let quality = score_quality(snapshot, &findings);
    let report = Report::new(snapshot, findings, quality, disabled)
        .with_severity_overrides(overrides.clone());
    match config {
        Some(config) => report.with_config(config.file, config.fail_under),
        None => report,
    }
}

/// Reject flag combinations that cannot work: `--locked` with SEC008 disabled
/// would compare nothing and still look like a locked run.
fn validate_locked(disabled: &[String], locked: &LockedArgs) -> Result<(), String> {
    let sec008_disabled = disabled.iter().any(|id| id.eq_ignore_ascii_case("SEC008"));
    if locked.locked && sec008_disabled {
        return Err(
            "--locked and --disable SEC008 contradict each other: SEC008 is the check that compares the tools with the lockfile. Drop one of them".to_string(),
        );
    }
    Ok(())
}

/// Read the lockfile named by `--locked`/`--lockfile`, or `None` without `--locked`.
/// The error is a message for the user; callers exit with the usage code.
fn load_lockfile(args: &LockedArgs) -> Result<Option<Lockfile>, String> {
    if !args.locked {
        if args.lockfile.is_some() {
            return Err(
                "--lockfile only applies with --locked (or the lock command): without --locked no lockfile is read, so the flag would be ignored".to_string(),
            );
        }
        return Ok(None);
    }
    let path = args
        .lockfile
        .as_deref()
        .unwrap_or(Path::new(DEFAULT_LOCKFILE));
    let text = std::fs::read_to_string(path).map_err(|error| {
        format!(
            "--locked needs a lockfile but cannot read {}: {error} (create one with `mcpgrader lock`)",
            path.display()
        )
    })?;
    // Look at the version and hash input before deserializing: a lockfile from
    // another version may have a different shape, and should say so instead of
    // failing with a confusing parse error.
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("{} is not a valid lockfile: {error}", path.display()))?;
    match value
        .get("lockfileVersion")
        .and_then(serde_json::Value::as_u64)
    {
        Some(version) if version == u64::from(LOCKFILE_VERSION) => {}
        Some(version) => {
            return Err(format!(
                "{} has lockfile version {version}, but this mcpgrader reads version {LOCKFILE_VERSION}. Regenerate it with `mcpgrader lock`",
                path.display()
            ));
        }
        None => {
            return Err(format!(
                "{} is not a valid lockfile: missing `lockfileVersion`",
                path.display()
            ));
        }
    }
    if value.get("hashInput").and_then(serde_json::Value::as_str) != Some(HASH_INPUT) {
        return Err(format!(
            "{} was hashed differently from what this mcpgrader expects (hashInput {HASH_INPUT}). Regenerate it with `mcpgrader lock`",
            path.display()
        ));
    }
    let lockfile: Lockfile = serde_json::from_value(value)
        .map_err(|error| format!("{} is not a valid lockfile: {error}", path.display()))?;
    Ok(Some(lockfile))
}

/// Check, before probing, that a lockfile can be written to `path`: it must not
/// be a directory, and its directory must exist.
fn check_lockfile_target(path: &Path) -> Result<(), String> {
    if path.is_dir() {
        return Err(format!(
            "{} is a directory: pass a file path to --lockfile",
            path.display()
        ));
    }
    let dir = lockfile_dir(path);
    if !dir.is_dir() {
        return Err(format!(
            "cannot write {}: directory {} does not exist",
            path.display(),
            dir.display()
        ));
    }
    Ok(())
}

/// The directory a file will be created in (`.` for a bare file name).
fn lockfile_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// Write `text` to `path` by writing a temporary file in the same directory and
/// renaming it, so a crash never leaves a half-written lockfile.
fn write_atomically(path: &Path, text: &str) -> anyhow::Result<()> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = lockfile_dir(path).join(format!(".{name}.tmp-{}", std::process::id()));
    std::fs::write(&temp, text).with_context(|| format!("writing {}", temp.display()))?;
    if let Err(error) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(error).with_context(|| format!("replacing {}", path.display()));
    }
    Ok(())
}

/// Largest snapshot file `load_snapshot` reads. A real snapshot is well under a few MiB.
const MAX_SNAPSHOT_BYTES: u64 = 64 * 1024 * 1024;

/// Read a snapshot file. The error is a message for the user, shown with exit code 3.
fn load_snapshot(path: &Path) -> Result<Snapshot, String> {
    load_snapshot_capped(path, MAX_SNAPSHOT_BYTES)
}

/// Read a snapshot file of at most `limit` bytes, checking its size before reading it.
fn load_snapshot_capped(path: &Path, limit: u64) -> Result<Snapshot, String> {
    parse_snapshot_text(&read_snapshot_text(path, limit)?, path)
}

/// The text of a snapshot file of at most `limit` bytes, size-checked before it is read.
fn read_snapshot_text(path: &Path, limit: u64) -> Result<String, String> {
    use std::io::Read;
    let too_big = || {
        let size = if limit.is_multiple_of(1024 * 1024) {
            format!("{} MiB", limit / (1024 * 1024))
        } else {
            format!("{limit} bytes")
        };
        format!(
            "{} is larger than {size}, too big to be a snapshot",
            clean(&path.display().to_string())
        )
    };
    let unreadable = |error: std::io::Error| {
        format!(
            "cannot read {}: {}",
            clean(&path.display().to_string()),
            excerpt(&error.to_string(), LINE_CHARS)
        )
    };
    let file = std::fs::File::open(path).map_err(unreadable)?;
    if file.metadata().map_err(unreadable)?.len() > limit {
        return Err(too_big());
    }
    // The file may grow after the size check, so the read is capped too.
    let mut text = String::new();
    file.take(limit + 1)
        .read_to_string(&mut text)
        .map_err(unreadable)?;
    if text.len() as u64 > limit {
        return Err(too_big());
    }
    Ok(text)
}

fn parse_snapshot_text(text: &str, path: &Path) -> Result<Snapshot, String> {
    serde_json::from_str(text).map_err(|error| {
        format!(
            "{} is not a valid snapshot: {}",
            clean(&path.display().to_string()),
            mcpgrader_core::json_error_text(&error)
        )
    })
}

/// Files SARIF results point at when `--sarif-file` is not given, in order of preference.
const SARIF_FILE_CANDIDATES: [&str; 3] = ["mcpgrader.toml", "mcpgrader.lock", "README.md"];

/// The file SARIF results point at: `--sarif-file`, else the first candidate that
/// exists in the current directory, else the first candidate. Checks stay pure, so
/// the filesystem is looked at here.
fn sarif_file(output: &OutputArgs) -> String {
    if let Some(file) = &output.sarif_file {
        return file.clone();
    }
    SARIF_FILE_CANDIDATES
        .into_iter()
        .find(|name| Path::new(name).is_file())
        .unwrap_or(SARIF_FILE_CANDIDATES[0])
        .to_string()
}

/// Render the report in `format`.
fn render_report(
    report: &Report,
    format: Format,
    output: &OutputArgs,
    verbose: bool,
) -> anyhow::Result<String> {
    Ok(match format {
        Format::Json => report.to_json().context("serializing report")?,
        Format::Markdown => report.to_markdown(),
        Format::Sarif => report
            .to_sarif(&sarif_file(output))
            .context("serializing report")?,
        Format::Junit => report.to_junit(),
        Format::Terminal => render::terminal(
            report,
            verbose,
            batch::utf8_locale(|key| std::env::var(key).ok()),
        ),
    })
}

/// Create the missing parent directories of an output file.
fn create_parent_dirs(path: &Path) -> anyhow::Result<()> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display())),
        _ => Ok(()),
    }
}

/// Write `text` to `path`. A file never gets colour codes.
fn write_report_file(path: &Path, text: &str) -> anyhow::Result<()> {
    let plain = anstream::adapter::strip_str(text).to_string();
    create_parent_dirs(path)?;
    std::fs::write(path, plain).with_context(|| format!("writing {}", path.display()))
}

/// Write the `--report` files, then the report to `--out` or stdout in the chosen format.
fn emit(
    report: &Report,
    snapshot: &Snapshot,
    output: &OutputArgs,
    verbose: bool,
    color: ColorMode,
    interactive: bool,
) -> anyhow::Result<()> {
    for (format, path) in &output.report {
        let text = render_report(report, *format, output, verbose)?;
        write_report_file(path, &text)?;
        confirm_written(path, report);
    }
    if interactive {
        // The normal report is printed below, once the view is closed.
        let utf8 = batch::utf8_locale(|key| std::env::var(key).ok());
        if let Err(error) = tui::view_report(report, snapshot, output.card.theme(), utf8) {
            eprintln!("warning: interactive view failed: {error}");
        }
    }
    let text = render_report(report, output.format, output, verbose)?;
    match &output.out {
        Some(path) => {
            write_report_file(path, &text)?;
            confirm_written(path, report);
        }
        None => {
            // With `auto`, colour is stripped unless stdout is a TTY and NO_COLOR is unset.
            let mut stdout = anstream::AutoStream::new(std::io::stdout(), color.choice());
            // Ignore errors such as a closed pipe (`mcpgrader ... | head`).
            let _ = write!(stdout, "{text}");
            let _ = stdout.flush();
        }
    }
    Ok(())
}

/// The separator for status lines: `·`, or `|` when the locale is not UTF-8.
fn separator() -> &'static str {
    if batch::utf8_locale(|key| std::env::var(key).ok()) {
        "·"
    } else {
        "|"
    }
}

/// One stderr line per file written, so a run with `--out` or `--report` is not silent.
fn confirm_written(path: &Path, report: &Report) {
    eprintln!(
        "wrote {} {} grade {} ({})",
        clean(&path.display().to_string()),
        separator(),
        report.grade,
        report.score
    );
}

/// Print why the probe failed and return the matching exit code.
fn report_probe_failure(error: &ProbeError, verbose: bool) -> u8 {
    if matches!(error, ProbeError::Interrupted) {
        eprintln!("interrupted");
        return EXIT_INTERRUPTED;
    }
    // Messages can embed text the server sent, so they are cleaned, kept to one
    // line and cut short like everything else.
    eprintln!("error: {}", excerpt(&error.to_string(), LINE_CHARS));
    if verbose && let Some(detail) = error.detail() {
        eprintln!("detail: {}", excerpt(&detail, DETAIL_CHARS));
    }
    if matches!(error, ProbeError::InvalidHeader(_) | ProbeError::InvalidUrl) {
        return EXIT_USAGE;
    }
    EXIT_PROBE_FAILED
}

/// What to probe.
enum ProbeTarget {
    Stdio(Vec<String>),
    Http(String),
}

impl ProbeTarget {
    /// A single http(s) argument is a URL; anything else is a command line.
    fn from_args(args: Vec<String>) -> Self {
        match args.as_slice() {
            [only] if is_http_url(only) => Self::Http(only.clone()),
            _ => Self::Stdio(args),
        }
    }
}

/// Everything needed to probe one server, as typed on the command line.
struct ProbeRequest {
    target: ProbeTarget,
    env: Vec<(String, String)>,
    /// Raw `--header` values, still holding `${VAR}` placeholders.
    headers: Vec<String>,
    /// `--user-agent`, else the config's. HTTP targets only; a `User-Agent` header wins over it.
    user_agent: Option<String>,
    timeout: u64,
    raw: bool,
    warmup: bool,
    calls: CallPolicy,
}

/// The opt-in tool calls of a run: fixtures from `--config` and the flags that widen what may be called.
#[derive(Default)]
struct CallPolicy {
    fixtures: Vec<CallFixture>,
    allow_destructive: bool,
    allow_side_effects: bool,
}

/// Why a probe did not produce a snapshot.
enum ProbeFailure {
    /// The request itself is unusable, e.g. a header that does not parse.
    Usage(String),
    Probe(ProbeError),
}

impl ProbeFailure {
    /// The message for the user. Server text is cleaned.
    fn message(&self) -> String {
        match self {
            Self::Usage(message) => message.clone(),
            Self::Probe(error) => excerpt(&error.to_string(), LINE_CHARS),
        }
    }

    /// The class of failure, for the `kind` field of JSON output.
    fn kind(&self) -> Option<FailureKind> {
        match self {
            Self::Usage(_) => None,
            Self::Probe(error) => error.kind(),
        }
    }

    /// The raw cause, cleaned and cut short, which only `-v` shows.
    fn detail(&self) -> Option<String> {
        match self {
            Self::Usage(_) => None,
            Self::Probe(error) => error.detail().map(|detail| excerpt(&detail, DETAIL_CHARS)),
        }
    }
}

/// Probe the server. On failure the message is already printed and the exit code is returned.
/// A spinner is reported to and, on failure, cleared before the message is printed.
async fn probe(
    request: ProbeRequest,
    verbose: bool,
    spinner: &mut Option<Spinner>,
) -> Result<Snapshot, u8> {
    let progress = spinner.as_ref().map(Spinner::progress);
    let probed = try_probe_with(request, progress).await;
    probed.map_err(|failure| {
        spinner.take();
        match failure {
            ProbeFailure::Usage(message) => {
                eprintln!("error: {message}");
                EXIT_USAGE
            }
            ProbeFailure::Probe(error) => report_probe_failure(&error, verbose),
        }
    })
}

/// Probe the server and say why on failure, without printing anything.
async fn try_probe(request: ProbeRequest) -> Result<Snapshot, ProbeFailure> {
    try_probe_with(request, None).await
}

async fn try_probe_with(
    request: ProbeRequest,
    progress: Option<Progress>,
) -> Result<Snapshot, ProbeFailure> {
    let ProbeRequest {
        target,
        env,
        headers,
        user_agent,
        timeout,
        raw,
        warmup,
        calls,
    } = request;
    let usage = ProbeFailure::Usage;
    let total_timeout = Duration::from_secs(timeout);

    let result = match target {
        ProbeTarget::Stdio(command) => {
            if !headers.is_empty() {
                return Err(usage(
                    "--header only applies to HTTP targets (an http:// or https:// URL)".into(),
                ));
            }
            if user_agent.is_some() {
                return Err(usage(
                    "--user-agent only applies to HTTP targets (an http:// or https:// URL)".into(),
                ));
            }
            let opts = ProbeOptions {
                env,
                total_timeout,
                raw,
                warmup,
                fixtures: calls.fixtures,
                allow_destructive: calls.allow_destructive,
                allow_side_effects: calls.allow_side_effects,
                progress,
                ..ProbeOptions::default()
            };
            debug!(command = ?redact_args(&command), "probing");
            probe_stdio(command, opts).await
        }
        ProbeTarget::Http(url) => {
            if !env.is_empty() {
                return Err(usage(
                    "--env only applies to commands: an HTTP target has no process to pass variables to".into(),
                ));
            }
            reject_userinfo(&url).map_err(usage)?;
            let headers = resolve_headers(&headers).map_err(usage)?;
            let opts = ProbeOptions {
                headers,
                user_agent,
                total_timeout,
                raw,
                warmup,
                fixtures: calls.fixtures,
                allow_destructive: calls.allow_destructive,
                allow_side_effects: calls.allow_side_effects,
                progress,
                ..ProbeOptions::default()
            };
            debug!(url = %loggable_url(&url), ?opts, "probing");
            probe_http(&url, opts).await
        }
    };
    result.map_err(ProbeFailure::Probe)
}

/// The URL with its query redacted and fragment dropped, either of which may carry a token.
fn loggable_url(url: &str) -> String {
    Url::parse(url).map_or_else(|_| "<invalid url>".to_string(), |url| redact_url(&url))
}

/// Turn each `Name: Value` into a pair and fill in `${VAR}` placeholders from the
/// environment. Errors name the header or variable, never a value.
fn resolve_headers(raw: &[String]) -> Result<Vec<(String, String)>, String> {
    raw.iter()
        .map(|header| {
            let (name, value) = header
                .split_once(':')
                .map(|(name, value)| (name.trim(), value.trim_start()))
                .filter(|(name, _)| !name.is_empty())
                .ok_or("--header must look like \"Name: Value\"")?;
            let value = interpolate_env(value, |var| std::env::var(var).ok())
                .map_err(|error| format!("--header `{name}`: {error}"))?;
            Ok((name.to_string(), value))
        })
        .collect()
}

/// Replace every `${VAR}` in `text` with `lookup(VAR)`.
fn interpolate_env(text: &str, lookup: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after
            .find('}')
            .ok_or("unterminated `${` (write `}` after the variable name)")?;
        let var = &after[..end];
        if var.is_empty() || !var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err("`${...}` must hold an environment variable name".to_string());
        }
        let value =
            lookup(var).ok_or_else(|| format!("environment variable `{var}` is not set"))?;
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// How a report is shown: its colour, and whether it opens in the interactive view.
struct Display {
    color: ColorMode,
    mode: tui::Mode,
}

/// `mcpgrader -- <cmd>`: probe the server, run the checks and print the report.
async fn grade_live(
    request: ProbeRequest,
    output: OutputArgs,
    locked: LockedArgs,
    overrides: SeverityOverrides,
    config_use: Option<ConfigUse>,
    verbose: bool,
    display: Display,
) -> anyhow::Result<u8> {
    let Display { color, mode } = display;
    if let Err(message) = validate_disabled(&output.disable) {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    if let Err(message) = card::prepare(&output.card) {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    let interactive = match decide_interactive(mode, &output, verbose) {
        Ok(interactive) => interactive,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    if let Err(message) = card::check_theme(&output.card, interactive) {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    if let Err(message) = validate_locked(&output.disable, &locked) {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    // Read the lockfile before probing so a missing one fails fast.
    let lockfile = match load_lockfile(&locked) {
        Ok(lockfile) => lockfile,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    let mut spinner = progress::start(
        progress::terminal_report(&output),
        verbose,
        !request.calls.fixtures.is_empty(),
        color,
        "",
        match request.target {
            ProbeTarget::Http(_) => Phase::Connecting,
            ProbeTarget::Stdio(_) => Phase::Starting,
        },
    );
    let snapshot = match probe(request, verbose, &mut spinner).await {
        Ok(snapshot) => snapshot,
        Err(code) => return Ok(code),
    };

    if let Some(spinner) = &mut spinner {
        spinner.exit_on_ctrl_c();
        // Tokenizing is the slow part of grading, and the result is remembered for `grade`.
        spinner.set(Status::CountingTokens);
        tools_list_metrics(&snapshot);
        spinner.set(Status::Grading);
    }
    let report = grade(
        &snapshot,
        &output.disable,
        lockfile.as_ref(),
        &overrides,
        config_use,
    );
    drop(spinner);
    emit(&report, &snapshot, &output, verbose, color, interactive)?;
    card::write_server(&output.card, &report, &snapshot)?;
    // A list that failed means the report is incomplete (and graded F), so say
    // so in the exit code too, after printing it. Notes do not count.
    if !snapshot.errors.is_empty() {
        return Ok(EXIT_PROBE_FAILED);
    }
    Ok(exit_for_grade(&report, output.fail_under))
}

/// `mcpgrader check --snapshot <file>`: grade a saved snapshot. A `"kind": "cli"` snapshot is
/// graded with the CLI rules, like `mcpgrader cli`.
fn check(args: CheckArgs, verbose: bool, color: ColorMode, mode: tui::Mode) -> anyhow::Result<u8> {
    let text = if cli::oversize_cli(&args.snapshot) {
        eprintln!("error: {}", cli::oversize_message(&args.snapshot));
        return Ok(EXIT_USAGE);
    } else {
        read_snapshot_text(&args.snapshot, MAX_SNAPSHOT_BYTES)
    };
    if let Ok(text) = &text
        && cli::is_cli_snapshot(text)
    {
        let (locked, config) = (&args.locked, &args.config);
        if locked.locked
            || locked.no_locked
            || locked.lockfile.is_some()
            || config.config.is_some()
            || config.no_config
        {
            eprintln!(
                "error: --locked, --no-locked, --lockfile, --config and --no-config do not apply to a CLI snapshot"
            );
            return Ok(EXIT_USAGE);
        }
        return cli::check(text, &args.snapshot, args.output, color, mode, verbose);
    }
    let config = match Config::load(&args.config) {
        Ok(config) => config,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    let (mut output, mut locked) = (args.output, args.locked);
    let mut overrides = SeverityOverrides::new();
    let mut config_use = None;
    if let Some(config) = &config {
        config_use = Some(config.usage(output.fail_under));
        config.apply(&mut output, &mut locked);
        overrides.clone_from(&config.severity);
    }
    if let Err(message) = validate_disabled(&output.disable) {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    if let Err(message) = card::prepare(&output.card) {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    let interactive = match decide_interactive(mode, &output, verbose) {
        Ok(interactive) => interactive,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    if let Err(message) = card::check_theme(&output.card, interactive) {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    if let Err(message) = validate_locked(&output.disable, &locked) {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    let lockfile = match load_lockfile(&locked) {
        Ok(lockfile) => lockfile,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    let snapshot = match text.and_then(|text| parse_snapshot_text(&text, &args.snapshot)) {
        Ok(snapshot) => snapshot,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    let report = grade(
        &snapshot,
        &output.disable,
        lockfile.as_ref(),
        &overrides,
        config_use,
    );
    emit(&report, &snapshot, &output, verbose, color, interactive)?;
    card::write_server(&output.card, &report, &snapshot)?;
    Ok(exit_for_grade(&report, output.fail_under))
}

/// Whether the single-server report opens in the interactive view.
fn decide_interactive(mode: tui::Mode, output: &OutputArgs, verbose: bool) -> Result<bool, String> {
    let plain_output = output.format == Format::Terminal && output.out.is_none();
    tui::decide(mode, &tui::Env::current(), plain_output, verbose)
}

/// Exit code after printing: 1 when the grade is below `--fail-under`, else 0.
fn exit_for_grade(report: &Report, fail_under: Option<Grade>) -> u8 {
    match fail_under {
        Some(threshold) if report.grade.is_below(threshold) => EXIT_BELOW_THRESHOLD,
        _ => EXIT_OK,
    }
}

/// `mcpgrader lock`: pin the tools of a live server (or a saved snapshot) in a lockfile.
async fn lock(args: LockArgs, user_agent: Option<String>, verbose: bool) -> anyhow::Result<u8> {
    // Fail before probing if the lockfile could not be written anyway.
    if let Err(message) = check_lockfile_target(&args.lockfile) {
        eprintln!("error: {message}");
        return Ok(EXIT_USAGE);
    }
    if args.snapshot.is_some() && user_agent.is_some() {
        eprintln!("error: --user-agent does not apply to --snapshot: nothing is probed");
        return Ok(EXIT_USAGE);
    }
    let snapshot = match &args.snapshot {
        Some(path) => match load_snapshot(path) {
            Ok(snapshot) => snapshot,
            Err(message) => {
                eprintln!("error: {message}");
                return Ok(EXIT_USAGE);
            }
        },
        None => {
            let target = match args.url {
                Some(url) => ProbeTarget::Http(url),
                None => ProbeTarget::from_args(args.target),
            };
            let request = ProbeRequest {
                target,
                env: args.env,
                headers: args.header,
                user_agent,
                timeout: args.timeout,
                raw: args.raw,
                warmup: false,
                calls: CallPolicy::default(),
            };
            match probe(request, verbose, &mut None).await {
                Ok(snapshot) => snapshot,
                Err(code) => return Ok(code),
            }
        }
    };

    // A lockfile built from a partial tool list would flag every missing tool later.
    if let Some(error) = snapshot
        .errors
        .iter()
        .find(|error| failed_list_method(error) == Some("tools/list"))
    {
        eprintln!(
            "error: not writing a lockfile: {}",
            excerpt(error, LINE_CHARS)
        );
        return Ok(EXIT_PROBE_FAILED);
    }

    let lockfile = Lockfile::from_snapshot(&snapshot);
    let json = lockfile.to_json().context("serializing lockfile")?;
    write_atomically(&args.lockfile, &json)?;
    println!(
        "wrote {} ({})",
        args.lockfile.display(),
        mcpgrader_report::tools_noun(lockfile.tools.len())
    );
    Ok(EXIT_OK)
}

async fn snapshot(
    args: SnapshotArgs,
    user_agent: Option<String>,
    verbose: bool,
) -> anyhow::Result<u8> {
    let request = ProbeRequest {
        target: ProbeTarget::from_args(args.target),
        env: args.env,
        headers: args.header,
        user_agent,
        timeout: args.timeout,
        raw: !args.no_raw,
        warmup: !args.no_warmup,
        calls: CallPolicy::default(),
    };
    let snapshot = match probe(request, verbose, &mut None).await {
        Ok(snapshot) => snapshot,
        Err(code) => return Ok(code),
    };

    let json = serde_json::to_string_pretty(&snapshot).context("serializing snapshot")?;
    match args.out {
        // `with_context` adds a message to the error; `?` then returns it.
        Some(path) => {
            create_parent_dirs(&path)?;
            std::fs::write(&path, format!("{json}\n"))
                .with_context(|| format!("writing {}", path.display()))?;
            eprintln!(
                "wrote {} {} {}",
                clean(&path.display().to_string()),
                separator(),
                mcpgrader_report::tools_noun(snapshot.tools.len())
            );
        }
        None => println!("{json}"),
    }
    Ok(EXIT_OK)
}

fn is_http_url(target: &str) -> bool {
    target.starts_with("http://") || target.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sarif_file_flag_wins_and_the_default_is_a_candidate() {
        let mut output = OutputArgs {
            format: Format::Sarif,
            out: None,
            report: Vec::new(),
            card: card::CardFlags::default(),
            sarif_file: Some("docs/x.md".to_string()),
            disable: Vec::new(),
            fail_under: None,
        };
        assert_eq!(sarif_file(&output), "docs/x.md");
        output.sarif_file = None;
        assert!(SARIF_FILE_CANDIDATES.contains(&sarif_file(&output).as_str()));
    }

    #[test]
    fn parses_report_specs() {
        assert_eq!(
            parse_report("markdown=a/b.md"),
            Ok((Format::Markdown, PathBuf::from("a/b.md")))
        );
        assert_eq!(
            parse_report("sarif=x=y"),
            Ok((Format::Sarif, PathBuf::from("x=y")))
        );
        assert!(parse_report("markdown").is_err());
        assert!(parse_report("markdown=").is_err());
        assert!(parse_report("html=a.html").is_err());
    }

    #[test]
    fn parses_env_pairs() {
        assert_eq!(parse_env("A=b=c"), Ok(("A".into(), "b=c".into())));
        assert_eq!(parse_env("A="), Ok(("A".into(), String::new())));
        assert!(parse_env("A").is_err());
        assert!(parse_env("=x").is_err());
    }

    #[test]
    fn detects_http_urls() {
        assert!(is_http_url("https://example.com/mcp"));
        assert!(is_http_url("http://localhost:3000"));
        assert!(!is_http_url("node"));
    }

    #[test]
    fn interpolates_env_placeholders() {
        let lookup = |var: &str| (var == "TOKEN").then(|| "abc".to_string());
        assert_eq!(
            interpolate_env("Bearer ${TOKEN}!", lookup),
            Ok("Bearer abc!".to_string())
        );
        assert_eq!(
            interpolate_env("plain $ text", lookup),
            Ok("plain $ text".into())
        );
        let missing = interpolate_env("${NOPE}", lookup).unwrap_err();
        assert!(missing.contains("NOPE"));
        assert!(interpolate_env("${TOKEN", lookup).is_err());
        assert!(interpolate_env("${}", lookup).is_err());
        assert!(interpolate_env("${A B}", lookup).is_err());
    }

    #[test]
    fn header_errors_do_not_echo_the_value() {
        let error = resolve_headers(&["no-colon-secret-value".to_string()]).unwrap_err();
        assert!(!error.contains("secret"));
        let ok = resolve_headers(&["X-Key:  literal".to_string()]).unwrap();
        assert_eq!(ok, vec![("X-Key".to_string(), "literal".to_string())]);
        assert!(resolve_headers(&[": v".to_string()]).is_err());
    }

    #[test]
    fn a_lone_url_argument_is_an_http_target() {
        assert!(matches!(
            ProbeTarget::from_args(vec!["https://example.com/mcp".into()]),
            ProbeTarget::Http(_)
        ));
        assert!(matches!(
            ProbeTarget::from_args(vec!["node".into(), "https://x".into()]),
            ProbeTarget::Stdio(_)
        ));
        assert_eq!(
            loggable_url("https://h/p?token=1#f"),
            "https://h/p?<redacted>"
        );
        assert_eq!(loggable_url("https://h/p#f"), "https://h/p");
    }

    #[test]
    fn a_snapshot_over_the_limit_is_refused_before_it_is_parsed() {
        let dir = std::env::temp_dir().join(format!("mcpgrader-cap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("snapshot.json");
        std::fs::write(&path, format!("{{\"pad\": \"{}\"}}", "x".repeat(200))).unwrap();
        let error = load_snapshot_capped(&path, 100).unwrap_err();
        assert!(
            error.ends_with("is larger than 100 bytes, too big to be a snapshot"),
            "{error}"
        );
        // Under the limit the file is read and parsed (and found not to be a snapshot).
        let error = load_snapshot_capped(&path, 10_000).unwrap_err();
        assert!(error.contains("is not a valid snapshot"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unknown_disabled_rules() {
        assert!(validate_disabled(&["qual001".into(), "SPEC005".into()]).is_ok());
        assert!(validate_disabled(&["NOPE".into()]).is_err());
    }

    #[test]
    fn fail_under_compares_grades() {
        let snapshot: Snapshot =
            serde_json::from_str(include_str!("../../../fixtures/snapshots/malicious.json"))
                .unwrap();
        let report = grade(&snapshot, &[], None, &SeverityOverrides::new(), None);
        assert_eq!(exit_for_grade(&report, None), EXIT_OK);
        assert_eq!(exit_for_grade(&report, Some(report.grade)), EXIT_OK);
        assert_eq!(
            exit_for_grade(&report, Some(Grade::A)),
            EXIT_BELOW_THRESHOLD
        );
    }

    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
