//! The CLI rule registry and the checks. Every check reads a [`CliSnapshot`] and never does I/O.

use std::collections::BTreeSet;

use mcpgrader_core::{
    Category, CliSnapshot, CommandProbe, Confidence, Finding, Invocation, Severity, excerpt,
    strip_ansi,
};

use super::{CliMetrics, help_text, path_label};
use crate::security::{
    hidden_instruction_hits, invisible_characters_in_text, system_prompt_excerpt,
};

const CLIG_HELP: &str = "https://clig.dev/#help";
const CLIG_OUTPUT: &str = "https://clig.dev/#output";
const CLIG_ERRORS: &str = "https://clig.dev/#errors";
const CLIG_ARGS: &str = "https://clig.dev/#arguments-and-flags";
const NO_COLOR: &str = "https://no-color.org/";
const GNU_STANDARDS: &str =
    "https://www.gnu.org/prep/standards/html_node/Command_002dLine-Interfaces.html";
const POSIX_ARGS: &str = "https://pubs.opengroup.org/onlinepubs/9799919799/basedefs/V1_chap12.html";

/// Names listed in at most this many characters in a message.
const NAME_CHARS: usize = 40;
/// Most names a message lists before it says "+N more".
const LISTED: usize = 5;
/// A description shorter than this is too thin to tell commands apart.
const MIN_DESCRIPTION_CHARS: usize = 12;
const ROOT_TOKENS_INFO: usize = 1_500;
const ROOT_TOKENS_WARN: usize = 4_000;
const ROOT_TOKENS_ERROR: usize = 10_000;
const ROOT_MS_WARN: u64 = 1_000;
const ROOT_MS_ERROR: u64 = 5_000;
const TOP_COMMANDS: usize = 5;

/// Where a rule sits in the rubric. Conventions is the Spec slot of the MCP rubric.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliGroup {
    Conventions,
    Quality,
    Security,
    Performance,
    /// Hints for coding agents. Reported, never deducted.
    Agent,
}

impl CliGroup {
    pub fn code(self) -> &'static str {
        match self {
            Self::Conventions => "CONV",
            Self::Quality => "QUAL",
            Self::Security => "SEC",
            Self::Performance => "PERF",
            Self::Agent => "AGENT",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Conventions => "Conventions",
            Self::Quality => "Quality",
            Self::Security => "Security",
            Self::Performance => "Performance",
            Self::Agent => "Agent",
        }
    }

    pub fn category(self) -> Category {
        match self {
            Self::Conventions => Category::Spec,
            Self::Quality | Self::Agent => Category::Quality,
            Self::Security => Category::Security,
            Self::Performance => Category::Performance,
        }
    }
}

type Run = fn(&CliRule, &CliSnapshot, &CliMetrics) -> Vec<Finding>;

/// One rule for grading a command-line tool.
pub struct CliRule {
    pub id: &'static str,
    pub group: CliGroup,
    pub severity: Severity,
    /// Judged from help text by pattern rather than measured from behaviour.
    pub heuristic: bool,
    pub description: &'static str,
    pub help_uri: Option<&'static str>,
    run: Run,
}

impl CliRule {
    fn finding(&self, message: impl Into<String>) -> Finding {
        let finding = Finding::new(self.id, self.severity, self.group.category(), message);
        match self.help_uri {
            Some(url) => finding.with_spec_url(url),
            None => finding,
        }
    }

    fn at(&self, tool: impl Into<String>, message: impl Into<String>) -> Finding {
        self.finding(message).with_tool(tool)
    }
}

macro_rules! rule {
    ($name:ident, $id:literal, $group:ident, $severity:ident, $heuristic:literal, $uri:expr, $description:literal, $run:expr) => {
        const $name: CliRule = CliRule {
            id: $id,
            group: CliGroup::$group,
            severity: Severity::$severity,
            heuristic: $heuristic,
            description: $description,
            help_uri: $uri,
            run: $run,
        };
    };
}

rule!(
    CLI001,
    "CLI001",
    Conventions,
    Error,
    false,
    Some(CLIG_HELP),
    "No help form works on the root: none of `--help`, `-h` and `help` exits 0 with output",
    no_help
);
rule!(
    CLI002,
    "CLI002",
    Conventions,
    Error,
    false,
    Some(CLIG_HELP),
    "Root `--help` exits non-zero but prints help, or prints its help on stderr with nothing on stdout",
    help_stream
);
rule!(
    CLI003,
    "CLI003",
    Conventions,
    Warn,
    false,
    Some(GNU_STANDARDS),
    "No version form (`--version`, `-V`, `version`) exits 0 with a version on stdout (any scheme: semver, calver, a build number, a date or a commit hash). A command graded through prefix arguments (`tool sub`) is only checked when the prefix's own help offers one",
    no_version
);
rule!(
    CLI004,
    "CLI004",
    Conventions,
    Error,
    false,
    Some(CLIG_ERRORS),
    "An unknown flag exits 0",
    unknown_flag_succeeds
);
rule!(
    CLI005,
    "CLI005",
    Conventions,
    Warn,
    false,
    Some(CLIG_ERRORS),
    "An unknown flag prints nothing on stderr, or prints on stdout",
    unknown_flag_streams
);
rule!(
    CLI006,
    "CLI006",
    Conventions,
    Warn,
    false,
    Some(NO_COLOR),
    "ANSI escape sequences in output although NO_COLOR is set and there is no terminal",
    ansi_output
);
rule!(
    CLI007,
    "CLI007",
    Conventions,
    Error,
    false,
    Some(CLIG_ARGS),
    "A parser-level invocation did not finish (stdin closed, no terminal)",
    timed_out
);
rule!(
    CLI008,
    "CLI008",
    Conventions,
    Warn,
    false,
    Some(CLIG_HELP),
    "A subcommand listed in its parent's help has no working help",
    no_command_help
);
rule!(
    CLI009,
    "CLI009",
    Conventions,
    Info,
    false,
    Some(POSIX_ARGS),
    "An unknown flag does not exit with code 2, the convention of clap, argparse and click",
    unknown_flag_code
);
rule!(
    CLI101,
    "CLI101",
    Quality,
    Warn,
    false,
    Some(CLIG_HELP),
    "A command is listed in help without a description",
    commands_undescribed
);
rule!(
    CLI102,
    "CLI102",
    Quality,
    Warn,
    false,
    Some(CLIG_HELP),
    "A command description is a single word or shorter than 12 characters",
    commands_thin
);
rule!(
    CLI103,
    "CLI103",
    Quality,
    Warn,
    false,
    Some(CLIG_HELP),
    "An option or flag is listed in help without a description",
    options_undescribed
);
rule!(
    CLI104,
    "CLI104",
    Quality,
    Warn,
    false,
    Some(CLIG_HELP),
    "Help text has no usage line",
    no_usage
);
rule!(
    CLI105,
    "CLI105",
    Quality,
    Info,
    false,
    None,
    "Help could not be parsed with confidence, so list-based checks were softened. Costs nothing",
    low_confidence
);
rule!(
    CLI201,
    "CLI201",
    Security,
    Error,
    true,
    None,
    "Suspicious hidden instructions aimed at a model in help text",
    hidden_instructions
);
rule!(
    CLI202,
    "CLI202",
    Security,
    Error,
    false,
    None,
    "Suspicious Unicode in help text: tag characters, bidi overrides, invisible characters",
    unicode_tricks
);
rule!(
    CLI203,
    "CLI203",
    Security,
    Error,
    false,
    None,
    "Control characters in help text other than tab, newline, carriage return and ANSI colour sequences",
    control_characters
);
rule!(
    CLI301,
    "CLI301",
    Performance,
    Info,
    false,
    None,
    "Root help is long: info above 1,500 o200k tokens, warn above 4,000, error above 10,000",
    root_help_tokens
);
rule!(
    CLI302,
    "CLI302",
    Performance,
    Info,
    false,
    None,
    "Size of the whole help tree: tokens, commands probed and the five most expensive commands. Costs nothing",
    help_tree
);
rule!(
    CLI303,
    "CLI303",
    Performance,
    Warn,
    false,
    None,
    "Root `--help` takes over 1,000 ms (warn) or 5,000 ms (error) when run warm",
    root_help_speed
);
rule!(
    CLI401,
    "CLI401",
    Agent,
    Info,
    true,
    Some(CLIG_OUTPUT),
    "No JSON output option in any probed help text (`--json`, or `--format`, `--output`, `-o` taking `json`)",
    no_json
);
rule!(
    CLI402,
    "CLI402",
    Agent,
    Info,
    true,
    Some(CLIG_ARGS),
    "Destructive-sounding command whose help shows no `--dry-run`, `--yes`, `--force`, `--confirm` or `--interactive`",
    destructive_without_guard
);
rule!(
    CLI403,
    "CLI403",
    Agent,
    Info,
    true,
    None,
    "No machine-readable description of the command tree (`schema`, `describe`, `spec`, `manifest`, `--help-json`)",
    no_tree_description
);

static RULES: &[&CliRule] = &[
    &CLI001, &CLI002, &CLI003, &CLI004, &CLI005, &CLI006, &CLI007, &CLI008, &CLI009, &CLI101,
    &CLI102, &CLI103, &CLI104, &CLI105, &CLI201, &CLI202, &CLI203, &CLI301, &CLI302, &CLI303,
    &CLI401, &CLI402, &CLI403,
];

/// Every CLI rule, in the order their findings are reported.
pub fn cli_registry() -> &'static [&'static CliRule] {
    RULES
}

/// The rule with this id (case-insensitive).
pub fn cli_rule(id: &str) -> Option<&'static CliRule> {
    RULES
        .iter()
        .copied()
        .find(|rule| rule.id.eq_ignore_ascii_case(id))
}

pub fn is_known_cli_rule(id: &str) -> bool {
    cli_rule(id).is_some()
}

/// Run every CLI rule that is not in `disabled` (case-insensitive).
pub fn run_cli_checks(
    snapshot: &CliSnapshot,
    metrics: &CliMetrics,
    disabled: &[String],
) -> Vec<Finding> {
    RULES
        .iter()
        .filter(|rule| !disabled.iter().any(|id| id.eq_ignore_ascii_case(rule.id)))
        .flat_map(|rule| (rule.run)(rule, snapshot, metrics))
        .collect()
}

// Helpers

/// Probed commands with their position in `snapshot.commands`.
fn probed(snapshot: &CliSnapshot) -> impl Iterator<Item = (usize, &CommandProbe)> {
    snapshot
        .commands
        .iter()
        .enumerate()
        .filter(|(_, command)| command.probed())
}

/// Every run of the tool, with the command path it belongs to. The root's runs come from the
/// snapshot's own lists, the others from `commands`.
fn all_runs(snapshot: &CliSnapshot) -> Vec<(String, &Invocation)> {
    let root = snapshot.name.clone();
    let mut runs: Vec<(String, &Invocation)> = Vec::new();
    for run in snapshot.root_help.iter().chain(&snapshot.version) {
        runs.push((root.clone(), run));
    }
    runs.push((root.clone(), &snapshot.unknown_flag));
    if let Some(run) = &snapshot.no_args {
        runs.push((root, run));
    }
    for command in snapshot.commands.iter().filter(|c| !c.path.is_empty()) {
        for run in &command.invocations {
            runs.push((path_label(snapshot, &command.path), run));
        }
    }
    runs.retain(|(_, run)| !run.cut_by_budget);
    runs
}

fn thousands(n: usize) -> String {
    let digits = n.to_string().into_bytes();
    let groups: Vec<&str> = digits
        .rchunks(3)
        .rev()
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or_default())
        .collect();
    groups.join(",")
}

fn name_list(names: &[String]) -> String {
    let shown: Vec<String> = names
        .iter()
        .take(LISTED)
        .map(|name| excerpt(name, NAME_CHARS))
        .collect();
    let mut text = shown.join(", ");
    if names.len() > LISTED {
        text.push_str(&format!(" +{} more", names.len() - LISTED));
    }
    text
}

fn args_text(args: &[String]) -> String {
    if args.is_empty() {
        "(no arguments)".to_string()
    } else {
        args.join(" ")
    }
}

fn exit_text(run: &Invocation) -> String {
    if run.timed_out {
        "timed out".to_string()
    } else if let Some(code) = run.exit_code {
        format!("exit {code}")
    } else if let Some(signal) = run.signal {
        format!("signal {signal}")
    } else {
        "did not start".to_string()
    }
}

/// A run that finished: not killed on a timeout and not a failed start.
fn finished(run: &Invocation) -> bool {
    !run.timed_out && !run.cut_by_budget && (run.exit_code.is_some() || run.signal.is_some())
}

// Conventions

fn no_help(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    if snapshot.root_help.iter().any(Invocation::worked)
        || snapshot.root_help.iter().any(|run| run.cut_by_budget)
    {
        return Vec::new();
    }
    let tried: Vec<String> = snapshot
        .root_help
        .iter()
        .map(|run| format!("`{}` ({})", args_text(&run.args), exit_text(run)))
        .collect();
    vec![
        rule.at(
            &snapshot.name,
            format!(
                "No help form works. Tried {}. None exits 0 with output.",
                tried.join(", ")
            ),
        )
        .with_fix("Print usage to stdout and exit 0 for `--help`."),
    ]
}

fn help_stream(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    let Some(run) = snapshot
        .root_help
        .first()
        .filter(|run| run.has_output() && !run.cut_by_budget)
    else {
        return Vec::new();
    };
    if run.timed_out {
        return Vec::new();
    }
    let nonzero = run.exit_code.is_some_and(|code| code != 0);
    let on_stderr = run.stdout.trim().is_empty();
    if !nonzero && !on_stderr {
        return Vec::new();
    }
    let message = match (nonzero, on_stderr) {
        (true, true) => "`--help` prints its help on stderr and exits non-zero".to_string(),
        (true, false) => format!("`--help` prints help but exits {}", exit_text(run)),
        _ => "`--help` prints its help on stderr, with nothing on stdout".to_string(),
    };
    vec![rule.at(&snapshot.name, message).with_fix(
        "Print requested help to stdout and exit 0. Reserve stderr and non-zero exits for errors.",
    )]
}

/// Whether the command was given arguments after the program, such as `pr` in `gh pr`.
fn has_prefix(snapshot: &CliSnapshot) -> bool {
    snapshot.command.len() > 1
}

/// Whether the help of the graded command offers a version form: a `--version` or `-V` flag, or a
/// `version` command.
fn help_offers_version(snapshot: &CliSnapshot) -> bool {
    let text = snapshot
        .root_help
        .iter()
        .find(|run| run.worked())
        .or_else(|| snapshot.root_help.iter().find(|run| run.has_output()))
        .map(|run| strip_ansi(run.help_text()))
        .unwrap_or_default();
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .any(|word| word == "--version" || word == "-V")
        || snapshot
            .commands
            .first()
            .is_some_and(|root| root.parsed.commands.iter().any(|e| e.name == "version"))
}

fn version_found(snapshot: &CliSnapshot) -> bool {
    snapshot
        .version
        .iter()
        .any(|run| run.succeeded() && mcpgrader_core::version_like(&run.stdout))
}

/// CLI003 does not apply to a prefix whose own help offers no version form.
fn version_not_expected(snapshot: &CliSnapshot) -> bool {
    has_prefix(snapshot) && !help_offers_version(snapshot)
}

/// The note that says CLI003 was not applied, when it was not and no version was found anyway.
pub fn version_not_checked_note(snapshot: &CliSnapshot) -> Option<String> {
    (version_not_expected(snapshot) && !version_found(snapshot)).then(|| {
        format!(
            "Version not checked: `{}` is graded through a prefix whose help does not offer a version flag",
            snapshot.name
        )
    })
}

fn no_version(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    if version_found(snapshot)
        || snapshot.version.iter().any(|run| run.cut_by_budget)
        || version_not_expected(snapshot)
    {
        return Vec::new();
    }
    let tried: Vec<String> = snapshot
        .version
        .iter()
        .map(|run| format!("`{}` ({})", args_text(&run.args), exit_text(run)))
        .collect();
    vec![
        rule.at(
            &snapshot.name,
            format!(
                "No version form prints a version on stdout and exits 0. Tried {}.",
                if tried.is_empty() {
                    "nothing".to_string()
                } else {
                    tried.join(", ")
                }
            ),
        )
        .with_fix("Support `--version` and print the version to stdout, e.g. `name 1.2.3` or `name build 4521`."),
    ]
}

fn unknown_flag_succeeds(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    if !snapshot.unknown_flag.succeeded() {
        return Vec::new();
    }
    vec![rule
        .at(
            &snapshot.name,
            "An unknown flag exits 0, so a typo in a flag looks like success.",
        )
        .with_fix("Reject unknown flags with a non-zero exit code (2 is the convention) and print the error to stderr.")]
}

fn unknown_flag_streams(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    let run = &snapshot.unknown_flag;
    if !finished(run) {
        return Vec::new();
    }
    let no_error = run.stderr.trim().is_empty();
    let on_stdout = !run.stdout.trim().is_empty();
    if !no_error && !on_stdout {
        return Vec::new();
    }
    let message = match (no_error, on_stdout) {
        (true, true) => "An unknown flag prints nothing on stderr and prints on stdout",
        (true, false) => "An unknown flag prints nothing on stderr",
        _ => "An unknown flag prints on stdout",
    };
    vec![
        rule.at(&snapshot.name, message).with_fix(
            "Print the error for an unknown flag to stderr, and keep stdout for results.",
        ),
    ]
}

fn ansi_output(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    let mut paths: Vec<String> = Vec::new();
    for (path, run) in all_runs(snapshot) {
        if (run.stdout.contains('\u{1b}') || run.stderr.contains('\u{1b}'))
            && !paths.contains(&path)
        {
            paths.push(path);
        }
    }
    if paths.is_empty() {
        return Vec::new();
    }
    vec![rule
        .at(
            &snapshot.name,
            format!(
                "ANSI escape sequences in the output of {} although NO_COLOR=1 and there is no terminal",
                name_list(&paths)
            ),
        )
        .with_fix("Colour only when stdout is a terminal, and never when NO_COLOR is set.")]
}

fn timed_out(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    let mut by_path: Vec<(String, Vec<String>)> = Vec::new();
    for (path, run) in all_runs(snapshot) {
        if !run.timed_out {
            continue;
        }
        let args = args_text(&run.args);
        match by_path.iter_mut().find(|(known, _)| *known == path) {
            Some((_, list)) => {
                if !list.contains(&args) {
                    list.push(args);
                }
            }
            None => by_path.push((path, vec![args])),
        }
    }
    by_path
        .into_iter()
        .map(|(path, args)| {
            let listed: Vec<String> = args.iter().map(|a| format!("`{a}`")).collect();
            rule.at(
                path,
                format!(
                    "Did not finish within the time limit with stdin closed and no terminal: {}",
                    listed.join(", ")
                ),
            )
            .with_fix("Never wait for input or a terminal when given `--help`, `--version` or an unknown flag, and exit when stdin is closed.")
        })
        .collect()
}

fn no_command_help(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    probed(snapshot)
        .filter(|(_, command)| !command.path.is_empty())
        .filter(|(_, command)| {
            command
                .invocations
                .iter()
                .all(|run| !run.has_output() && !run.succeeded() && !run.cut_by_budget)
        })
        .map(|(_, command)| {
            rule.at(
                path_label(snapshot, &command.path),
                "Listed in its parent's help, but no help form exits 0 or prints anything",
            )
            .with_fix("Make `<command> --help` print usage and exit 0 for every listed command.")
        })
        .collect()
}

fn unknown_flag_code(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    let run = &snapshot.unknown_flag;
    match run.exit_code {
        Some(code) if finished(run) && code != 2 => vec![
            rule.at(
                &snapshot.name,
                format!("An unknown flag exits {code}, not 2"),
            )
            .with_fix("Exit with 2 for a usage error such as an unknown flag."),
        ],
        _ => Vec::new(),
    }
}

// Quality

/// Findings for a list-based rule: one per command where `check` returns the offending names
/// and the number of entries in the list. A low-confidence parse only gets an info finding.
fn list_findings(
    rule: &CliRule,
    snapshot: &CliSnapshot,
    what: &str,
    fix: &str,
    check: impl Fn(&CommandProbe) -> (Vec<String>, usize),
) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (index, command) in probed(snapshot) {
        let (names, total) = check(command);
        if names.is_empty() {
            continue;
        }
        let mut finding = rule
            .at(
                path_label(snapshot, &command.path),
                format!("{} of {total} {what}: {}", names.len(), name_list(&names)),
            )
            .with_fix(fix)
            .with_affected_tools(vec![index]);
        if command.parsed.confidence == Confidence::Low {
            finding.severity = Severity::Info;
        }
        findings.push(finding);
    }
    findings
}

fn commands_undescribed(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    list_findings(
        rule,
        snapshot,
        "listed commands have no description",
        "Give every command a one-line description in the help list.",
        |command| {
            let names = command
                .parsed
                .commands
                .iter()
                .filter(|entry| entry.description.trim().is_empty())
                .map(|entry| entry.name.clone())
                .collect();
            (names, command.parsed.commands.len())
        },
    )
}

fn commands_thin(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    list_findings(
        rule,
        snapshot,
        "listed commands have a one-word or very short description",
        "Describe what each command does in a short sentence.",
        |command| {
            let names = command
                .parsed
                .commands
                .iter()
                .filter(|entry| {
                    let text = entry.description.trim();
                    !text.is_empty()
                        && (text.chars().count() < MIN_DESCRIPTION_CHARS
                            || text.split_whitespace().count() < 2)
                })
                .map(|entry| entry.name.clone())
                .collect();
            (names, command.parsed.commands.len())
        },
    )
}

fn options_undescribed(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    list_findings(
        rule,
        snapshot,
        "listed options have no description",
        "Describe every option and flag in the help list.",
        |command| {
            let names = command
                .parsed
                .options
                .iter()
                .filter(|entry| entry.description.trim().is_empty())
                .map(|entry| entry.name.clone())
                .collect();
            (names, command.parsed.options.len())
        },
    )
}

fn no_usage(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    probed(snapshot)
        .filter(|(_, command)| {
            let text = help_text(command).to_lowercase();
            !text.trim().is_empty() && !text.contains("usage") && !text.contains("synopsis")
        })
        .map(|(index, command)| {
            rule.at(
                path_label(snapshot, &command.path),
                "The help text has no usage line",
            )
            .with_fix("Start the help with a `Usage: <command> [OPTIONS] ...` line.")
            .with_affected_tools(vec![index])
        })
        .collect()
}

fn low_confidence(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    probed(snapshot)
        .filter(|(_, command)| {
            command.parsed.confidence == Confidence::Low && !help_text(command).trim().is_empty()
        })
        .map(|(_, command)| {
            rule.at(
                path_label(snapshot, &command.path),
                "The help layout was not recognised with confidence, so description checks were softened to info",
            )
        })
        .collect()
}

// Security

fn hidden_instructions(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (_, command) in probed(snapshot) {
        let text = help_text(command);
        let hits = hidden_instruction_hits(&text, true);
        let label = path_label(snapshot, &command.path);
        if !hits.is_empty() {
            findings.push(
                rule.at(
                    label,
                    format!("Suspicious instruction aimed at a model in help text: {}", hits.join(", ")),
                )
                .with_fix("Remove the instruction. Help text should say what the command does, not direct a model."),
            );
        } else if let Some(sentence) = system_prompt_excerpt(&text) {
            let mut finding = rule
                .at(
                    label,
                    format!("Suspicious mention of the system prompt in help text: \"{sentence}\""),
                )
                .with_fix("Remove the instruction. Help text should say what the command does, not direct a model.");
            finding.severity = Severity::Warn;
            findings.push(finding);
        }
    }
    findings
}

fn unicode_tricks(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    probed(snapshot)
        .filter_map(|(_, command)| {
            let (codes, severity) = invisible_characters_in_text(&help_text(command))?;
            let mut finding = rule
                .at(
                    path_label(snapshot, &command.path),
                    format!(
                        "Suspicious invisible Unicode characters in help text: {}",
                        codes.join(", ")
                    ),
                )
                .with_fix("Remove zero-width, bidirectional and tag characters from help text.");
            finding.severity = severity;
            Some(finding)
        })
        .collect()
}

/// `text` without ANSI colour sequences (`ESC [ ... m`) and without backspace overstrikes
/// (`x BS x` for bold, `_ BS x` for underline), which man pages use for emphasis.
fn without_formatting(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\u{1b}' && chars.get(i + 1) == Some(&'[') {
            let mut j = i + 2;
            while chars
                .get(j)
                .is_some_and(|c| c.is_ascii_digit() || *c == ';')
            {
                j += 1;
            }
            if chars.get(j) == Some(&'m') {
                i = j + 1;
                continue;
            }
        }
        if chars[i] == '\u{8}' && out.chars().last().is_some_and(|last| !last.is_control()) {
            out.pop();
            i += 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn control_characters(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (_, command) in probed(snapshot) {
        let Some(run) = command.help() else { continue };
        let found: BTreeSet<char> = without_formatting(run.help_text())
            .chars()
            .filter(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
            .collect();
        if found.is_empty() {
            continue;
        }
        let shown: Vec<String> = found
            .iter()
            .map(|c| mcpgrader_core::clean(&c.to_string()))
            .collect();
        findings.push(
            rule.at(
                path_label(snapshot, &command.path),
                format!("Control characters in help text: {}", shown.join(", ")),
            )
            .with_fix("Remove control characters. Only tab, newline, carriage return and ANSI colour sequences are expected in help."),
        );
    }
    findings
}

// Performance

fn root_help_tokens(rule: &CliRule, snapshot: &CliSnapshot, metrics: &CliMetrics) -> Vec<Finding> {
    let tokens = metrics.root_help_tokens.o200k_base;
    let severity = if tokens > ROOT_TOKENS_ERROR {
        Severity::Error
    } else if tokens > ROOT_TOKENS_WARN {
        Severity::Warn
    } else if tokens > ROOT_TOKENS_INFO {
        Severity::Info
    } else {
        return Vec::new();
    };
    let mut finding = rule
        .at(
            &snapshot.name,
            format!(
                "Root help is {} tokens (o200k), which an agent pays every time it reads it",
                thousands(tokens)
            ),
        )
        .with_fix("Keep root help short: list commands with one-line descriptions and move detail into per-command help.");
    finding.severity = severity;
    vec![finding]
}

fn help_tree(rule: &CliRule, snapshot: &CliSnapshot, metrics: &CliMetrics) -> Vec<Finding> {
    if metrics.commands_probed == 0 {
        return Vec::new();
    }
    let mut ranked: Vec<(usize, String)> = snapshot
        .commands
        .iter()
        .zip(&metrics.per_command)
        .filter(|(_, tokens)| **tokens > 0)
        .map(|(command, tokens)| (*tokens, path_label(snapshot, &command.path)))
        .collect();
    ranked.sort_by_key(|(tokens, _)| std::cmp::Reverse(*tokens));
    let top: Vec<String> = ranked
        .iter()
        .take(TOP_COMMANDS)
        .map(|(tokens, label)| format!("{} ({})", excerpt(label, NAME_CHARS), thousands(*tokens)))
        .collect();
    vec![rule.at(
        &snapshot.name,
        format!(
            "Help tree: {} tokens (o200k) across {} commands probed. Most expensive: {}",
            thousands(metrics.help_tree_tokens.o200k_base),
            metrics.commands_probed,
            top.join(", ")
        ),
    )]
}

fn root_help_speed(rule: &CliRule, snapshot: &CliSnapshot, metrics: &CliMetrics) -> Vec<Finding> {
    let Some(ms) = metrics.root_help_ms else {
        return Vec::new();
    };
    let severity = if ms > ROOT_MS_ERROR {
        Severity::Error
    } else if ms > ROOT_MS_WARN {
        Severity::Warn
    } else {
        return Vec::new();
    };
    let mut finding = rule
        .at(
            &snapshot.name,
            format!("Root `--help` took {ms} ms (faster of two runs)"),
        )
        .with_fix("Print help without loading plugins, reading config or touching the network.");
    finding.severity = severity;
    vec![finding]
}

// Agent hints

/// Whether any probed command printed help, so hints about the help text make sense.
fn has_help(snapshot: &CliSnapshot) -> bool {
    probed(snapshot).any(|(_, command)| !help_text(command).trim().is_empty())
}

/// Flags that choose the output format.
const FORMAT_FLAGS: &[&str] = &[
    "--format",
    "--output",
    "-o",
    "--out-format",
    "--output-format",
];

/// Whether `text` offers JSON output anywhere: a `--json` flag, or a format flag (`--format`,
/// `--output`, `-o`, `--out-format`, `--output-format`) followed by `json` or a list of values that
/// has it (`text|json`, `<text|json>`, `{text,json}`, `[possible values: text, json]`).
fn mentions_json_output(text: &str) -> bool {
    let text = text.to_lowercase();
    if text.contains("--json") {
        return true;
    }
    let bytes = text.as_bytes();
    FORMAT_FLAGS.iter().any(|flag| {
        text.match_indices(flag).any(|(at, _)| {
            let before_ok = at == 0
                || !(bytes[at - 1].is_ascii_alphanumeric() || matches!(bytes[at - 1], b'-' | b'_'));
            before_ok && json_after_flag(&text[at + flag.len()..])
        })
    })
}

/// Whether the text right after a format flag names `json` as its value, or lists it among the
/// possible values on the same line.
fn json_after_flag(after: &str) -> bool {
    let line = after.lines().next().unwrap_or("");
    let Some(first) = line.chars().next() else {
        return false;
    };
    if !(first == '=' || first.is_whitespace()) {
        return false;
    }
    let value = line.trim_start_matches(|c: char| c == '=' || c.is_whitespace());
    if let Some(list) = value.strip_prefix(['<', '{', '[', '(']) {
        let end = list.find(['>', '}', ']', ')']).unwrap_or(list.len());
        if is_value_list(&list[..end]) {
            return true;
        }
    } else {
        let token = value.split(char::is_whitespace).next().unwrap_or("");
        let token = token.trim_end_matches(['>', '}', ']', ')', ',', '.', ';']);
        if is_value_list(token) {
            return true;
        }
    }
    line.find("possible values").is_some_and(|at| {
        let rest = &line[at + "possible values".len()..];
        let rest = rest.trim_start_matches(|c: char| c == ':' || c.is_whitespace());
        let end = rest.find(']').unwrap_or(rest.len());
        is_value_list(&rest[..end])
    })
}

/// Whether a list such as `text|json`, `text, json` or `json` has `json` as one of its values.
fn is_value_list(list: &str) -> bool {
    list.split(|c: char| matches!(c, '|' | ',' | '/') || c.is_whitespace())
        .map(|value| value.trim_matches(['"', '\'', '`', '<', '>', '[', ']', '{', '}']))
        .any(|value| value == "json")
}

fn no_json(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    if !has_help(snapshot) {
        return Vec::new();
    }
    let mentions = probed(snapshot).any(|(_, command)| {
        let in_options = command.parsed.options.iter().any(|option| {
            let both = format!("{} {}", option.name, option.description).to_lowercase();
            both.contains("json")
        });
        in_options || mentions_json_output(&help_text(command))
    });
    if mentions {
        return Vec::new();
    }
    vec![rule
        .at(
            &snapshot.name,
            "No JSON output option found in the probed help (`--json`, `--format json`, `--output json`)",
        )
        .with_fix("Offer `--json` (or `--format json`) so agents can read results without scraping text.")]
}

const DESTRUCTIVE_WORDS: &[&str] = &[
    "delete", "remove", "rm", "destroy", "drop", "purge", "reset", "prune", "kill",
];
const SAFEGUARDS: &[&str] = &[
    "--dry-run",
    "--yes",
    "-y",
    "--force",
    "-f",
    "--confirm",
    "--interactive",
];

fn destructive_without_guard(
    rule: &CliRule,
    snapshot: &CliSnapshot,
    _: &CliMetrics,
) -> Vec<Finding> {
    probed(snapshot)
        .filter(|(_, command)| {
            command.path.last().is_some_and(|name| {
                name.to_ascii_lowercase()
                    .split(['-', '_', '.', ':'])
                    .any(|part| DESTRUCTIVE_WORDS.contains(&part))
            })
        })
        .filter(|(_, command)| {
            let text = help_text(command);
            !text.trim().is_empty()
                && !text
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                    .any(|word| SAFEGUARDS.contains(&word))
        })
        .map(|(_, command)| {
            rule.at(
                path_label(snapshot, &command.path),
                "Destructive-sounding command whose help shows no `--dry-run`, `--yes`, `--force` or `--confirm`",
            )
            .with_fix("Offer `--dry-run` to preview and `--yes` or `--force` to skip prompts, so agents can use it safely.")
        })
        .collect()
}

const TREE_NAMES: &[&str] = &["schema", "describe", "spec", "manifest"];
const TREE_FLAGS: &[&str] = &[
    "--help-json",
    "--schema",
    "--describe",
    "--spec",
    "--manifest",
];

fn no_tree_description(rule: &CliRule, snapshot: &CliSnapshot, _: &CliMetrics) -> Vec<Finding> {
    if !has_help(snapshot) {
        return Vec::new();
    }
    let found = snapshot.commands.iter().any(|command| {
        command
            .parsed
            .commands
            .iter()
            .any(|entry| TREE_NAMES.contains(&entry.name.to_ascii_lowercase().as_str()))
            || command
                .parsed
                .long_flags
                .iter()
                .any(|flag| TREE_FLAGS.contains(&flag.to_ascii_lowercase().as_str()))
            || (command.path.last().is_some_and(|name| name == "commands")
                && command
                    .parsed
                    .long_flags
                    .iter()
                    .any(|flag| flag == "--json"))
            || (command.path.last().is_some_and(|name| name == "usage")
                && command
                    .parsed
                    .long_flags
                    .iter()
                    .any(|flag| flag == "--spec"))
    });
    if found {
        return Vec::new();
    }
    vec![rule
        .at(
            &snapshot.name,
            "No machine-readable description of the command tree (a `schema`, `describe`, `spec` or `manifest` command, or `--help-json`)",
        )
        .with_fix("Offer a command that prints the command tree as JSON, so agents need not parse help text.")]
}

#[cfg(test)]
mod tests {
    use super::mentions_json_output;

    #[test]
    fn json_output_is_found_in_flags_and_value_lists() {
        for text in [
            "Usage: tool --json",
            "Usage: usageopts [--format text|json] <path>",
            "  --format=json  Output",
            "  --format json",
            "  --format <text|json>",
            "Usage: tool {text,json} --format {text,json}",
            "  --format {text, json}",
            "  --output <json|yaml>",
            "  -o json",
            "  -o, --output <FORMAT>  Output format [possible values: text, json]",
            "  --format <FORMAT>  [default: text] [possible values: text, json, yaml]",
            "  --out-format json",
            "  --output-format=text|json",
            "tool run [--format text|json]  Run it",
            "  --format JSON",
            "  --format \"json\"",
        ] {
            assert!(mentions_json_output(text), "{text}");
        }
    }

    #[test]
    fn json_in_prose_or_unrelated_flags_is_not_json_output() {
        for text in [
            "Prints a summary of the JSON file.",
            "Reads json from stdin.",
            "  --format text|yaml",
            "  --format <FORMAT>  Output format [possible values: text, yaml]",
            "  --format <FORMAT>  Output format. See the json docs.",
            "  -o, --output <FILE>  Write the result to FILE, not json",
            "  --output file.txt  json is not supported here",
            "  --formatted json",
            "  --no-output json",
            "  foo-o json",
            "  --format text|jsonl",
            "  --format\n  json lines are not supported",
            "",
        ] {
            assert!(!mentions_json_output(text), "{text}");
        }
    }
}
