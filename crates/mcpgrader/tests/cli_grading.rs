//! End-to-end tests for `mcpgrader cli`. The fixture tools are `sh` scripts, so these run on unix.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use serde_json::Value;

fn fixture(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/cli")
        .join(name);
    path.to_string_lossy().into_owned()
}

fn mcpgrader(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .args(args)
        .output()
        .expect("failed to run mcpgrader")
}

fn json(args: &[&str]) -> (Value, Option<i32>) {
    let mut all = vec!["cli", "--format", "json"];
    all.extend_from_slice(args);
    let output = mcpgrader(&all);
    let report = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("stdout should be JSON ({e}): {output:?}"));
    (report, output.status.code())
}

fn finding_ids(report: &Value) -> Vec<&str> {
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect()
}

#[test]
fn a_good_tool_gets_an_a_or_b() {
    let (report, code) = json(&["--", &fixture("good")]);
    assert_eq!(code, Some(0));
    assert_eq!(report["kind"], "cli");
    assert_eq!(report["experimental"], true);
    assert_eq!(report["rubric"], "cli-v1");
    assert_eq!(report["schemaVersion"], "1");
    let grade = report["grade"].as_str().unwrap();
    assert!(matches!(grade, "A" | "B"), "{grade}: {report}");
    assert_eq!(report["cli"]["name"], "good");
    assert_eq!(report["cli"]["version"], "good 1.2.3");
    assert_eq!(report["metrics"]["commandsProbed"], 4);
    assert!(
        report["metrics"]["rootHelpTokens"]["o200k_base"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(report["commands"].as_array().unwrap().len(), 4);
    assert!(report["scoreExact"].is_number());
}

#[test]
fn a_bad_tool_is_graded_d_or_f() {
    let (report, code) = json(&["--", &fixture("bad")]);
    // A tool that starts but has no working help is graded, not a failed probe.
    assert_eq!(code, Some(0));
    let grade = report["grade"].as_str().unwrap();
    assert!(matches!(grade, "D" | "F"), "{grade}");
    let ids = finding_ids(&report);
    for expected in ["CLI002", "CLI004", "CLI006", "CLI101"] {
        assert!(ids.contains(&expected), "{expected} in {ids:?}");
    }
    assert!(
        report["whyNotA"]
            .as_array()
            .is_some_and(|reasons| !reasons.is_empty())
    );
}

#[test]
fn a_hanging_tool_is_flagged_quickly() {
    let started = Instant::now();
    let (report, _) = json(&["--invocation-timeout", "1", "--", &fixture("hang")]);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert!(finding_ids(&report).contains(&"CLI007"));
}

#[test]
fn the_side_effect_guard_is_never_tripped() {
    let marker = std::env::temp_dir().join(format!("mcpgrader-cli-marker-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let env = format!("SIDEEFFECT_MARKER={}", marker.display());
    let (report, _) = json(&["--env", &env, "--", &fixture("sideeffect")]);
    assert!(
        !marker.exists(),
        "the tool was run in a way it must never be"
    );
    assert_eq!(report["metrics"]["commandsSkipped"], 1);
    assert!(!Path::new("sideeffect-marker").exists());
}

#[test]
fn fail_under_sets_the_exit_code() {
    let output = mcpgrader(&[
        "cli",
        "--fail-under",
        "A",
        "--format",
        "json",
        "--",
        &fixture("bad"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let output = mcpgrader(&[
        "cli",
        "--fail-under",
        "F",
        "--format",
        "json",
        "--",
        &fixture("bad"),
    ]);
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn a_missing_command_exits_2_and_no_command_is_a_usage_error() {
    let output = mcpgrader(&["cli", "--", "/definitely/not/a/command"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot start"));
    let output = mcpgrader(&["cli"]);
    assert_eq!(output.status.code(), Some(3));
    let output = mcpgrader(&["cli", "--"]);
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn a_trailing_help_form_is_graded_as_the_base_command_with_a_note() {
    let good = fixture("good");
    let (plain, _) = json(&["--", &good]);
    for form in ["--help", "-h", "help"] {
        let (report, code) = json(&["--", &good, form]);
        assert_eq!(code, Some(0), "{form}");
        assert_eq!(report["grade"], plain["grade"], "{form}");
        assert_eq!(report["scoreExact"], plain["scoreExact"], "{form}");
        assert_eq!(report["findings"], plain["findings"], "{form}");
        let notes = report["probeNotes"].as_array().unwrap();
        assert!(
            notes.iter().any(|note| note
                .as_str()
                .unwrap()
                .contains(&format!("ended with `{form}`"))),
            "{form}: {notes:?}"
        );
    }
}

#[test]
fn bad_options_are_usage_errors() {
    for args in [
        &["cli", "--disable", "SEC001", "--", "true"][..],
        &["cli", "--format", "junit", "--", "true"][..],
        &["cli", "--report", "junit=x.xml", "--", "true"][..],
        &["cli", "--interactive", "--", "true"][..],
    ] {
        assert_eq!(mcpgrader(args).status.code(), Some(3), "{args:?}");
    }
}

#[test]
fn disabled_rules_are_left_out() {
    let (report, _) = json(&["--disable", "cli004", "--", &fixture("bad")]);
    assert!(!finding_ids(&report).contains(&"CLI004"));
}

#[test]
fn markdown_and_sarif_render() {
    let output = mcpgrader(&["cli", "--format", "markdown", "--", &fixture("bad")]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("grade"), "{text}");
    assert!(text.contains("CLI004"));
    assert!(text.contains("experimental"));
    assert!(text.chars().count() <= 60_000);
    let output = mcpgrader(&[
        "cli",
        "--format",
        "sarif",
        "--sarif-file",
        "README.md",
        "--",
        &fixture("bad"),
    ]);
    let sarif: Value = serde_json::from_slice(&output.stdout).unwrap();
    let run = &sarif["runs"][0];
    assert_eq!(run["tool"]["driver"]["rules"].as_array().unwrap().len(), 23);
    assert!(
        run["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["ruleId"] == "CLI004")
    );
    assert_eq!(
        run["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "README.md"
    );
}

#[test]
fn the_terminal_report_names_the_four_scores() {
    let output = mcpgrader(&["cli", "--color", "never", "--", &fixture("good")]);
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "CLI grade",
        "experimental",
        "Conventions",
        "Quality",
        "Security",
        "Performance",
    ] {
        assert!(text.contains(expected), "{expected} in {text}");
    }
    assert!(!text.contains('\u{1b}'));
}

#[test]
fn report_files_are_written_next_to_the_normal_output() {
    let dir = std::env::temp_dir().join(format!("mcpgrader-cli-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let md = dir.join("nested/report.md");
    let out = dir.join("report.json");
    let output = mcpgrader(&[
        "cli",
        "--format",
        "json",
        "--out",
        out.to_str().unwrap(),
        "--report",
        &format!("markdown={}", md.display()),
        "--",
        &fixture("good"),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stdout.is_empty());
    let report: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(report["kind"], "cli");
    assert!(
        std::fs::read_to_string(&md)
            .unwrap()
            .contains("mcpgrader cli")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Grades a real tool when it is installed. Only checks that a grade comes out and the run ends
/// in time, so a different version of the tool cannot make it flaky.
fn smoke(name: &str) {
    let Some(path) = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(name))
            .find(|candidate| candidate.is_file())
    }) else {
        eprintln!("skipping: {name} is not installed");
        return;
    };
    let started = Instant::now();
    let output = mcpgrader(&["cli", "--format", "json", "--", path.to_str().unwrap()]);
    assert!(started.elapsed() < Duration::from_secs(120));
    // 2 is "could not start": the tool may be a shim that needs its environment.
    assert!(matches!(output.status.code(), Some(0 | 2)), "{output:?}");
    if output.status.code() == Some(0) {
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(["A", "B", "C", "D", "F"].contains(&report["grade"].as_str().unwrap()));
    }
}

#[test]
fn smoke_git() {
    smoke("git");
}

#[test]
fn smoke_cargo() {
    smoke("cargo");
}

#[test]
fn an_absolute_tool_path_never_reaches_the_reports() {
    let path = fixture("good");
    assert!(Path::new(&path).is_absolute());
    let (report, _) = json(&["--", &path]);
    assert_eq!(report["cli"]["name"], "good");
    assert_eq!(report["target"]["command"][0], "good");
    for format in ["json", "markdown", "sarif", "terminal"] {
        let output = mcpgrader(&["cli", "--format", format, "--color", "never", "--", &path]);
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(!text.contains(&path), "{format}: {text}");
        assert!(!text.contains("fixtures/cli"), "{format}: {text}");
    }
    let markdown = mcpgrader(&["cli", "--format", "markdown", "--", &path]);
    assert!(String::from_utf8_lossy(&markdown.stdout).starts_with("<!-- mcpgrader-report -->"));
}

#[test]
fn a_skipped_command_is_named_and_explained() {
    let (report, _) = json(&["--", &fixture("issue72-helpcmd")]);
    assert_eq!(report["metrics"]["commandsSkipped"], 1);
    assert_eq!(report["skipped"][0]["path"], serde_json::json!(["run"]));
    assert!(
        report["skipped"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("no `help` command")
    );
    let notes = report["probeNotes"].as_array().unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0]
            .as_str()
            .unwrap()
            .starts_with("Skipped 1 listed command (run)")
    );
    let markdown = mcpgrader(&[
        "cli",
        "--format",
        "markdown",
        "--",
        &fixture("issue72-helpcmd"),
    ]);
    let markdown = String::from_utf8_lossy(&markdown.stdout).into_owned();
    assert!(markdown.contains("### Skipped commands"), "{markdown}");
    assert!(markdown.contains("`run`"), "{markdown}");
}

#[test]
fn a_format_value_list_in_a_usage_line_is_a_json_option() {
    let (report, _) = json(&["--", &fixture("issue73-usageopts")]);
    assert!(!finding_ids(&report).contains(&"CLI401"), "{report}");
}

#[test]
fn a_command_group_prefix_is_not_asked_to_have_a_version() {
    let (report, _) = json(&["--", &fixture("issue75-nested"), "pr"]);
    assert!(!finding_ids(&report).contains(&"CLI003"), "{report}");
    let notes = report["probeNotes"].as_array().unwrap();
    assert!(
        notes.iter().any(|note| note
            .as_str()
            .unwrap()
            .starts_with("Version not checked: `issue75-nested pr`")),
        "{notes:?}"
    );
    let (root, _) = json(&["--", &fixture("issue75-nested")]);
    assert!(!finding_ids(&root).contains(&"CLI003"));
    assert!(root["probeNotes"].as_array().unwrap().is_empty());
}

const THROWAWAY: &str = "a scrubbed environment and a throwaway HOME.";
const REAL_HOME: &str = "a scrubbed environment and your real HOME (--keep-home).";

fn terminal_report(args: &[&str], envs: &[(&str, &str)]) -> String {
    let mut all = vec!["cli", "--color", "never"];
    all.extend_from_slice(args);
    all.extend(["--", "__TOOL__"]);
    let tool = fixture("good");
    let all: Vec<&str> = all
        .into_iter()
        .map(|arg| {
            if arg == "__TOOL__" {
                tool.as_str()
            } else {
                arg
            }
        })
        .collect();
    let output = Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .args(&all)
        .env_remove("MCPGRADER_KEEP_HOME")
        .envs(envs.iter().copied())
        .output()
        .expect("failed to run mcpgrader");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn keep_home_changes_the_sandbox_line_and_adds_a_note() {
    let plain = terminal_report(&[], &[]);
    assert!(plain.contains(THROWAWAY), "{plain}");
    assert!(!plain.contains("--keep-home"), "{plain}");

    let kept = terminal_report(&["--keep-home"], &[]);
    assert!(kept.contains(REAL_HOME), "{kept}");
    assert!(!kept.contains(THROWAWAY), "{kept}");
    assert!(
        kept.contains("note: ran with the real HOME (--keep-home)"),
        "{kept}"
    );
}

#[test]
fn the_keep_home_environment_variable_does_the_same_unless_it_is_off() {
    let kept = terminal_report(&[], &[("MCPGRADER_KEEP_HOME", "1")]);
    assert!(kept.contains(REAL_HOME), "{kept}");
    for off in ["0", "", "off"] {
        let plain = terminal_report(&[], &[("MCPGRADER_KEEP_HOME", off)]);
        assert!(plain.contains(THROWAWAY), "{off:?}: {plain}");
    }
}

#[test]
fn the_json_report_says_keep_home_only_when_it_was_on() {
    let (plain, _) = json(&["--", &fixture("good")]);
    assert!(plain.get("keepHome").is_none());
    let (kept, _) = json(&["--keep-home", "--", &fixture("good")]);
    assert_eq!(kept["keepHome"], true);
}
