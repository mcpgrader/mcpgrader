//! Checks and grading for `mcpgrader cli`: a command-line tool graded from the help, version
//! and error behaviour recorded in a [`CliSnapshot`].
//!
//! Like the MCP checks, everything here is a pure function of the snapshot.

mod grade;
mod rules;

use mcpgrader_core::{CliSnapshot, CommandProbe, strip_ansi};
use mcpgrader_tokens::{Tokenizer, claude_estimate_from, count};

use crate::metrics::TokenCounts;

pub use grade::{
    CLI_RUBRIC_VERSION, CliCommandSummary, CliGrading, CliScores, grade_cli, quality_weights,
};
pub use rules::{CliGroup, CliRule, cli_registry, cli_rule, is_known_cli_rule, run_cli_checks};

/// What the help text of a command costs to read, and how big the probe was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliMetrics {
    pub root_help_tokens: TokenCounts,
    pub help_tree_tokens: TokenCounts,
    /// `o200k_base` tokens of each command's help, in `snapshot.commands` order. 0 when not run.
    pub per_command: Vec<usize>,
    pub root_help_ms: Option<u64>,
    pub commands_probed: usize,
    pub commands_discovered: usize,
    pub commands_skipped: usize,
    pub truncated: bool,
}

/// The help text of a command with ANSI sequences removed, or empty when it printed none.
pub(crate) fn help_text(command: &CommandProbe) -> String {
    command
        .help()
        .map(|run| strip_ansi(run.help_text()))
        .unwrap_or_default()
}

fn counts(text: &str) -> TokenCounts {
    let o200k_base = count(text, Tokenizer::O200kBase).tokens;
    let cl100k_base = count(text, Tokenizer::Cl100kBase).tokens;
    TokenCounts {
        o200k_base,
        cl100k_base,
        claude_est: claude_estimate_from(cl100k_base),
    }
}

/// Count the tokens of every command's help, and the size of the probe.
pub fn cli_metrics(snapshot: &CliSnapshot) -> CliMetrics {
    let mut per_command = Vec::with_capacity(snapshot.commands.len());
    let mut root_text = String::new();
    let mut tree = String::new();
    for command in &snapshot.commands {
        let text = help_text(command);
        per_command.push(if text.is_empty() {
            0
        } else {
            count(&text, Tokenizer::O200kBase).tokens
        });
        if command.path.is_empty() {
            root_text.clone_from(&text);
        }
        tree.push_str(&text);
        tree.push('\n');
    }
    CliMetrics {
        root_help_tokens: counts(&root_text),
        help_tree_tokens: counts(&tree),
        per_command,
        root_help_ms: snapshot.root_help_ms,
        commands_probed: snapshot.commands.iter().filter(|c| c.probed()).count(),
        commands_discovered: snapshot.discovered,
        commands_skipped: snapshot
            .commands
            .iter()
            .filter(|c| c.skipped.is_some())
            .count(),
        truncated: snapshot.truncated,
    }
}

/// The name a command goes by in findings: its path, or the CLI's own name for the root.
pub(crate) fn path_label(snapshot: &CliSnapshot, path: &[String]) -> String {
    if path.is_empty() {
        snapshot.name.clone()
    } else {
        path.join(" ")
    }
}
