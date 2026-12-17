//! Probes a command-line tool and records a [`CliSnapshot`].
//!
//! The probe only runs parser-level invocations: the help forms, a version form, one unknown
//! flag, and, for a tool that lists subcommands, no arguments at all. It never runs a
//! subcommand other than to ask for its help. Every run has stdin closed, a scrubbed
//! environment and a throwaway home and working directory, its own process group (unix),
//! capped output and a timeout. `keep_home` (`--keep-home`) gives the tool the real home and
//! XDG directories instead, for a tool that needs its own config, plugins or login; the temp
//! directory and the working directory stay throwaway.
//!
//! This is not a sandbox: a tool that ignores `--help` and acts anyway still acts. Run
//! untrusted tools in a container without network access.

mod derive;
mod help;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use mcpgrader_core::{
    CLI_SNAPSHOT_VERSION, CliSnapshot, CommandProbe, CommandRoute, Confidence, Entry, Invocation,
    MAX_STREAM_BYTES, ParsedHelp, SNAPSHOT_BUDGET_BYTES, clean, cut_text, excerpt, redact_args,
    strip_ansi, version_like,
};
use process_wrap::std::CommandWrap;

use crate::progress::{Phase, Progress};

use derive::derive;
pub use derive::rebuild_cli_snapshot;
pub use help::{parse_help, valid_name};

/// Bytes kept of each of stdout and stderr per run.
const OUTPUT_CAP: usize = MAX_STREAM_BYTES;
/// A run is not started with less overall time than this left.
const MIN_RUN: Duration = Duration::from_millis(100);
/// Characters of the tool's own output quoted in the root help failure hint.
const HINT_EXCERPT_CHARS: usize = 160;
/// How often a running child is checked.
const POLL: Duration = Duration::from_millis(10);
/// The flag used to see how a tool treats an option it does not know.
pub const UNKNOWN_FLAG: &str = "--mcpgrader-probe-unknown-flag";
/// Names never crawled, however they are listed.
const NEVER_PROBED: &[&str] = &["help", "completion", "completions", "__complete"];
/// A command whose name contains one of these may do something. Its help is only read
/// through the parent's `help` command, never by running it.
const RISKY_WORDS: &[&str] = &[
    "delete",
    "remove",
    "rm",
    "destroy",
    "drop",
    "purge",
    "reset",
    "prune",
    "kill",
    "uninstall",
    "install",
    "upgrade",
    "update",
    "login",
    "logout",
    "auth",
    "init",
    "apply",
    "deploy",
    "publish",
    "push",
    "send",
    "exec",
    "run",
    "start",
    "stop",
    "restart",
];

/// Whether a command name is on the risky list (case-insensitive, whole name).
///
/// A name counts when it equals a risky word or contains one as a `-`/`_`/`.`/`:` separated
/// part, so `rm` and `git-push` count but `format` (which contains `rm`) does not.
pub fn is_risky(name: &str) -> bool {
    name.to_ascii_lowercase()
        .split(['-', '_', '.', ':'])
        .any(|part| RISKY_WORDS.contains(&part))
}

#[derive(Debug, Clone)]
pub struct CliProbeOptions {
    /// Deepest command path probed. The root is 0.
    pub max_depth: usize,
    /// Most commands probed, the root included.
    pub max_commands: usize,
    /// Limit for one run.
    pub invocation_timeout: Duration,
    /// Limit for the whole probe. Commands left when it passes are skipped.
    pub total_timeout: Duration,
    /// Extra environment variables, added after the scrubbed ones.
    pub env: Vec<(String, String)>,
    /// Run with the real home and XDG directories instead of throwaway ones. The tool can then
    /// read and change the user's home directory.
    pub keep_home: bool,
    /// Set from another thread to stop the probe, e.g. on Ctrl-C.
    pub cancel: Option<Arc<AtomicBool>>,
    /// Told which command is being probed. `None` (the default) reports nothing.
    pub progress: Option<Progress>,
}

impl Default for CliProbeOptions {
    fn default() -> Self {
        Self {
            max_depth: 2,
            max_commands: 50,
            invocation_timeout: Duration::from_secs(5),
            total_timeout: Duration::from_secs(120),
            env: Vec::new(),
            keep_home: false,
            cancel: None,
            progress: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CliProbeError {
    #[error("no command given")]
    Empty,
    #[error("cannot start `{command}`: {source}")]
    NotStarted {
        command: String,
        source: std::io::Error,
    },
    #[error("cannot create a temporary directory: {0}")]
    TempDir(std::io::Error),
    #[error("interrupted")]
    Interrupted,
}

/// A fresh directory under the system temp dir, removed when dropped.
struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn create() -> std::io::Result<Self> {
        // The counter keeps probes started in the same process (and the same clock tick) apart.
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "mcpgrader-cli-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.join("cwd"))?;
        Ok(Self { root })
    }

    fn cwd(&self) -> PathBuf {
        self.root.join("cwd")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The environment every run gets: only what the spec lists, then the user's variables.
///
/// `parent` reads the parent process's environment. With `keep_home` the tool gets the real
/// home and the real XDG directories (an XDG variable the parent lacks stays unset, so the
/// tool falls back to its defaults under the home); the temp directory is still `home`.
fn scrubbed_env(
    home: &Path,
    keep_home: bool,
    extra: &[(String, String)],
    parent: &dyn Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = Vec::new();
    let from_parent: &[&str] = if cfg!(windows) {
        &[
            "PATH",
            "SystemRoot",
            "PATHEXT",
            "windir",
            "COMSPEC",
            "LANG",
            "LC_ALL",
        ]
    } else {
        &["PATH", "LANG", "LC_ALL"]
    };
    for key in from_parent {
        if let Some(value) = parent(key) {
            env.push(((*key).to_string(), value.to_string_lossy().into_owned()));
        }
    }
    let home_text = home.to_string_lossy().into_owned();
    let real = |key: &str| parent(key).map(|value| value.to_string_lossy().into_owned());
    for key in ["HOME", "USERPROFILE"] {
        let value = if keep_home {
            real(key).unwrap_or_else(|| home_text.clone())
        } else {
            home_text.clone()
        };
        env.push((key.to_string(), value));
    }
    for key in [
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
    ] {
        if !keep_home {
            env.push((key.to_string(), home_text.clone()));
        } else if let Some(value) = real(key) {
            env.push((key.to_string(), value));
        }
    }
    env.push(("TMPDIR".to_string(), home_text));
    // Toolchain managers (rustup, pyenv, asdf, mise, nvm, volta) install shims that find their
    // toolchains through these variables or through the real home directory. Without them a
    // shim such as rustup's `cargo` fails before the CLI's own parser runs, so pass them on,
    // and point rustup at its default directories when they exist and are not set.
    for key in [
        "RUSTUP_HOME",
        "CARGO_HOME",
        "RUSTUP_TOOLCHAIN",
        "PYENV_ROOT",
        "ASDF_DATA_DIR",
        "MISE_DATA_DIR",
        "NVM_DIR",
        "VOLTA_HOME",
    ] {
        if let Some(value) = parent(key) {
            env.push((key.to_string(), value.to_string_lossy().into_owned()));
        }
    }
    if let Some(real_home) = parent(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        let real_home = std::path::PathBuf::from(real_home);
        for (key, dir) in [("RUSTUP_HOME", ".rustup"), ("CARGO_HOME", ".cargo")] {
            let path = real_home.join(dir);
            if parent(key).is_none() && path.is_dir() {
                env.push((key.to_string(), path.to_string_lossy().into_owned()));
            }
        }
    }
    let fixed: &[(&str, &str)] = &[
        ("NO_COLOR", "1"),
        ("TERM", "dumb"),
        ("PAGER", "cat"),
        ("MANPAGER", "cat"),
        ("GIT_PAGER", "cat"),
        ("DO_NOT_TRACK", "1"),
        ("NO_UPDATE_NOTIFIER", "1"),
        ("HOMEBREW_NO_AUTO_UPDATE", "1"),
        ("COLUMNS", "100"),
    ];
    for (key, value) in fixed {
        env.push(((*key).to_string(), (*value).to_string()));
    }
    if cfg!(unix) {
        env.push(("BROWSER".to_string(), "true".to_string()));
    }
    env.extend(extra.iter().cloned());
    env
}

/// Longest a package manager's warm-up run may take: enough to download and install a package.
/// It still counts inside the overall time limit.
const WARM_UP_TIMEOUT: Duration = Duration::from_secs(60);

/// The probe note for a package-manager command that was warmed up.
fn warm_up_note(command: &[String]) -> String {
    format!(
        "`{}` runs through a package manager that may download the tool first, so `--help` was run once before grading to fill its cache. That run is not graded or timed",
        display_name(command)
    )
}

const KEEP_HOME_NOTE: &str = "ran with the real HOME (--keep-home): the tool could read and change your home directory, so this grade is not isolated";

/// The note for a root help that never worked in the throwaway home: what the tool printed,
/// if anything, and the way out.
fn no_help_hint(attempts: &[Invocation]) -> String {
    let printed = attempts
        .iter()
        .find(|run| run.has_output())
        .map(|run| {
            let text = if run.stderr.trim().is_empty() {
                &run.stdout
            } else {
                &run.stderr
            };
            excerpt(&strip_ansi(text), HINT_EXCERPT_CHARS)
        })
        .filter(|text| !text.is_empty());
    // The advice goes first: notes are cut to a byte limit, so only the quote may be lost.
    let printed = printed.map_or_else(String::new, |text| format!(" The tool printed: \"{text}\""));
    format!(
        "no help form worked with a throwaway HOME. If it needs its own config, plugins or login, try --keep-home (the tool then sees your real home directory).{printed}"
    )
}

/// What a reader thread has collected so far: the kept bytes and whether the cap cut them.
type Collected = Arc<Mutex<(Vec<u8>, bool)>>;

/// How long to wait for the readers after the process group is killed. A descendant that left
/// the group (setsid) can hold the pipes open, and must not stall the probe.
const READER_GRACE: Duration = Duration::from_secs(1);

/// Read `source` to its end into `collected`, keeping the first [`OUTPUT_CAP`] bytes. The rest is
/// read and dropped so the child never blocks on a full pipe. `done` is sent at the end.
fn spawn_reader(source: Option<impl Read + Send + 'static>) -> (Collected, mpsc::Receiver<()>) {
    let collected: Collected = Arc::default();
    let (done, finished) = mpsc::channel();
    let target = Arc::clone(&collected);
    thread::spawn(move || {
        if let Some(mut source) = source {
            let mut buffer = [0u8; 8192];
            loop {
                match source.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let Ok(mut guard) = target.lock() else { break };
                        let room = OUTPUT_CAP.saturating_sub(guard.0.len());
                        if n > room {
                            guard.1 = true;
                        }
                        guard.0.extend_from_slice(&buffer[..n.min(room)]);
                    }
                }
            }
        }
        let _ = done.send(());
    });
    (collected, finished)
}

fn take_collected(collected: &Collected) -> (Vec<u8>, bool) {
    collected
        .lock()
        .map(|mut guard| (std::mem::take(&mut guard.0), guard.1))
        .unwrap_or_default()
}

#[cfg(unix)]
fn signal_of(status: std::process::ExitStatus) -> Option<i32> {
    std::os::unix::process::ExitStatusExt::signal(&status)
}

#[cfg(not(unix))]
fn signal_of(_status: std::process::ExitStatus) -> Option<i32> {
    None
}

/// Runs invocations of one command in one sandbox.
struct Runner {
    program: String,
    prefix: Vec<String>,
    env: Vec<(String, String)>,
    cwd: PathBuf,
    cancel: Option<Arc<AtomicBool>>,
}

impl Runner {
    fn cancelled(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }

    /// Run the command with `args` after its prefix. `Err` only when it cannot be started.
    fn run(&self, args: &[String], timeout: Duration) -> std::io::Result<Invocation> {
        let mut command = Command::new(&self.program);
        command
            .args(&self.prefix)
            .args(args)
            .env_clear()
            .envs(self.env.iter().map(|(key, value)| (key, value)))
            .current_dir(&self.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut wrapped = CommandWrap::from(command);
        #[cfg(unix)]
        wrapped.wrap(process_wrap::std::ProcessGroup::leader());
        let started = Instant::now();
        let mut child = wrapped.spawn()?;
        let stdout = child.stdout().take();
        let stderr = child.stderr().take();
        let (out_buffer, out_done) = spawn_reader(stdout);
        let (err_buffer, err_done) = spawn_reader(stderr);

        let deadline = started + timeout;
        let mut timed_out = false;
        let mut interrupted = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {}
                Err(_) => break None,
            }
            if self.cancelled() {
                interrupted = true;
                break None;
            }
            if Instant::now() >= deadline {
                timed_out = true;
                break None;
            }
            thread::sleep(POLL);
        };
        // Every exit path kills the whole group, so nothing the tool started outlives the run.
        let _ = child.start_kill();
        let _ = child.wait();
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let grace = Instant::now() + READER_GRACE;
        for done in [&out_done, &err_done] {
            let _ = done.recv_timeout(grace.saturating_duration_since(Instant::now()));
        }
        let (stdout, mut stdout_truncated) = take_collected(&out_buffer);
        let (stderr, mut stderr_truncated) = take_collected(&err_buffer);
        // Invalid bytes become three-byte replacement characters, so cut again.
        let mut stdout = String::from_utf8_lossy(&stdout).into_owned();
        let mut stderr = String::from_utf8_lossy(&stderr).into_owned();
        stdout_truncated |= cut_text(&mut stdout, OUTPUT_CAP);
        stderr_truncated |= cut_text(&mut stderr, OUTPUT_CAP);
        if interrupted {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "interrupted",
            ));
        }
        Ok(Invocation {
            args: args.to_vec(),
            exit_code: status.and_then(|status| status.code()),
            signal: status.and_then(signal_of),
            stdout,
            stderr,
            duration_ms,
            timed_out,
            stdout_truncated,
            stderr_truncated,
            cut_by_budget: false,
        })
    }
}

/// The invocation recorded when a later run cannot be started (the first one is an error).
fn failed_to_start(args: &[String]) -> Invocation {
    Invocation {
        args: args.to_vec(),
        ..Invocation::default()
    }
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

/// Whether the help text mentions `-V` as a flag.
fn mentions_flag(text: &str, flag: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .any(|word| word == flag)
}

/// An argument as it is shown: as typed, except that an absolute path is shown relative to the
/// current directory when it is under it, else by its file name. Resolved paths stay out of reports.
fn display_arg(arg: &str) -> String {
    let path = Path::new(arg);
    if !path.is_absolute() {
        return arg.to_string();
    }
    if let Ok(cwd) = std::env::current_dir()
        && let Ok(relative) = path.strip_prefix(&cwd)
        && !relative.as_os_str().is_empty()
        && relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return relative.to_string_lossy().into_owned();
    }
    path.file_name().map_or_else(
        || arg.to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The command as shown in reports, with secret-looking arguments redacted.
fn display_command(command: &[String]) -> Vec<String> {
    let shown: Vec<String> = command.iter().map(|arg| display_arg(arg)).collect();
    redact_args(&shown)
}

/// The name shown for a command: the base name of the program, then its prefix arguments.
fn display_name(command: &[String]) -> String {
    let program = command.first().map(String::as_str).unwrap_or_default();
    let base = Path::new(program).file_name().map_or_else(
        || program.to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let mut parts = vec![base];
    parts.extend(command.iter().skip(1).map(|arg| display_arg(arg)));
    clean(&redact_args(&parts).join(" "))
}

/// A program that is a relative path must still be found once the working directory changes.
fn resolve_program(program: &str) -> String {
    let has_separator = program.contains('/') || (cfg!(windows) && program.contains('\\'));
    if has_separator
        && !Path::new(program).is_absolute()
        && let Ok(cwd) = std::env::current_dir()
    {
        return cwd.join(program).to_string_lossy().into_owned();
    }
    program.to_string()
}

struct Probe<'a> {
    runner: &'a Runner,
    opts: &'a CliProbeOptions,
    started: Instant,
    snapshot: CliSnapshot,
    first_run: bool,
}

impl Probe<'_> {
    fn remaining(&self) -> Duration {
        self.opts
            .total_timeout
            .saturating_sub(self.started.elapsed())
    }

    /// Mark a run that the overall time limit stopped, so the tool is not blamed for it.
    fn cut_by_budget(&mut self, mut invocation: Invocation) -> Invocation {
        invocation.cut_by_budget = true;
        if !self.snapshot.truncated {
            self.snapshot.notes.push(
                "the overall time limit passed: the runs it stopped are not held against the tool"
                    .to_string(),
            );
        }
        self.snapshot.truncated = true;
        invocation
    }

    fn out_of_time(&self) -> bool {
        self.remaining().is_zero()
    }

    /// Run `--help` once, unmeasured, so a package manager (`npx`, `uvx`, ...) downloads and
    /// installs the tool before any graded run. It gets `WARM_UP_TIMEOUT` instead of the
    /// per-run limit, within the overall limit, and its result is thrown away. A command that
    /// cannot start fails here as it would on the first graded run.
    fn warm_up(&mut self) -> Result<(), CliProbeError> {
        if self.runner.cancelled() {
            return Err(CliProbeError::Interrupted);
        }
        let timeout = WARM_UP_TIMEOUT.min(self.remaining());
        if timeout < MIN_RUN {
            return Ok(());
        }
        match self.runner.run(&strings(&["--help"]), timeout) {
            Ok(_) => {
                self.first_run = false;
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                Err(CliProbeError::Interrupted)
            }
            Err(error) => Err(CliProbeError::NotStarted {
                command: display_arg(&self.runner.program),
                source: error,
            }),
        }
    }

    /// Run one invocation within the per-run and overall limits.
    fn run(&mut self, args: &[String]) -> Result<Invocation, CliProbeError> {
        if self.runner.cancelled() {
            return Err(CliProbeError::Interrupted);
        }
        let budget = self.remaining();
        if budget < MIN_RUN {
            return Ok(self.cut_by_budget(Invocation {
                args: args.to_vec(),
                ..Invocation::default()
            }));
        }
        let budget_binds = budget < self.opts.invocation_timeout;
        let timeout = self.opts.invocation_timeout.min(budget);
        match self.runner.run(args, timeout) {
            Ok(mut invocation) => {
                self.first_run = false;
                if invocation.timed_out && budget_binds {
                    invocation.timed_out = false;
                    invocation = self.cut_by_budget(invocation);
                }
                Ok(invocation)
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                Err(CliProbeError::Interrupted)
            }
            Err(error) if self.first_run => Err(CliProbeError::NotStarted {
                // The command as the user typed it, never the resolved absolute path.
                command: display_arg(&self.runner.program),
                source: error,
            }),
            Err(error) => {
                self.snapshot.errors.push(format!(
                    "could not start the command for `{}`: {error}",
                    args.join(" ")
                ));
                Ok(failed_to_start(args))
            }
        }
    }

    /// Try each form in turn until one works. Every attempt is kept.
    fn first_working(
        &mut self,
        forms: &[Vec<String>],
        works: impl Fn(&Invocation) -> bool,
    ) -> Result<Vec<Invocation>, CliProbeError> {
        let mut attempts = Vec::new();
        for form in forms {
            if !attempts.is_empty() && self.out_of_time() {
                break;
            }
            let invocation = self.run(form)?;
            let done = works(&invocation);
            attempts.push(invocation);
            if done {
                break;
            }
        }
        Ok(attempts)
    }
}

/// Parse the run a command's help is read from.
fn parse_invocations(invocations: &[Invocation]) -> ParsedHelp {
    let probe = CommandProbe {
        invocations: invocations.to_vec(),
        ..CommandProbe::default()
    };
    probe
        .help()
        .map_or_else(ParsedHelp::default, |run| parse_help(run.help_text()))
}

fn has_help_command(parsed: &ParsedHelp) -> bool {
    parsed.commands.iter().any(|entry| entry.name == "help")
}

/// The root help forms, tried in this order.
const HELP_FORMS: [&str; 3] = ["--help", "-h", "help"];

/// A command whose last argument is a help form is graded without it: the probe adds the
/// help forms itself, and `tool --help --help` would clash. Returns the base command and,
/// when one was taken off, the probe note that says so.
fn trim_trailing_help(mut command: Vec<String>) -> (Vec<String>, Option<String>) {
    let ends_in_help = command.len() > 1
        && command
            .last()
            .is_some_and(|last| HELP_FORMS.contains(&last.as_str()));
    if !ends_in_help {
        return (command, None);
    }
    let form = command.pop().unwrap_or_default();
    let note = format!(
        "the command ended with `{form}`, a help form the probe adds itself, so it was graded as `{}`",
        display_command(&command).join(" ")
    );
    (command, Some(note))
}

/// Grade-ready snapshot of the command-line tool `command`. A trailing help form is taken
/// off first (see `trim_trailing_help`), so every run uses the base command.
pub fn probe_cli(
    command: Vec<String>,
    opts: &CliProbeOptions,
) -> Result<CliSnapshot, CliProbeError> {
    let (command, trimmed_note) = trim_trailing_help(command);
    let Some(program) = command.first() else {
        return Err(CliProbeError::Empty);
    };
    Progress::report(&opts.progress, Phase::CliCommand { index: 1, total: 1 });
    let sandbox = Sandbox::create().map_err(CliProbeError::TempDir)?;
    let runner = Runner {
        program: resolve_program(program),
        prefix: command[1..].to_vec(),
        env: scrubbed_env(&sandbox.root, opts.keep_home, &opts.env, &|key| {
            std::env::var_os(key)
        }),
        cwd: sandbox.cwd(),
        cancel: opts.cancel.clone(),
    };
    let mut probe = Probe {
        runner: &runner,
        opts,
        started: Instant::now(),
        snapshot: CliSnapshot {
            mcpgrader_version: env!("CARGO_PKG_VERSION").to_string(),
            kind: "cli".to_string(),
            snapshot_version: CLI_SNAPSHOT_VERSION.to_string(),
            command: display_command(&command),
            name: display_name(&command),
            ..CliSnapshot::default()
        },
        first_run: true,
    };
    probe.snapshot.notes.extend(trimmed_note);
    if opts.keep_home {
        probe.snapshot.keep_home = true;
        probe.snapshot.notes.push(KEEP_HOME_NOTE.to_string());
    }

    // 0. A package manager may download the tool on its first run: warm it up, unmeasured.
    if crate::stdio::is_package_runner(&command) {
        probe.warm_up()?;
        probe.snapshot.notes.push(warm_up_note(&command));
    }

    // 1. Root help: `--help`, then `-h`, then `help`, until one works.
    let help_forms = HELP_FORMS.map(|form| strings(&[form]));
    let attempts = probe.first_working(&help_forms, Invocation::worked)?;
    let root_parsed = parse_invocations(&attempts);
    let help_text: String = attempts
        .iter()
        .find(|run| run.worked())
        .or_else(|| attempts.iter().find(|run| run.has_output()))
        .map(|run| strip_ansi(run.help_text()))
        .unwrap_or_default();
    let winning_form = attempts
        .iter()
        .find(|run| run.worked())
        .map(|run| run.args.clone());
    if !opts.keep_home
        && !attempts.iter().any(Invocation::worked)
        && !attempts.iter().any(|run| run.cut_by_budget)
    {
        probe.snapshot.notes.push(no_help_hint(&attempts));
    }
    probe.snapshot.root_help = attempts;

    // Root help, a second time: the faster of the two is the timing.
    if let Some(form) = winning_form {
        let first_ms = probe
            .snapshot
            .root_help
            .iter()
            .find(|run| run.worked())
            .map_or(u64::MAX, |run| run.duration_ms);
        let warm = probe.run(&form)?;
        let faster = if warm.worked() {
            first_ms.min(warm.duration_ms)
        } else {
            first_ms
        };
        probe.snapshot.root_help_ms = Some(faster);
    }

    // 2. Version: `--version`, then `-V` and `version` when the help mentions them.
    let mut version_forms = vec![strings(&["--version"])];
    if mentions_flag(&help_text, "-V") {
        version_forms.push(strings(&["-V"]));
    }
    if root_parsed
        .commands
        .iter()
        .any(|entry| entry.name == "version")
    {
        version_forms.push(strings(&["version"]));
    }
    let versions = probe.first_working(&version_forms, |run| {
        run.succeeded() && version_like(&run.stdout)
    })?;
    probe.snapshot.version = versions;

    // 3. One unknown flag.
    probe.snapshot.unknown_flag = probe.run(&strings(&[UNKNOWN_FLAG]))?;

    // 4. No arguments, only for a tool with subcommands, for the hang check.
    if !root_parsed.commands.is_empty() {
        if probe.out_of_time() {
            probe.snapshot.truncated = true;
            probe.snapshot.notes.push(
                "the overall time limit passed: the run without arguments was skipped".to_string(),
            );
        } else {
            probe.snapshot.no_args = Some(probe.run(&[])?);
        }
    }

    // 5. Subcommands, breadth first.
    let root_route = CommandRoute::Flag;
    let root_invocations = probe.snapshot.root_help.clone();
    probe.snapshot.commands.push(CommandProbe {
        path: Vec::new(),
        route: root_route,
        invocations: root_invocations,
        parsed: root_parsed,
        skipped: None,
    });
    crawl(&mut probe)?;
    if runner.cancelled() {
        return Err(CliProbeError::Interrupted);
    }

    let mut snapshot = probe.snapshot;
    snapshot.limit_labels();
    trim_to_budget(&mut snapshot);
    derive(&mut snapshot);
    if let Some(note) = snapshot.skipped_note() {
        snapshot.notes.push(note);
    }
    Ok(snapshot)
}

/// Bytes of captured output recorded so far, a cheap measure of the snapshot's size.
fn recorded_bytes(snapshot: &CliSnapshot) -> usize {
    let runs = snapshot
        .root_help
        .iter()
        .chain(&snapshot.version)
        .chain(std::iter::once(&snapshot.unknown_flag))
        .chain(&snapshot.no_args)
        .chain(snapshot.commands.iter().flat_map(|c| &c.invocations));
    runs.map(|run| run.stdout.len() + run.stderr.len()).sum()
}

/// Drop the last commands until the serialized snapshot is under [`SNAPSHOT_BUDGET_BYTES`].
fn trim_to_budget(snapshot: &mut CliSnapshot) {
    let size = |snapshot: &CliSnapshot| serde_json::to_vec(snapshot).map_or(0, |json| json.len());
    let mut cut = false;
    while snapshot.commands.len() > 1 && size(snapshot) > SNAPSHOT_BUDGET_BYTES {
        snapshot.commands.pop();
        cut = true;
    }
    if cut {
        snapshot.truncated = true;
        snapshot.notes.push(
            "the snapshot size limit was reached: the last commands were left out".to_string(),
        );
    }
}

/// A command waiting to be probed: the parent's index in `snapshot.commands` and the entry.
struct Pending {
    parent: usize,
    entry: Entry,
}

fn crawl(probe: &mut Probe<'_>) -> Result<(), CliProbeError> {
    let mut queue: std::collections::VecDeque<Pending> = std::collections::VecDeque::new();
    let mut seen: std::collections::HashSet<Vec<String>> = std::collections::HashSet::new();
    let mut probed = 1usize;
    let mut depth_cut = false;
    let mut count_cut = false;
    let mut time_cut = false;
    let mut size_cut = false;

    // `queue` holds children of commands already probed. Process parents in the order found.
    let mut next_parent = 0usize;
    loop {
        if queue.is_empty() {
            let Some(parent) = probe.snapshot.commands.get(next_parent) else {
                break;
            };
            let parent_index = next_parent;
            next_parent += 1;
            if parent.skipped.is_some() || !parent.probed() {
                continue;
            }
            // A help text that was not understood would only yield made-up subcommands.
            if parent.parsed.confidence != Confidence::High {
                continue;
            }
            let parent_depth = parent.path.len();
            let children = parent.parsed.commands.clone();
            let valid: Vec<Entry> = children
                .into_iter()
                .filter(|entry| valid_name(&entry.name))
                .filter(|entry| !NEVER_PROBED.contains(&entry.name.to_ascii_lowercase().as_str()))
                .collect();
            if valid.is_empty() {
                continue;
            }
            if parent_depth >= probe.opts.max_depth {
                depth_cut = true;
                continue;
            }
            for entry in valid {
                queue.push_back(Pending {
                    parent: parent_index,
                    entry,
                });
            }
        }
        let Some(pending) = queue.pop_front() else {
            continue;
        };
        let parent = &probe.snapshot.commands[pending.parent];
        let mut path = parent.path.clone();
        path.push(pending.entry.name.clone());
        if !seen.insert(path.clone()) {
            continue;
        }
        let parent_path = parent.path.clone();
        let parent_has_help = has_help_command(&parent.parsed);
        let risky = is_risky(&pending.entry.name);

        if risky && !parent_has_help {
            probe.snapshot.commands.push(CommandProbe {
                path,
                route: CommandRoute::HelpCommand,
                invocations: Vec::new(),
                parsed: ParsedHelp::default(),
                skipped: Some(derive::SKIPPED_REASON.to_string()),
            });
            continue;
        }
        if probed >= probe.opts.max_commands {
            count_cut = true;
            continue;
        }
        if probe.out_of_time() {
            time_cut = true;
            continue;
        }
        if recorded_bytes(&probe.snapshot) > SNAPSHOT_BUDGET_BYTES {
            size_cut = true;
            continue;
        }

        Progress::report(
            &probe.opts.progress,
            Phase::CliCommand {
                index: probed + 1,
                total: (probed + 1 + queue.len())
                    .min(probe.opts.max_commands)
                    .max(probed + 1),
            },
        );
        let name = pending.entry.name.clone();
        let mut via_help = parent_path.clone();
        via_help.extend(strings(&["help"]));
        via_help.push(name.clone());
        let mut via_flag = parent_path;
        via_flag.push(name);
        via_flag.push("--help".to_string());
        let (route, first, second) = if parent_has_help {
            (
                CommandRoute::HelpCommand,
                via_help,
                (!risky).then_some(via_flag),
            )
        } else {
            (CommandRoute::Flag, via_flag, None)
        };
        let mut invocations = vec![probe.run(&first)?];
        let mut final_route = route;
        if !invocations[0].worked()
            && let Some(second) = second
            && !probe.out_of_time()
        {
            invocations.push(probe.run(&second)?);
            if invocations[1].worked() {
                final_route = CommandRoute::Flag;
            }
        }
        probed += 1;
        let parsed = parse_invocations(&invocations);
        probe.snapshot.commands.push(CommandProbe {
            path,
            route: final_route,
            invocations,
            parsed,
            skipped: None,
        });
    }

    if depth_cut {
        probe.snapshot.truncated = true;
        probe.snapshot.notes.push(format!(
            "stopped at depth {}: deeper subcommands were not probed",
            probe.opts.max_depth
        ));
    }
    if count_cut {
        probe.snapshot.truncated = true;
        probe.snapshot.notes.push(format!(
            "stopped at {} commands: more were listed",
            probe.opts.max_commands
        ));
    }
    if size_cut {
        probe.snapshot.truncated = true;
        probe.snapshot.notes.push(
            "the snapshot size limit was reached: the remaining commands were skipped".to_string(),
        );
    }
    if time_cut {
        probe.snapshot.truncated = true;
        probe
            .snapshot
            .notes
            .push("the overall time limit passed: the remaining commands were skipped".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod display_tests {
    use super::*;

    #[test]
    fn a_trailing_help_form_is_taken_off_and_noted() {
        for form in HELP_FORMS {
            let (base, note) = trim_trailing_help(strings(&["atlas", "ads", form]));
            assert_eq!(base, ["atlas", "ads"], "{form}");
            let note = note.unwrap_or_else(|| panic!("{form} should be noted"));
            assert!(note.contains(&format!("`{form}`")), "{note}");
            assert!(note.ends_with("graded as `atlas ads`"), "{note}");
        }
    }

    #[test]
    fn a_help_form_elsewhere_or_as_the_program_is_kept() {
        for command in [
            strings(&["atlas", "ads"]),
            strings(&["atlas", "--help", "ads"]),
            strings(&["help"]),
            strings(&["--help"]),
            strings(&["tool", "--helpful"]),
            strings(&["tool", "HELP"]),
            Vec::new(),
        ] {
            assert_eq!(
                trim_trailing_help(command.clone()),
                (command.clone(), None),
                "{command:?}"
            );
        }
    }

    #[test]
    fn an_absolute_path_is_shown_by_its_file_name_or_relative_to_the_current_directory() {
        assert_eq!(display_arg("gh"), "gh");
        assert_eq!(display_arg("./tool"), "./tool");
        assert_eq!(display_arg("--config=/etc/x"), "--config=/etc/x");
        #[cfg(unix)]
        {
            assert_eq!(display_arg("/home/runner/work/app/dist/cli.js"), "cli.js");
            let cwd = std::env::current_dir().unwrap();
            let under = cwd.join("dist/cli.js");
            assert_eq!(display_arg(&under.to_string_lossy()), "dist/cli.js");
            let command = vec![
                "node".to_string(),
                "/home/runner/work/app/dist/cli.js".to_string(),
            ];
            assert_eq!(display_name(&command), "node cli.js");
            assert_eq!(display_command(&command), ["node", "cli.js"]);
        }
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn the_last_commands_are_dropped_to_keep_a_snapshot_under_the_budget() {
        let mut snapshot = CliSnapshot::default();
        for index in 0..40 {
            snapshot.commands.push(CommandProbe {
                path: if index == 0 {
                    Vec::new()
                } else {
                    vec![format!("c{index}")]
                },
                invocations: vec![Invocation {
                    stdout: "x".repeat(MAX_STREAM_BYTES),
                    ..Invocation::default()
                }],
                ..CommandProbe::default()
            });
        }
        trim_to_budget(&mut snapshot);
        let size = serde_json::to_vec(&snapshot).unwrap().len();
        assert!(size <= SNAPSHOT_BUDGET_BYTES, "{size}");
        assert!(snapshot.truncated);
        assert!(!snapshot.notes.is_empty());
        assert!(snapshot.commands.len() > 10);
    }
}

#[cfg(test)]
mod env_tests {
    use super::*;

    fn parent(key: &str) -> Option<std::ffi::OsString> {
        match key {
            "PATH" => Some("/usr/bin".into()),
            "HOME" => Some("/home/real".into()),
            "USERPROFILE" => Some("C:\\Users\\real".into()),
            "XDG_CONFIG_HOME" => Some("/home/real/cfg".into()),
            "XDG_DATA_HOME" => Some("/home/real/data".into()),
            _ => None,
        }
    }

    fn env_of(
        keep_home: bool,
        extra: &[(String, String)],
    ) -> std::collections::HashMap<String, String> {
        scrubbed_env(Path::new("/sandbox"), keep_home, extra, &parent)
            .into_iter()
            .collect()
    }

    #[test]
    fn a_throwaway_home_replaces_home_and_the_xdg_directories() {
        let env = env_of(false, &[]);
        for key in [
            "HOME",
            "USERPROFILE",
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "TMPDIR",
        ] {
            assert_eq!(env[key], "/sandbox", "{key}");
        }
    }

    #[test]
    fn keep_home_passes_the_real_home_and_only_the_xdg_directories_that_are_set() {
        let env = env_of(true, &[]);
        assert_eq!(env["HOME"], "/home/real");
        assert_eq!(env["USERPROFILE"], "C:\\Users\\real");
        assert_eq!(env["XDG_CONFIG_HOME"], "/home/real/cfg");
        assert_eq!(env["XDG_DATA_HOME"], "/home/real/data");
        assert!(!env.contains_key("XDG_CACHE_HOME"));
        assert!(!env.contains_key("XDG_STATE_HOME"));
        assert_eq!(env["TMPDIR"], "/sandbox");
        assert_eq!(env["NO_COLOR"], "1");
        assert_eq!(env["PATH"], "/usr/bin");
    }

    #[test]
    fn keep_home_falls_back_to_the_sandbox_when_the_parent_has_no_home() {
        let env: std::collections::HashMap<String, String> =
            scrubbed_env(Path::new("/sandbox"), true, &[], &|_| None)
                .into_iter()
                .collect();
        assert_eq!(env["HOME"], "/sandbox");
        assert!(!env.contains_key("XDG_CONFIG_HOME"));
    }

    #[test]
    fn the_users_env_values_come_last_and_win() {
        let extra = vec![("HOME".to_string(), "/custom".to_string())];
        for keep_home in [false, true] {
            let all = scrubbed_env(Path::new("/sandbox"), keep_home, &extra, &parent);
            assert_eq!(all.last(), extra.first());
            let last_home = all.iter().rev().find(|(key, _)| key == "HOME").unwrap();
            assert_eq!(last_home.1, "/custom");
        }
    }
}
