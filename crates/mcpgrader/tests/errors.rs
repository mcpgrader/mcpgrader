//! Failures are one short plain-English line, whatever a server sends back, and the
//! batch summary is one line per server. Everything runs on 127.0.0.1.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;

use serde_json::Value;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/snapshots")
        .join(name)
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn mcpgrader_in(dir: &Path, envs: &[(&str, &str)], args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .current_dir(dir)
        .envs(envs.iter().copied())
        .args(args)
        .output()
        .expect("failed to run mcpgrader")
}

fn mcpgrader(args: &[&str]) -> Output {
    mcpgrader_in(Path::new(env!("CARGO_TARGET_TMPDIR")), &[], args)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A 130 KB HTML page with escape sequences and CR/LF, like a real server's 404 page.
fn html_page() -> String {
    format!(
        "<!DOCTYPE html>\r\n<html>{}</html>",
        "<p>not here \u{1b}[31m\u{1b}]0;owned\u{7}</p>\r\n".repeat(3_500)
    )
}

/// Answers every request on a free port with `status`, `headers` and `body`.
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

/// No escape or carriage return survives.
fn assert_clean(text: &str) {
    assert!(
        !text.contains('\u{1b}') && !text.contains('\r'),
        "{text:.300?}"
    );
}

/// Nothing of the server's page is quoted at all.
fn assert_no_page(text: &str) {
    assert!(
        !text.contains("<!DOCTYPE") && !text.contains("not here"),
        "{text:.300}"
    );
}

#[test]
fn a_404_html_page_becomes_one_short_line() {
    let port = canned_server("404 Not Found", "", html_page());
    let url = format!("http://127.0.0.1:{port}/mcp");
    let output = mcpgrader(&[&url]);
    assert_eq!(output.status.code(), Some(2));
    let err = stderr(&output);
    assert_eq!(
        err,
        format!("error: HTTP 404 at {url}, check the URL\n"),
        "{err:.300}"
    );
    assert_clean(&err);
    assert_no_page(&err);

    // -v adds the raw detail: cleaned, on one line, about 1,000 characters at most.
    let output = mcpgrader(&["-v", &url]);
    let err = stderr(&output);
    let detail = err
        .lines()
        .find_map(|line| line.strip_prefix("detail: "))
        .expect("a detail line with -v");
    assert!(
        detail.chars().count() <= 1_000,
        "{}",
        detail.chars().count()
    );
    assert_clean(detail);
    assert!(detail.contains("404"), "{detail}");
}

#[test]
fn common_failures_read_in_plain_english() {
    let port = free_port();
    let refused = stderr(&mcpgrader(&[&format!("http://127.0.0.1:{port}/mcp")]));
    assert_eq!(
        refused,
        format!("error: connection refused at 127.0.0.1:{port}, is the server running?\n")
    );

    let port = canned_server(
        "401 Unauthorized",
        "www-authenticate: Bearer\r\n",
        html_page(),
    );
    let unauthorized = stderr(&mcpgrader(&[&format!("http://127.0.0.1:{port}/mcp")]));
    assert_eq!(
        unauthorized,
        "error: needs authentication: the server refused the request without credentials. Pass them with --header \"Authorization: Bearer <token>\" (or the header the server expects)\n"
    );

    // User-Agent alone is not a credential, so the advice stays "needs authentication".
    let port = canned_server("401 Unauthorized", "", html_page());
    let url = format!("http://127.0.0.1:{port}/mcp");
    let with_agent = stderr(&mcpgrader(&["--header", "User-Agent: x", &url]));
    assert!(
        with_agent.starts_with("error: needs authentication:"),
        "{with_agent}"
    );
    let with_flag = stderr(&mcpgrader(&["--user-agent", "x", &url]));
    assert!(
        with_flag.starts_with("error: needs authentication:"),
        "{with_flag}"
    );
    let with_token = stderr(&mcpgrader(&["--header", "X-Api-Key: k", &url]));
    assert_eq!(
        with_token,
        "error: the server rejected the credentials that were sent (HTTP 401)\n"
    );

    let port = canned_server("405 Method Not Allowed", "", html_page());
    let rejected = stderr(&mcpgrader(&[&format!("http://127.0.0.1:{port}/mcp")]));
    assert_eq!(
        rejected,
        "error: the endpoint rejected POST (HTTP 405); it may only support the older HTTP+SSE transport\n"
    );

    let output = mcpgrader(&["--", "sh", "-c", "echo boom >&2; exit 3"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        stderr(&output),
        "error: the server process exited (code 3) before answering (run with -v to see the server's stderr)\n"
    );

    let missing = stderr(&mcpgrader(&[
        "--",
        "definitely-not-a-real-command-mcpgrader",
    ]));
    assert_eq!(
        missing,
        "error: could not start definitely-not-a-real-command-mcpgrader: not found\n"
    );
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
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .find_map(|msg| {
                    let exe = msg["executable"].as_str()?;
                    (msg["target"]["name"] == "fixture-server").then(|| PathBuf::from(exe))
                })
                .expect("cargo did not report the fixture-server executable")
        })
        .clone()
}

struct HangingServer(Child, String);

impl Drop for HangingServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_hanging_server_times_out_with_the_number_of_seconds() {
    let mut child = Command::new(fixture_server())
        .arg("--tools")
        .arg(fixture("good.json"))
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
    let server = HangingServer(child, format!("http://{addr}/mcp"));

    let output = mcpgrader(&["--timeout", "2", &server.1]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stderr(&output), "error: timed out after 2s\n");
}

fn batch_file(dir: &Path) -> PathBuf {
    let not_found = canned_server("404 Not Found", "", html_page());
    let unauthorized = canned_server(
        "401 Unauthorized",
        "www-authenticate: Bearer\r\n",
        html_page(),
    );
    let refused = free_port();
    let path = dir.join("servers.toml");
    std::fs::write(
        &path,
        format!(
            r#"
[[server]]
name = "gone"
url = "http://127.0.0.1:{not_found}/mcp"

[[server]]
name = "locked"
url = "http://127.0.0.1:{unauthorized}/mcp"

[[server]]
name = "down"
url = "http://127.0.0.1:{refused}/mcp"

[[server]]
name = "crashes"
command = ["sh", "-c", "printf '\\033[31mboom\\033[0m\\r\\n' >&2; exit 4"]
"#
        ),
    )
    .unwrap();
    path
}

fn all_files_text(dir: &Path) -> String {
    let mut text = String::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            text.push_str(&all_files_text(&path));
        } else {
            text.push_str(&std::fs::read_to_string(&path).unwrap_or_default());
        }
    }
    text
}

#[test]
fn batch_errors_are_short_classified_and_clean_in_every_output() {
    let dir = scratch("errors-batch");
    let servers = batch_file(&dir);
    let out = dir.join("out");
    let output = mcpgrader_in(
        &dir,
        &[("LC_ALL", "en_US.UTF-8")],
        &[
            "batch",
            servers.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert_eq!(output.status.code(), Some(2));

    let index: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(out.join("index.json")).unwrap()).unwrap();
    let row = |name: &str| index.iter().find(|row| row["name"] == name).unwrap();
    for (name, kind) in [
        ("gone", "not_found"),
        ("locked", "auth_required"),
        ("down", "connection_refused"),
        ("crashes", "process_exited"),
    ] {
        let error = row(name)["error"].as_str().unwrap();
        assert!(error.chars().count() <= 400, "{name}: {}", error.len());
        assert_eq!(row(name)["errorKind"], kind, "{name}");
        assert_clean(error);
        assert_no_page(error);
        let file = std::fs::read_to_string(out.join(name).join("error.txt")).unwrap();
        assert_eq!(file, format!("{error}\n"), "{name}");
    }
    assert!(
        row("crashes")["error"]
            .as_str()
            .unwrap()
            .contains("(code 4)")
    );
    // Nothing the servers sent is left anywhere in the results, or on the terminal.
    for text in [all_files_text(&out), stdout(&output), stderr(&output)] {
        assert_clean(&text);
    }
    assert_no_page(&stdout(&output));
    assert_no_page(&stderr(&output));

    // The terminal gets one line per server and the totals, with no error detail.
    let summary = stdout(&output);
    let lines: Vec<&str> = summary.lines().collect();
    assert_eq!(lines.len(), 5, "{summary}");
    assert!(
        lines
            .iter()
            .take(4)
            .all(|line| line.starts_with('\u{2717}')),
        "{summary}"
    );
    assert!(
        lines.iter().all(|line| line.chars().count() < 200),
        "{summary}"
    );
    assert!(
        lines[4].starts_with("0 graded \u{b7} 4 failed (details in "),
        "{summary}"
    );
    assert!(!stderr(&output).contains("detail:"), "{}", stderr(&output));
}

#[test]
fn batch_summary_uses_ascii_icons_when_the_locale_is_not_utf8() {
    let dir = scratch("errors-batch-ascii");
    let servers = batch_file(&dir);
    let out = dir.join("out");
    let output = mcpgrader_in(
        &dir,
        &[("LC_ALL", "C")],
        &[
            "batch",
            servers.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ],
    );
    let summary = stdout(&output);
    assert!(
        summary.lines().take(4).all(|line| line.starts_with("x ")),
        "{summary}"
    );
    assert!(
        summary.contains(" | ") && !summary.contains('\u{b7}'),
        "{summary}"
    );
    assert!(!summary.contains('\u{2717}'), "{summary}");
}

#[test]
fn batch_verbose_adds_the_raw_detail_to_error_txt_and_stderr() {
    let dir = scratch("errors-batch-verbose");
    let servers = batch_file(&dir);
    let out = dir.join("out");
    let output = mcpgrader_in(
        &dir,
        &[],
        &[
            "-v",
            "batch",
            servers.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ],
    );
    let file = std::fs::read_to_string(out.join("gone/error.txt")).unwrap();
    let detail = file
        .lines()
        .nth(1)
        .and_then(|line| line.strip_prefix("detail: "))
        .unwrap();
    assert!(detail.chars().count() <= 1_000);
    assert!(file.lines().count() == 2, "{file:.300}");
    assert_clean(&file);
    assert!(
        stderr(&output).contains("  detail: "),
        "{:.500}",
        stderr(&output)
    );
    assert!(
        !stdout(&output).contains("details in"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn regrading_a_snapshot_with_huge_error_text_stays_short() {
    let dir = scratch("errors-regrade");
    let out = dir.join("out");
    std::fs::create_dir_all(out.join("big")).unwrap();
    let mut snapshot: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture("good.json")).unwrap()).unwrap();
    snapshot["errors"] = Value::from(vec![format!("tools/list failed: {}", html_page())]);
    snapshot["notes"] = Value::from(vec![html_page()]);
    std::fs::write(out.join("big/snapshot.json"), snapshot.to_string()).unwrap();

    let output = mcpgrader_in(&dir, &[], &["batch", "--regrade", out.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2));
    let index: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(out.join("index.json")).unwrap()).unwrap();
    let error = index[0]["error"].as_str().unwrap();
    assert!(error.chars().count() <= 400, "{}", error.len());
    assert_clean(error);

    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("big/report.json")).unwrap())
            .unwrap();
    for key in ["probeErrors", "probeNotes"] {
        for text in report[key].as_array().unwrap() {
            let text = text.as_str().unwrap();
            assert!(text.chars().count() <= 200, "{key}: {}", text.len());
            assert_clean(text);
        }
    }
    assert_clean(&std::fs::read_to_string(out.join("big/report.md")).unwrap());
    assert_clean(&stdout(&output));
    assert_clean(&stderr(&output));
}

#[test]
fn check_with_huge_error_text_stays_short_in_every_format() {
    let dir = scratch("errors-check");
    let mut snapshot: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture("good.json")).unwrap()).unwrap();
    snapshot["errors"] = Value::from(vec![format!("tools/list failed: {}", html_page())]);
    let path = dir.join("snapshot.json");
    std::fs::write(&path, snapshot.to_string()).unwrap();
    for format in ["terminal", "json", "markdown", "sarif", "junit"] {
        let output = mcpgrader_in(
            &dir,
            &[],
            &[
                "check",
                "--snapshot",
                path.to_str().unwrap(),
                "--format",
                format,
            ],
        );
        let text = stdout(&output);
        assert!(text.len() < 25_000, "{format}: {}", text.len());
        assert!(text.matches("not here").count() < 20, "{format}");
        assert!(
            !anstream::adapter::strip_str(&text)
                .to_string()
                .contains('\u{1b}'),
            "{format}"
        );
    }
}

#[test]
fn out_and_report_confirm_each_file_on_stderr() {
    let dir = scratch("errors-confirm");
    let snapshot = fixture("good.json");
    let snapshot = snapshot.to_str().unwrap();
    let output = mcpgrader_in(
        &dir,
        &[("LC_ALL", "en_US.UTF-8")],
        &[
            "check",
            "--snapshot",
            snapshot,
            "--format",
            "markdown",
            "--out",
            "report.md",
            "--report",
            "json=report.json",
            "--report",
            "sarif=report.sarif",
        ],
    );
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "");
    let lines: Vec<String> = stderr(&output).lines().map(str::to_string).collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines[0].starts_with("wrote report.json \u{b7} grade A ("),
        "{lines:?}"
    );
    assert!(
        lines[1].starts_with("wrote report.sarif \u{b7} grade A ("),
        "{lines:?}"
    );
    assert!(
        lines[2].starts_with("wrote report.md \u{b7} grade A ("),
        "{lines:?}"
    );
    assert!(dir.join("report.md").is_file() && dir.join("report.json").is_file());

    // With stdout as the only output there is nothing to confirm.
    let output = mcpgrader_in(
        &dir,
        &[],
        &["check", "--snapshot", snapshot, "--format", "json"],
    );
    assert_eq!(stderr(&output), "");
    assert!(!stdout(&output).is_empty());
}

#[test]
fn user_agent_does_not_apply_to_a_command() {
    let output = mcpgrader(&["--user-agent", "x", "--", "sh", "-c", "exit 0"]);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        stderr(&output),
        "error: --user-agent only applies to HTTP targets (an http:// or https:// URL)\n"
    );
}

#[test]
fn a_bad_user_agent_is_a_usage_error() {
    let url = "http://127.0.0.1:9/mcp";
    for bad in ["", "a\u{1}b"] {
        let output = mcpgrader(&["--user-agent", bad, url]);
        assert_eq!(output.status.code(), Some(3));
        assert!(
            stderr(&output).starts_with("error: --user-agent must be"),
            "{}",
            stderr(&output)
        );
    }
}

#[test]
fn user_agent_does_not_apply_to_check() {
    let snapshot = fixture("good.json");
    let output = mcpgrader(&[
        "check",
        "--snapshot",
        snapshot.to_str().unwrap(),
        "--user-agent",
        "x",
    ]);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        stderr(&output),
        "error: --user-agent does not apply to this command: nothing is probed\n"
    );
}

#[test]
fn an_oversized_snapshot_is_a_usage_error() {
    let dir = scratch("oversized-snapshot");
    let path = dir.join("big.json");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(65 * 1024 * 1024).unwrap();
    let output = mcpgrader(&["check", "--snapshot", path.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        stderr(&output),
        format!(
            "error: {} is larger than 64 MiB, too big to be a snapshot\n",
            path.display()
        )
    );
}
