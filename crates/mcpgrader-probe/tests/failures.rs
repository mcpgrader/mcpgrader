//! A probe that cannot talk to a server says why in plain English: refused, 404, 405,
//! 401, TLS, a hang, a process that exits, a command that does not exist.
//! Everything runs on 127.0.0.1. No external network.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use mcpgrader_probe::{FailureKind, ProbeError, ProbeOptions, probe_http, probe_stdio};

/// A 130 KB HTML page, like the one a real server returned for a wrong URL.
fn html_page() -> String {
    format!(
        "<!DOCTYPE html>\r\n<html>{}</html>",
        "<p>not here \u{1b}[31m</p>\r\n".repeat(5_000)
    )
}

/// Answers every request on a free port with `status`, `headers` and `body`.
/// Returns the port. The thread ends with the test process.
fn canned_server(status: &str, headers: &'static str, body: String) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let status = status.to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (status, body) = (status.clone(), body.clone());
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let mut request_body = vec![0; length];
                let _ = reader.read_exact(&mut request_body);
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\n{headers}content-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    port
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn http_failure(url: &str) -> ProbeError {
    probe_http(url, ProbeOptions::default())
        .await
        .expect_err("the probe should fail")
}

fn assert_one_clean_line(text: &str) {
    assert!(
        !text.contains('\n') && !text.contains('\r') && !text.contains('\u{1b}'),
        "{text:?}"
    );
}

#[tokio::test]
async fn a_refused_connection_names_the_host_and_port() {
    let port = free_port();
    let error = http_failure(&format!("http://127.0.0.1:{port}/mcp")).await;
    assert_eq!(
        error.kind(),
        Some(FailureKind::ConnectionRefused),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        format!("connection refused at 127.0.0.1:{port}, is the server running?")
    );
}

#[tokio::test]
async fn a_404_page_is_not_echoed_and_the_url_is_redacted() {
    let port = canned_server("404 Not Found", "", html_page());
    let error = http_failure(&format!("http://127.0.0.1:{port}/mcp?token=SECRET")).await;
    assert_eq!(error.kind(), Some(FailureKind::NotFound), "{error:?}");
    let message = error.to_string();
    assert_eq!(
        message,
        format!("HTTP 404 at http://127.0.0.1:{port}/mcp?<redacted>, check the URL")
    );
    let detail = error.detail().expect("a detail for -v");
    assert!(detail.chars().count() <= 1_000, "{}", detail.len());
    assert_one_clean_line(&detail);
    assert!(!detail.contains("SECRET") && !message.contains("SECRET"));
}

#[tokio::test]
async fn a_405_points_at_the_older_transport() {
    let port = canned_server("405 Method Not Allowed", "allow: GET\r\n", html_page());
    let error = http_failure(&format!("http://127.0.0.1:{port}/mcp")).await;
    assert_eq!(
        error.kind(),
        Some(FailureKind::MethodNotAllowed),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "the endpoint rejected POST (HTTP 405); it may only support the older HTTP+SSE transport"
    );
}

#[tokio::test]
async fn a_401_asks_for_a_login() {
    for headers in ["www-authenticate: Bearer realm=\"x\"\r\n", ""] {
        let port = canned_server("401 Unauthorized", headers, html_page());
        let error = http_failure(&format!("http://127.0.0.1:{port}/mcp")).await;
        assert_eq!(error.kind(), Some(FailureKind::AuthRequired), "{error:?}");
        assert_eq!(
            error.to_string(),
            "needs a login (OAuth or a token); pass one with --header 'Authorization: Bearer …'"
        );
        assert_one_clean_line(&error.to_string());
    }
}

#[tokio::test]
async fn plain_http_on_an_https_url_is_a_tls_failure() {
    let port = canned_server("200 OK", "", "hello".into());
    let error = http_failure(&format!("https://127.0.0.1:{port}/mcp")).await;
    assert_eq!(error.kind(), Some(FailureKind::TlsFailure), "{error:?}");
    assert_eq!(error.to_string(), "TLS handshake failed with 127.0.0.1");
}

fn fixture_server() -> PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT
        .get_or_init(|| {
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
                    let exe = msg["executable"].as_str()?;
                    (msg["target"]["name"] == "fixture-server").then(|| PathBuf::from(exe))
                })
                .expect("cargo did not report the fixture-server executable")
        })
        .clone()
}

/// A fixture server that never answers. Killed when dropped.
struct HangingServer(Child, String);

impl HangingServer {
    fn start() -> Self {
        let tools =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshots/good.json");
        let mut child = Command::new(fixture_server())
            .arg("--tools")
            .arg(tools)
            .args(["--http", "0", "--hang"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("failed to start fixture-server");
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let addr = line
            .trim()
            .strip_prefix("listening ")
            .expect("port line")
            .to_string();
        Self(child, format!("http://{addr}/mcp"))
    }
}

impl Drop for HangingServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
async fn a_server_that_never_answers_times_out_in_seconds() {
    let server = HangingServer::start();
    let opts = ProbeOptions {
        connect_timeout: Duration::from_secs(1),
        total_timeout: Duration::from_secs(3),
        ..ProbeOptions::default()
    };
    let error = probe_http(&server.1, opts)
        .await
        .expect_err("a hang cannot be probed");
    assert_eq!(error.kind(), Some(FailureKind::Timeout), "{error:?}");
    assert_eq!(error.to_string(), "timed out after 1s");
}

#[tokio::test]
async fn a_process_that_exits_reports_its_code_and_last_stderr_line() {
    let script = format!(
        "echo first >&2; printf '\\033]0;owned\\007last \\033[2Jline {}\\r\\n' >&2; exit 3",
        "x".repeat(400)
    );
    let cmd = ["sh", "-c", script.as_str()].map(String::from).to_vec();
    let error = probe_stdio(cmd, ProbeOptions::default())
        .await
        .expect_err("the server exits at once");
    assert_eq!(error.kind(), Some(FailureKind::ProcessExited), "{error:?}");
    let message = error.to_string();
    assert!(
        message.starts_with("the server process exited (code 3) before answering (stderr: "),
        "{message}"
    );
    assert!(message.contains("last"), "{message}");
    assert!(!message.contains("first"), "{message}");
    assert_one_clean_line(&message);
    assert!(message.chars().count() < 300, "{}", message.chars().count());
}

#[tokio::test]
async fn a_missing_command_says_not_found() {
    let cmd = vec!["definitely-not-a-real-command-mcpgrader".to_string()];
    let error = probe_stdio(cmd, ProbeOptions::default())
        .await
        .expect_err("spawn should fail");
    assert_eq!(error.kind(), Some(FailureKind::SpawnFailed), "{error:?}");
    assert_eq!(
        error.to_string(),
        "could not start definitely-not-a-real-command-mcpgrader: not found"
    );
}
