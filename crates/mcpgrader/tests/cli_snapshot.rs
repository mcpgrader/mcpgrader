//! `mcpgrader cli snapshot`, `check --snapshot` for a CLI snapshot, and `batch --regrade` with
//! CLI snapshots. The fixture tools are `sh` scripts, so these run on unix.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> String {
    root()
        .join("fixtures/cli")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn mcpgrader(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .args(args)
        .output()
        .expect("failed to run mcpgrader")
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mcpgrader-cli-snapshot-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Snapshot a fixture and read the file back.
fn snapshot_of(tool: &str, dir: &Path) -> (PathBuf, Value) {
    let path = dir.join(format!("{tool}.json"));
    let output = mcpgrader(&[
        "cli",
        "snapshot",
        "--out",
        path.to_str().unwrap(),
        "--",
        &fixture(tool),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    (path, value)
}

fn write(dir: &Path, name: &str, value: &Value) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
    path
}

fn check(path: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "--color",
        "never",
        "check",
        "--snapshot",
        path.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    mcpgrader(&args)
}

fn check_json(path: &Path) -> Value {
    let output = check(path, &["--format", "json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    serde_json::from_slice(&output.stdout).unwrap()
}

/// A forged or oversize snapshot is refused with exit 3 and a message containing `needle`.
fn refused(path: &Path, needle: &str) {
    let output = check(path, &["--format", "json"]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert!(output.stdout.is_empty());
    let message = stderr(&output);
    assert!(message.contains(needle), "{message}");
}

fn without_source(mut report: Value) -> Value {
    let object = report.as_object_mut().unwrap();
    object.remove("source");
    object.remove("snapshotVersion");
    object.remove("snapshotMcpgraderVersion");
    report
}

#[test]
fn a_snapshot_regrades_to_the_report_of_the_live_run() {
    let dir = dir("roundtrip");
    for tool in ["good", "bad"] {
        let path = dir.join(format!("{tool}-live.json"));
        let live = mcpgrader(&[
            "cli",
            "--format",
            "json",
            "--snapshot-out",
            path.to_str().unwrap(),
            "--report",
            &format!("markdown={}", dir.join(format!("{tool}-live.md")).display()),
            "--sarif-file",
            "README.md",
            "--report",
            &format!("sarif={}", dir.join(format!("{tool}-live.sarif")).display()),
            "--",
            &fixture(tool),
        ]);
        assert_eq!(live.status.code(), Some(0), "{}", stderr(&live));
        let live: Value = serde_json::from_slice(&live.stdout).unwrap();
        let regraded = check_json(&path);
        assert_eq!(regraded["source"], "snapshot");
        assert_eq!(regraded["snapshotVersion"], "1");
        assert_eq!(
            regraded["snapshotMcpgraderVersion"],
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(without_source(regraded), live, "{tool}");

        let markdown = check(&path, &["--format", "markdown"]);
        assert_eq!(
            String::from_utf8_lossy(&markdown.stdout),
            std::fs::read_to_string(dir.join(format!("{tool}-live.md"))).unwrap()
        );
        let sarif = check(&path, &["--format", "sarif", "--sarif-file", "README.md"]);
        let live_sarif: Value =
            serde_json::from_slice(&std::fs::read(dir.join(format!("{tool}-live.sarif"))).unwrap())
                .unwrap();
        let sarif: Value = serde_json::from_slice(&sarif.stdout).unwrap();
        assert_eq!(
            sarif["runs"][0]["results"],
            live_sarif["runs"][0]["results"]
        );
    }
}

#[test]
fn a_separate_snapshot_run_grades_the_same() {
    let dir = dir("separate");
    for tool in ["good", "bad"] {
        let (path, raw) = snapshot_of(tool, &dir);
        assert_eq!(raw["kind"], "cli");
        assert_eq!(raw["snapshotVersion"], "1");
        assert!(raw["commands"][0].get("parsed").is_none());
        let regraded = check_json(&path);
        let live = mcpgrader(&["cli", "--format", "json", "--", &fixture(tool)]);
        let live: Value = serde_json::from_slice(&live.stdout).unwrap();
        for key in [
            "grade",
            "score",
            "scoreExact",
            "findings",
            "scores",
            "caps",
            "commands",
        ] {
            assert_eq!(regraded[key], live[key], "{tool} {key}");
        }
    }
}

#[test]
fn a_snapshot_with_a_trailing_help_form_records_the_base_command_and_regrades() {
    let dir = dir("trailing-help");
    let path = dir.join("good.json");
    let good = fixture("good");
    let output = mcpgrader(&[
        "cli",
        "snapshot",
        "--out",
        path.to_str().unwrap(),
        "--",
        &good,
        "--help",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let raw: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(
        raw["command"]
            .as_array()
            .unwrap()
            .iter()
            .all(|arg| arg != "--help"),
        "{}",
        raw["command"]
    );
    assert!(raw["notes"].to_string().contains("ended with `--help`"));
    let regraded = check_json(&path);
    let live = mcpgrader(&["cli", "--format", "json", "--", &good]);
    let live: Value = serde_json::from_slice(&live.stdout).unwrap();
    for key in ["grade", "scoreExact", "findings", "commands"] {
        assert_eq!(regraded[key], live[key], "{key}");
    }
    assert!(
        regraded["probeNotes"]
            .to_string()
            .contains("ended with `--help`")
    );
}

#[test]
fn snapshot_goes_to_stdout_without_out_and_the_usage_exit_codes_hold() {
    let output = mcpgrader(&["cli", "snapshot", "--", &fixture("good")]);
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["kind"], "cli");
    assert_eq!(mcpgrader(&["cli", "snapshot"]).status.code(), Some(3));
    assert_eq!(
        mcpgrader(&["cli", "snapshot", "--", "/nonexistent/tool"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        mcpgrader(&["cli", "snapshot", "--max-depth", "x", "--", "sh"])
            .status
            .code(),
        Some(3)
    );
}

#[test]
fn check_honours_out_report_disable_and_fail_under() {
    let dir = dir("flags");
    let (path, _) = snapshot_of("bad", &dir);
    let out = dir.join("r.json");
    let md = dir.join("r.md");
    let output = check(
        &path,
        &[
            "--format",
            "json",
            "--out",
            out.to_str().unwrap(),
            "--report",
            &format!("markdown={}", md.display()),
            "--fail-under",
            "B",
        ],
    );
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(output.stdout.is_empty());
    let report: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(report["kind"], "cli");
    assert!(md.is_file());

    let first = report["findings"][0]["id"].as_str().unwrap().to_string();
    let disabled = check(&path, &["--format", "json", "--disable", &first]);
    let report: Value = serde_json::from_slice(&disabled.stdout).unwrap();
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["id"] != first.as_str())
    );
    let unknown = check(&path, &["--disable", "NOPE1"]);
    assert_eq!(unknown.status.code(), Some(3));
    let junit = check(&path, &["--format", "junit"]);
    assert_eq!(junit.status.code(), Some(3));
}

#[test]
fn an_mcp_snapshot_still_checks_as_before() {
    let path = root().join("fixtures/snapshots/good.json");
    let output = check(&path, &["--format", "json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report.get("kind").is_none() || report["kind"] != "cli");
    assert!(report["grade"].is_string());
    assert!(report.get("source").is_none());
}

#[test]
fn a_snapshot_of_another_kind_is_not_graded_as_a_cli() {
    let dir = dir("kind");
    let path = write(
        &dir,
        "s.json",
        &json!({ "kind": "other", "snapshotVersion": "1" }),
    );
    let output = check(&path, &["--format", "json"]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!text.contains("\"kind\": \"cli\""), "{text}");
    assert_ne!(output.status.code(), Some(4), "{}", stderr(&output));
}

#[test]
fn forged_arguments_are_refused() {
    let dir = dir("forged-args");
    let (_, mut value) = snapshot_of("good", &dir);
    value["commands"][1]["invocations"][0]["args"] = json!(["--delete-everything"]);
    refused(
        &write(&dir, "a.json", &value),
        "arguments the probe never uses",
    );

    let (_, mut value) = snapshot_of("good", &dir);
    value["rootHelp"][0]["args"] = json!(["rm", "-rf"]);
    refused(
        &write(&dir, "b.json", &value),
        "arguments the probe never uses",
    );

    let (_, mut value) = snapshot_of("good", &dir);
    value["unknownFlag"]["args"] = json!(["--other"]);
    refused(
        &write(&dir, "c.json", &value),
        "arguments the probe never uses",
    );
}

#[test]
fn a_command_its_parent_does_not_list_is_refused() {
    let dir = dir("ghost");
    let (_, mut value) = snapshot_of("good", &dir);
    let mut ghost = value["commands"][1].clone();
    ghost["path"] = json!(["ghost"]);
    ghost["invocations"][0]["args"] = json!(["ghost", "--help"]);
    value["commands"].as_array_mut().unwrap().push(ghost);
    refused(
        &write(&dir, "a.json", &value),
        "not listed in the help of its parent",
    );

    let (_, mut value) = snapshot_of("good", &dir);
    let mut orphan = value["commands"][1].clone();
    orphan["path"] = json!(["a", "b"]);
    value["commands"].as_array_mut().unwrap().push(orphan);
    refused(&write(&dir, "b.json", &value), "has no parent");

    let (_, mut value) = snapshot_of("good", &dir);
    let mut named = value["commands"][1].clone();
    named["path"] = json!(["bad name!"]);
    value["commands"].as_array_mut().unwrap().push(named);
    refused(
        &write(&dir, "c.json", &value),
        "not listed in the help of its parent",
    );
}

#[test]
fn forged_derived_data_is_ignored() {
    let dir = dir("derived");
    let (path, mut value) = snapshot_of("bad", &dir);
    let honest = check_json(&path);
    value["discovered"] = json!(999);
    value["versionText"] = json!("forged 9.9.9");
    value["commands"][0]["parsed"] = json!({
        "framework": "clap", "confidence": "high", "usage": "x", "description": "A perfect tool",
        "commands": [{ "name": "ghost", "description": "never probed" }],
        "options": [], "longFlags": ["--json"]
    });
    value["commands"][0]["skipped"] = json!("forged");
    let forged = check_json(&write(&dir, "f.json", &value));
    assert_eq!(forged, honest);
}

#[test]
fn oversize_and_overfull_snapshots_are_refused() {
    let dir = dir("limits");
    let (_, value) = snapshot_of("good", &dir);

    let mut big_stream = value.clone();
    big_stream["rootHelp"][0]["stdout"] = json!("x".repeat(256 * 1024 + 1));
    refused(
        &write(&dir, "stream.json", &big_stream),
        "captured output over 256 KiB",
    );

    let mut at_limit = value.clone();
    at_limit["unknownFlag"]["stderr"] = json!("x".repeat(256 * 1024));
    let output = check(
        &write(&dir, "at-limit.json", &at_limit),
        &["--format", "json"],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));

    let mut big_file = value.clone();
    big_file["notes"] = json!(["y".repeat(5 * 1024 * 1024)]);
    refused(&write(&dir, "file.json", &big_file), "larger than 5 MiB");

    let mut many = value.clone();
    let command = many["commands"][1].clone();
    many["commands"] = json!(vec![command; 201]);
    refused(&write(&dir, "many.json", &many), "than the limit of 200");

    let mut runs = value.clone();
    let run = runs["commands"][1]["invocations"][0].clone();
    runs["commands"][1]["invocations"] = json!(vec![run; 5]);
    refused(&write(&dir, "runs.json", &runs), "runs of one command");
}

#[test]
fn the_snapshot_version_is_checked() {
    let dir = dir("version");
    let (_, value) = snapshot_of("good", &dir);
    let mut wrong = value.clone();
    wrong["snapshotVersion"] = json!("2");
    refused(
        &write(&dir, "wrong.json", &wrong),
        "unsupported snapshotVersion `2`",
    );
    let mut missing = value;
    missing.as_object_mut().unwrap().remove("snapshotVersion");
    refused(
        &write(&dir, "missing.json", &missing),
        "unsupported snapshotVersion",
    );
}

#[test]
fn missing_fields_do_not_panic() {
    let dir = dir("missing");
    let minimal = json!({ "kind": "cli", "snapshotVersion": "1" });
    let output = check(&write(&dir, "min.json", &minimal), &["--format", "json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let wrong_type = json!({ "kind": "cli", "snapshotVersion": "1", "commands": "no" });
    let output = check(
        &write(&dir, "type.json", &wrong_type),
        &["--format", "json"],
    );
    assert_eq!(output.status.code(), Some(3));
    assert!(stderr(&output).contains("not a valid CLI snapshot"));
    let (_, mut value) = snapshot_of("good", &dir);
    value.as_object_mut().unwrap().remove("commands");
    value.as_object_mut().unwrap().remove("rootHelp");
    value.as_object_mut().unwrap().remove("noArgs");
    value.as_object_mut().unwrap().remove("rootHelpMs");
    value.as_object_mut().unwrap().remove("version");
    let output = check(&write(&dir, "gone.json", &value), &["--format", "json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}

fn assert_clean(value: &Value) {
    match value {
        Value::String(text) => assert!(
            !text.chars().any(|c| c.is_control() && c != '\n'),
            "uncleaned: {text:?}"
        ),
        Value::Array(items) => items.iter().for_each(assert_clean),
        Value::Object(map) => map.values().for_each(assert_clean),
        _ => {}
    }
}

#[test]
fn hostile_strings_come_out_cleaned() {
    let dir = dir("hostile");
    let (_, mut value) = snapshot_of("good", &dir);
    let hostile = "\u{1b}[31mred\u{1b}]0;title\u{7}\u{202e}evil\u{0}";
    value["name"] = json!(hostile);
    value["command"] = json!([hostile, format!("{hostile}{}", "z".repeat(300))]);
    value["notes"] = json!([hostile, "n".repeat(300)]);
    value["errors"] = json!([hostile]);
    let help = value["rootHelp"][0]["stdout"].as_str().unwrap().to_string();
    value["rootHelp"][0]["stdout"] = json!(format!("{help}\n{hostile}\n"));
    value["commands"][0]["invocations"] = json!([]);
    value["version"][0]["stdout"] = json!(format!("good 1.2.3 {hostile}\n"));
    let path = write(&dir, "h.json", &value);

    let report = check_json(&path);
    assert_clean(&report);
    for format in ["terminal", "markdown", "sarif"] {
        let output = check(&path, &["--format", format]);
        assert_eq!(output.status.code(), Some(0), "{format}");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            !text.contains('\u{1b}'),
            "{format}: escape sequence in output"
        );
        assert!(!text.contains('\u{202e}'), "{format}");
        assert!(!text.contains('\u{7}'), "{format}");
    }
}

#[test]
fn batch_regrade_handles_a_directory_of_cli_and_mcp_snapshots() {
    let dir = dir("batch");
    for tool in ["good", "bad"] {
        let sub = dir.join(format!("cli-{tool}"));
        std::fs::create_dir_all(&sub).unwrap();
        let (path, _) = snapshot_of(tool, &sub);
        std::fs::rename(path, sub.join("snapshot.json")).unwrap();
    }
    let mcp = dir.join("mcp-good");
    std::fs::create_dir_all(&mcp).unwrap();
    std::fs::copy(
        root().join("fixtures/snapshots/good.json"),
        mcp.join("snapshot.json"),
    )
    .unwrap();

    let output = mcpgrader(&["batch", "--regrade", dir.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));

    let report: Value =
        serde_json::from_slice(&std::fs::read(dir.join("cli-bad/report.json")).unwrap()).unwrap();
    assert_eq!(report["kind"], "cli");
    assert_eq!(report["source"], "snapshot");
    assert!(dir.join("cli-bad/report.md").is_file());
    assert!(dir.join("mcp-good/report.md").is_file());

    let index: Vec<Value> =
        serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
    assert_eq!(index.len(), 3);
    let row = |name: &str| index.iter().find(|row| row["name"] == name).unwrap();
    let cli = row("cli-bad");
    assert_eq!(cli["kind"], "cli");
    assert_eq!(cli["grade"], report["grade"]);
    assert_eq!(cli["score"], report["score"]);
    assert_eq!(cli["scoreExact"], report["scoreExact"]);
    assert_eq!(cli["scores"], report["scores"]);
    assert_eq!(cli["toolsCount"], report["metrics"]["commandsProbed"]);
    assert_eq!(cli["tokens"], report["metrics"]["rootHelpTokens"]);
    assert_eq!(cli["target"]["type"], "stdio");
    assert!(cli["findingCounts"]["error"].is_u64());
    assert!(cli["findingCounts"]["warning"].is_u64());
    assert!(cli["findingCounts"]["info"].is_u64());
    assert_eq!(row("mcp-good")["kind"], "mcp");

    let forged = dir.join("cli-bad/snapshot.json");
    let mut value: Value = serde_json::from_slice(&std::fs::read(&forged).unwrap()).unwrap();
    value["rootHelp"][0]["args"] = json!(["--evil"]);
    std::fs::write(&forged, serde_json::to_vec(&value).unwrap()).unwrap();
    let output = mcpgrader(&["batch", "--regrade", dir.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    let index: Vec<Value> =
        serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
    assert_eq!(index.len(), 3);
    let failed = index.iter().find(|row| row["name"] == "cli-bad").unwrap();
    assert_eq!(failed["kind"], "cli");
    assert!(failed["grade"].is_null());
    let error = failed["error"].as_str().unwrap();
    assert!(error.contains("arguments the probe never uses"), "{error}");
    assert!(!error.contains("mcpgrader-cli-snapshot"), "{error}");
    assert!(dir.join("cli-bad/error.txt").is_file());
    assert!(!dir.join("cli-bad/report.json").exists());
    for ok in ["cli-good", "mcp-good"] {
        let row = index.iter().find(|row| row["name"] == ok).unwrap();
        assert!(!row["grade"].is_null(), "{ok}");
        assert!(dir.join(ok).join("report.json").is_file());
    }
}

/// A minimal snapshot of a tool whose root help failed, like the forgeries under review.
fn minimal(cut: bool) -> Value {
    json!({
        "kind": "cli", "snapshotVersion": "1", "mcpgraderVersion": "x",
        "command": ["foo"], "name": "foo",
        "rootHelp": [{ "args": ["--help"], "exitCode": 1, "stdout": "", "stderr": "",
                       "durationMs": 5, "cutByBudget": cut }],
        "unknownFlag": { "args": ["--mcpgrader-probe-unknown-flag"], "exitCode": 0,
                         "stdout": "", "stderr": "", "durationMs": 5 },
        "commands": [{ "path": [], "invocations": [] }]
    })
}

#[test]
fn a_forged_cut_by_budget_cannot_hide_findings() {
    let dir = dir("cut");
    let honest = check_json(&write(&dir, "b.json", &minimal(false)));
    assert!(
        honest["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == "CLI001")
    );
    let note = "marked as cut by the time limit";
    refused(&write(&dir, "a.json", &minimal(true)), note);

    let mut timed_out = minimal(true);
    timed_out["truncated"] = json!(true);
    timed_out["rootHelp"][0]["timedOut"] = json!(true);
    refused(&write(&dir, "t.json", &timed_out), note);

    // Truncated, so a cut run is allowed, but a later run that was not cut is not.
    let mut gap = minimal(true);
    gap["truncated"] = json!(true);
    refused(&write(&dir, "gap.json", &gap), "follows one that was cut");

    let mut suffix = minimal(true);
    suffix["truncated"] = json!(true);
    suffix["unknownFlag"]["cutByBudget"] = json!(true);
    let report = check_json(&write(&dir, "ok.json", &suffix));
    assert!(report["findings"].is_array());
}

#[test]
fn recorded_facts_the_probe_cannot_produce_are_refused() {
    let dir = dir("facts");
    let (_, good) = snapshot_of("good", &dir);

    let mut timing = good.clone();
    timing["rootHelpMs"] = json!(0);
    check_json(&write(&dir, "zero.json", &timing));
    let fastest = good["rootHelp"]
        .as_array()
        .unwrap()
        .iter()
        .map(|run| run["durationMs"].as_u64().unwrap())
        .min()
        .unwrap();
    timing["rootHelpMs"] = json!(fastest + 1);
    refused(&write(&dir, "slow.json", &timing), "timing does not match");

    let mut no_run = minimal(false);
    no_run["rootHelpMs"] = json!(1);
    refused(&write(&dir, "none.json", &no_run), "timing does not match");

    let mut dropped = good.clone();
    dropped.as_object_mut().unwrap().remove("noArgs");
    refused(&write(&dir, "noargs.json", &dropped), "no-arguments run");

    let mut extra = minimal(false);
    extra["noArgs"] = json!({ "args": [], "exitCode": 0, "stdout": "", "stderr": "" });
    refused(&write(&dir, "extra.json", &extra), "no-arguments run");

    let mut version = good.clone();
    version["version"] = json!([{ "args": ["version"], "exitCode": 0, "stdout": "1.0.0",
                                   "stderr": "", "durationMs": 1 }]);
    let help = version["rootHelp"][0]["stdout"]
        .as_str()
        .unwrap()
        .to_string();
    if !help.contains("  version") {
        refused(&write(&dir, "ver.json", &version), "version run used");
    }
    let mut dash_v = minimal(false);
    dash_v["version"] = json!([{ "args": ["-V"], "exitCode": 0, "stdout": "", "stderr": "" }]);
    refused(&write(&dir, "dashv.json", &dash_v), "version run used");
}

#[test]
fn a_snapshot_cannot_make_the_reader_allocate_what_it_describes() {
    let dir = dir("amplify");
    let mut text = String::from("{\"kind\":\"cli\",\"snapshotVersion\":\"1\",\"commands\":[");
    while text.len() < 5 * 1024 * 1024 - 8 {
        text.push_str("{},");
    }
    text.push_str("{}]}");
    let path = dir.join("c.json");
    std::fs::write(&path, text).unwrap();
    refused(&path, "more commands than the limit of 200");

    let mut notes = String::from("{\"kind\":\"cli\",\"snapshotVersion\":\"1\",\"notes\":[");
    while notes.len() < 5 * 1024 * 1024 - 8 {
        notes.push_str("\"a\",");
    }
    notes.push_str("\"a\"]}");
    let path = dir.join("g.json");
    std::fs::write(&path, notes).unwrap();
    refused(&path, "more notes or errors than the limit of 50");

    let (_, mut value) = snapshot_of("good", &dir);
    value["name"] = json!("n".repeat(201));
    refused(&write(&dir, "name.json", &value), "over the size limits");
    let (_, mut value) = snapshot_of("good", &dir);
    value["errors"] = json!(["e".repeat(401)]);
    refused(&write(&dir, "err.json", &value), "400 bytes");
}

#[test]
fn flags_that_do_not_apply_to_a_cli_snapshot_are_refused() {
    let dir = dir("flags-na");
    let (path, _) = snapshot_of("good", &dir);
    for flag in [
        &["--locked"][..],
        &["--no-locked"],
        &["--lockfile", "x.lock"],
        &["--config", "x.toml"],
        &["--no-config"],
    ] {
        let output = check(&path, flag);
        assert_eq!(output.status.code(), Some(3), "{flag:?}");
        assert!(stderr(&output).contains("do not apply to a CLI snapshot"));
    }
}

#[test]
fn batch_regrade_turns_every_bad_directory_into_a_failed_row() {
    let dir = dir("batch-bad");
    let (_, good) = snapshot_of("good", &dir);
    let put = |name: &str, bytes: &[u8]| {
        let sub = dir.join(name);
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("snapshot.json"), bytes).unwrap();
    };
    put("ok", &serde_json::to_vec(&good).unwrap());
    put("not-json", b"this is not json \x1b[31m");
    put("not-utf8", &[0xff, 0xfe, 0x00, 0x80]);
    put("dup-kind", br#"{"kind":"cli","kind":"cli"}"#);
    put("mcp-bad", br#"{"tools": 5}"#);
    let mut big = String::from("{\"kind\":\"cli\",\"pad\":\"");
    big.push_str(&"x".repeat(5 * 1024 * 1024));
    big.push_str("\"}");
    put("big", big.as_bytes());
    put("a\u{1b}b", br#"{"kind":"cli"}"#);

    let output = mcpgrader(&["batch", "--regrade", dir.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    let index: Vec<Value> =
        serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
    let row = |name: &str| {
        index
            .iter()
            .find(|row| row["name"] == name)
            .unwrap_or_else(|| panic!("no row {name}: {index:?}"))
    };
    assert!(!row("ok")["grade"].is_null());
    for name in ["not-json", "not-utf8", "dup-kind", "mcp-bad", "big"] {
        let row = row(name);
        assert!(row["grade"].is_null(), "{name}");
        assert_eq!(row["errorKind"], "invalid_snapshot", "{name}");
        let error = row["error"].as_str().unwrap();
        assert!(!error.contains("mcpgrader-cli-snapshot"), "{name}: {error}");
        assert!(!error.chars().any(char::is_control), "{name}: {error}");
        assert!(dir.join(name).join("error.txt").is_file());
    }
    assert!(row("not-json").get("kind").is_none());
    assert!(row("mcp-bad").get("kind").is_none());
    assert_eq!(row("big")["kind"], "cli");
    assert!(
        index
            .iter()
            .all(|row| { !row["name"].as_str().unwrap().chars().any(char::is_control) })
    );
    assert_eq!(index.len(), 7);
}

#[test]
fn batch_regrade_never_follows_symlinks() {
    use std::os::unix::fs::symlink;
    let dir = dir("symlinks");
    let outside = dir.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let (_, good) = snapshot_of("good", &outside);
    let victim = outside.join("victim.txt");
    std::fs::write(&victim, "keep me").unwrap();
    let mcp_victim = outside.join("mcp-victim.txt");
    std::fs::write(&mcp_victim, "keep me too").unwrap();
    let batch = dir.join("batch");
    let make = |name: &str| {
        let sub = batch.join(name);
        std::fs::create_dir_all(&sub).unwrap();
        sub
    };

    // A symlinked snapshot.json.
    symlink(
        outside.join("good.json"),
        make("linked").join("snapshot.json"),
    )
    .unwrap();
    // Output files that are symlinks to files outside the directory.
    let cli_dir = make("cli");
    std::fs::write(
        cli_dir.join("snapshot.json"),
        serde_json::to_vec(&good).unwrap(),
    )
    .unwrap();
    symlink(&victim, cli_dir.join("report.json")).unwrap();
    symlink(&victim, cli_dir.join("report.md")).unwrap();
    let mcp_dir = make("mcp");
    std::fs::copy(
        root().join("fixtures/snapshots/good.json"),
        mcp_dir.join("snapshot.json"),
    )
    .unwrap();
    symlink(&mcp_victim, mcp_dir.join("report.json")).unwrap();
    symlink(&mcp_victim, mcp_dir.join("report.md")).unwrap();
    // A directory that is a symlink.
    symlink(&cli_dir, batch.join("dirlink")).unwrap();

    let output = mcpgrader(&["batch", "--regrade", batch.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep me");
    assert_eq!(std::fs::read_to_string(&mcp_victim).unwrap(), "keep me too");
    for file in [cli_dir.join("report.json"), mcp_dir.join("report.md")] {
        assert!(!file.symlink_metadata().unwrap().file_type().is_symlink());
    }
    let index: Vec<Value> =
        serde_json::from_slice(&std::fs::read(batch.join("index.json")).unwrap()).unwrap();
    let names: Vec<&str> = index.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(index.len(), 3, "{names:?}");
    assert!(!names.contains(&"dirlink"));
    let linked = index.iter().find(|r| r["name"] == "linked").unwrap();
    assert!(linked["grade"].is_null());
    assert!(linked["error"].as_str().unwrap().contains("symbolic link"));
}

#[test]
fn a_regraded_report_shows_the_skipped_note_once() {
    let dir = dir("skipped-note");
    let (path, value) = snapshot_of("issue72-helpcmd", &dir);
    assert_eq!(value["notes"].as_array().unwrap().len(), 1, "{value}");
    let live = mcpgrader(&["cli", "--format", "json", "--", &fixture("issue72-helpcmd")]);
    let live: Value = serde_json::from_slice(&live.stdout).unwrap();
    let regraded = check_json(&path);
    assert_eq!(regraded["probeNotes"], live["probeNotes"]);
    assert_eq!(regraded["probeNotes"].as_array().unwrap().len(), 1);
    assert_eq!(regraded["skipped"], live["skipped"]);

    // A snapshot without the note (an older one) still gets it in the report, once.
    let mut older = value.clone();
    older["notes"] = json!([]);
    let older = write(&dir, "older.json", &older);
    assert_eq!(check_json(&older)["probeNotes"], live["probeNotes"]);
}

#[test]
fn keep_home_is_recorded_in_the_snapshot_and_survives_regrading() {
    let dir = dir("keep-home");
    let (_, plain) = snapshot_of("good", &dir);
    assert!(plain.get("keepHome").is_none());

    let path = dir.join("kept.json");
    let output = mcpgrader(&[
        "cli",
        "snapshot",
        "--keep-home",
        "--out",
        path.to_str().unwrap(),
        "--",
        &fixture("good"),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let snapshot: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(snapshot["keepHome"], true);

    let report = check_json(&path);
    assert_eq!(report["keepHome"], true);
    let notes = report["probeNotes"].as_array().unwrap();
    assert!(
        notes
            .iter()
            .any(|note| note.as_str().unwrap().starts_with("ran with the real HOME")),
        "{notes:?}"
    );
    let terminal = check(&path, &[]);
    let text = String::from_utf8_lossy(&terminal.stdout);
    assert!(text.contains("your real HOME (--keep-home)"), "{text}");
}
