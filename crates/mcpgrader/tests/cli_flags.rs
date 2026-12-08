//! End-to-end tests of CLI flags and exit codes that the other test files leave out:
//! `--fail-under` at the threshold, every `--format` written with `--out`, `--no-config`
//! against an implicit `./mcpgrader.toml`, config `disable` and severity overrides,
//! the `--allow-*` flags, and exit code 4.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use serde_json::{Value, json};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/snapshots")
        .join(name)
}

fn path_str(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// A fresh, empty directory in cargo's per-target scratch space, used as the working
/// directory so that no stray `mcpgrader.toml` is picked up.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("cliflags-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("failed to run mcpgrader")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json_stdout(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| panic!("{e}: {output:?}"))
}

fn finding_ids(report: &Value) -> Vec<&str> {
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect()
}

fn fixture_server() -> PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(build_fixture_server).clone()
}

fn build_fixture_server() -> PathBuf {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let output = Command::new(cargo)
        .args([
            "build",
            "-q",
            "-p",
            "mcpgrader-fixture-server",
            "--message-format=json",
        ])
        .output()
        .expect("failed to run cargo build");
    assert!(output.status.success(), "building fixture-server failed");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|msg| {
            let is_fixture = msg["target"]["name"] == "fixture-server";
            let exe = msg["executable"].as_str()?;
            is_fixture.then(|| PathBuf::from(exe))
        })
        .expect("cargo did not report the fixture-server executable")
}

// --fail-under ---------------------------------------------------------------------------

#[test]
fn fail_under_passes_at_the_threshold_and_fails_one_grade_below_it() {
    // sloppy.json grades D, so D is "at the threshold" and C is one step above the grade.
    let dir = scratch("fail-under");
    let sloppy = path_str(&fixture("sloppy.json")).to_string();
    let grade = json_stdout(&run_in(
        &dir,
        &["check", "--snapshot", &sloppy, "--format", "json"],
    ))["grade"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(grade, "D", "the fixture's grade changed; update this test");

    let exit = |threshold: &str| {
        run_in(
            &dir,
            &["check", "--snapshot", &sloppy, "--fail-under", threshold],
        )
        .status
        .code()
    };
    assert_eq!(exit("F"), Some(0), "F is below D, so D passes");
    assert_eq!(exit("D"), Some(0), "a grade equal to the threshold passes");
    assert_eq!(exit("C"), Some(1), "D is below C, so the run must fail");
    assert_eq!(exit("A"), Some(1));
}

// --format with --out ----------------------------------------------------------------------

#[test]
fn every_format_written_with_out_is_a_parseable_file() {
    let dir = scratch("formats");
    let malicious = path_str(&fixture("malicious.json")).to_string();
    let write = |format: &str, file: &str| -> String {
        let path = dir.join(file);
        let output = run_in(
            &dir,
            &[
                "check",
                "--snapshot",
                &malicious,
                "--format",
                format,
                "--out",
                path_str(&path),
            ],
        );
        assert_eq!(output.status.code(), Some(0), "{format}: {output:?}");
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{format}: {e}"))
    };

    let json: Value = serde_json::from_str(&write("json", "r.json")).expect("json is valid JSON");
    assert_eq!(json["schemaVersion"], "2");
    assert_eq!(json["grade"], "F");

    let sarif: Value = serde_json::from_str(&write("sarif", "r.sarif")).expect("sarif is JSON");
    assert_eq!(sarif["version"], "2.1.0");
    let runs = sarif["runs"].as_array().expect("sarif has `runs`");
    assert!(!runs.is_empty(), "sarif has no runs");
    let results = runs[0]["results"].as_array().expect("run has `results`");
    assert!(
        results.iter().any(|r| r["ruleId"] == "SEC001"),
        "SEC001 missing from the sarif results"
    );

    let markdown = write("markdown", "r.md");
    assert!(
        markdown.starts_with("<!-- mcpgrader-report -->"),
        "{markdown}"
    );
    assert!(markdown.contains("SEC001"), "{markdown}");

    let junit = write("junit", "r.xml");
    assert!(junit.starts_with("<?xml"), "{junit}");
    assert!(junit.trim_end().ends_with("</testsuites>"), "{junit}");
    assert_eq!(
        junit.matches("<testsuite ").count(),
        junit.matches("</testsuite>").count(),
        "unbalanced <testsuite> tags"
    );
    assert!(
        junit.contains("<failure"),
        "a malicious server must produce failed test cases: {junit}"
    );
    assert!(
        !junit.contains("failures=\"0\"></testsuites>"),
        "the total failure count must not be zero"
    );
}

// --no-config and the implicit config ---------------------------------------------------------

const GRADING_CONFIG: &str = r#"[grading]
fail_under = "A"
disable = ["QUAL005"]
severity = { SPEC005 = "info" }
"#;

#[test]
fn an_implicit_config_applies_and_no_config_ignores_it() {
    let dir = scratch("implicit-vs-no-config");
    std::fs::write(dir.join("mcpgrader.toml"), GRADING_CONFIG).unwrap();
    let sloppy = path_str(&fixture("sloppy.json")).to_string();

    let implicit = run_in(&dir, &["check", "--snapshot", &sloppy, "--format", "json"]);
    // The config's fail_under = "A" fails a sloppy server.
    assert_eq!(implicit.status.code(), Some(1), "{implicit:?}");
    let report = json_stdout(&implicit);
    assert_eq!(report["configFile"], "./mcpgrader.toml");
    assert_eq!(report["failUnder"], "A");
    assert_eq!(report["failUnderSource"], "config");
    assert_eq!(report["severityOverrides"], json!({ "SPEC005": "info" }));
    assert!(
        !finding_ids(&report).contains(&"QUAL005"),
        "a disabled rule must not report"
    );

    let ignored = run_in(
        &dir,
        &[
            "check",
            "--no-config",
            "--snapshot",
            &sloppy,
            "--format",
            "json",
        ],
    );
    assert_eq!(ignored.status.code(), Some(0), "{ignored:?}");
    let report = json_stdout(&ignored);
    for key in [
        "configFile",
        "failUnder",
        "failUnderSource",
        "severityOverrides",
    ] {
        assert!(
            report.get(key).is_none(),
            "--no-config left `{key}` in the report"
        );
    }
    assert!(
        finding_ids(&report).contains(&"QUAL005"),
        "--no-config must not disable QUAL005"
    );
    let spec005 = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "SPEC005")
        .expect("sloppy.json has SPEC005");
    assert_ne!(spec005["severity"], "info");
}

#[test]
fn a_cli_fail_under_beats_the_implicit_configs_and_is_reported_as_cli() {
    let dir = scratch("implicit-fail-under");
    std::fs::write(dir.join("mcpgrader.toml"), GRADING_CONFIG).unwrap();
    let output = run_in(
        &dir,
        &[
            "check",
            "--snapshot",
            path_str(&fixture("sloppy.json")),
            "--fail-under",
            "F",
            "--format",
            "json",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(json_stdout(&output)["failUnderSource"], "cli");
}

fn run_with_token(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .current_dir(dir)
        .env("TOKEN", "topsecret-value-456")
        .arg("--no-raw")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn an_implicit_config_with_a_variable_in_the_server_env_is_a_usage_error() {
    let dir = scratch("implicit-var-env");
    std::fs::write(
        dir.join("mcpgrader.toml"),
        "[server]\ncommand = [\"definitely-not-a-real-command\"]\nenv = { API_KEY = \"${TOKEN}\" }\n",
    )
    .unwrap();
    let output = run_with_token(&dir, &[]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let text = stderr(&output);
    assert!(text.contains("needs an explicit --config"), "{text}");
    assert!(!text.contains("topsecret-value-456"), "{text}");
    // With --config the same file is allowed (the command then fails to start: exit 2).
    let output = run_with_token(&dir, &["--config", "mcpgrader.toml"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!stderr(&output).contains("topsecret-value-456"));
}

#[test]
fn a_variable_in_the_server_command_is_never_expanded() {
    // `${VAR}` is only read from `env` and `headers` values; in `command` it stays literal text,
    // so even an implicit config cannot use it to pull the environment into a process line.
    let dir = scratch("implicit-var-command");
    std::fs::write(
        dir.join("mcpgrader.toml"),
        "[server]\ncommand = [\"definitely-not-a-real-command\", \"${TOKEN}\"]\n",
    )
    .unwrap();
    let output = run_with_token(&dir, &[]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let everything = format!(
        "{}{}",
        stderr(&output),
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(!everything.contains("topsecret-value-456"), "{everything}");
    assert!(everything.contains("${TOKEN}"), "{everything}");
}

// --config with disable and severity overrides -------------------------------------------------

#[test]
fn config_overrides_are_recorded_with_each_findings_default_severity_and_disable_removes_rules() {
    let dir = scratch("config-explicit");
    let config = dir.join("custom.toml");
    std::fs::write(
        &config,
        "[grading]\ndisable = [\"MIG001\", \"qual005\"]\nseverity = { SPEC005 = \"error\", QUAL001 = \"info\" }\n",
    )
    .unwrap();
    let output = run_in(
        &dir,
        &[
            "check",
            "--snapshot",
            path_str(&fixture("sloppy.json")),
            "--config",
            path_str(&config),
            "--format",
            "json",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report = json_stdout(&output);
    assert_eq!(
        report["severityOverrides"],
        json!({ "SPEC005": "error", "QUAL001": "info" })
    );
    assert_eq!(report["configFile"], path_str(&config));

    let ids = finding_ids(&report);
    for disabled in ["MIG001", "QUAL005"] {
        assert!(
            !ids.contains(&disabled),
            "{disabled} still reported: {ids:?}"
        );
    }
    assert!(ids.contains(&"MIG002"), "only the named rules are disabled");

    let findings = report["findings"].as_array().unwrap();
    let of = |id: &'static str| findings.iter().filter(move |f| f["id"] == id);
    assert!(of("SPEC005").count() > 0 && of("QUAL001").count() > 0);
    for finding in of("SPEC005") {
        assert_eq!(finding["severity"], "error");
        assert_eq!(finding["defaultSeverity"], "warn", "{finding}");
    }
    for finding in of("QUAL001") {
        assert_eq!(finding["severity"], "info");
        assert!(finding["defaultSeverity"].is_string(), "{finding}");
    }
    // A finding the config did not touch records no default.
    assert!(of("QUAL002").all(|f| f.get("defaultSeverity").is_none()));
    // Raising SPEC005 to an error is what caps the grade.
    assert!(
        report["caps"][0].as_str().unwrap().contains("SPEC005"),
        "{}",
        report["caps"]
    );
}

// --allow-destructive and --allow-side-effects ----------------------------------------------------

/// A callable fixture server with one tool carrying `annotations`, and a config that lists a
/// fixture for it. Returns the directory to run in.
fn call_setup(name: &str, annotations: Option<Value>) -> PathBuf {
    let dir = scratch(name);
    let mut tool = json!({
        "name": "act",
        "description": "Does one thing to the issue tracker and returns a short confirmation.",
        "inputSchema": { "type": "object", "properties": {} }
    });
    if let Some(annotations) = annotations {
        tool["annotations"] = annotations;
    }
    let tools = dir.join("tools.json");
    std::fs::write(&tools, json!([tool]).to_string()).unwrap();
    let server = fixture_server();
    let command = [path_str(&server), "--tools", path_str(&tools), "--callable"];
    let text = format!(
        "[server]\ncommand = {}\n\n[[probe.fixture]]\ntool = \"act\"\nargs = {{}}\ncalls = 1\n",
        serde_json::to_string(&command).unwrap()
    );
    std::fs::write(dir.join("mcpgrader.toml"), text).unwrap();
    dir
}

/// Run the config's server and return (was the tool called, stderr).
fn called(dir: &Path, flags: &[&str]) -> (bool, String) {
    let mut args = vec!["--config", "mcpgrader.toml", "--format", "json"];
    args.extend_from_slice(flags);
    let output = run_in(dir, &args);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = stderr(&output);
    let called = text.contains("mcpgrader: calling act ");
    assert_ne!(
        called,
        text.contains("mcpgrader: not calling act"),
        "exactly one of calling / not calling must be announced: {text}"
    );
    (called, text)
}

#[test]
fn the_allow_flags_lift_exactly_the_refusals_they_name() {
    // No annotations: destructiveHint defaults to true and nothing says it is safe to repeat,
    // so both gates refuse.
    let dir = call_setup("allow-plain", None);

    let (was_called, text) = called(&dir, &[]);
    assert!(!was_called, "{text}");
    assert!(
        text.contains("pass --allow-destructive and --allow-side-effects to call it anyway"),
        "{text}"
    );

    let (was_called, text) = called(&dir, &["--allow-destructive"]);
    assert!(
        !was_called,
        "--allow-destructive alone must not open the side-effect gate: {text}"
    );
    assert!(
        text.contains("pass --allow-side-effects to call it anyway"),
        "{text}"
    );
    assert!(!text.contains("--allow-destructive"), "{text}");

    let (was_called, text) = called(&dir, &["--allow-side-effects"]);
    assert!(
        !was_called,
        "--allow-side-effects alone must not open the destructive gate: {text}"
    );
    assert!(
        text.contains("pass --allow-destructive to call it anyway"),
        "{text}"
    );
    assert!(!text.contains("--allow-side-effects"), "{text}");

    let (was_called, text) = called(&dir, &["--allow-destructive", "--allow-side-effects"]);
    assert!(was_called, "{text}");
    assert!(
        text.contains("mcpgrader: calling act 2 times (1 warm-up)"),
        "{text}"
    );
}

#[test]
fn a_non_destructive_tool_that_is_not_idempotent_needs_only_allow_side_effects() {
    let dir = call_setup(
        "allow-side-effects",
        Some(json!({ "destructiveHint": false })),
    );
    let (was_called, text) = called(&dir, &[]);
    assert!(!was_called, "{text}");
    assert!(
        text.contains("pass --allow-side-effects to call it anyway"),
        "{text}"
    );
    assert!(!text.contains("--allow-destructive"), "{text}");
    let (was_called, text) = called(&dir, &["--allow-side-effects"]);
    assert!(was_called, "{text}");
}

#[test]
fn a_tool_that_claims_read_only_and_destructive_needs_allow_destructive() {
    let dir = call_setup(
        "allow-contradiction",
        Some(json!({ "readOnlyHint": true, "destructiveHint": true })),
    );
    let (was_called, text) = called(&dir, &[]);
    assert!(!was_called, "{text}");
    assert!(
        text.contains("both readOnlyHint: true and destructiveHint: true"),
        "{text}"
    );
    assert!(
        text.contains("pass --allow-destructive to call it anyway"),
        "{text}"
    );
    let (was_called, text) = called(&dir, &["--allow-destructive"]);
    assert!(was_called, "{text}");
}

#[test]
fn a_read_only_or_idempotent_tool_is_called_without_any_allow_flag() {
    for (name, annotations) in [
        ("allow-read-only", json!({ "readOnlyHint": true })),
        (
            "allow-idempotent",
            json!({ "destructiveHint": false, "idempotentHint": true }),
        ),
    ] {
        let dir = call_setup(name, Some(annotations));
        let (was_called, text) = called(&dir, &[]);
        assert!(was_called, "{name}: {text}");
    }
}

#[test]
fn the_allow_flags_are_accepted_by_check_and_change_nothing_without_fixtures() {
    // They are parse-level no-ops for a snapshot: no server is started, no tool is called.
    let dir = scratch("allow-check");
    let snapshot = path_str(&fixture("good.json")).to_string();
    let plain = run_in(
        &dir,
        &["check", "--snapshot", &snapshot, "--format", "json"],
    );
    let allowed = run_in(
        &dir,
        &[
            "--allow-destructive",
            "--allow-side-effects",
            "check",
            "--snapshot",
            &snapshot,
            "--format",
            "json",
        ],
    );
    assert_eq!(allowed.status.code(), Some(0), "{allowed:?}");
    assert_eq!(json_stdout(&plain), json_stdout(&allowed));
    assert!(
        !stderr(&allowed).contains("calling"),
        "{}",
        stderr(&allowed)
    );
}

// Exit code 4 -----------------------------------------------------------------------------------

#[test]
fn an_out_path_that_cannot_be_written_is_an_internal_error_with_exit_4() {
    let dir = scratch("exit-4");
    let snapshot = path_str(&fixture("good.json")).to_string();

    // The parent of the report is a regular file, so the directory cannot be created.
    let file = dir.join("a-file");
    std::fs::write(&file, "x").unwrap();
    let under_a_file = file.join("sub/report.json");
    let output = run_in(
        &dir,
        &[
            "check",
            "--snapshot",
            &snapshot,
            "--format",
            "json",
            "--out",
            path_str(&under_a_file),
        ],
    );
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let text = stderr(&output);
    assert!(text.starts_with("error: creating "), "{text}");
    assert!(!text.contains("panicked"), "{text}");

    // The report path is an existing directory.
    let output = run_in(
        &dir,
        &[
            "check",
            "--snapshot",
            &snapshot,
            "--format",
            "json",
            "--out",
            path_str(&dir),
        ],
    );
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let text = stderr(&output);
    assert!(text.starts_with("error: writing "), "{text}");
    assert!(!text.contains("panicked"), "{text}");
}
