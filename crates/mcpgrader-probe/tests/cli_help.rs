//! The help parser on real and hand-written help texts. It must read the common layouts and
//! never panic on anything else.

use std::path::Path;

use mcpgrader_core::{Confidence, ParsedHelp};
use mcpgrader_probe::parse_help;

fn parsed(name: &str) -> ParsedHelp {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/cli-help")
        .join(name);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    parse_help(&String::from_utf8_lossy(&bytes))
}

fn command_names(help: &ParsedHelp) -> Vec<&str> {
    help.commands.iter().map(|c| c.name.as_str()).collect()
}

fn description_of<'a>(help: &'a ParsedHelp, name: &str) -> &'a str {
    help.commands
        .iter()
        .find(|c| c.name == name)
        .map_or("", |c| c.description.as_str())
}

#[test]
fn clap() {
    let help = parsed("clap.txt");
    assert_eq!(help.confidence, Confidence::High);
    assert_eq!(help.usage.as_deref(), Some("uv [OPTIONS] <COMMAND>"));
    assert_eq!(
        help.description.as_deref(),
        Some("An extremely fast Python package manager.")
    );
    let names = command_names(&help);
    assert!(names.contains(&"run") && names.contains(&"pip") && names.contains(&"help"));
    assert_eq!(
        description_of(&help, "venv"),
        "Create a virtual environment"
    );
    assert!(help.long_flags.iter().any(|f| f == "--cache-dir"));
}

#[test]
fn clap_long_help_puts_print_help_on_the_next_line() {
    // `--help` on a clap command with long descriptions: each description is on its own line.
    let help = parsed("clap-long.txt");
    assert_eq!(help.framework.as_deref(), Some("clap"));
    assert_eq!(help.confidence, Confidence::High);
    assert_eq!(command_names(&help), ["snapshot", "help"]);
    assert!(help.long_flags.iter().any(|f| f == "--max-depth"));
}

#[test]
fn cobra_style_upper_case_sections() {
    let help = parsed("cobra.txt");
    assert_eq!(help.confidence, Confidence::High);
    assert_eq!(help.usage.as_deref(), Some("gh pr <command> [flags]"));
    let names = command_names(&help);
    assert!(names.contains(&"create") && names.contains(&"checkout"));
    // `update-branch:` is longer than the column, so only one space follows it.
    assert_eq!(
        description_of(&help, "update-branch"),
        "Update a pull request branch"
    );
    assert!(help.long_flags.iter().any(|f| f == "--repo"));
}

#[test]
fn click() {
    let help = parsed("click.txt");
    assert_eq!(help.framework.as_deref(), Some("click"));
    assert_eq!(help.confidence, Confidence::High);
    assert_eq!(command_names(&help), ["routes", "run", "shell"]);
    assert_eq!(description_of(&help, "run"), "Run a development server.");
    assert!(help.long_flags.contains(&"--version".to_string()));
    assert_eq!(
        help.description.as_deref(),
        Some("A general utility script for Flask applications.")
    );
}

#[test]
fn argparse_options_and_positionals() {
    let help = parsed("argparse.txt");
    assert_eq!(help.framework.as_deref(), Some("argparse"));
    assert_eq!(help.confidence, Confidence::High);
    assert!(help.commands.is_empty());
    assert!(help.long_flags.iter().any(|f| f == "--bind"));
    let bind = help
        .options
        .iter()
        .find(|o| o.name.starts_with("--bind"))
        .expect("--bind is listed");
    assert!(
        bind.description
            .starts_with("Specify alternate bind address")
    );
}

#[test]
fn argparse_brace_group_lists_subcommands() {
    let help = parsed("argparse_sub.txt");
    assert_eq!(command_names(&help), ["init", "build", "serve"]);
    assert_eq!(description_of(&help, "build"), "Build the project");
}

#[test]
fn commander() {
    let help = parsed("commander.txt");
    assert_eq!(help.framework.as_deref(), Some("commander"));
    assert_eq!(command_names(&help), ["search", "info", "help"]);
}

#[test]
fn oclif_topics_keep_their_colons() {
    let help = parsed("oclif.txt");
    assert_eq!(help.framework.as_deref(), Some("oclif"));
    assert_eq!(help.usage.as_deref(), Some("$ app-cli [COMMAND]"));
    let names = command_names(&help);
    assert!(names.contains(&"apps:create") && names.contains(&"apps:list"));
    assert!(help.long_flags.contains(&"--version".to_string()));
}

#[test]
fn typer_boxes_are_read_as_sections() {
    let help = parsed("typer.txt");
    assert_eq!(command_names(&help), ["add", "done"]);
    assert!(
        help.long_flags
            .contains(&"--install-completion".to_string())
    );
    assert_eq!(
        help.usage.as_deref(),
        Some("tasks [OPTIONS] COMMAND [ARGS]...")
    );
}

#[test]
fn git_style_headers_without_colons() {
    let help = parsed("git.txt");
    assert_eq!(help.confidence, Confidence::High);
    assert!(
        help.usage
            .as_deref()
            .is_some_and(|u| u.starts_with("git [-v | --version]"))
    );
    let names = command_names(&help);
    assert!(names.contains(&"clone") && names.contains(&"add") && names.contains(&"rm"));
    assert_eq!(
        description_of(&help, "clone"),
        "Clone a repository into a new directory"
    );
}

#[test]
fn garbage_and_empty_input_give_a_low_confidence_result() {
    for name in ["garbage.txt", "empty.txt"] {
        let help = parsed(name);
        assert_eq!(help.confidence, Confidence::Low, "{name}");
        assert!(help.commands.is_empty() && help.usage.is_none(), "{name}");
    }
    assert_eq!(parse_help(""), ParsedHelp::default());
}

#[test]
fn never_panics_on_noise() {
    // A small deterministic generator: no extra dependency, same input every run.
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let alphabet: Vec<char> = "  \t\n\r:-{},|<>[]\u{1b}\u{8}\u{7}aAzZ09._é─│╭╮╯\u{200d}\u{0}"
        .chars()
        .collect();
    for _ in 0..300 {
        let length = (next() % 400) as usize;
        let text: String = (0..length)
            .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
            .collect();
        let _ = parse_help(&text);
    }
    let bytes: Vec<u8> = (0..4096).map(|_| (next() % 256) as u8).collect();
    let _ = parse_help(&String::from_utf8_lossy(&bytes));
    let _ = parse_help(&"x".repeat(2_000_000));
    let _ = parse_help(&"  -a  b\n".repeat(100_000));
}
