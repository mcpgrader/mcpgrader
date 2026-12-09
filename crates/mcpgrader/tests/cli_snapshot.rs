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
        assert_eq!(regraded["snapshotVersion"], env!("CARGO_PKG_VERSION"));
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
    refused(
        &write(&dir, "many.json", &many),
        "more than the limit of 200",
    );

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
    value["command"] = json!([hostile, format!("{hostile}{}", "z".repeat(200_000))]);
    value["notes"] = json!([hostile, "n".repeat(200_000)]);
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
