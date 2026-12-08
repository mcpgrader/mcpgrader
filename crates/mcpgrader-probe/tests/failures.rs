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
    // Port 1 (tcpmux) has no listener on a normal machine or CI runner. A port from
    // free_port() is released before the probe connects, so a test running in parallel could
    // take it and turn the refusal into a different error.
    let port = 1;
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

/// A 403 whose body echoes the request URL: neither the default message nor `-v` may leak the query.
#[tokio::test]
async fn an_echoed_query_does_not_leak() {
    let port = canned_server("403 Forbidden", "", "forbidden?token=SECRET".into());
    let error = http_failure(&format!("http://127.0.0.1:{port}/mcp?token=SECRET")).await;
    let message = error.to_string();
    let detail = error.detail().unwrap_or_default();
    assert!(
        !message.contains("SECRET") && !detail.contains("SECRET"),
        "{message} / {detail}"
    );
}

const NO_HEADERS_ADVICE: &str = "needs authentication: the server refused the request without credentials. Pass them with --header \"Authorization: Bearer <token>\" (or the header the server expects)";

#[tokio::test]
async fn a_401_without_headers_asks_for_credentials() {
    let port = canned_server("401 Unauthorized", "", html_page());
    let error = http_failure(&format!("http://127.0.0.1:{port}/mcp")).await;
    assert_eq!(error.kind(), Some(FailureKind::AuthRequired), "{error:?}");
    assert_eq!(error.to_string(), NO_HEADERS_ADVICE);
    assert_one_clean_line(&error.to_string());
}

#[tokio::test]
async fn a_bearer_challenge_with_parameters_mentions_oauth() {
    let port = canned_server(
        "401 Unauthorized",
        "www-authenticate: Bearer realm=\"x\"\r\n",
        html_page(),
    );
    let error = http_failure(&format!("http://127.0.0.1:{port}/mcp")).await;
    assert_eq!(
        error.to_string(),
        format!("{NO_HEADERS_ADVICE}. The server advertises OAuth sign-in")
    );
    let port = canned_server(
        "401 Unauthorized",
        "www-authenticate: Basic realm=\"x\"\r\n",
        html_page(),
    );
    let error = http_failure(&format!("http://127.0.0.1:{port}/mcp")).await;
    assert_eq!(error.to_string(), NO_HEADERS_ADVICE);
}

#[tokio::test]
async fn a_401_with_headers_says_the_credentials_were_rejected() {
    let port = canned_server("401 Unauthorized", "", html_page());
    let opts = ProbeOptions {
        headers: vec![("Authorization".into(), "Bearer SECRETTOKEN".into())],
        ..ProbeOptions::default()
    };
    let error = probe_http(&format!("http://127.0.0.1:{port}/mcp"), opts)
        .await
        .expect_err("the probe should fail");
    assert_eq!(error.kind(), Some(FailureKind::AuthRequired), "{error:?}");
    assert_eq!(
        error.to_string(),
        "the server rejected the credentials that were sent (HTTP 401)"
    );
}

#[tokio::test]
async fn a_403_with_a_scope_says_the_scope_is_missing() {
    let port = canned_server(
        "403 Forbidden",
        "www-authenticate: Bearer error=\"insufficient_scope\", scope=\"mcp:write\"\r\n",
        html_page(),
    );
    let opts = ProbeOptions {
        headers: vec![("Authorization".into(), "Bearer t".into())],
        ..ProbeOptions::default()
    };
    let error = probe_http(&format!("http://127.0.0.1:{port}/mcp"), opts)
        .await
        .expect_err("the probe should fail");
    assert_eq!(
        error.to_string(),
        "the token was accepted but lacks the required scope",
        "{error:?}"
    );
}

#[tokio::test]
async fn a_host_named_tls_with_a_refused_connection_still_says_refused() {
    let port = free_port();
    let error = http_failure(&format!("http://tls.localhost:{port}/mcp")).await;
    assert_eq!(
        error.kind(),
        Some(FailureKind::ConnectionRefused),
        "{error:?}"
    );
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
        connect_timeout: Some(Duration::from_secs(1)),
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
async fn a_process_that_exits_reports_its_code_and_hides_stderr_until_verbose() {
    let script = format!(
        "echo first >&2; printf '\\033]0;owned\\007last API_KEY=hunter2 Bearer abc123 \\033[2Jline {}\\r\\n' >&2; exit 3",
        "x".repeat(400)
    );
    let cmd = ["sh", "-c", script.as_str()].map(String::from).to_vec();
    let error = probe_stdio(cmd, ProbeOptions::default())
        .await
        .expect_err("the server exits at once");
    assert_eq!(error.kind(), Some(FailureKind::ProcessExited), "{error:?}");
    let message = error.to_string();
    assert_eq!(
        message,
        "the server process exited (code 3) before answering (run with -v to see the server's stderr)"
    );
    let detail = error.detail().expect("a detail for -v");
    assert!(
        detail.contains("last API_KEY=<redacted> Bearer <redacted>"),
        "{detail}"
    );
    assert!(
        !detail.contains("hunter2") && !detail.contains("abc123"),
        "{detail}"
    );
    assert!(!detail.contains("first"), "{detail}");
    assert_one_clean_line(&detail);
    assert!(
        detail.chars().count() <= 1_000,
        "{}",
        detail.chars().count()
    );
}

/// A stdio server whose JSON-RPC error reads like an HTTP failure still gets the neutral message.
#[tokio::test]
async fn a_stdio_json_rpc_error_that_looks_like_http_stays_neutral() {
    let script = r#"while read line; do case "$line" in *'"id"'*) id=$(printf '%s' "$line" | sed 's/.*"id":\([0-9]*\).*/\1/'); printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32600,"message":"HTTP 401 Unauthorized"}}\n' "$id";; esac; done"#;
    let cmd = ["sh", "-c", script].map(String::from).to_vec();
    let error = probe_stdio(cmd, ProbeOptions::default())
        .await
        .expect_err("the server answers with an error");
    let message = error.to_string();
    assert!(
        message.starts_with("the server returned an error: "),
        "{message}"
    );
    assert!(
        !message.contains("--header") && !message.contains("URL"),
        "{message}"
    );
    assert_ne!(error.kind(), Some(FailureKind::AuthRequired), "{error:?}");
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

/// Answers 401 to every request and keeps each request's `User-Agent` line.
fn recording_server() -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let log = log.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                    if line.trim().is_empty() {
                        break;
                    }
                    let lower = line.to_ascii_lowercase();
                    if lower.starts_with("user-agent:") {
                        log.lock().unwrap().push(lower.trim().to_string());
                    }
                    if let Some(value) = lower.strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let mut request_body = vec![0; length];
                let _ = reader.read_exact(&mut request_body);
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                );
            });
        }
    });
    (port, seen)
}

#[tokio::test]
async fn the_transport_sends_the_default_user_agent_a_custom_one_or_the_header() {
    let (port, seen) = recording_server();
    let url = format!("http://127.0.0.1:{port}/mcp");
    let _ = http_failure(&url).await;
    let default = seen.lock().unwrap().clone();
    assert!(
        !default.is_empty()
            && default
                .iter()
                .all(|line| line.starts_with("user-agent: mcpgrader/")),
        "{default:?}"
    );

    seen.lock().unwrap().clear();
    let opts = ProbeOptions {
        user_agent: Some("Custom/9".into()),
        ..ProbeOptions::default()
    };
    let _ = probe_http(&url, opts).await;
    let custom = seen.lock().unwrap().clone();
    assert!(
        !custom.is_empty() && custom.iter().all(|line| line == "user-agent: custom/9"),
        "{custom:?}"
    );

    seen.lock().unwrap().clear();
    let opts = ProbeOptions {
        user_agent: Some("Custom/9".into()),
        headers: vec![("User-Agent".into(), "Header/1".into())],
        ..ProbeOptions::default()
    };
    let _ = probe_http(&url, opts).await;
    let header = seen.lock().unwrap().clone();
    assert!(
        !header.is_empty() && header.iter().all(|line| line == "user-agent: header/1"),
        "{header:?}"
    );
}

#[tokio::test]
async fn a_401_with_only_a_user_agent_still_asks_for_credentials() {
    let port = canned_server("401 Unauthorized", "", html_page());
    let opts = ProbeOptions {
        headers: vec![("User-Agent".into(), "x".into())],
        ..ProbeOptions::default()
    };
    let error = probe_http(&format!("http://127.0.0.1:{port}/mcp"), opts)
        .await
        .expect_err("the probe should fail");
    assert_eq!(error.to_string(), NO_HEADERS_ADVICE);
}

#[tokio::test]
async fn a_401_with_a_non_auth_header_still_asks_for_credentials() {
    let port = canned_server("401 Unauthorized", "", html_page());
    let opts = ProbeOptions {
        headers: vec![("X-Request-Id".into(), "abc".into())],
        ..ProbeOptions::default()
    };
    let error = probe_http(&format!("http://127.0.0.1:{port}/mcp"), opts)
        .await
        .expect_err("the probe should fail");
    assert_eq!(error.to_string(), NO_HEADERS_ADVICE);
}

#[tokio::test]
async fn a_401_says_the_credentials_were_rejected_for_any_credential_like_header_even_beside_a_user_agent()
 {
    let rejected = "the server rejected the credentials that were sent (HTTP 401)";
    let cases: [&[(&str, &str)]; 4] = [
        &[("Cookie", "sid=1")],
        &[("X-API-Key", "k")],
        &[("Proxy-Authorization", "Basic eA==")],
        &[("User-Agent", "x"), ("Authorization", "Bearer t")],
    ];
    for headers in cases {
        let port = canned_server("401 Unauthorized", "", html_page());
        let opts = ProbeOptions {
            headers: headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            ..ProbeOptions::default()
        };
        let error = probe_http(&format!("http://127.0.0.1:{port}/mcp"), opts)
            .await
            .expect_err("the probe should fail");
        assert_eq!(error.to_string(), rejected, "headers {headers:?}");
        assert_eq!(
            error.kind(),
            Some(FailureKind::AuthRequired),
            "headers {headers:?}"
        );
    }
}
