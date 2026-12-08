//! Tests that the probe never leaves server processes behind and never calls tools.
//! Unix only: they look for leftover processes with `pgrep`.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use mcpgrader_probe::{ProbeError, ProbeOptions, probe_stdio};

/// Whether any running process has a command line matching the regex `pattern`.
fn process_running(pattern: &str) -> bool {
    Command::new("pgrep")
        .args(["-f", pattern])
        .status()
        .expect("failed to run pgrep")
        .success()
}

/// Wait briefly for processes to disappear: a killed process can show up for a
/// moment until its parent (or init) reaps it.
fn gone_soon(pattern: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if !process_running(pattern) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Path of the `fixture-server` binary, built (or refreshed) first.
///
/// Cargo only sets `CARGO_BIN_EXE_*` for binaries of the package under test, and
/// where test binaries live inside `target/` differs between cargo versions. So
/// we ask cargo itself: `--message-format=json` reports each built executable's path.
fn fixture_server() -> PathBuf {
    // Tests run in parallel; build once so they do not race each other.
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(build_fixture_server).clone()
}

fn build_fixture_server() -> PathBuf {
    // Always run the build: it is a no-op when up to date, and it avoids testing a stale binary.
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
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find_map(|msg| {
            let is_fixture = msg["target"]["name"] == "fixture-server";
            let exe = msg["executable"].as_str()?;
            is_fixture.then(|| PathBuf::from(exe))
        })
        .expect("cargo did not report the fixture-server executable")
}

fn good_tools() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshots/good.json")
}

#[tokio::test]
async fn a_server_that_never_speaks_mcp_is_killed_with_its_children() {
    // Unusual sleep lengths so `pgrep` cannot match anything else on the machine.
    let cmd = ["sh", "-c", "sleep 40731 & sleep 40732"]
        .map(String::from)
        .to_vec();
    let opts = ProbeOptions {
        total_timeout: Duration::from_secs(2),
        ..ProbeOptions::default()
    };

    let started = Instant::now();
    let error = probe_stdio(cmd, opts)
        .await
        .expect_err("a silent server cannot be probed");

    assert!(matches!(error, ProbeError::StartTimeout(..)), "{error:?}");
    assert!(
        started.elapsed() < Duration::from_secs(6),
        "{:?}",
        started.elapsed()
    );
    assert!(
        gone_soon("sleep 4073[12]"),
        "sleep processes were left running"
    );
}

#[tokio::test]
async fn the_fixture_server_is_gone_after_a_successful_probe() {
    // A unique tools file name makes this server's command line unique too.
    let tools = std::env::temp_dir().join(format!(
        "mcpgrader-probe-test-{}-tools.json",
        std::process::id()
    ));
    std::fs::copy(good_tools(), &tools).unwrap();
    let cmd = vec![
        fixture_server().to_str().unwrap().to_string(),
        "--tools".to_string(),
        tools.to_str().unwrap().to_string(),
    ];

    let snapshot = probe_stdio(cmd, ProbeOptions::default()).await;

    let still_running = !gone_soon(tools.to_str().unwrap());
    let _ = std::fs::remove_file(&tools);
    let snapshot = snapshot.expect("probe should succeed");
    assert_eq!(snapshot.server.name, "fixture-server");
    assert!(!still_running, "fixture-server was left running");
}

#[tokio::test]
async fn the_probe_never_calls_tools() {
    let cmd = vec![
        fixture_server().to_str().unwrap().to_string(),
        "--tools".to_string(),
        good_tools().to_str().unwrap().to_string(),
    ];

    let snapshot = probe_stdio(cmd, ProbeOptions::default())
        .await
        .expect("probe should succeed");

    // The fixture server logs every method it receives, so the log must show the
    // probe really listed tools, and must not show a call.
    assert!(
        snapshot.stderr_tail.contains("received tools/list"),
        "{}",
        snapshot.stderr_tail
    );
    assert!(
        !snapshot.stderr_tail.contains("tools/call"),
        "{}",
        snapshot.stderr_tail
    );
}
