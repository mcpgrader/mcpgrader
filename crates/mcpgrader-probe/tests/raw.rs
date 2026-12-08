//! Raw JSON-RPC probes against the fixture server, over stdio and over HTTP.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use mcpgrader_checks::run_checks;
use mcpgrader_core::{Category, Era, Finding, RawProbe, Severity, Snapshot};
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
        Self::start_with_tools(&good_tools(), extra)
    }

    fn start_with_tools(tools: &Path, extra: &[&str]) -> Self {
        let mut child = Command::new(fixture_server())
            .arg("--tools")
            .arg(tools)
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
    stdio_snapshot_with_tools(&good_tools(), flags).await
}

async fn stdio_snapshot_with_tools(tools: &Path, flags: &[&str]) -> Snapshot {
    let mut cmd = vec![
        fixture_server().to_string_lossy().into_owned(),
        "--tools".to_string(),
        tools.to_string_lossy().into_owned(),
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

/// The `Mcp-Method` probes only run over HTTP, and a modern fixture rejects both with -32020.
fn assert_method_header_rejected(raw: &RawProbe, http: bool) {
    if !http {
        assert!(raw.method_header_mismatch.is_none());
        assert!(raw.method_header_missing.is_none());
        return;
    }
    for reply in [&raw.method_header_mismatch, &raw.method_header_missing] {
        let reply = reply.as_ref().expect("the header probe got a reply");
        assert_eq!(reply.error_code(), Some(-32020));
        assert_eq!(reply.http_status, Some(400));
    }
}

fn assert_modern_clean(snapshot: &Snapshot, http: bool) {
    assert_eq!(snapshot.era, Era::Modern);
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    assert!(snapshot.notes.is_empty(), "{:?}", snapshot.notes);
    let raw = snapshot.raw.as_ref().expect("raw probes were recorded");
    assert_eq!(raw.no_meta.as_ref().unwrap().error_code(), Some(-32602));
    assert!(raw.discover.as_ref().unwrap().result.is_some());
    assert_method_header_rejected(raw, http);
    assert!(raw.notifications_message.is_empty());
    let codes: &[i64] = if http { &[-32602, -32020] } else { &[-32602] };
    assert_eq!(raw.error_codes, codes);
    assert_eq!(migration(snapshot), []);
}

fn assert_modern_sloppy(snapshot: &Snapshot, http: bool) {
    assert_eq!(snapshot.era, Era::Modern);
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    let raw = snapshot.raw.as_ref().expect("raw probes were recorded");
    assert!(raw.no_meta.as_ref().unwrap().result.is_some());
    let codes: &[i64] = if http { &[-32020, -32002] } else { &[-32002] };
    assert_eq!(raw.error_codes, codes);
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
    assert_modern_clean(&stdio_snapshot(&["--modern", "--resources"]).await, false);
}

#[tokio::test]
async fn stdio_modern_sloppy_gets_the_expected_findings() {
    assert_modern_sloppy(
        &stdio_snapshot(&["--modern-sloppy", "--resources"]).await,
        false,
    );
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
    assert_modern_clean(&http_snapshot(&server).await, true);
}

#[tokio::test]
async fn http_modern_sloppy_gets_the_expected_findings() {
    let server = HttpFixture::start(&["--modern-sloppy", "--resources"]);
    assert_modern_sloppy(&http_snapshot(&server).await, true);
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
    let server = HttpFixture::start(&["--modern"]);
    let opts = ProbeOptions {
        headers: vec![("X-Probe-Test".to_string(), "secret-value-123".to_string())],
        ..ProbeOptions::default()
    };
    let snapshot = probe_http(&server.url, opts).await.unwrap();

    let text = serde_json::to_string(&snapshot).unwrap();
    assert!(!text.contains("secret-value-123"));
    assert!(snapshot.raw.is_some(), "the raw probes did not run");
    // The fixture logs a request's header names, then `request <METHOD> <path>`. Every request,
    // whichever probe sent it, must carry the header. The number of timing requests varies on a
    // slow machine, so nothing here counts them.
    let log = server.log();
    let mut headers = Vec::new();
    let mut requests = Vec::new();
    for line in log.lines() {
        if let Some(name) = line.strip_prefix("fixture-server: header ") {
            headers.push(name.to_string());
        } else if let Some(request) = line.strip_prefix("fixture-server: request ") {
            requests.push((request.to_string(), std::mem::take(&mut headers)));
        }
    }
    let posts = requests
        .iter()
        .filter(|(request, _)| request.starts_with("POST"))
        .count();
    assert!(
        posts >= 8,
        "too few POSTs to include the raw session: {log}"
    );
    for (request, names) in &requests {
        assert!(
            names.iter().any(|name| name == "x-probe-test"),
            "{request} was sent without the custom header (it had {names:?})"
        );
    }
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

fn tools_with_headers() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/tools/x_mcp_header.json")
}

#[tokio::test]
async fn http_server_that_accepts_a_wrong_or_missing_method_header_gets_mig012() {
    let server = HttpFixture::start(&["--modern", "--accept-mismatched-method-header"]);
    let snapshot = http_snapshot(&server).await;
    let raw = snapshot.raw.as_ref().unwrap();
    assert!(
        raw.method_header_mismatch
            .as_ref()
            .unwrap()
            .result
            .is_some()
    );
    assert!(raw.method_header_missing.as_ref().unwrap().result.is_some());
    assert_eq!(
        ids(&migration(&snapshot)),
        [("MIG012", Severity::Error), ("MIG012", Severity::Error)]
    );
}

#[tokio::test]
async fn method_header_probes_never_call_tools() {
    let server = HttpFixture::start(&["--modern"]);
    http_snapshot(&server).await;
    let log = server.log();
    assert!(!log.contains("tools/call"), "{log}");
}

#[tokio::test]
async fn stdio_server_that_logs_without_a_log_level_gets_mig014() {
    let snapshot = stdio_snapshot(&["--modern", "--emit-log-notifications"]).await;
    assert_eq!(snapshot.era, Era::Modern);
    // Three `tools/list` calls, plus the one without `_meta`.
    assert_eq!(
        snapshot.raw.as_ref().unwrap().notifications_message,
        ["tools/list"; 4]
    );
    assert_eq!(
        migration(&snapshot),
        [("MIG014".to_string(), Severity::Warn)]
    );
}

#[tokio::test]
async fn a_start_up_log_notification_on_stdio_does_not_fire_mig014() {
    let snapshot = stdio_snapshot(&["--modern", "--startup-log"]).await;
    assert_eq!(snapshot.era, Era::Modern);
    let raw = snapshot.raw.as_ref().unwrap();
    assert!(raw.notifications_message.is_empty(), "{raw:?}");
    assert!(
        migration(&snapshot).is_empty(),
        "{:?}",
        migration(&snapshot)
    );
}

#[tokio::test]
async fn a_slow_start_up_log_notification_on_stdio_does_not_fire_mig014() {
    let snapshot =
        stdio_snapshot(&["--modern", "--startup-log", "--startup-delay-ms", "500"]).await;
    assert_eq!(snapshot.era, Era::Modern);
    let raw = snapshot.raw.as_ref().unwrap();
    assert!(raw.notifications_message.is_empty(), "{raw:?}");
    assert!(
        migration(&snapshot).is_empty(),
        "{:?}",
        migration(&snapshot)
    );
}

#[tokio::test]
async fn http_server_that_logs_without_a_log_level_gets_mig014() {
    let server = HttpFixture::start(&["--modern", "--emit-log-notifications"]);
    let snapshot = http_snapshot(&server).await;
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    // The `tools/list` without `_meta` is rejected before it can log.
    let raw = snapshot.raw.as_ref().unwrap();
    assert!(
        raw.notifications_message.len() >= 3,
        "{:?}",
        raw.notifications_message
    );
    assert!(raw.notifications_message.iter().all(|m| m == "tools/list"));
    assert_eq!(ids(&migration(&snapshot)), [("MIG014", Severity::Warn)]);
}

#[tokio::test]
async fn legacy_server_that_logs_is_not_held_to_mig014() {
    let snapshot = stdio_snapshot(&["--emit-log-notifications"]).await;
    assert_eq!(snapshot.era, Era::Legacy);
    assert_eq!(
        ids(&migration(&snapshot)),
        [("MIG001", Severity::Info), ("MIG002", Severity::Info)]
    );
}

#[tokio::test]
async fn header_annotations_are_checked_over_a_live_stdio_probe() {
    let snapshot = stdio_snapshot_with_tools(&tools_with_headers(), &["--modern"]).await;
    assert_eq!(snapshot.tools.len(), 2);
    let findings = run_checks(&snapshot, &[]);
    let by_tool = |id: &str| -> Vec<(&str, &str)> {
        findings
            .iter()
            .filter(|f| f.id == id)
            .map(|f| (f.tool.as_deref().unwrap_or(""), f.message.as_str()))
            .collect()
    };
    let mig013 = by_tool("MIG013");
    assert!(
        mig013.iter().all(|(tool, _)| *tool == "bad_headers"),
        "{mig013:?}"
    );
    // region and zone repeat, ratio is a number, label is not a token, tags is unreachable.
    assert_eq!(mig013.len(), 5, "{mig013:?}");
    let sec011 = by_tool("SEC011");
    assert_eq!(sec011.len(), 1, "{sec011:?}");
    assert_eq!(sec011[0].0, "bad_headers");
}

#[tokio::test]
async fn a_live_http_probe_sees_the_tool_with_valid_header_annotations() {
    let server = HttpFixture::start_with_tools(&tools_with_headers(), &["--modern"]);
    let snapshot = http_snapshot(&server).await;
    // The HTTP client library drops a tool whose annotations are invalid, as the spec requires of clients.
    let names: Vec<&str> = snapshot
        .tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(names, ["good_headers"]);
    let findings = run_checks(&snapshot, &[]);
    assert!(
        findings
            .iter()
            .all(|f| f.id != "MIG013" && f.id != "SEC011"),
        "{findings:?}"
    );
}
