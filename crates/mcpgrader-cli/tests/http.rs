//! End-to-end tests of HTTP targets against the fixture server on 127.0.0.1.
//! No external network.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

const SECRET: &str = "tok-9f8e7d6c5b4a";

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

/// A fixture server on a free port, killed when dropped.
struct HttpFixture {
    child: Child,
    url: String,
    stderr: Arc<Mutex<String>>,
}

impl HttpFixture {
    fn start() -> Self {
        let tools =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshots/good.json");
        let mut child = Command::new(fixture_server())
            .arg("--tools")
            .arg(tools)
            .args(["--http", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("failed to start fixture-server");
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let addr = line.trim().strip_prefix("listening ").expect("port line");

        let stderr = Arc::new(Mutex::new(String::new()));
        let sink = Arc::clone(&stderr);
        let pipe = child.stderr.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                let mut log = sink.lock().unwrap();
                log.push_str(&line);
                log.push('\n');
            }
        });
        Self {
            child,
            url: format!("http://{addr}/mcp"),
            stderr,
        }
    }
}

impl Drop for HttpFixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn mcpgrader(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .args(args)
        .env("MCPGRADER_TEST_TOKEN", SECRET)
        .env_remove("MCPGRADER_TEST_MISSING")
        .output()
        .expect("failed to run mcpgrader")
}

fn all_output(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn an_http_url_is_graded() {
    let server = HttpFixture::start();

    let output = mcpgrader(&["--format", "json", &server.url]);

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["server"]["name"], "fixture-server");
    assert!(report["grade"].is_string());
    assert!(report["tools"].as_array().is_some_and(|t| !t.is_empty()));
    // Loopback http is exempt from SEC010.
    let ids: Vec<&str> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["id"].as_str())
        .collect();
    assert!(!ids.contains(&"SEC010"), "{ids:?}");
}

#[test]
fn the_header_value_never_appears_in_any_output() {
    let server = HttpFixture::start();
    let header = "Authorization: Bearer ${MCPGRADER_TEST_TOKEN}";

    for args in [
        vec!["-vv", "--header", header, &server.url],
        vec!["--format", "json", "--header", header, &server.url],
        vec!["snapshot", "-vv", "--header", header, &server.url],
    ] {
        let output = mcpgrader(&args);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(!all_output(&output).contains(SECRET), "{args:?}");
    }

    // The server did receive the header, by name.
    let log = server.stderr.lock().unwrap().clone();
    assert!(log.contains("header authorization"), "{log}");
    assert!(!log.contains(SECRET));
}

#[test]
fn a_literal_header_value_stays_out_of_error_output() {
    // Nothing listens on port 9 (discard) locally, so the probe fails.
    let output = mcpgrader(&[
        "-vv",
        "--header",
        &format!("X-Api-Key: {SECRET}"),
        "http://127.0.0.1:9/mcp",
    ]);

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!all_output(&output).contains(SECRET));
}

#[test]
fn a_missing_env_var_in_a_header_is_a_usage_error() {
    let output = mcpgrader(&[
        "--header",
        "Authorization: Bearer ${MCPGRADER_TEST_MISSING}",
        "http://127.0.0.1:9/mcp",
    ]);

    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("MCPGRADER_TEST_MISSING"), "{stderr}");
    assert!(!stderr.contains("Bearer"), "{stderr}");
}

#[test]
fn env_with_a_url_is_a_usage_error() {
    let output = mcpgrader(&["--env", "A=b", "http://127.0.0.1:9/mcp"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");

    let output = mcpgrader(&["snapshot", "--env", "A=b", "http://127.0.0.1:9/mcp"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
}

#[test]
fn header_with_a_command_is_a_usage_error() {
    let output = mcpgrader(&["--header", "A: b", "--", "node"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
}

#[test]
fn snapshot_and_lock_accept_a_url() {
    let server = HttpFixture::start();

    let output = mcpgrader(&["snapshot", &server.url]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let snapshot: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(snapshot["target"]["type"], "http");
    assert_eq!(snapshot["target"]["url"], server.url.as_str());
    assert_eq!(snapshot["stderrTail"], "");

    let lockfile = std::env::temp_dir().join(format!("mcpgrader-http-{}.lock", std::process::id()));
    let output = mcpgrader(&[
        "lock",
        "--lockfile",
        lockfile.to_str().unwrap(),
        &server.url,
    ]);
    let wrote = lockfile.exists();
    let _ = std::fs::remove_file(&lockfile);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(wrote);
}

#[test]
fn flags_before_a_subcommand_are_still_rejected_for_header() {
    let output = mcpgrader(&["--header", "A: b", "snapshot", "http://127.0.0.1:9/mcp"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
}

#[test]
fn a_non_http_positional_is_a_usage_error() {
    let output = mcpgrader(&["ftp://example.com/mcp"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
}

const URL_SECRET: &str = "SECRETQ";

#[test]
fn a_refused_connection_does_not_leak_the_query() {
    let url = format!("http://127.0.0.1:1/mcp?token={URL_SECRET}");

    for args in [vec![url.as_str()], vec!["-v", url.as_str()]] {
        let output = mcpgrader(&args);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(!all_output(&output).contains(URL_SECRET), "{args:?}");
    }
}

#[test]
fn the_url_query_never_appears_in_any_output() {
    let server = HttpFixture::start();
    let url = format!("{}?token={URL_SECRET}", server.url);

    let output = mcpgrader(&["--format", "json", &url]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(!all_output(&output).contains(URL_SECRET));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["target"]["url"],
        format!("{}?<redacted>", server.url)
    );

    let output = mcpgrader(&["-vv", &url]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(!all_output(&output).contains(URL_SECRET));

    let out = std::env::temp_dir().join(format!("mcpgrader-url-{}.json", std::process::id()));
    let output = mcpgrader(&["snapshot", "-vv", "--out", out.to_str().unwrap(), &url]);
    let written = std::fs::read_to_string(&out);
    let _ = std::fs::remove_file(&out);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(!all_output(&output).contains(URL_SECRET));
    assert!(!written.unwrap().contains(URL_SECRET));
}

#[test]
fn credentials_in_the_url_are_a_usage_error() {
    for args in [
        vec!["http://user:PASSWORDX@127.0.0.1:1/mcp"],
        vec!["snapshot", "http://user:PASSWORDX@127.0.0.1:1/mcp"],
    ] {
        let output = mcpgrader(&args);
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        let text = all_output(&output);
        assert!(!text.contains("PASSWORDX"), "{text}");
        assert!(text.contains("credentials in the URL are not supported"));
    }
}
