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

/// The most non-empty lines a version form may print and still count as a version.
const VERSION_MAX_LINES: usize = 20;
/// The longest first line a version form may print and still count as a version.
const VERSION_MAX_FIRST_LINE: usize = 200;

/// Whether `text` reads as the output of a version form, in any versioning scheme: semver
/// (`1.2.3`), calver (`2024.12`), a build number (`build 4521`), a date (`20241215`) or a commit
/// hash (`a1b2c3d`). Its first non-empty line is short and holds a digit, and the output is not
/// help text: no line starts with `usage` and it is at most a few lines long. A tool that ignores
/// `--version` and prints its help, or nothing, does not count.
pub fn version_like(text: &str) -> bool {
    let text = strip_ansi(text);
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(first) = lines.next() else {
        return false;
    };
    let looks_like_help = std::iter::once(first)
        .chain(lines.clone())
        .any(|line| line.to_ascii_lowercase().starts_with("usage"));
    first.chars().count() <= VERSION_MAX_FIRST_LINE
        && first.chars().any(|c| c.is_ascii_digit())
        && lines.count() < VERSION_MAX_LINES
        && !looks_like_help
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
    /// The tool ran with the real home directory (`--keep-home`), so the grade is not isolated.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep_home: bool,
    /// The faster of two root `--help` runs.
    pub root_help_ms: Option<u64>,
    pub notes: Vec<String>,
    pub errors: Vec<String>,
}

/// Most skipped commands a note names.
const SKIPPED_NAMED: usize = 5;

impl CliSnapshot {
    /// The commands that were listed but not run, with why.
    pub fn skipped_commands(&self) -> impl Iterator<Item = (&[String], &str)> {
        self.commands
            .iter()
            .filter_map(|command| Some((command.path.as_slice(), command.skipped.as_deref()?)))
    }

    /// One line that names the skipped commands, or `None` when there are none. The live probe
    /// records it in `notes`, and a report adds it only when `notes` lacks it.
    pub fn skipped_note(&self) -> Option<String> {
        let names: Vec<String> = self
            .skipped_commands()
            .map(|(path, _)| crate::excerpt(&path.join(" "), 40))
            .collect();
        if names.is_empty() {
            return None;
        }
        let listed = names
            .iter()
            .take(SKIPPED_NAMED)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let more = names.len().saturating_sub(SKIPPED_NAMED);
        Some(format!(
            "Skipped {} listed command{} ({listed}{}): risky name and no `help` command to read {} through",
            names.len(),
            if names.len() == 1 { "" } else { "s" },
            if more > 0 {
                format!(", +{more} more")
            } else {
                String::new()
            },
            if names.len() == 1 { "it" } else { "them" },
        ))
    }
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

/// Most notes, and most errors, a snapshot may list, and the bytes of each.
pub const MAX_NOTES: usize = 50;
pub const MAX_NOTE_BYTES: usize = 400;
/// Bytes of the shown name, most arguments in the shown command, and the bytes of each.
pub const MAX_NAME_BYTES: usize = 200;
pub const MAX_COMMAND_ARGS: usize = 64;
pub const MAX_ARG_BYTES: usize = 400;

/// Prefix of the errors [`precheck_json`] raises, so a caller can tell them from syntax errors.
const LIMIT_PREFIX: &str = "snapshot limit: ";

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

/// Which part of a snapshot a [`Shape`] checks.
#[derive(Clone, Copy)]
enum Part {
    Top,
    Commands,
    Command,
    Runs,
    Run,
    Stream,
    Notes,
    Args,
    Short,
}

/// Walks the JSON of a snapshot without building it, so the limits hold before anything large
/// is allocated.
struct Shape(Part);

impl<'de> serde::de::DeserializeSeed<'de> for Shape {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(Both(self.0))
    }
}

struct Both(Part);

impl<'de> serde::de::Visitor<'de> for Both {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a snapshot")
    }
    fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<(), E> {
        let (max, what) = match self.0 {
            Part::Stream => (MAX_STREAM_BYTES, "captured output over 256 KiB"),
            Part::Short => (MAX_NOTE_BYTES, "a note, error or argument over 400 bytes"),
            _ => return Ok(()),
        };
        if text.len() > max {
            return Err(E::custom(format!("{LIMIT_PREFIX}{what}")));
        }
        Ok(())
    }
    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_none<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_some<D: serde::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        serde::de::DeserializeSeed::deserialize(Shape(self.0), d)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let (limit, item, what) = match self.0 {
            Part::Commands => (
                MAX_SNAPSHOT_COMMANDS,
                Part::Command,
                "more commands than the limit of",
            ),
            Part::Runs => (
                MAX_RUNS,
                Part::Run,
                "more runs of one command than the limit of",
            ),
            Part::Notes => (
                MAX_NOTES,
                Part::Short,
                "more notes or errors than the limit of",
            ),
            Part::Args => (
                MAX_COMMAND_ARGS,
                Part::Short,
                "more command arguments than the limit of",
            ),
            _ => (usize::MAX, Part::Top, ""),
        };
        let mut count = 0usize;
        while seq.next_element_seed(Shape(item))?.is_some() {
            count += 1;
            if count > limit {
                return Err(serde::de::Error::custom(format!(
                    "{LIMIT_PREFIX}{what} {limit}"
                )));
            }
        }
        Ok(())
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<std::borrow::Cow<'de, str>>()? {
            let part = match (self.0, key.as_ref()) {
                (Part::Top, "commands") => Part::Commands,
                (Part::Top, "rootHelp" | "version") | (Part::Command, "invocations") => Part::Runs,
                (Part::Top, "unknownFlag" | "noArgs") => Part::Run,
                (Part::Top, "notes" | "errors") => Part::Notes,
                (Part::Top, "command") => Part::Args,
                (Part::Run, "stdout" | "stderr") => Part::Stream,
                _ => {
                    map.next_value::<serde::de::IgnoredAny>()?;
                    continue;
                }
            };
            map.next_value_seed(Shape(part))?;
        }
        Ok(())
    }
}

/// Check the limits on the text of a snapshot file (at most [`MAX_SNAPSHOT_BYTES`]) before it is
/// deserialized, without allocating what it describes: too many commands, runs of one command,
/// or a captured stream that is too long.
pub fn precheck_json(text: &str) -> Result<(), String> {
    use serde::de::DeserializeSeed;
    let mut deserializer = serde_json::Deserializer::from_str(text);
    Shape(Part::Top)
        .deserialize(&mut deserializer)
        .map_err(|error| {
            let text = error.to_string();
            text.strip_prefix(LIMIT_PREFIX).map_or_else(
                || json_error_text(&error),
                |rest| rest.split(" at line ").next().unwrap_or(rest).to_string(),
            )
        })
}

/// What went wrong in a JSON error, without the text of the file that the error may quote.
pub fn json_error_text(error: &serde_json::Error) -> String {
    let what = match error.classify() {
        serde_json::error::Category::Io => "cannot be read",
        serde_json::error::Category::Syntax => "is not valid JSON",
        serde_json::error::Category::Data => "has a field of the wrong type",
        serde_json::error::Category::Eof => "ends too early",
    };
    format!("{what} (line {}, column {})", error.line(), error.column())
}

impl CliSnapshot {
    /// Keep the labels a snapshot carries within [`check_limits`](Self::check_limits): the
    /// shown name and command, the notes and the errors.
    pub fn limit_labels(&mut self) {
        cut_text(&mut self.name, MAX_NAME_BYTES);
        self.command.truncate(MAX_COMMAND_ARGS);
        for arg in &mut self.command {
            cut_text(arg, MAX_ARG_BYTES);
        }
        for list in [&mut self.notes, &mut self.errors] {
            list.truncate(MAX_NOTES);
            for text in list.iter_mut() {
                cut_text(text, MAX_NOTE_BYTES);
            }
        }
    }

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
        if self.name.len() > MAX_NAME_BYTES
            || self.command.len() > MAX_COMMAND_ARGS
            || self.command.iter().any(|arg| arg.len() > MAX_ARG_BYTES)
            || [&self.notes, &self.errors]
                .iter()
                .any(|list| list.len() > MAX_NOTES || list.iter().any(|t| t.len() > MAX_NOTE_BYTES))
        {
            return Err(
                "the snapshot's name, command, notes or errors are over the size limits".into(),
            );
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

#[cfg(test)]
mod tests {
    use super::version_like;

    #[test]
    fn any_versioning_scheme_counts() {
        for text in [
            "tool 1.2.3\n",
            "tool version 2024.12\n",
            "build 4521\n",
            "tool 20241215-a1b2c3d\n",
            "20301293-239b3433\n",
            "tool version 20301293-239b3433\n",
            "a1b2c3d\n",
            "r12345\n",
            "\u{1b}[1mtool\u{1b}[0m 7\n",
            "gcc (GCC) 14.2.0\nCopyright (C) 2024 Free Software Foundation, Inc.\n",
        ] {
            assert!(version_like(text), "{text:?}");
        }
    }

    #[test]
    fn help_text_empty_output_and_digitless_words_do_not() {
        let long = format!("{}\n", "x".repeat(150) + &"1".repeat(60));
        let many = "tool 1.0\n".repeat(21);
        for text in [
            "",
            "\n  \n",
            "tool\n",
            "unknown\n",
            "Usage: tool [OPTIONS] 1\n",
            "tool 1.0\n\nusage: tool <command>\n",
            long.as_str(),
            many.as_str(),
        ] {
            assert!(!version_like(text), "{text:?}");
        }
    }
}
