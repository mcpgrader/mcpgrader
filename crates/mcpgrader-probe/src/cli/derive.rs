//! Rebuilds everything in a [`CliSnapshot`] that is derived from the raw runs, and checks that a
//! snapshot only claims runs the live probe could have made.
//!
//! The live probe calls [`derive`] on its result, and a snapshot read from a file goes through
//! [`validate`] and [`derive`], so both build the parsed help, the routes, the skipped commands,
//! the version text and the discovered count the same way, from the recorded stdout and stderr.
//! Whatever a file says about those is ignored.

use std::collections::{HashMap, HashSet};

use mcpgrader_core::{
    CliSnapshot, CommandProbe, CommandRoute, Confidence, Invocation, ParsedHelp, excerpt,
    strip_ansi, version_like,
};

use super::{
    NEVER_PROBED, UNKNOWN_FLAG, has_help_command, is_risky, mentions_flag, parse_invocations,
    valid_name,
};

/// Why a command was listed but not run.
pub(super) const SKIPPED_REASON: &str =
    "risky name, and the parent lists no `help` command, so it is only read through `help <name>`";

fn listed(entry_name: &str) -> bool {
    valid_name(entry_name) && !NEVER_PROBED.contains(&entry_name.to_ascii_lowercase().as_str())
}

/// Set the derived fields from the raw runs: each command's parsed help, route and skip reason,
/// the root's runs, `version_text` and `discovered`.
pub fn derive(snapshot: &mut CliSnapshot) {
    snapshot.version_text = snapshot
        .version
        .iter()
        .find(|run| run.succeeded() && version_like(&run.stdout))
        .and_then(|run| run.stdout.lines().find(|line| !line.trim().is_empty()))
        .map(|line| excerpt(line, 100));
    let root_help = snapshot.root_help.clone();
    for (index, command) in snapshot.commands.iter_mut().enumerate() {
        let is_root = command.path.is_empty();
        if is_root && index == 0 {
            command.invocations.clone_from(&root_help);
        }
        command.parsed = if command.invocations.is_empty() {
            ParsedHelp::default()
        } else {
            parse_invocations(&command.invocations)
        };
        command.skipped =
            (!is_root && command.invocations.is_empty()).then(|| SKIPPED_REASON.to_string());
        command.route = route_of(command);
    }
    let mut found: HashSet<Vec<String>> = HashSet::new();
    for command in &snapshot.commands {
        if !command.probed() || command.parsed.confidence != Confidence::High {
            continue;
        }
        for entry in command.parsed.commands.iter().filter(|e| listed(&e.name)) {
            let mut path = command.path.clone();
            path.push(entry.name.clone());
            found.insert(path);
        }
    }
    snapshot.discovered = found.len();
}

/// `help <name>` unless the `--help` run is the one that worked.
fn route_of(command: &CommandProbe) -> CommandRoute {
    let by_help = command
        .invocations
        .first()
        .is_some_and(|run| run.args.last().map(String::as_str) != Some("--help"));
    let flag_worked = command.invocations.get(1).is_some_and(Invocation::worked);
    if by_help && !flag_worked {
        CommandRoute::HelpCommand
    } else {
        CommandRoute::Flag
    }
}

/// Make a snapshot read from an untrusted file ready to grade: refuse it when it breaks a limit
/// of the format or claims runs the probe cannot make, and replace everything derived with what
/// the recorded output says.
pub fn rebuild_cli_snapshot(snapshot: &mut CliSnapshot) -> Result<(), String> {
    snapshot.check_limits()?;
    derive(snapshot);
    validate(snapshot)
}

/// `cutByBudget` is only for runs the overall time limit stopped: the snapshot says it was cut
/// short, the run did not time out, and every later run in probe order was cut too.
fn check_budget_cuts(snapshot: &CliSnapshot) -> Result<(), String> {
    let in_order = snapshot
        .root_help
        .iter()
        .chain(&snapshot.version)
        .chain((snapshot.unknown_flag != Invocation::default()).then_some(&snapshot.unknown_flag))
        .chain(&snapshot.no_args)
        .chain(
            snapshot
                .commands
                .iter()
                .skip(1)
                .flat_map(|command| &command.invocations),
        );
    let mut cut = false;
    for run in in_order {
        if run.cut_by_budget {
            if !snapshot.truncated || run.timed_out {
                return Err(
                    "a run is marked as cut by the time limit, which the snapshot does not support"
                        .into(),
                );
            }
            cut = true;
        } else if cut {
            return Err("a run follows one that was cut by the time limit".into());
        }
    }
    Ok(())
}

fn strs(run: &Invocation) -> Vec<&str> {
    run.args.iter().map(String::as_str).collect()
}

fn shown(path: &[String]) -> String {
    excerpt(&path.join(" "), 60)
}

/// Check a snapshot whose derived fields were just set by [`derive`]: every recorded run is one
/// the live probe can make, and every command is listed by the parsed help of a probed parent.
fn validate(snapshot: &CliSnapshot) -> Result<(), String> {
    for run in &snapshot.root_help {
        if !matches!(strs(run).as_slice(), ["--help"] | ["-h"] | ["help"]) {
            return Err("the root help was run with arguments the probe never uses".into());
        }
    }
    let root_parsed = parse_invocations(&snapshot.root_help);
    let help_text: String = snapshot
        .root_help
        .iter()
        .find(|run| run.worked())
        .or_else(|| snapshot.root_help.iter().find(|run| run.has_output()))
        .map(|run| strip_ansi(run.help_text()))
        .unwrap_or_default();
    for run in &snapshot.version {
        let allowed = match strs(run).as_slice() {
            ["--version"] => true,
            ["-V"] => mentions_flag(&help_text, "-V"),
            ["version"] => root_parsed.commands.iter().any(|e| e.name == "version"),
            _ => false,
        };
        if !allowed {
            return Err("a version run used arguments the probe never uses".into());
        }
    }
    if snapshot.unknown_flag != Invocation::default()
        && strs(&snapshot.unknown_flag).as_slice() != [UNKNOWN_FLAG]
    {
        return Err("the unknown-flag run used arguments the probe never uses".into());
    }
    if snapshot
        .no_args
        .as_ref()
        .is_some_and(|run| !run.args.is_empty())
    {
        return Err("the no-arguments run has arguments".into());
    }
    let lists_commands = !root_parsed.commands.is_empty();
    if snapshot.no_args.is_some() != lists_commands && (!lists_commands || !snapshot.truncated) {
        return Err("the no-arguments run does not match the commands the root help lists".into());
    }
    let fastest = snapshot
        .root_help
        .iter()
        .filter(|run| run.worked())
        .map(|run| run.duration_ms)
        .min();
    if let Some(ms) = snapshot.root_help_ms
        && fastest.is_none_or(|fastest| ms > fastest)
    {
        return Err("the root help timing does not match the recorded runs".into());
    }
    check_budget_cuts(snapshot)?;

    let mut index: HashMap<&[String], usize> = HashMap::new();
    for (at, command) in snapshot.commands.iter().enumerate() {
        let Some((name, parent_path)) = command.path.split_last() else {
            if at != 0 {
                return Err("a command other than the first has an empty path".into());
            }
            index.insert(&command.path, at);
            continue;
        };
        if at == 0 {
            return Err("the first command is not the root".into());
        }
        let place = shown(&command.path);
        let parent = index
            .get(parent_path)
            .map(|&parent| &snapshot.commands[parent])
            .ok_or_else(|| format!("command `{place}` has no parent before it"))?;
        let lists_it = parent.probed()
            && parent.parsed.confidence == Confidence::High
            && parent
                .parsed
                .commands
                .iter()
                .any(|entry| entry.name == *name);
        if !lists_it || !listed(name) {
            return Err(format!(
                "command `{place}` is not listed in the help of its parent"
            ));
        }
        if index.insert(&command.path, at).is_some() {
            return Err(format!("command `{place}` is listed twice"));
        }
        let parent_has_help = has_help_command(&parent.parsed);
        let risky = is_risky(name);
        if command.invocations.is_empty() {
            if !risky || parent_has_help {
                return Err(format!("command `{place}` has no recorded run"));
            }
            continue;
        }
        let mut via_help = parent_path.to_vec();
        via_help.extend(["help".to_string(), name.clone()]);
        let mut via_flag = parent_path.to_vec();
        via_flag.extend([name.clone(), "--help".to_string()]);
        let help_ok = parent_has_help;
        let flag_ok = !risky;
        for run in &command.invocations {
            let ok = (help_ok && run.args == via_help) || (flag_ok && run.args == via_flag);
            if !ok {
                return Err(format!(
                    "command `{place}` was run with arguments the probe never uses"
                ));
            }
        }
    }
    Ok(())
}
