//! The CLI probe against small `sh` fixture tools. Unix only: the fixtures are shell scripts.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mcpgrader_core::{CliSnapshot, CommandRoute};
use mcpgrader_probe::{CliProbeError, CliProbeOptions, probe_cli};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/cli")
        .join(name)
}

fn probe(name: &str, opts: &CliProbeOptions) -> CliSnapshot {
    probe_cli(vec![fixture(name).to_string_lossy().into_owned()], opts).expect("probe runs")
}

fn command<'a>(snapshot: &'a CliSnapshot, path: &[&str]) -> &'a mcpgrader_core::CommandProbe {
    snapshot
        .commands
        .iter()
        .find(|c| c.path == path)
        .unwrap_or_else(|| panic!("no command {path:?}"))
}

#[test]
fn a_well_behaved_tool_is_read_through_help_and_version() {
    let snapshot = probe("good", &CliProbeOptions::default());
    assert_eq!(snapshot.kind, "cli");
    assert_eq!(snapshot.name, "good");
    assert_eq!(snapshot.version_text.as_deref(), Some("good 1.2.3"));
    assert_eq!(snapshot.root_help.len(), 1);
    assert!(snapshot.root_help[0].worked());
    assert!(snapshot.root_help_ms.is_some());
    assert_eq!(snapshot.unknown_flag.exit_code, Some(2));
    assert!(snapshot.no_args.is_some());
    assert_eq!(snapshot.discovered, 3);
    assert!(!snapshot.truncated);
    // The parent lists `help`, so every child is read through it, even `delete`.
    for name in ["list", "show", "delete"] {
        let probe = command(&snapshot, &[name]);
        assert_eq!(probe.route, CommandRoute::HelpCommand, "{name}");
        assert_eq!(probe.invocations[0].args, ["help", name]);
        assert!(probe.invocations[0].worked());
    }
    assert!(
        command(&snapshot, &["delete"])
            .parsed
            .long_flags
            .contains(&"--dry-run".to_string())
    );
}

#[test]
fn a_trailing_help_form_is_not_doubled_and_every_run_uses_the_base_command() {
    let program = fixture("good").to_string_lossy().into_owned();
    let plain = probe("good", &CliProbeOptions::default());
    for form in ["--help", "-h", "help"] {
        let snapshot = probe_cli(
            vec![program.clone(), form.to_string()],
            &CliProbeOptions::default(),
        )
        .expect("probe runs");
        assert_eq!(snapshot.command, plain.command, "{form}");
        assert_eq!(snapshot.name, "good", "{form}");
        // The same runs as for the bare command: no `--help --help`, `--version` on the base,
        // the unknown flag on its own, and subcommands under the root.
        assert_eq!(snapshot.root_help.len(), 1, "{form}");
        assert_eq!(snapshot.root_help[0].args, ["--help"], "{form}");
        assert_eq!(snapshot.version[0].args, ["--version"], "{form}");
        assert_eq!(
            snapshot.unknown_flag.args,
            ["--mcpgrader-probe-unknown-flag"],
            "{form}"
        );
        assert_eq!(
            command(&snapshot, &["list"]).invocations[0].args,
            ["help", "list"]
        );
        assert_eq!(snapshot.commands.len(), plain.commands.len(), "{form}");
        assert!(
            snapshot
                .notes
                .iter()
                .any(|note| note.contains(&format!("ended with `{form}`"))),
            "{form}: {:?}",
            snapshot.notes
        );
    }
    assert!(plain.notes.iter().all(|note| !note.contains("ended with")));
}

#[test]
fn every_run_has_a_scrubbed_environment_and_closed_stdin() {
    let opts = CliProbeOptions {
        env: vec![("MCPGRADER_TEST_EXTRA".into(), "1".into())],
        ..CliProbeOptions::default()
    };
    let script = "if [ -t 0 ]; then echo tty; else echo notty; fi; env | sort";
    let snapshot = probe_cli(
        vec![
            "/bin/sh".into(),
            "-c".into(),
            script.into(),
            "envdump".into(),
        ],
        &opts,
    )
    .unwrap();
    let out = &snapshot.root_help[0].stdout;
    assert!(out.starts_with("notty"), "{out}");
    for expected in [
        "NO_COLOR=1",
        "TERM=dumb",
        "PAGER=cat",
        "COLUMNS=100",
        "MCPGRADER_TEST_EXTRA=1",
    ] {
        assert!(out.contains(expected), "missing {expected} in {out}");
    }
    let home = out
        .lines()
        .find_map(|line| line.strip_prefix("HOME="))
        .expect("HOME is set");
    assert!(home.contains("mcpgrader-cli-"), "{home}");
    assert!(
        !out.lines().any(|line| line.starts_with("SSH_AUTH_SOCK=")
            || line.starts_with("USER=")
            || line.starts_with("SHELL=")),
        "the parent environment leaked: {out}"
    );
    // The throwaway home is gone once the probe is done.
    assert!(!Path::new(home).exists());
}

#[test]
fn a_tool_that_hangs_is_killed_and_the_probe_finishes() {
    let started = Instant::now();
    let snapshot = probe(
        "hang",
        &CliProbeOptions {
            invocation_timeout: Duration::from_secs(1),
            ..CliProbeOptions::default()
        },
    );
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "{:?}",
        started.elapsed()
    );
    assert!(snapshot.unknown_flag.timed_out);
    assert_eq!(snapshot.unknown_flag.exit_code, None);
}

#[test]
fn risky_commands_are_only_read_through_a_help_command() {
    let marker = std::env::temp_dir().join(format!("mcpgrader-marker-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let opts = CliProbeOptions {
        env: vec![(
            "SIDEEFFECT_MARKER".into(),
            marker.to_string_lossy().into_owned(),
        )],
        ..CliProbeOptions::default()
    };
    let snapshot = probe("sideeffect", &opts);
    assert!(
        !marker.exists(),
        "the tool was run in a way it must never be"
    );
    assert!(!Path::new("sideeffect-marker").exists());
    let start = command(&snapshot, &["start"]);
    assert!(start.invocations.is_empty());
    assert!(
        start
            .skipped
            .as_deref()
            .is_some_and(|reason| reason.contains("help"))
    );
    assert!(command(&snapshot, &["status"]).probed());
}

#[test]
fn a_missing_command_is_an_error_and_a_broken_one_is_a_snapshot() {
    let missing = probe_cli(
        vec!["/definitely/not/a/command".to_string()],
        &CliProbeOptions::default(),
    );
    assert!(matches!(missing, Err(CliProbeError::NotStarted { .. })));
    let empty = probe_cli(Vec::new(), &CliProbeOptions::default());
    assert!(matches!(empty, Err(CliProbeError::Empty)));
    let bad = probe("bad", &CliProbeOptions::default());
    assert_eq!(bad.root_help.len(), 3, "all three help forms were tried");
    assert!(bad.root_help.iter().all(|run| !run.worked()));
}

#[test]
fn limits_are_recorded_as_truncation() {
    let snapshot = probe(
        "good",
        &CliProbeOptions {
            max_commands: 2,
            ..CliProbeOptions::default()
        },
    );
    assert!(snapshot.truncated);
    assert_eq!(snapshot.commands.iter().filter(|c| c.probed()).count(), 2);
    assert!(
        snapshot
            .notes
            .iter()
            .any(|note| note.contains("2 commands"))
    );
}

#[test]
fn interruption_stops_the_probe() {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    let cancel = Arc::new(AtomicBool::new(true));
    let result = probe_cli(
        vec![fixture("good").to_string_lossy().into_owned()],
        &CliProbeOptions {
            cancel: Some(cancel),
            ..CliProbeOptions::default()
        },
    );
    assert!(matches!(result, Err(CliProbeError::Interrupted)));
}

#[test]
fn a_descendant_outside_the_process_group_cannot_stall_the_probe() {
    let detach = if which("perl") {
        "perl -e 'use POSIX; setsid(); sleep 8'"
    } else if which("python3") {
        "python3 -c 'import os,time; os.setsid(); time.sleep(8)'"
    } else {
        eprintln!("skipping: neither perl nor python3 is installed");
        return;
    };
    // Prints help, exits, and leaves a session leader holding the output pipes open.
    let script = format!("echo 'Usage: leaky [OPTIONS]'; ({detach} &); exit 0");
    let started = Instant::now();
    let snapshot = probe_cli(
        vec!["/bin/sh".into(), "-c".into(), script, "leaky".into()],
        &CliProbeOptions {
            invocation_timeout: Duration::from_secs(2),
            total_timeout: Duration::from_secs(5),
            ..CliProbeOptions::default()
        },
    )
    .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(7),
        "{:?}",
        started.elapsed()
    );
    assert!(snapshot.root_help[0].stdout.contains("Usage: leaky"));
}

fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
}

#[test]
fn runs_stopped_by_the_overall_budget_are_not_blamed_on_the_tool() {
    let snapshot = probe(
        "hang",
        &CliProbeOptions {
            invocation_timeout: Duration::from_secs(5),
            total_timeout: Duration::from_secs(1),
            ..CliProbeOptions::default()
        },
    );
    assert!(snapshot.unknown_flag.cut_by_budget);
    assert!(!snapshot.unknown_flag.timed_out);
    assert!(snapshot.truncated);
    assert!(
        snapshot
            .notes
            .iter()
            .any(|note| note.contains("overall time limit"))
    );
    let mut rebuilt: CliSnapshot =
        serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
    mcpgrader_probe::rebuild_cli_snapshot(&mut rebuilt).unwrap();
    assert_eq!(rebuilt, snapshot);
}

#[test]
fn a_live_snapshot_is_what_the_rebuild_derives_from_its_raw_runs() {
    for name in ["good", "bad", "sideeffect", "hang"] {
        let snapshot = probe(
            name,
            &CliProbeOptions {
                invocation_timeout: Duration::from_millis(500),
                ..CliProbeOptions::default()
            },
        );
        let mut rebuilt: CliSnapshot =
            serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
        mcpgrader_probe::rebuild_cli_snapshot(&mut rebuilt).unwrap();
        assert_eq!(rebuilt, snapshot, "{name}");
    }
}

#[test]
fn captured_output_is_cut_at_256_kib_when_it_is_recorded() {
    let script = "head -c 600000 /dev/zero | tr '\\0' x";
    let command = vec!["sh".to_string(), "-c".to_string(), script.to_string()];
    let snapshot = probe_cli(command, &CliProbeOptions::default()).unwrap();
    let run = &snapshot.root_help[0];
    assert_eq!(run.stdout.len(), 256 * 1024);
    assert!(run.stdout_truncated);
    snapshot.check_limits().unwrap();
}

#[test]
fn a_skipped_risky_command_is_named_in_a_note() {
    let snapshot = probe("issue72-helpcmd", &CliProbeOptions::default());
    let run = command(&snapshot, &["run"]);
    assert!(run.invocations.is_empty());
    assert!(
        run.skipped
            .as_deref()
            .is_some_and(|reason| reason.starts_with("risky name"))
    );
    assert!(command(&snapshot, &["show"]).probed());
    assert_eq!(
        snapshot.notes,
        ["Skipped 1 listed command (run): risky name and no `help` command to read it through"]
    );
}

fn failing_ads() -> Vec<String> {
    vec![
        "/bin/sh".into(),
        "-c".into(),
        "echo 'command ads not installed' >&2; exit 1".into(),
        "ads".into(),
    ]
}

#[test]
fn a_root_help_that_fails_gets_a_hint_to_try_keep_home() {
    let snapshot = probe_cli(failing_ads(), &CliProbeOptions::default()).unwrap();
    assert!(!snapshot.keep_home);
    let hint = snapshot
        .notes
        .iter()
        .find(|note| note.starts_with("no help form worked with a throwaway HOME."))
        .unwrap_or_else(|| panic!("no hint in {:?}", snapshot.notes));
    assert!(
        hint.contains("The tool printed: \"command ads not installed\""),
        "{hint}"
    );
    assert!(hint.contains("--keep-home"), "{hint}");
}

#[test]
fn the_hint_has_no_quote_when_the_tool_printed_nothing() {
    let silent = vec!["/bin/sh".into(), "-c".into(), "exit 1".into(), "ads".into()];
    let snapshot = probe_cli(silent, &CliProbeOptions::default()).unwrap();
    let hint = snapshot
        .notes
        .iter()
        .find(|note| note.starts_with("no help form worked"))
        .unwrap_or_else(|| panic!("no hint in {:?}", snapshot.notes));
    assert!(!hint.contains("The tool printed"), "{hint}");
    assert!(hint.contains("--keep-home"), "{hint}");
}

#[test]
fn a_working_root_help_gets_no_hint() {
    let snapshot = probe("good", &CliProbeOptions::default());
    assert!(
        snapshot
            .notes
            .iter()
            .all(|note| !note.contains("--keep-home"))
    );
}

#[test]
fn keep_home_is_recorded_noted_and_replaces_the_hint() {
    let opts = CliProbeOptions {
        keep_home: true,
        ..CliProbeOptions::default()
    };
    let snapshot = probe_cli(failing_ads(), &opts).unwrap();
    assert!(snapshot.keep_home);
    assert!(
        snapshot.notes.iter().any(|note| note
            == "ran with the real HOME (--keep-home): the tool could read and change your home directory, so this grade is not isolated"),
        "{:?}",
        snapshot.notes
    );
    assert!(
        snapshot
            .notes
            .iter()
            .all(|note| !note.starts_with("no help form worked")),
        "{:?}",
        snapshot.notes
    );
}

#[test]
fn keep_home_gives_the_tool_the_real_home_but_not_the_temp_directory() {
    let Some(real_home) = std::env::var_os("HOME") else {
        return;
    };
    let real_home = real_home.to_string_lossy().into_owned();
    let script = "echo \"home=$HOME\"; echo \"tmp=$TMPDIR\"; pwd";
    let command = vec![
        "/bin/sh".into(),
        "-c".into(),
        script.into(),
        "envdump".into(),
    ];
    let kept = probe_cli(
        command.clone(),
        &CliProbeOptions {
            keep_home: true,
            ..CliProbeOptions::default()
        },
    )
    .unwrap();
    let out = &kept.root_help[0].stdout;
    assert!(out.contains(&format!("home={real_home}\n")), "{out}");
    assert!(
        out.contains("tmp=") && out.contains("mcpgrader-cli-"),
        "{out}"
    );
    let thrown = probe_cli(command, &CliProbeOptions::default()).unwrap();
    assert!(
        !thrown.root_help[0]
            .stdout
            .contains(&format!("home={real_home}\n"))
    );
}

#[test]
fn a_package_runner_is_warmed_up_before_root_help_is_timed() {
    // The fixture `npx` takes 2 s on its first run in a HOME, longer than the 1 s run limit.
    let opts = CliProbeOptions {
        invocation_timeout: Duration::from_secs(1),
        ..CliProbeOptions::default()
    };
    let npx = fixture("runner/npx").to_string_lossy().into_owned();
    let snapshot = probe_cli(vec![npx, "-y".into(), "tool".into()], &opts).expect("probe runs");
    assert_eq!(snapshot.root_help.len(), 1, "{:?}", snapshot.root_help);
    assert!(snapshot.root_help[0].worked(), "{:?}", snapshot.root_help);
    assert!(snapshot.root_help_ms.is_some_and(|ms| ms < 1000));
    assert_eq!(snapshot.version_text.as_deref(), Some("tool 1.0.0"));
    assert!(
        snapshot
            .notes
            .iter()
            .any(|note| note.starts_with("`npx -y tool` runs through a package manager")),
        "{:?}",
        snapshot.notes
    );
}

#[test]
fn a_command_that_is_not_a_package_runner_gets_no_warm_up() {
    let snapshot = probe("good", &CliProbeOptions::default());
    assert!(
        snapshot
            .notes
            .iter()
            .all(|note| !note.contains("package manager")),
        "{:?}",
        snapshot.notes
    );
}
