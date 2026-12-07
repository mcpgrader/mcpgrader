//! End-to-end tests for `mcpgrader.toml` and `mcpgrader batch`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use serde_json::Value;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/snapshots")
        .join(name)
}

/// A fresh, empty directory in cargo's per-target scratch space.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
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

/// Run in a directory with no mcpgrader.toml. Created once: tests run in parallel.
fn run(args: &[&str]) -> Output {
    static EMPTY: OnceLock<PathBuf> = OnceLock::new();
    run_in(EMPTY.get_or_init(|| scratch("config-empty-cwd")), args)
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| panic!("{e}: {output:?}"))
}

/// Path of the `fixture-server` binary, built (or refreshed) first.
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

/// A TOML array of the fixture server command, serving `tools`.
fn server_command(tools: &str) -> String {
    format!(
        "[{:?}, \"--tools\", {:?}]",
        fixture_server().to_str().unwrap(),
        fixture(tools).to_str().unwrap()
    )
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

fn check_json(config: &Path, snapshot: &str) -> Output {
    run(&[
        "check",
        "--snapshot",
        fixture(snapshot).to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
        "--format",
        "json",
    ])
}

#[test]
fn config_fail_under_applies_and_a_flag_overrides_it() {
    let dir = scratch("config-fail-under");
    let config = write(&dir, "c.toml", "[grading]\nfail_under = \"A\"\n");
    let snapshot = fixture("sloppy.json");
    let base = ["check", "--snapshot", snapshot.to_str().unwrap()];
    let with = |extra: &[&str]| {
        let mut args = base.to_vec();
        args.extend_from_slice(extra);
        run(&args)
    };
    let path = config.to_str().unwrap();
    assert_eq!(with(&["--config", path]).status.code(), Some(1));
    assert_eq!(
        with(&["--config", path, "--fail-under", "F"]).status.code(),
        Some(0)
    );
    // The flag wins in the other direction too, and --no-config skips the file.
    assert_eq!(with(&["--no-config"]).status.code(), Some(0));
}

#[test]
fn config_disable_is_merged_with_the_flag() {
    let dir = scratch("config-disable");
    let config = write(&dir, "c.toml", "[grading]\ndisable = [\"QUAL001\"]\n");
    let snapshot = fixture("sloppy.json");
    let output = run(&[
        "check",
        "--snapshot",
        snapshot.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
        "--disable",
        "QUAL002",
        "--format",
        "json",
    ]);
    let ids: Vec<String> = json(&output)["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap().to_string())
        .collect();
    assert!(
        !ids.iter().any(|id| id == "QUAL001" || id == "QUAL002"),
        "{ids:?}"
    );
    assert!(ids.iter().any(|id| id == "QUAL003"), "{ids:?}");
}

#[test]
fn bad_config_is_a_usage_error_with_the_key_path() {
    let dir = scratch("config-bad");
    let cases = [
        ("[grading]\nfail_unnder = \"B\"\n", "grading"),
        ("[bogus]\n", "bogus"),
        ("[grading]\nfail_under = \"E\"\n", "fail_under"),
        ("[grading]\nseverity = { PERF004 = \"loud\" }\n", "PERF004"),
        ("[grading]\nseverity = { NOPE999 = \"info\" }\n", "NOPE999"),
        ("[grading]\ndisable = [\"NOPE999\"]\n", "NOPE999"),
        (
            "[server]\ncommand = [\"x\"]\nurl = \"https://h/mcp\"\n",
            "mutually exclusive",
        ),
    ];
    for (text, needle) in cases {
        let config = write(&dir, "c.toml", text);
        let output = check_json(&config, "good.json");
        assert_eq!(output.status.code(), Some(3), "{text}: {output:?}");
        assert!(
            stderr(&output).contains(needle),
            "{text}: {}",
            stderr(&output)
        );
    }
    let output = run(&[
        "check",
        "--snapshot",
        "x",
        "--config",
        "/nonexistent/c.toml",
    ]);
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn a_severity_override_changes_the_grade_and_is_reported() {
    let dir = scratch("config-severity");
    let plain = json(&run(&[
        "check",
        "--snapshot",
        fixture("malicious.json").to_str().unwrap(),
        "--format",
        "json",
    ]));
    assert_eq!(plain["grade"], "F");
    assert!(!plain["caps"].as_array().unwrap().is_empty());
    assert!(plain.get("severityOverrides").is_none());

    let config = write(
        &dir,
        "c.toml",
        "[grading]\nseverity = { SEC001 = \"info\", sec003 = \"info\" }\n",
    );
    let lowered = json(&check_json(&config, "malicious.json"));
    assert_eq!(lowered["caps"], serde_json::json!([]));
    assert!(lowered["score"].as_u64() > plain["score"].as_u64());
    assert_ne!(lowered["grade"], "F");
    assert_eq!(
        lowered["severityOverrides"],
        serde_json::json!({ "SEC001": "info", "SEC003": "info" })
    );
    let severities: Vec<&str> = lowered["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["id"] == "SEC001")
        .map(|f| f["severity"].as_str().unwrap())
        .collect();
    assert_eq!(severities, ["info", "info"]);
}

#[test]
fn a_bare_run_grades_the_config_server_from_the_working_directory() {
    let dir = scratch("config-bare-run");
    write(
        &dir,
        "mcpgrader.toml",
        &format!(
            "[server]\ncommand = {}\ntimeout = 30\n\n[grading]\ndisable = [\"QUAL011\"]\n",
            server_command("good.json")
        ),
    );
    let output = run_in(&dir, &["--no-raw", "--format", "json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{output:?} {}",
        stderr(&output)
    );
    assert!(
        stderr(&output).contains("mcpgrader: grading the server from ./mcpgrader.toml: "),
        "{}",
        stderr(&output)
    );
    let report = json(&output);
    assert_eq!(report["target"]["type"], "stdio");
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["id"] != "QUAL011")
    );

    // --no-config leaves nothing to grade.
    let output = run_in(&dir, &["--no-config"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    // A target on the command line replaces [server].
    let output = run_in(
        &dir,
        &[
            "--format",
            "json",
            "--no-raw",
            "--",
            fixture_server().to_str().unwrap(),
            "--tools",
            fixture("sloppy.json").to_str().unwrap(),
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_ne!(json(&output)["server"]["name"], "");
}

#[test]
fn check_ignores_the_config_server_but_uses_the_rest() {
    let dir = scratch("config-check");
    write(
        &dir,
        "mcpgrader.toml",
        "[server]\ncommand = [\"/nonexistent/server\"]\n\n[grading]\nfail_under = \"A\"\n",
    );
    let output = run_in(
        &dir,
        &[
            "check",
            "--snapshot",
            fixture("sloppy.json").to_str().unwrap(),
        ],
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "{output:?} {}",
        stderr(&output)
    );
}

#[test]
fn config_header_values_never_appear_in_errors() {
    let dir = scratch("config-secret");
    write(
        &dir,
        "mcpgrader.toml",
        "[server]\nurl = \"http://127.0.0.1:1/mcp\"\nheaders = { Authorization = \"Bearer ${MCPGRADER_UNSET_TOKEN_VAR}\", X-Key = \"sk-secret-value\" }\n",
    );
    let output = run_in(&dir, &["--no-raw", "--config", "mcpgrader.toml"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let text = stderr(&output);
    assert!(text.contains("MCPGRADER_UNSET_TOKEN_VAR"), "{text}");
    assert!(!text.contains("sk-secret-value"), "{text}");
}

#[test]
fn an_implicit_config_cannot_read_the_environment() {
    let dir = scratch("config-implicit-env");
    let toml = "[server]\nurl = \"http://127.0.0.1:1/mcp\"\nheaders = { X = \"${SECRET}\" }\n";
    write(&dir, "mcpgrader.toml", toml);
    let output = Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .current_dir(&dir)
        .env("SECRET", "topsecret-value-123")
        .arg("--no-raw")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let text = stderr(&output);
    assert!(text.contains("needs an explicit --config"), "{text}");
    let everything = format!("{text}{}", String::from_utf8_lossy(&output.stdout));
    assert!(!everything.contains("topsecret-value-123"), "{everything}");
    // No probe was attempted, so the notice never appears.
    assert!(!text.contains("grading the server from"), "{text}");

    // The same file works when named explicitly (the probe then fails to connect, exit 2).
    let output = Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .current_dir(&dir)
        .env("SECRET", "topsecret-value-123")
        .args(["--no-raw", "--config", "mcpgrader.toml"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let text = stderr(&output);
    assert!(!text.contains("topsecret-value-123"), "{text}");
}

#[test]
fn an_implicit_config_cannot_lower_a_sec_rule_but_can_raise_one() {
    let dir = scratch("config-implicit-sec");
    write(
        &dir,
        "mcpgrader.toml",
        "[grading]\nseverity = { SEC001 = \"info\" }\n",
    );
    let snapshot = fixture("malicious.json");
    let args = ["check", "--snapshot", snapshot.to_str().unwrap()];
    let output = run_in(&dir, &args);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let text = stderr(&output);
    assert!(
        text.contains("SEC001") && text.contains("--config"),
        "{text}"
    );

    let mut explicit = args.to_vec();
    explicit.extend(["--config", "mcpgrader.toml", "--format", "json"]);
    let output = run_in(&dir, &explicit);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report = json(&output);
    assert_eq!(report["configFile"], "mcpgrader.toml");
    let lowered = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "SEC001")
        .unwrap();
    assert_eq!(lowered["severity"], "info");
    assert_eq!(lowered["defaultSeverity"], "error");

    write(
        &dir,
        "mcpgrader.toml",
        "[grading]\nseverity = { QUAL001 = \"error\", PERF004 = \"error\" }\n",
    );
    let output = run_in(&dir, &args);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{output:?} {}",
        stderr(&output)
    );
}

#[test]
fn a_config_fail_under_is_reported_with_its_source() {
    let dir = scratch("config-fail-under-source");
    let config = write(&dir, "c.toml", "[grading]\nfail_under = \"F\"\n");
    let report = json(&check_json(&config, "sloppy.json"));
    assert_eq!(report["failUnderSource"], "config");
    assert_eq!(report["failUnder"], "F");
    let output = run(&[
        "check",
        "--snapshot",
        fixture("sloppy.json").to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
        "--fail-under",
        "F",
        "--format",
        "json",
    ]);
    assert_eq!(json(&output)["failUnderSource"], "cli");
    let terminal = run(&[
        "check",
        "--snapshot",
        fixture("sloppy.json").to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
    ]);
    let text = String::from_utf8_lossy(&terminal.stdout);
    assert!(text.contains("fail-under F (from "), "{text}");
}

#[test]
fn rules_that_differ_only_in_case_are_a_usage_error() {
    let dir = scratch("config-case-dupes");
    for toml in [
        "[grading]\nseverity = { SEC001 = \"info\", sec001 = \"warn\" }\n",
        "[grading]\ndisable = [\"QUAL011\", \"qual011\"]\n",
    ] {
        let config = write(&dir, "c.toml", toml);
        let output = check_json(&config, "good.json");
        assert_eq!(output.status.code(), Some(3), "{toml}: {output:?}");
    }
}

#[test]
fn no_locked_turns_off_a_config_lock() {
    let dir = scratch("config-no-locked");
    let config = write(
        &dir,
        "c.toml",
        "[lock]\nlocked = true\nlockfile = \"missing.lock\"\n",
    );
    let snapshot = fixture("good.json");
    let base = [
        "check",
        "--snapshot",
        snapshot.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
    ];
    assert_eq!(run(&base).status.code(), Some(3));
    let mut args = base.to_vec();
    args.push("--no-locked");
    let output = run(&args);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{output:?} {}",
        stderr(&output)
    );
    args.push("--locked");
    assert_eq!(run(&args).status.code(), Some(3));
}

fn batch_file(dir: &Path) -> PathBuf {
    write(
        dir,
        "servers.toml",
        &format!(
            "[[server]]\nname = \"zeta-good\"\ncommand = {good}\nargs = {{ no_raw = true }}\n\n\
             [[server]]\nname = \"alpha-sloppy\"\ncommand = {sloppy}\nargs = {{ no_raw = true }}\n\n\
             [[server]]\nname = \"broken\"\ncommand = [\"/nonexistent/mcpgrader-server\"]\n",
            good = server_command("good.json"),
            sloppy = server_command("sloppy.json"),
        ),
    )
}

#[test]
fn batch_writes_files_and_a_sorted_index_and_exits_2_for_a_broken_server() {
    let dir = scratch("batch-run");
    let servers = batch_file(&dir);
    let out = dir.join("out");
    let output = run_in(
        &dir,
        &[
            "batch",
            servers.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--jobs",
            "2",
        ],
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "{output:?} {}",
        stderr(&output)
    );

    for name in ["zeta-good", "alpha-sloppy"] {
        for file in ["snapshot.json", "report.json", "report.md"] {
            assert!(out.join(name).join(file).is_file(), "{name}/{file}");
        }
        assert!(!out.join(name).join("error.txt").exists());
    }
    assert!(out.join("broken/error.txt").is_file());
    assert!(!out.join("broken/snapshot.json").exists());
    let error = std::fs::read_to_string(out.join("broken/error.txt")).unwrap();
    assert!(error.contains("could not start"), "{error}");

    let index: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(out.join("index.json")).unwrap()).unwrap();
    let names: Vec<&str> = index.iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["zeta-good", "alpha-sloppy", "broken"]);
    assert!(index[0]["score"].as_u64() > index[1]["score"].as_u64());
    assert_eq!(index[0]["target"]["type"], "stdio");
    assert!(index[0]["grade"].is_string());
    assert!(index[0]["toolsCount"].as_u64().unwrap() > 0);
    assert!(index[0]["tokens"]["o200k_base"].as_u64().unwrap() > 0);
    assert!(index[0]["scores"]["spec"].is_u64());
    assert!(index[0]["migration"]["target"].is_string());
    assert_eq!(index[0]["era"], "legacy");
    assert!(index[0].get("error").is_none());
    assert!(index[2]["grade"].is_null() && index[2]["score"].is_null());
    assert!(
        index[2]["error"]
            .as_str()
            .unwrap()
            .contains("could not start")
    );

    // One line per server, then the totals; the failure is a short reason, not a table cell.
    let summary = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = summary.lines().collect();
    assert_eq!(lines.len(), 4, "{summary}");
    assert!(
        lines[0].contains("zeta-good") && lines[0].contains("tools"),
        "{summary}"
    );
    assert!(
        lines[0].contains("tokens") && lines[0].contains('('),
        "{summary}"
    );
    assert!(
        lines[2].contains("broken") && lines[2].contains("could not start"),
        "{summary}"
    );
    assert!(
        lines[3].starts_with("2 graded ")
            && lines[3].contains(" 1 failed (details in ")
            && lines[3].contains(['\u{b7}', '|']),
        "{summary}"
    );

    // Regrade: offline, from the saved snapshots.
    std::fs::write(out.join("zeta-good/report.json"), "stale").unwrap();
    let before = std::fs::read_to_string(out.join("index.json")).unwrap();
    std::fs::remove_file(out.join("index.json")).unwrap();
    let output = run_in(&dir, &["batch", "--regrade", out.to_str().unwrap()]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{output:?} {}",
        stderr(&output)
    );
    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("zeta-good/report.json")).unwrap())
            .unwrap();
    assert_eq!(report["tool"], "mcpgrader");
    let regraded: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(out.join("index.json")).unwrap()).unwrap();
    // Without the old index the failed server has no row; the others match the first run.
    let first: Vec<Value> = serde_json::from_str(&before).unwrap();
    assert_eq!(regraded, first[..2]);
}

#[test]
fn regrade_keeps_the_rows_of_servers_that_never_produced_a_snapshot() {
    let dir = scratch("batch-regrade-keep");
    let servers = batch_file(&dir);
    let out = dir.join("out");
    run_in(
        &dir,
        &[
            "batch",
            servers.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ],
    );
    let output = run_in(&dir, &["batch", "--regrade", out.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let index: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(out.join("index.json")).unwrap()).unwrap();
    assert_eq!(index.len(), 3);
    assert_eq!(index[2]["name"], "broken");
}

#[test]
fn a_rerun_that_fails_leaves_no_files_from_the_earlier_run() {
    let dir = scratch("batch-stale");
    let out = dir.join("out");
    let good = |command: &str| {
        write(
            &dir,
            "servers.toml",
            &format!("[[server]]\nname = \"one\"\ncommand = {command}\n"),
        )
    };
    let batch = |servers: &Path| {
        run_in(
            &dir,
            &[
                "batch",
                servers.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
            ],
        )
    };
    let output = batch(&good(&server_command("good.json")));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(out.join("one/snapshot.json").is_file());

    let output = batch(&good("[\"/nonexistent/mcpgrader-server\"]"));
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let mut files: Vec<String> = std::fs::read_dir(out.join("one"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files, ["error.txt"]);
    let index: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(out.join("index.json")).unwrap()).unwrap();
    assert!(index[0]["grade"].is_null());
    assert!(index[0]["error"].is_string());

    let output = run_in(&dir, &["batch", "--regrade", out.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(!out.join("one/report.json").exists());
    let index: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(out.join("index.json")).unwrap()).unwrap();
    assert!(index[0]["grade"].is_null() && index[0]["error"].is_string());
}

#[test]
fn batch_file_mistakes_are_usage_errors() {
    let dir = scratch("batch-bad");
    let out = dir.join("out");
    let cases = [
        (
            "[[server]]\nname = \"a\"\ncommand = [\"x\"]\nbogus = 1\n",
            "bogus",
        ),
        ("[[server]]\nname = \"A\"\ncommand = [\"x\"]\n", "name"),
        (
            "[[server]]\nname = \"a\"\ncommand = [\"x\"]\n[[server]]\nname = \"a\"\ncommand = [\"y\"]\n",
            "twice",
        ),
        ("[[server]]\nname = \"a\"\n", "command"),
        (
            "[[server]]\nname = \"a\"\ncommand = [\"x\"]\nargs = { no_rawr = true }\n",
            "no_rawr",
        ),
    ];
    for (text, needle) in cases {
        let servers = write(&dir, "s.toml", text);
        let output = run_in(
            &dir,
            &[
                "batch",
                servers.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
            ],
        );
        assert_eq!(output.status.code(), Some(3), "{text}: {output:?}");
        assert!(
            stderr(&output).contains(needle),
            "{text}: {}",
            stderr(&output)
        );
    }
    assert!(!out.exists());
}

/// Ctrl-C kills the running server's group, starts no more servers and still
/// writes an index of the ones that finished.
#[cfg(unix)]
#[test]
fn sigint_stops_the_batch_and_writes_the_index_of_finished_servers() {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let dir = scratch("batch-sigint");
    let servers = write(
        &dir,
        "servers.toml",
        &format!(
            "[[server]]\nname = \"first\"\ncommand = {good}\nargs = {{ no_raw = true }}\n\n\
             [[server]]\nname = \"hangs\"\ncommand = [\"sh\", \"-c\", \"sleep 40761 & sleep 40762\"]\n\n\
             [[server]]\nname = \"never-started\"\ncommand = {good}\n",
            good = server_command("good.json"),
        ),
    );
    let out = dir.join("out");
    let mut child = Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .args([
            "batch",
            servers.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("failed to run mcpgrader");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !out.join("first/report.md").is_file() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    // Let it start the hanging server.
    std::thread::sleep(Duration::from_secs(1));
    let status = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("failed to run kill");
    assert!(status.success());
    assert_eq!(child.wait().unwrap().code(), Some(130));

    let index: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(out.join("index.json")).unwrap()).unwrap();
    assert_eq!(index.len(), 1);
    assert_eq!(index[0]["name"], "first");
    assert!(!out.join("never-started").exists());

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut leftover = true;
    while leftover && Instant::now() < deadline {
        leftover = Command::new("pgrep")
            .args(["-f", "sleep 4076[12]"])
            .status()
            .expect("failed to run pgrep")
            .success();
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!leftover, "server processes survived Ctrl-C");
}
