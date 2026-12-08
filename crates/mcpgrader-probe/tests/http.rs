//! Probes the fixture server over Streamable HTTP on 127.0.0.1. No external network.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use mcpgrader_core::{Era, Target};
use mcpgrader_probe::{ProbeError, ProbeOptions, probe_http};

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

/// A fixture server listening on a free port. Killed when dropped.
struct HttpFixture {
    child: Child,
    url: String,
    stderr: Arc<Mutex<String>>,
}

impl HttpFixture {
    fn start(extra: &[&str]) -> Self {
        let mut child = Command::new(fixture_server())
            .arg("--tools")
            .arg(good_tools())
            .args(["--http", "0"])
            .args(extra)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("failed to start fixture-server");
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let addr = line
            .trim()
            .strip_prefix("listening ")
            .unwrap_or_else(|| panic!("unexpected first line {line:?}"))
            .to_string();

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
async fn legacy_fixture_is_probed_over_http() {
    let server = HttpFixture::start(&[]);

    let snapshot = probe_http(&server.url, ProbeOptions::default())
        .await
        .expect("probe should succeed");

    assert_eq!(snapshot.era, Era::Legacy);
    assert_eq!(
        snapshot.target,
        Target::Http {
            url: server.url.clone()
        }
    );
    assert_eq!(snapshot.server.name, "fixture-server");
    assert!(!snapshot.tools.is_empty());
    assert_eq!(snapshot.tools_second_list.as_ref(), Some(&snapshot.tools));
    assert!(snapshot.stderr_tail.is_empty());
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
}

#[tokio::test]
async fn modern_fixture_is_probed_over_http() {
    let server = HttpFixture::start(&["--modern"]);

    let snapshot = probe_http(&server.url, ProbeOptions::default())
        .await
        .expect("probe should succeed");

    assert_eq!(snapshot.era, Era::Modern);
    assert_eq!(snapshot.protocol_version, "2026-07-28");
    assert!(!snapshot.tools.is_empty());
    assert_eq!(snapshot.tools_second_list.as_ref(), Some(&snapshot.tools));
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
}

#[tokio::test]
async fn custom_headers_are_sent_and_tools_are_never_called() {
    let server = HttpFixture::start(&[]);
    let opts = ProbeOptions {
        headers: vec![("X-Probe-Test".into(), "secret-value-123".into())],
        ..ProbeOptions::default()
    };

    probe_http(&server.url, opts)
        .await
        .expect("probe should succeed");

    let log = server.log();
    assert!(log.contains("header x-probe-test"), "{log}");
    assert!(log.contains("received tools/list"), "{log}");
    assert!(!log.contains("tools/call"), "{log}");
    assert!(!log.contains("secret-value-123"), "{log}");
}

#[tokio::test]
async fn an_unreachable_port_fails_quickly() {
    // Bind to get a free port, then close it so nothing listens there.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();

    let started = Instant::now();
    let error = probe_http(
        &format!("http://127.0.0.1:{port}/mcp"),
        ProbeOptions::default(),
    )
    .await
    .expect_err("nothing is listening");

    assert!(matches!(error, ProbeError::Connect(_)), "{error:?}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_server_that_never_answers_hits_the_timeout() {
    let server = HttpFixture::start(&["--hang"]);
    let opts = ProbeOptions {
        connect_timeout: Some(Duration::from_secs(1)),
        total_timeout: Duration::from_secs(2),
        ..ProbeOptions::default()
    };

    let started = Instant::now();
    let error = probe_http(&server.url, opts)
        .await
        .expect_err("a silent server cannot be probed");

    assert!(
        matches!(
            error,
            ProbeError::ConnectTimeout(_) | ProbeError::TotalTimeout(_)
        ),
        "{error:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(6),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn an_invalid_header_is_rejected_without_echoing_its_value() {
    let opts = ProbeOptions {
        headers: vec![("X-Ok".into(), "line\nbreak-secret".into())],
        ..ProbeOptions::default()
    };

    let error = probe_http("http://127.0.0.1:9/mcp", opts)
        .await
        .expect_err("invalid header");

    assert!(matches!(error, ProbeError::InvalidHeader(_)), "{error:?}");
    assert!(!error.to_string().contains("secret"));
}

#[tokio::test]
async fn a_constant_network_delay_does_not_trigger_perf002() {
    // Every request, including the baseline one, waits 700 ms, like a distant server.
    let server = HttpFixture::start(&["--response-delay-ms", "700"]);
    let opts = ProbeOptions {
        raw: false,
        ..ProbeOptions::default()
    };

    let snapshot = probe_http(&server.url, opts)
        .await
        .expect("probe should succeed");

    let timings = &snapshot.timings;
    assert_eq!(timings.list_samples, Some(5));
    let list_ms = timings.list_ms["tools/list"];
    let baseline = timings.list_baseline_ms.expect("a baseline was measured");
    assert!(list_ms >= 700, "{list_ms} ms");
    assert!(baseline >= 700, "{baseline} ms");
    let findings = mcpgrader_checks::run_checks(&snapshot, &[]);
    assert!(
        findings.iter().all(|f| f.id != "PERF002"),
        "list {list_ms} ms, baseline {baseline} ms: {findings:#?}"
    );
}

#[tokio::test]
async fn http_timings_record_the_median_samples_and_baseline() {
    let server = HttpFixture::start(&[]);
    let opts = ProbeOptions {
        raw: false,
        ..ProbeOptions::default()
    };

    let snapshot = probe_http(&server.url, opts)
        .await
        .expect("probe should succeed");

    assert_eq!(snapshot.timings.list_samples, Some(5));
    assert!(snapshot.timings.list_baseline_ms.is_some());
    assert!(!snapshot.timings.startup_warm);
}

#[tokio::test]
async fn an_options_request_that_hangs_does_not_stall_the_probe() {
    let server = HttpFixture::start(&["--hang-options"]);
    let opts = ProbeOptions {
        raw: false,
        raw_request_timeout: Duration::from_secs(10),
        ..ProbeOptions::default()
    };

    let began = Instant::now();
    let snapshot = probe_http(&server.url, opts)
        .await
        .expect("probe should succeed");

    assert_eq!(snapshot.timings.list_baseline_ms, None);
    assert!(
        began.elapsed() < Duration::from_secs(8),
        "{:?}",
        began.elapsed()
    );
}

#[tokio::test]
async fn a_slow_options_answer_is_capped_so_perf002_still_fires() {
    // Every request, OPTIONS included, takes 1.6 s: the baseline is capped at 1 s.
    let server = HttpFixture::start(&["--response-delay-ms", "1600"]);
    let opts = ProbeOptions {
        raw: false,
        ..ProbeOptions::default()
    };

    let snapshot = probe_http(&server.url, opts)
        .await
        .expect("probe should succeed");

    let timings = &snapshot.timings;
    assert_eq!(timings.list_baseline_ms, Some(1_000));
    assert!(timings.list_ms["tools/list"] >= 1_600);
    let findings = mcpgrader_checks::run_checks(&snapshot, &[]);
    let perf002: Vec<_> = findings.iter().filter(|f| f.id == "PERF002").collect();
    assert_eq!(perf002.len(), 1, "{findings:#?}");
    assert!(perf002[0].message.contains("capped at 1000 ms"));
}
