//! End-to-end tests of the opt-in tool-call fixtures: config rules, PERF003,
//! PERF006, SPEC004, secrecy of the arguments and responses, and Ctrl-C.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use serde_json::{Value, json};

const SENTINEL: &str = "SENTINEL-77ab31";
/// Put into a response (an object key) to prove SPEC004 never prints response data.
const RESPONSE_SENTINEL: &str = "RESPONSE-KEY-5e0c42";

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

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("calls-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A tools file with one read-only tool that has an output schema.
fn write_tools(dir: &Path, fixture_is_error: bool) -> PathBuf {
    let tools = json!([{
        "name": "search",
        "description": "Searches the issue tracker and returns matching issue titles.",
        "inputSchema": {
            "type": "object",
            "properties": { "limit": { "type": "integer" } },
            "required": ["limit"]
        },
        "outputSchema": {
            "type": "object",
            "properties": { "ok": { "type": "boolean" } },
            "required": ["ok"]
        },
        "annotations": { "readOnlyHint": true },
        "fixtureStructuredContent": { "ok": true },
        "fixtureIsError": fixture_is_error
    }]);
    let path = dir.join("tools.json");
    std::fs::write(&path, tools.to_string()).unwrap();
    path
}

/// Write `mcpgrader.toml` in `dir` for a callable fixture server and return its path.
fn write_config(dir: &Path, tools: &Path, server_flags: &[&str], calls: u32) -> PathBuf {
    let mut command = vec![
        fixture_server().to_str().unwrap().to_string(),
        "--tools".into(),
        tools.to_str().unwrap().into(),
        "--callable".into(),
    ];
    command.extend(server_flags.iter().map(ToString::to_string));
    let text = format!(
        "[server]\ncommand = {}\n\n[[probe.fixture]]\ntool = \"search\"\nargs = {{ limit = 3, token = \"{SENTINEL}\" }}\ncalls = {calls}\n",
        serde_json::to_string(&command).unwrap()
    );
    let path = dir.join("mcpgrader.toml");
    std::fs::write(&path, text).unwrap();
    path
}

fn run_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("failed to run mcpgrader")
}

fn finding_ids(output: &Output) -> Vec<String> {
    let report: Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|e| panic!("{e}: {output:?}"));
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap().to_string())
        .collect()
}

fn grade_json(dir: &Path, extra: &[&str]) -> Output {
    let mut args = vec!["--config", "mcpgrader.toml", "--format", "json"];
    args.extend_from_slice(extra);
    run_in(dir, &args)
}

#[test]
fn an_implicit_config_with_fixtures_is_a_usage_error() {
    let dir = scratch("implicit");
    let tools = write_tools(&dir, false);
    write_config(&dir, &tools, &[], 2);

    let output = run_in(&dir, &["--format", "json"]);

    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--config"), "{stderr}");
    assert!(!stderr.contains("calling search"), "{stderr}");
    assert!(!stderr.contains(SENTINEL), "{stderr}");
}

#[test]
fn fixtures_never_run_against_a_target_from_the_command_line() {
    let dir = scratch("cli-target");
    let tools = write_tools(&dir, false);
    write_config(&dir, &tools, &[], 2);
    let command = fixture_server();
    let target = [
        "--",
        command.to_str().unwrap(),
        "--tools",
        tools.to_str().unwrap(),
        "--callable",
    ];

    for (config_args, path) in [
        (&["--config", "mcpgrader.toml"][..], "mcpgrader.toml"),
        (&[][..], "./mcpgrader.toml"),
    ] {
        let mut args = config_args.to_vec();
        args.extend(["--format", "json"]);
        args.extend(target);
        let output = run_in(&dir, &args);

        assert_eq!(output.status.code(), Some(3), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!(
                "fixtures in {path} only run against its [server]; remove the target or use --no-config"
            )),
            "{stderr}"
        );
        assert!(!stderr.contains("calling search"), "{stderr}");
        assert!(!stderr.contains(SENTINEL), "{stderr}");
    }
}

#[test]
fn check_ignores_fixtures_in_an_implicit_config() {
    let dir = scratch("check-implicit");
    let tools = write_tools(&dir, false);
    write_config(&dir, &tools, &[], 2);
    let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshots/good.json");

    let output = run_in(
        &dir,
        &[
            "check",
            "--snapshot",
            snapshot.to_str().unwrap(),
            "--format",
            "json",
        ],
    );

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(!String::from_utf8_lossy(&output.stderr).contains("calling"));
}

#[test]
fn bad_fixtures_are_usage_errors_that_never_echo_arguments() {
    let dir = scratch("bad-config");
    let cases = [
        format!("[[probe.fixture]]\ntool = \"a\"\ncalls = 51\nargs = {{ t = \"{SENTINEL}\" }}\n"),
        format!("[[probe.fixture]]\ntool = \"a\"\ncalls = 0\nargs = {{ t = \"{SENTINEL}\" }}\n"),
        format!("[[probe.fixture]]\ntool = \"a\"\nargs = [\"{SENTINEL}\"]\n"),
        format!(
            "[[probe.fixture]]\ntool = \"a\"\nargs = {{ t = \"{SENTINEL}\" }}\n[[probe.fixture]]\ntool = \"a\"\n"
        ),
        format!("[[probe.fixture]]\ntool = \"a\"\nbogus = \"{SENTINEL}\"\n"),
    ];
    for text in cases {
        std::fs::write(
            dir.join("c.toml"),
            format!("[server]\ncommand = [\"true\"]\n{text}"),
        )
        .unwrap();
        let output = run_in(&dir, &["--config", "c.toml"]);
        assert_eq!(output.status.code(), Some(3), "{text}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!stderr.contains(SENTINEL), "{stderr}");
    }
}

#[test]
fn fixtures_are_called_announced_and_never_leaked() {
    let dir = scratch("good");
    let tools = write_tools(&dir, false);
    write_config(&dir, &tools, &[], 3);

    let output = grade_json(
        &dir,
        &[
            "--report",
            "markdown=report.md",
            "--report",
            "sarif=report.sarif",
            "--report",
            "junit=report.xml",
            "-vv",
        ],
    );

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "mcpgrader: calling search 4 times (1 warm-up) with the configured arguments"
        ),
        "{stderr}"
    );
    let ids = finding_ids(&output);
    assert!(
        !ids.iter()
            .any(|id| id == "SPEC004" || id == "PERF003" || id == "PERF006"),
        "{ids:?}"
    );

    // The arguments, which the server echoes back as text, appear nowhere.
    let mut everything = String::from_utf8_lossy(&output.stdout).into_owned();
    everything.push_str(&stderr);
    for file in ["report.md", "report.sarif", "report.xml"] {
        everything.push_str(&std::fs::read_to_string(dir.join(file)).unwrap());
    }
    assert!(!everything.contains(SENTINEL));
}

#[test]
fn a_slow_tool_gets_perf003() {
    let dir = scratch("slow");
    let tools = write_tools(&dir, false);
    write_config(&dir, &tools, &["--call-delay-ms", "1010"], 10);

    let output = grade_json(&dir, &[]);

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(finding_ids(&output).contains(&"PERF003".to_string()));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let message = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "PERF003")
        .unwrap()["message"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(message.contains("p50") && message.contains("p95") && message.contains("max"));
    assert!(!message.contains(SENTINEL));
}

#[test]
fn bad_structured_content_gets_spec004_and_good_content_does_not() {
    let dir = scratch("spec004");
    let tools = write_tools(&dir, false);
    write_config(&dir, &tools, &["--bad-output"], 1);

    let output = grade_json(&dir, &[]);

    assert!(
        finding_ids(&output).contains(&"SPEC004".to_string()),
        "{output:?}"
    );
    let good = scratch("spec004-good");
    let tools = write_tools(&good, false);
    write_config(&good, &tools, &[], 1);
    assert!(!finding_ids(&grade_json(&good, &[])).contains(&"SPEC004".to_string()));
}

#[test]
fn spec004_and_the_reports_never_print_response_data() {
    let dir = scratch("response-secret");
    let tools = json!([{
        "name": "search",
        "description": "Searches the issue tracker and returns matching issue titles.",
        "inputSchema": {
            "type": "object",
            "properties": { "limit": { "type": "integer" } },
            "required": ["limit"]
        },
        "outputSchema": { "type": "object", "additionalProperties": false },
        "annotations": { "readOnlyHint": true },
        "fixtureStructuredContent": { RESPONSE_SENTINEL: { "nested": RESPONSE_SENTINEL } }
    }]);
    let tools_path = dir.join("tools.json");
    std::fs::write(&tools_path, tools.to_string()).unwrap();
    write_config(&dir, &tools_path, &[], 1);

    let output = grade_json(
        &dir,
        &[
            "--report",
            "markdown=report.md",
            "--report",
            "sarif=report.sarif",
            "--report",
            "junit=report.xml",
            "-vv",
        ],
    );
    let terminal = run_in(&dir, &["--config", "mcpgrader.toml", "-vv"]);

    assert!(
        finding_ids(&output).contains(&"SPEC004".to_string()),
        "{output:?}"
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let message = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "SPEC004")
        .unwrap()["message"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        message.contains("at #/additionalProperties (additionalProperties)"),
        "{message}"
    );
    assert!(String::from_utf8_lossy(&terminal.stdout).contains("SPEC004"));

    let mut everything = String::new();
    for text in [
        &output.stdout,
        &output.stderr,
        &terminal.stdout,
        &terminal.stderr,
    ] {
        everything.push_str(&String::from_utf8_lossy(text));
    }
    for file in ["report.md", "report.sarif", "report.xml"] {
        everything.push_str(&std::fs::read_to_string(dir.join(file)).unwrap());
    }
    assert!(!everything.contains(RESPONSE_SENTINEL), "{everything}");
    assert!(!everything.contains(SENTINEL));
}

#[test]
fn calls_that_always_return_is_error_get_the_info_finding() {
    let dir = scratch("iserror");
    let tools = write_tools(&dir, true);
    write_config(&dir, &tools, &[], 2);

    let output = grade_json(&dir, &[]);

    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let perf006 = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "PERF006")
        .expect("PERF006");
    assert_eq!(perf006["severity"], "info");
    let message = perf006["message"].as_str().unwrap();
    assert!(
        message.contains(
            "all 2 fixture calls failed (2 returned isError: true, 0 returned a JSON-RPC error)"
        ),
        "{message}"
    );
}

#[test]
fn no_config_never_calls_tools() {
    let dir = scratch("no-config");
    let tools = write_tools(&dir, false);
    write_config(&dir, &tools, &[], 2);
    let command = fixture_server();

    let output = run_in(
        &dir,
        &[
            "--no-config",
            "--format",
            "json",
            "--",
            command.to_str().unwrap(),
            "--tools",
            tools.to_str().unwrap(),
            "--callable",
        ],
    );

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(!String::from_utf8_lossy(&output.stderr).contains("calling"));
}

/// Ctrl-C during a call stops the calls and kills the server's process group.
#[cfg(unix)]
#[test]
fn sigint_during_calls_exits_130_and_kills_the_server() {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let dir = scratch("sigint-calls-marker");
    let tools = write_tools(&dir, false);
    write_config(&dir, &tools, &["--call-delay-ms", "30000"], 3);

    let mut child = Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .current_dir(&dir)
        .args(["--config", "mcpgrader.toml", "--no-raw"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run mcpgrader");
    // Wait until the first call has been announced, so the signal lands during the calls.
    let mut stderr = child.stderr.take().unwrap();
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut byte = [0u8; 1];
    while !String::from_utf8_lossy(&seen).contains("calling search") {
        assert!(Instant::now() < deadline, "no announcement");
        use std::io::Read;
        if stderr.read(&mut byte).unwrap() == 0 {
            break;
        }
        seen.push(byte[0]);
    }
    std::thread::sleep(Duration::from_millis(500));
    let status = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());

    assert_eq!(child.wait().unwrap().code(), Some(130));
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut leftover = true;
    while leftover && Instant::now() < deadline {
        leftover = Command::new("pgrep")
            .args(["-f", "calls-sigint-calls-marker"])
            .status()
            .unwrap()
            .success();
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!leftover, "the server survived Ctrl-C");
}
