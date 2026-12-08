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
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// The command name, or the option's flag text such as `-o, --output <FILE>`.
    pub name: String,
    pub description: String,
}

/// What the help parser found in one help text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
pub struct CommandProbe {
    pub path: Vec<String>,
    pub route: CommandRoute,
    pub invocations: Vec<Invocation>,
    pub parsed: ParsedHelp,
    /// Why the command was listed but not run.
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
#[serde(rename_all = "camelCase")]
pub struct CliSnapshot {
    pub mcpgrader_version: String,
    /// Always `cli`.
    pub kind: String,
    /// The command as given, with secret-looking arguments redacted.
    pub command: Vec<String>,
    /// Base name of the command plus its prefix arguments, e.g. `python3 -m pip`.
    pub name: String,
    pub version_text: Option<String>,
    /// Every attempt at the root help, in order.
    pub root_help: Vec<Invocation>,
    /// Every attempt at a version form, in order.
    pub version: Vec<Invocation>,
    pub unknown_flag: Invocation,
    pub no_args: Option<Invocation>,
    /// The root (empty path) first, then every command in the order it was found.
    pub commands: Vec<CommandProbe>,
    /// Distinct command names found in help text, probed or not.
    pub discovered: usize,
    pub truncated: bool,
    /// The faster of two root `--help` runs.
    pub root_help_ms: Option<u64>,
    pub notes: Vec<String>,
    pub errors: Vec<String>,
}

impl CliSnapshot {
    /// The root's entry in `commands`.
    pub fn root(&self) -> Option<&CommandProbe> {
        self.commands.iter().find(|command| command.path.is_empty())
    }
}
