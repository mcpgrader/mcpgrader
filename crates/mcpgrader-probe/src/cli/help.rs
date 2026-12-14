//! A forgiving parser for the `--help` output of command-line tools.
//!
//! It reads the layout most frameworks share (clap, cobra, click, argparse, commander, oclif,
//! git): section headers, then indented `term  description` entries. It never fails and never
//! panics: input it does not understand gives a low-confidence, mostly empty result.

use mcpgrader_core::{Confidence, Entry, ParsedHelp, strip_ansi};

/// Lines read from one help text. Anything past this is ignored.
const MAX_LINES: usize = 5_000;
/// Entries kept per kind (commands, options).
const MAX_ENTRIES: usize = 500;
/// Characters kept of a usage line or a description.
const MAX_TEXT_CHARS: usize = 400;
/// Longest section header, in characters.
const MAX_HEADER_CHARS: usize = 80;
/// Box-drawing characters that rich and typer draw around sections.
const BOX_CHARS: &str = "╭╮╰╯│┃║─━═┌┐└┘├┤┏┓┗┛╞╡";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    /// Before any header, or after a line that ended the section.
    None,
    Usage,
    Description,
    Commands,
    Options,
    Arguments,
    Examples,
    /// A header that is none of the above (git's "start a working area (...)").
    Other,
}

/// Which list the last entry went to, so a continuation line can extend its description.
#[derive(Clone, Copy)]
enum Last {
    Command(usize),
    Option(usize),
}

fn indent_of(line: &str) -> usize {
    line.chars()
        .take_while(|c| c.is_whitespace())
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum()
}

fn limit(text: &str) -> String {
    text.chars().take(MAX_TEXT_CHARS).collect()
}

/// Draw rich/typer boxes as plain text: the title bar becomes a `Title:` header and the side
/// bars disappear.
fn normalize_line(line: &str) -> String {
    let line = line.trim_end();
    let trimmed = line.trim_start();
    match trimmed.chars().next() {
        Some('╭' | '┌' | '┏') => {
            let title = trimmed.trim_matches(|c: char| BOX_CHARS.contains(c) || c.is_whitespace());
            if title.is_empty() {
                String::new()
            } else {
                format!("{title}:")
            }
        }
        Some('╰' | '└' | '┗' | '├') => String::new(),
        Some(bar @ ('│' | '┃' | '║')) => {
            let inner = trimmed.trim_start_matches(bar);
            let inner =
                inner.trim_end_matches(|c: char| BOX_CHARS.contains(c) || c.is_whitespace());
            inner.to_string()
        }
        _ => line.to_string(),
    }
}

fn is_upper_header(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    letters >= 3
        && text.chars().count() <= 40
        && !text.chars().any(char::is_lowercase)
        && text
            .chars()
            .all(|c| c.is_alphabetic() || c.is_whitespace() || matches!(c, '&' | '-' | '/' | '_'))
}

fn classify(header: &str) -> Section {
    let lower = header.to_lowercase();
    let lower = lower.trim();
    if lower == "usage" {
        Section::Usage
    } else if lower == "description" {
        Section::Description
    } else if lower.starts_with("example") {
        Section::Examples
    } else if lower.contains("option") || lower.contains("flag") {
        Section::Options
    } else if lower.contains("command") {
        Section::Commands
    } else if lower.contains("argument") || lower == "args" {
        Section::Arguments
    } else {
        Section::Other
    }
}

/// The header a column-0 line introduces, if it is one.
fn header_section(line: &str, next: Option<&str>) -> Option<Section> {
    let text = line.trim_end();
    if text.chars().count() > MAX_HEADER_CHARS {
        return None;
    }
    if let Some(title) = text.strip_suffix(':') {
        return Some(classify(title));
    }
    if is_upper_header(text) {
        return Some(classify(text));
    }
    // A bare title line directly above indented entries.
    let next = next?;
    let starts_like_text = text.chars().next().is_some_and(char::is_alphanumeric);
    (starts_like_text && !next.trim().is_empty() && indent_of(next) >= 2 && !text.ends_with('.'))
        .then_some(Section::Other)
}

/// A command name: starts with a letter or digit, then letters, digits and `_ . : -`.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))
}

fn is_bare_lowercase_word(term: &str) -> bool {
    term.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && term.chars().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | ':' | '-')
        })
}

/// `term  description`: the term ends at the first run of two spaces or a tab. A first word
/// that ends in `:` is a term too, even with one space after it (`field-create: Create a field`).
fn split_entry(trimmed: &str) -> (&str, &str) {
    let gap = ["  ", "\t"]
        .iter()
        .filter_map(|sep| trimmed.find(sep))
        .min();
    let labelled = trimmed
        .split_whitespace()
        .next()
        .filter(|word| word.len() > 1 && word.ends_with(':') && !word.starts_with('-'))
        .map(str::len);
    match (gap, labelled) {
        (Some(at), Some(end)) if end < at => (&trimmed[..end], trimmed[end..].trim()),
        (Some(at), _) => (trimmed[..at].trim_end(), trimmed[at..].trim()),
        (None, Some(end)) if end < trimmed.len() => (&trimmed[..end], trimmed[end..].trim()),
        (None, _) => (trimmed, ""),
    }
}

/// The command name at the start of a term: `build, b`, `auth:`, `install|i [options]`.
fn command_name(term: &str) -> Option<String> {
    let first = term.split_whitespace().next()?;
    let first = first.split('|').next().unwrap_or(first);
    let name = first.trim_end_matches([',', ':']);
    valid_name(name).then(|| name.to_string())
}

/// `{a,b,c}`: argparse's list of subcommands.
fn brace_names(term: &str) -> Option<Vec<String>> {
    let inner = term.strip_prefix('{')?.strip_suffix('}')?;
    inner.contains(',').then(|| {
        inner
            .split(',')
            .map(str::trim)
            .filter(|name| valid_name(name))
            .map(str::to_string)
            .collect()
    })
}

/// Long flag names in an option term: `-o, --output <FILE>` gives `--output`.
fn long_flags_of(term: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in term
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '|' | '[' | ']' | '=' | '<' | '>'))
    {
        let Some(name) = word.strip_prefix("--") else {
            continue;
        };
        if name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            out.push(word.to_string());
        }
    }
    out
}

fn detect_framework(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let has = |needle: &str| text.contains(needle);
    let has_line = |wanted: &str| lines.contains(&wanted);
    let name = if (has("Use \"") && has("[command] --help\""))
        || (has("Available Commands:") && has("Flags:"))
    {
        "cobra"
    } else if has("Show this message and exit.") {
        "click"
    } else if has_line("USAGE") && (has_line("FLAGS") || has_line("COMMANDS")) {
        "oclif"
    } else if has("display help for command") {
        "commander"
    } else if has("Usage:") && has("Options:") && has_clap_help_flag(&lines) {
        "clap"
    } else if text.lines().any(|line| line.starts_with("usage:"))
        && (has("options:") || has("optional arguments:"))
    {
        "argparse"
    } else if has("[boolean]") {
        "yargs"
    } else {
        return None;
    };
    Some(name.to_string())
}

/// clap's `-h, --help` entry: `Print help` on the same line in short help, or on the next
/// non-empty line in long help (`--help` when any argument has a long description).
fn has_clap_help_flag(lines: &[&str]) -> bool {
    lines.iter().enumerate().any(|(i, line)| {
        line.starts_with("-h, --help")
            && (line.contains("Print help")
                || lines[i + 1..]
                    .iter()
                    .find(|next| !next.is_empty())
                    .is_some_and(|next| next.starts_with("Print help")))
    })
}

#[derive(Default)]
struct State {
    commands: Vec<Entry>,
    options: Vec<Entry>,
    last: Option<Last>,
    /// Indent of the first entry of the current section.
    base: Option<usize>,
    /// Inside an argparse `{a,b,c}` group, where deeper lines are `name  description` commands.
    brace_group: bool,
}

impl State {
    fn add_command(&mut self, name: String, description: &str) {
        if let Some(index) = self.commands.iter().position(|c| c.name == name) {
            if self.commands[index].description.is_empty() {
                self.commands[index].description = limit(description);
            }
            self.last = Some(Last::Command(index));
        } else if self.commands.len() < MAX_ENTRIES {
            self.commands.push(Entry {
                name,
                description: limit(description),
            });
            self.last = Some(Last::Command(self.commands.len() - 1));
        } else {
            self.last = None;
        }
    }

    fn add_option(&mut self, term: &str, description: &str) {
        if self.options.len() < MAX_ENTRIES {
            self.options.push(Entry {
                name: limit(term),
                description: limit(description),
            });
            self.last = Some(Last::Option(self.options.len() - 1));
        } else {
            self.last = None;
        }
    }

    fn extend_last(&mut self, text: &str) {
        let entry = match self.last {
            Some(Last::Command(index)) => self.commands.get_mut(index),
            Some(Last::Option(index)) => self.options.get_mut(index),
            None => None,
        };
        if let Some(entry) = entry
            && entry.description.chars().count() < MAX_TEXT_CHARS
        {
            if !entry.description.is_empty() {
                entry.description.push(' ');
            }
            entry.description = limit(&format!("{}{text}", entry.description));
        }
    }

    fn reset_section(&mut self) {
        self.last = None;
        self.base = None;
        self.brace_group = false;
    }

    /// One indented line inside a commands, options, arguments or other section.
    fn entry(&mut self, section: Section, line: &str) {
        let trimmed = line.trim();
        let indent = indent_of(line);
        let base = *self.base.get_or_insert(indent);
        let starts_option = trimmed.starts_with("--")
            && matches!(
                section,
                Section::Options | Section::Other | Section::Commands
            );
        if indent > base && !starts_option {
            if self.brace_group {
                let (term, description) = split_entry(trimmed);
                if let Some(name) = command_name(term).filter(|name| name == term) {
                    self.add_command(name, description);
                    return;
                }
            }
            self.extend_last(trimmed);
            return;
        }
        self.base = Some(base.min(indent));
        let (term, description) = split_entry(trimmed);
        if term.starts_with('-') {
            if matches!(
                section,
                Section::Options | Section::Commands | Section::Other
            ) {
                self.add_option(term, description);
            } else {
                self.last = None;
            }
            return;
        }
        match section {
            Section::Commands => match command_name(term) {
                Some(name) => self.add_command(name, description),
                None => self.last = None,
            },
            Section::Arguments => {
                self.last = None;
                if let Some(names) = brace_names(term) {
                    self.brace_group = true;
                    for name in names {
                        self.add_command(name, "");
                    }
                    self.last = None;
                }
            }
            Section::Other if is_bare_lowercase_word(term) && !description.is_empty() => {
                self.add_command(term.trim_end_matches(':').to_string(), description);
            }
            _ => self.last = None,
        }
    }
}

/// Parse one help text. Pure and total: any input gives a result.
pub fn parse_help(text: &str) -> ParsedHelp {
    let clean = strip_ansi(text);
    let lines: Vec<String> = clean.lines().take(MAX_LINES).map(normalize_line).collect();
    let mut state = State::default();
    let mut section = Section::None;
    let mut usage: Option<String> = None;
    let mut in_usage_block = false;
    let mut description: Option<String> = None;
    let mut seen_header = false;
    let mut known_section = false;

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            in_usage_block = false;
            continue;
        }
        let indent = indent_of(line);
        if indent <= 1
            && let Some(rest) = strip_prefix_ignore_case(trimmed, "usage:")
        {
            seen_header = true;
            state.reset_section();
            section = Section::Usage;
            let rest = rest.trim();
            if !rest.is_empty() && usage.is_none() {
                usage = Some(limit(rest));
                in_usage_block = true;
            }
            continue;
        }
        if indent == 0 {
            let next = lines.get(i + 1).map(String::as_str);
            if let Some(kind) = header_section(line, next) {
                seen_header = true;
                state.reset_section();
                section = kind;
                in_usage_block = false;
                known_section |= matches!(
                    kind,
                    Section::Commands | Section::Options | Section::Arguments
                );
                continue;
            }
            // Plain text at column 0 ends the section. Before any header it is the description.
            state.reset_section();
            section = Section::None;
            if description.is_none() && !seen_header {
                description = Some(limit(trimmed));
            }
            continue;
        }
        match section {
            Section::Usage => {
                if usage.is_none() {
                    usage = Some(limit(trimmed));
                    in_usage_block = true;
                } else if in_usage_block {
                    usage = usage.map(|current| limit(&format!("{current} {trimmed}")));
                } else if description.is_none() && !trimmed.contains("  ") {
                    // click and typer put the description after the usage line.
                    description = Some(limit(trimmed));
                }
            }
            Section::Description | Section::None => {
                if description.is_none() && !trimmed.starts_with('-') && !trimmed.contains("  ") {
                    description = Some(limit(trimmed));
                }
            }
            Section::Examples => {}
            Section::Commands | Section::Options | Section::Arguments | Section::Other => {
                state.entry(section, line);
            }
        }
    }

    let mut long_flags: Vec<String> = Vec::new();
    for option in &state.options {
        for flag in long_flags_of(&option.name) {
            if !long_flags.contains(&flag) {
                long_flags.push(flag);
            }
        }
    }
    let confidence = if usage.is_some() && known_section {
        Confidence::High
    } else {
        Confidence::Low
    };
    ParsedHelp {
        framework: detect_framework(&clean),
        confidence,
        usage,
        description,
        commands: state.commands,
        options: state.options,
        long_flags,
    }
}

/// `text` without a leading `prefix`, compared ignoring ASCII case.
fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}
