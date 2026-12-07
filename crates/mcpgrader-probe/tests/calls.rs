//! Tests of the opt-in tool-call fixtures. Without fixtures the probe never sends
//! `tools/call` (see `process_safety.rs` and `http.rs`); with them it sends exactly
//! the configured number, and only to tools that pass every refusal rule.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use mcpgrader_probe::{CallFixture, ProbeOptions, probe_http, probe_stdio};
use serde_json::{Value, json};

const SENTINEL: &str = "SENTINEL-4f9c1e";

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

fn tool(name: &str, annotations: Value) -> Value {
    json!({
        "name": name,
        "description": "Searches things.",
        "inputSchema": {
            "type": "object",
            "properties": { "limit": { "type": "integer" } },
            "required": ["limit"]
        },
        "annotations": annotations
    })
}

fn tools_file(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("calls-{name}.json"));
    let tools = json!([
        tool("read_only", json!({ "readOnlyHint": true })),
        tool(
            "idempotent",
            json!({ "idempotentHint": true, "destructiveHint": false }),
        ),
        tool("destructive", json!({ "destructiveHint": true })),
        tool("unannotated", json!({})),
    ]);
    std::fs::write(&path, tools.to_string()).unwrap();
    path
}

fn fixture(tool: &str, args: Value, calls: u32) -> CallFixture {
    CallFixture {
        tool: tool.into(),
        args: args.as_object().unwrap().clone(),
        calls,
    }
}

fn good_args() -> Value {
    json!({ "limit": 3, "token": SENTINEL })
}

fn count_calls(log: &str) -> usize {
    log.matches("received tools/call").count()
}

fn stdio_command(name: &str, extra: &[&str]) -> Vec<String> {
    let mut command = vec![
        fixture_server().to_str().unwrap().to_string(),
        "--tools".to_string(),
        tools_file(name).to_str().unwrap().to_string(),
        "--callable".to_string(),
    ];
    command.extend(extra.iter().map(ToString::to_string));
    command
}

#[tokio::test]
async fn stdio_sends_the_configured_number_of_calls_plus_one_warm_up() {
    let opts = ProbeOptions {
        fixtures: vec![fixture("read_only", good_args(), 4)],
        raw: false,
        ..ProbeOptions::default()
    };

    let snapshot = probe_stdio(stdio_command("stdio-n", &[]), opts)
        .await
        .expect("probe should succeed");

    assert_eq!(
        count_calls(&snapshot.stderr_tail),
        5,
        "{}",
        snapshot.stderr_tail
    );
    assert_eq!(snapshot.calls.len(), 1);
    let call = &snapshot.calls[0];
    assert_eq!(call.tool, "read_only");
    assert_eq!(call.durations_ms.len(), 4);
    assert_eq!(call.is_error_count, 0);
    assert_eq!(call.structured_content, Some(json!({ "ok": true })));
    // The server echoes the arguments back as text content. None of it may be kept.
    let stored = serde_json::to_string(&snapshot).unwrap();
    assert!(!stored.contains(SENTINEL), "{stored}");
    assert!(!stored.contains("tructuredContent"), "{stored}");
    assert!(!snapshot.stderr_tail.contains(SENTINEL));
}

#[tokio::test]
async fn idempotent_tools_are_called_too() {
    let opts = ProbeOptions {
        fixtures: vec![fixture("idempotent", good_args(), 2)],
        raw: false,
        ..ProbeOptions::default()
    };
    let snapshot = probe_stdio(stdio_command("stdio-idem", &[]), opts)
        .await
        .unwrap();
    assert_eq!(count_calls(&snapshot.stderr_tail), 3);
}

#[tokio::test]
async fn refused_fixtures_send_no_call_and_say_why() {
    let opts = ProbeOptions {
        fixtures: vec![
            fixture("destructive", good_args(), 3),
            fixture("unannotated", good_args(), 3),
            fixture("missing", good_args(), 3),
            fixture("read_only", json!({ "limit": SENTINEL }), 3),
        ],
        raw: false,
        ..ProbeOptions::default()
    };

    let snapshot = probe_stdio(stdio_command("stdio-refused", &[]), opts)
        .await
        .unwrap();

    assert_eq!(
        count_calls(&snapshot.stderr_tail),
        0,
        "{}",
        snapshot.stderr_tail
    );
    assert!(snapshot.calls.is_empty());
    let notes = snapshot.notes.join("\n");
    assert!(notes.contains("destructiveHint"), "{notes}");
    assert!(notes.contains("--allow-side-effects"), "{notes}");
    assert!(notes.contains("does not list"), "{notes}");
    assert!(notes.contains("inputSchema"), "{notes}");
    assert!(!notes.contains(SENTINEL));
}

#[tokio::test]
async fn the_allow_flags_lift_their_refusals_only() {
    let opts = ProbeOptions {
        fixtures: vec![
            fixture("destructive", good_args(), 1),
            fixture("unannotated", good_args(), 1),
            fixture("missing", good_args(), 1),
        ],
        allow_destructive: true,
        allow_side_effects: true,
        raw: false,
        ..ProbeOptions::default()
    };
    let snapshot = probe_stdio(stdio_command("stdio-allow", &[]), opts)
        .await
        .unwrap();
    assert_eq!(count_calls(&snapshot.stderr_tail), 4);
    assert_eq!(snapshot.calls.len(), 2);
}

#[tokio::test]
async fn call_durations_include_the_server_delay() {
    let opts = ProbeOptions {
        fixtures: vec![fixture("read_only", good_args(), 2)],
        raw: false,
        ..ProbeOptions::default()
    };
    let snapshot = probe_stdio(
        stdio_command("stdio-delay", &["--call-delay-ms", "60"]),
        opts,
    )
    .await
    .unwrap();
    assert!(snapshot.calls[0].durations_ms.iter().all(|&ms| ms >= 60));
}

#[tokio::test]
async fn a_timed_out_call_is_cancelled_and_ends_only_its_fixture() {
    let opts = ProbeOptions {
        fixtures: vec![
            fixture("read_only", good_args(), 5),
            fixture("idempotent", good_args(), 5),
        ],
        request_timeout: Duration::from_millis(300),
        raw: false,
        ..ProbeOptions::default()
    };
    let started = Instant::now();
    let snapshot = probe_stdio(stdio_command("stdio-hang", &["--call-hang"]), opts)
        .await
        .unwrap();

    assert!(started.elapsed() < Duration::from_secs(8));
    let log = &snapshot.stderr_tail;
    // One call per fixture: the timeout skips the rest of that fixture only.
    assert_eq!(count_calls(log), 2, "{log}");
    assert_eq!(
        log.matches("received notifications/cancelled").count(),
        2,
        "{log}"
    );
    assert_eq!(snapshot.calls.len(), 2);
    assert!(
        snapshot
            .calls
            .iter()
            .all(|call| call.durations_ms.is_empty())
    );
    let notes = snapshot.notes.join("\n");
    assert_eq!(notes.matches("timed out").count(), 2, "{notes}");
    assert!(!notes.contains(SENTINEL));
}

#[tokio::test]
async fn the_deadline_stops_every_remaining_fixture() {
    let opts = ProbeOptions {
        fixtures: vec![
            fixture("read_only", good_args(), 5),
            fixture("idempotent", good_args(), 5),
        ],
        total_timeout: Duration::from_secs(2),
        raw: false,
        ..ProbeOptions::default()
    };
    let started = Instant::now();
    let snapshot = probe_stdio(stdio_command("stdio-deadline", &["--call-hang"]), opts)
        .await
        .unwrap();

    assert!(started.elapsed() < Duration::from_secs(8));
    assert_eq!(
        count_calls(&snapshot.stderr_tail),
        1,
        "{}",
        snapshot.stderr_tail
    );
    assert!(
        snapshot
            .calls
            .iter()
            .all(|call| call.durations_ms.is_empty())
    );
    let notes = snapshot.notes.join("\n");
    assert!(notes.contains("overall timeout"), "{notes}");
}

#[tokio::test]
async fn without_fixtures_a_callable_server_is_never_called() {
    let snapshot = probe_stdio(stdio_command("stdio-none", &[]), ProbeOptions::default())
        .await
        .unwrap();
    assert!(snapshot.calls.is_empty());
    assert_eq!(count_calls(&snapshot.stderr_tail), 0);
}

/// A fixture server on a free port, killed when dropped.
struct HttpFixture {
    child: Child,
    url: String,
    stderr: Arc<Mutex<String>>,
}

impl HttpFixture {
    fn start(name: &str) -> Self {
        let mut child = Command::new(fixture_server())
            .arg("--tools")
            .arg(tools_file(name))
            .args(["--callable", "--http", "0"])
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

    fn log(&self) -> String {
        self.stderr.lock().unwrap().clone()
    }
}

impl Drop for HttpFixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[tokio::test]
async fn http_sends_exactly_the_configured_number_of_calls() {
    let server = HttpFixture::start("http-n");
    let opts = ProbeOptions {
        fixtures: vec![
            fixture("read_only", good_args(), 5),
            fixture("destructive", good_args(), 5),
        ],
        raw: false,
        ..ProbeOptions::default()
    };

    let snapshot = probe_http(&server.url, opts).await.unwrap();

    assert_eq!(count_calls(&server.log()), 6, "{}", server.log());
    assert_eq!(snapshot.calls.len(), 1);
    assert_eq!(snapshot.calls[0].durations_ms.len(), 5);
    assert!(!serde_json::to_string(&snapshot).unwrap().contains(SENTINEL));
}

#[tokio::test]
async fn http_without_fixtures_never_calls() {
    let server = HttpFixture::start("http-none");
    probe_http(&server.url, ProbeOptions::default())
        .await
        .unwrap();
    assert_eq!(count_calls(&server.log()), 0);
}
