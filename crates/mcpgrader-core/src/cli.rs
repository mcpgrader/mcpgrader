//! What `mcpgrader cli` records about a command-line tool: the parser-level
//! invocations it ran and the help text it parsed. Plain data, like [`crate::Snapshot`].

use serde::{Deserialize, Serialize};

/// Remove ANSI escape sequences, and apply backspace overstrikes the way a terminal would
/// (man pages use them for bold and underline).
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    for next in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(next) = chars.next() {
                        if next == '\u{7}' {
                            break;
                        }
                        if next == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) | None => {}
            },
            '\u{8}' => {
                out.pop();
            }
            '\r' => {}
            _ => out.push(c),
        }
    }
    out
}

/// Whether `text` has something shaped like a version number: a digit, a dot, a digit.
pub fn version_like(text: &str) -> bool {
    text.as_bytes()
        .windows(3)
        .any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit())
}

/// One run of the target command.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Invocation {
    /// The arguments after the base command.
    pub args: Vec<String>,
    /// `None` when a signal ended the process or it was killed on a timeout.
    pub exit_code: Option<i32>,
    /// The signal that ended the process, on unix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
    pub timed_out: bool,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    /// The overall time limit, not the tool, stopped this run (or kept it from starting). Rules
    /// and caps ignore such runs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut_by_budget: bool,
}

impl Invocation {
    /// Exited with status 0 and was not killed.
    pub fn succeeded(&self) -> bool {
        self.exit_code == Some(0) && !self.timed_out && !self.cut_by_budget
    }

    pub fn has_output(&self) -> bool {
        !self.stdout.trim().is_empty() || !self.stderr.trim().is_empty()
    }

    /// The text a help parser reads: stdout, or stderr when stdout is empty.
    pub fn help_text(&self) -> &str {
        if self.stdout.trim().is_empty() {
            &self.stderr
        } else {
            &self.stdout
        }
    }

    /// Exited 0 with output: what counts as a working help or version form.
    pub fn worked(&self) -> bool {
        self.succeeded() && self.has_output()
    }
}

/// How sure the help parser is about what it found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Confidence {
    High,
    #[default]
    Low,
}

/// A command or an option as listed in help text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    /// The command name, or the option's flag text such as `-o, --output <FILE>`.
    pub name: String,
    pub description: String,
}

/// What the help parser found in one help text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ParsedHelp {
    pub framework: Option<String>,
    pub confidence: Confidence,
    pub usage: Option<String>,
    pub description: Option<String>,
    pub commands: Vec<Entry>,
    pub options: Vec<Entry>,
    /// Long flag names (`--output`) found in the option entries.
    pub long_flags: Vec<String>,
}

/// How the help for a command was asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandRoute {
    /// `<path> --help`
    #[default]
    Flag,
    /// `<parent path> help <name>`
    HelpCommand,
}

/// A command (or the root, with an empty `path`) and what its help runs showed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CommandProbe {
    pub path: Vec<String>,
    /// Derived from the runs; not written, and ignored when read.
    #[serde(skip_serializing)]
    pub route: CommandRoute,
    pub invocations: Vec<Invocation>,
    /// What the help parser found in the runs. Derived; not written, and ignored when read.
    #[serde(skip_serializing)]
    pub parsed: ParsedHelp,
    /// Why the command was listed but not run. Derived; not written, and ignored when read.
    #[serde(skip_serializing)]
    pub skipped: Option<String>,
}

impl CommandProbe {
    /// The run that was parsed: the first that worked, else the first with output.
    pub fn help(&self) -> Option<&Invocation> {
        self.invocations
            .iter()
            .find(|run| run.worked())
            .or_else(|| self.invocations.iter().find(|run| run.has_output()))
    }

    /// Whether the command was run at all.
    pub fn probed(&self) -> bool {
        self.skipped.is_none() && !self.invocations.is_empty()
    }
}

/// Everything `mcpgrader cli` learned about one command-line tool.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CliSnapshot {
    pub mcpgrader_version: String,
    /// Always `cli`.
    pub kind: String,
    /// Layout version of this file, [`CLI_SNAPSHOT_VERSION`].
    pub snapshot_version: String,
    /// The command as given, with secret-looking arguments redacted.
    pub command: Vec<String>,
    /// Base name of the command plus its prefix arguments, e.g. `python3 -m pip`.
    pub name: String,
    /// Derived from `version`; not written, and ignored when read.
    #[serde(skip_serializing)]
    pub version_text: Option<String>,
    /// Every attempt at the root help, in order.
    pub root_help: Vec<Invocation>,
    /// Every attempt at a version form, in order.
    pub version: Vec<Invocation>,
    pub unknown_flag: Invocation,
    pub no_args: Option<Invocation>,
    /// The root (empty path) first, then every command in the order it was found.
    pub commands: Vec<CommandProbe>,
    /// Distinct commands listed in the help of probed commands. Derived; not written, and
    /// ignored when read.
    #[serde(skip_serializing)]
    pub discovered: usize,
    pub truncated: bool,
    /// The faster of two root `--help` runs.
    pub root_help_ms: Option<u64>,
    pub notes: Vec<String>,
    pub errors: Vec<String>,
}

/// The layout version of [`CliSnapshot`] that this build writes and reads.
pub const CLI_SNAPSHOT_VERSION: &str = "1";
/// Most commands a snapshot may list, the root included. The live probe stops at this many when
/// it writes a snapshot.
pub const MAX_SNAPSHOT_COMMANDS: usize = 200;
/// Most runs recorded for one command, and most root help or version attempts.
pub const MAX_RUNS: usize = 4;
/// Bytes kept of each captured stdout or stderr field, at record time.
pub const MAX_STREAM_BYTES: usize = 256 * 1024;
/// Largest snapshot file that is read back.
pub const MAX_SNAPSHOT_BYTES: usize = 5 * 1024 * 1024;
/// Size the live probe keeps a serialized snapshot under, below [`MAX_SNAPSHOT_BYTES`].
pub const SNAPSHOT_BUDGET_BYTES: usize = 4_718_592;

/// Cut `text` to at most `max` bytes at a char boundary. Whether it was cut.
pub fn cut_text(text: &mut String, max: usize) -> bool {
    if text.len() <= max {
        return false;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    true
}

impl CliSnapshot {
    /// Refuse a snapshot read from an untrusted file that breaks a limit of the format: an
    /// unknown version, too many commands or runs, or a captured stream over
    /// [`MAX_STREAM_BYTES`]. The file size is checked by the reader.
    pub fn check_limits(&self) -> Result<(), String> {
        if self.snapshot_version != CLI_SNAPSHOT_VERSION {
            return Err(format!(
                "unsupported snapshotVersion `{}`, this build reads `{CLI_SNAPSHOT_VERSION}`",
                crate::excerpt(&self.snapshot_version, 20)
            ));
        }
        if self.commands.len() > MAX_SNAPSHOT_COMMANDS {
            return Err(format!(
                "the snapshot lists {} commands, more than the limit of {MAX_SNAPSHOT_COMMANDS}",
                self.commands.len()
            ));
        }
        let lists = [&self.root_help, &self.version]
            .into_iter()
            .chain(self.commands.iter().map(|command| &command.invocations));
        for list in lists {
            if list.len() > MAX_RUNS {
                return Err(format!(
                    "the snapshot records {} runs of one command, more than the limit of {MAX_RUNS}",
                    list.len()
                ));
            }
        }
        let runs = self
            .root_help
            .iter()
            .chain(&self.version)
            .chain(std::iter::once(&self.unknown_flag))
            .chain(&self.no_args)
            .chain(self.commands.iter().flat_map(|c| &c.invocations));
        for run in runs {
            if run.stdout.len() > MAX_STREAM_BYTES || run.stderr.len() > MAX_STREAM_BYTES {
                return Err(format!(
                    "the snapshot has captured output over {} KiB",
                    MAX_STREAM_BYTES / 1024
                ));
            }
        }
        Ok(())
    }

    /// The root's entry in `commands`.
    pub fn root(&self) -> Option<&CommandProbe> {
        self.commands.iter().find(|command| command.path.is_empty())
    }
}
