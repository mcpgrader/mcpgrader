//! Raw JSON-RPC probes against the fixture server, over stdio and over HTTP.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use mcpgrader_checks::run_checks;
use mcpgrader_core::{Category, Era, Finding, Severity, Snapshot};
use mcpgrader_probe::{ProbeOptions, probe_http, probe_stdio};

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

/// Probe the fixture server over stdio with `flags`.
async fn stdio_snapshot(flags: &[&str]) -> Snapshot {
    let mut cmd = vec![
        fixture_server().to_string_lossy().into_owned(),
        "--tools".to_string(),
        good_tools().to_string_lossy().into_owned(),
    ];
    cmd.extend(flags.iter().map(ToString::to_string));
    probe_stdio(cmd, ProbeOptions::default())
        .await
        .expect("probe should succeed")
}

async fn http_snapshot(server: &HttpFixture) -> Snapshot {
    probe_http(&server.url, ProbeOptions::default())
        .await
        .expect("probe should succeed")
}

/// `(id, severity)` of every migration finding, in report order.
fn migration(snapshot: &Snapshot) -> Vec<(String, Severity)> {
    run_checks(snapshot, &[])
        .into_iter()
        .filter(|finding: &Finding| finding.category == Category::Migration)
        .map(|finding| (finding.id, finding.severity))
        .collect()
}

fn ids(findings: &[(String, Severity)]) -> Vec<(&str, Severity)> {
    findings
        .iter()
        .map(|(id, sev)| (id.as_str(), *sev))
        .collect()
}

fn assert_legacy(snapshot: &Snapshot) {
    assert_eq!(snapshot.era, Era::Legacy);
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    assert!(snapshot.notes.is_empty(), "{:?}", snapshot.notes);
    let raw = snapshot.raw.as_ref().expect("raw probes were recorded");
    assert_eq!(raw.discover.as_ref().unwrap().error_code(), Some(-32601));
    assert_eq!(raw.tools_lists.len(), 3);
    assert!(raw.no_meta.is_none());
    assert_eq!(raw.tools_lists[0].names.len(), snapshot.tools.len());
    assert_eq!(
        ids(&migration(snapshot)),
        [("MIG001", Severity::Info), ("MIG002", Severity::Info)]
    );
}

fn assert_modern_clean(snapshot: &Snapshot) {
    assert_eq!(snapshot.era, Era::Modern);
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    assert!(snapshot.notes.is_empty(), "{:?}", snapshot.notes);
    let raw = snapshot.raw.as_ref().expect("raw probes were recorded");
    assert_eq!(raw.no_meta.as_ref().unwrap().error_code(), Some(-32602));
    assert!(raw.discover.as_ref().unwrap().result.is_some());
    assert_eq!(raw.error_codes, [-32602]);
    assert_eq!(migration(snapshot), []);
}

fn assert_modern_sloppy(snapshot: &Snapshot) {
    assert_eq!(snapshot.era, Era::Modern);
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    let raw = snapshot.raw.as_ref().expect("raw probes were recorded");
    assert!(raw.no_meta.as_ref().unwrap().result.is_some());
    assert_eq!(raw.error_codes, [-32002]);
    assert_eq!(raw.resource_read_error.as_ref().unwrap()["code"], -32002);
    assert_eq!(
        ids(&migration(snapshot)),
        [
            ("MIG003", Severity::Error),
            ("MIG004", Severity::Error),
            ("MIG005", Severity::Warn),
            ("MIG007", Severity::Error),
        ]
    );
}

#[tokio::test]
async fn stdio_legacy_records_raw_probes_and_reports_info() {
    assert_legacy(&stdio_snapshot(&[]).await);
}

#[tokio::test]
async fn stdio_modern_passes_every_migration_check() {
    assert_modern_clean(&stdio_snapshot(&["--modern", "--resources"]).await);
}

#[tokio::test]
async fn stdio_modern_sloppy_gets_the_expected_findings() {
    assert_modern_sloppy(&stdio_snapshot(&["--modern-sloppy", "--resources"]).await);
}

#[tokio::test]
async fn stdio_legacy_resource_error_is_info() {
    let snapshot = stdio_snapshot(&["--resources"]).await;
    assert_eq!(snapshot.raw.as_ref().unwrap().error_codes, [-32601, -32002]);
    assert!(
        ids(&migration(&snapshot)).contains(&("MIG007", Severity::Info)),
        "{:?}",
        migration(&snapshot)
    );
}

#[tokio::test]
async fn no_raw_option_skips_the_raw_probes() {
    let cmd = vec![
        fixture_server().to_string_lossy().into_owned(),
        "--tools".to_string(),
        good_tools().to_string_lossy().into_owned(),
        "--modern".to_string(),
    ];
    let opts = ProbeOptions {
        raw: false,
        ..ProbeOptions::default()
    };
    let snapshot = probe_stdio(cmd, opts).await.unwrap();
    assert!(snapshot.raw.is_none());
    assert!(snapshot.notes.is_empty());
    assert_eq!(migration(&snapshot), []);
}

#[tokio::test]
async fn http_legacy_records_raw_probes_and_reports_info() {
    let server = HttpFixture::start(&[]);
    assert_legacy(&http_snapshot(&server).await);
}

#[tokio::test]
async fn http_modern_passes_every_migration_check() {
    let server = HttpFixture::start(&["--modern", "--resources"]);
    assert_modern_clean(&http_snapshot(&server).await);
}

#[tokio::test]
async fn http_modern_sloppy_gets_the_expected_findings() {
    let server = HttpFixture::start(&["--modern-sloppy", "--resources"]);
    assert_modern_sloppy(&http_snapshot(&server).await);
}

#[tokio::test]
async fn raw_probes_only_send_safe_read_only_methods() {
    for flags in [&[][..], &["--modern", "--resources"][..]] {
        let server = HttpFixture::start(flags);
        http_snapshot(&server).await;
        let log = server.log();
        let methods: Vec<&str> = log
            .lines()
            .filter_map(|line| line.strip_prefix("fixture-server: received "))
            .collect();
        for method in &methods {
            assert!(
                [
                    "initialize",
                    "notifications/initialized",
                    "server/discover",
                    "tools/list",
                    "resources/list",
                    "resources/templates/list",
                    "resources/read",
                ]
                .contains(method),
                "unexpected method {method} in {methods:?}"
            );
        }
        assert!(
            !log.contains("tools/call") && !log.contains("ping"),
            "{log}"
        );
    }
}

#[tokio::test]
async fn raw_http_probes_send_the_custom_headers_and_keep_them_out_of_the_snapshot() {
    let headers = vec![("X-Probe-Test".to_string(), "secret-value-123".to_string())];
    let sent = |raw: bool| {
        let headers = headers.clone();
        async move {
            let server = HttpFixture::start(&["--modern"]);
            let opts = ProbeOptions {
                headers,
                raw,
                ..ProbeOptions::default()
            };
            let snapshot = probe_http(&server.url, opts).await.unwrap();
            let text = serde_json::to_string(&snapshot).unwrap();
            assert!(!text.contains("secret-value-123"));
            server.log().matches("header x-probe-test").count()
        }
    };
    // discover, three tools/list and the one without `_meta`.
    assert_eq!(sent(true).await - sent(false).await, 5);
}

#[tokio::test]
async fn silent_discover_costs_the_raw_session_one_short_timeout() {
    let cmd = || {
        vec![
            fixture_server().to_string_lossy().into_owned(),
            "--tools".to_string(),
            good_tools().to_string_lossy().into_owned(),
            "--ignore-discover".to_string(),
        ]
    };
    let run = |raw: bool| async move {
        let opts = ProbeOptions {
            raw,
            ..ProbeOptions::default()
        };
        let started = std::time::Instant::now();
        let snapshot = probe_stdio(cmd(), opts).await.unwrap();
        (started.elapsed(), snapshot)
    };
    let (without, _) = run(false).await;
    let (with, snapshot) = run(true).await;
    assert!(
        with <= without + std::time::Duration::from_secs(6),
        "raw probes took {with:?}, without them {without:?}"
    );
    let stopped: Vec<&String> = snapshot
        .notes
        .iter()
        .filter(|note| note.starts_with("raw probe stopped: server/discover timed out"))
        .collect();
    assert_eq!(stopped.len(), 1, "{:?}", snapshot.notes);
    assert!(
        snapshot
            .notes
            .iter()
            .all(|note| !note.contains("tools/list")),
        "{:?}",
        snapshot.notes
    );
}
