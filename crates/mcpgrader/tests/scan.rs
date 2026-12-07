//! End-to-end tests for `mcpgrader scan`. The files in `fixtures/clients/` are
//! templates: `FIXTURE_SERVER` and `FIXTURE_TOOLS` are filled in with real paths.
//! Every secret in them starts with `SENTINEL`, and no output may contain one.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A fresh, empty directory in cargo's per-target scratch space.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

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

/// A JSON string body (no quotes) for a path.
fn escaped(path: &Path) -> String {
    let quoted = serde_json::to_string(path.to_str().unwrap()).unwrap();
    quoted[1..quoted.len() - 1].to_string()
}

/// Copy a client fixture to `dest`, filling in the fixture server and its tools.
fn install(fixture: &str, dest: &Path) {
    let text = std::fs::read_to_string(root().join("fixtures/clients").join(fixture)).unwrap();
    let text = text
        .replace("FIXTURE_SERVER", &escaped(&fixture_server()))
        .replace(
            "FIXTURE_TOOLS",
            &escaped(&root().join("fixtures/snapshots/good.json")),
        );
    std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
    std::fs::write(dest, text).unwrap();
}

/// Where Claude Desktop keeps its config, below a home directory.
fn desktop_path(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Claude/claude_desktop_config.json")
    } else if cfg!(windows) {
        home.join("AppData/Roaming/Claude/claude_desktop_config.json")
    } else {
        home.join(".config/Claude/claude_desktop_config.json")
    }
}

/// A fake home holding every user-level client file.
fn fake_home(name: &str) -> PathBuf {
    let home = scratch(name);
    install("claude_desktop_config.json", &desktop_path(&home));
    install("claude.json", &home.join(".claude.json"));
    install("cursor_mcp.json", &home.join(".cursor/mcp.json"));
    install(
        "windsurf_mcp_config.json",
        &home.join(".codeium/windsurf/mcp_config.json"),
    );
    home
}

/// A working directory with the three project-level files.
fn fake_project(name: &str) -> PathBuf {
    let cwd = scratch(name);
    install("claude_desktop_config.json", &cwd.join(".mcp.json"));
    install("cursor_mcp.json", &cwd.join(".cursor/mcp.json"));
    install("vscode_mcp.json", &cwd.join(".vscode/mcp.json"));
    cwd
}

fn scan(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .current_dir(cwd)
        .arg("scan")
        .args(args)
        .output()
        .expect("failed to run mcpgrader")
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn no_secrets(text: &str) {
    assert!(!text.contains("SENTINEL"), "a secret leaked:\n{text}");
}

fn code(output: &Output) -> i32 {
    output.status.code().unwrap()
}

/// All files below `dir`, as text.
fn all_text(dir: &Path) -> String {
    let mut text = String::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            text.push_str(&all_text(&path));
        } else {
            text.push_str(&std::fs::read_to_string(&path).unwrap_or_default());
        }
    }
    text
}

fn index(dir: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(dir.join("index.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn row<'a>(index: &'a [Value], name: &str) -> &'a Value {
    index
        .iter()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("no row {name} in {index:?}"))
}

#[test]
fn listing_shows_counts_and_never_values() {
    let cwd = scratch("scan-list-cwd");
    let dir = scratch("scan-list-files");
    let mut args = vec!["--source".to_string()];
    for (fixture, name) in [
        ("claude_desktop_config.json", "a.json"),
        ("vscode_mcp.json", "b.json"),
        ("claude.json", "c.json"),
        ("windsurf_mcp_config.json", "d.json"),
    ] {
        install(fixture, &dir.join(name));
        args.push(dir.join(name).to_str().unwrap().to_string());
        args.push("--source".to_string());
    }
    std::fs::copy(
        root().join("fixtures/clients/bad.json"),
        dir.join("bad.json"),
    )
    .unwrap();
    args.push(dir.join("bad.json").to_str().unwrap().to_string());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let output = scan(&cwd, &args);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let (stdout, stderr) = (out(&output), err(&output));
    no_secrets(&stdout);
    no_secrets(&stderr);
    let header = stdout.lines().next().unwrap();
    for column in ["source", "level", "name", "transport", "target", "keys"] {
        assert!(header.contains(column), "{header}");
    }
    // alpha, needs-token, vs-local, vs-remote, vs-env, remote, legacy, maybe-legacy,
    // claude-code project app-server, wind. The disabled entry is left out.
    assert_eq!(stdout.lines().count(), 1 + 10, "{stdout}");
    assert!(!stdout.contains("never-run (disabled)"));
    assert!(
        stdout.contains("https://127.0.0.1:9/mcp?<redacted>"),
        "{stdout}"
    );
    assert!(stdout.contains("sse"), "{stdout}");
    assert!(stdout.contains("app-server (app)"), "{stdout}");
    assert!(!stdout.contains("/work/app"), "{stdout}");
    assert!(stderr.contains("warning: bad.json"), "{stderr}");
}

#[test]
fn json_listing_has_counts_and_no_values() {
    let cwd = scratch("scan-json-cwd");
    let file = cwd.join("c.json");
    install("claude.json", &file);
    let output = scan(
        &cwd,
        &["--source", file.to_str().unwrap(), "--format", "json"],
    );
    assert_eq!(code(&output), 0, "{}", err(&output));
    no_secrets(&out(&output));
    let list: Vec<Value> = serde_json::from_str(&out(&output)).unwrap();
    assert_eq!(list.len(), 4);
    let remote = list.iter().find(|s| s["name"] == "remote").unwrap();
    assert_eq!(remote["transport"], "http");
    assert_eq!(remote["headerCount"], 1);
    assert_eq!(remote["envCount"], 0);
    assert_eq!(remote["level"], "user");
}

#[test]
fn a_fake_home_lists_user_and_project_servers() {
    let home = fake_home("scan-home-list");
    let cwd = fake_project("scan-home-list-cwd");
    let output = scan(&cwd, &["--home", home.to_str().unwrap()]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    no_secrets(&out(&output));
    no_secrets(&err(&output));
    let stdout = out(&output);
    let cwd_name = cwd.file_name().unwrap().to_str().unwrap();
    for source in [
        "claude_desktop_config.json",
        "~/.claude.json",
        "~/.cursor/mcp.json",
        "~/.codeium/windsurf/mcp_config.json",
        &format!("{cwd_name}/.mcp.json"),
        &format!("{cwd_name}/.cursor/mcp.json"),
        &format!("{cwd_name}/.vscode/mcp.json"),
    ] {
        assert!(stdout.contains(source), "{source} missing:\n{stdout}");
    }
    let local = stdout.lines().find(|l| l.contains("app-server")).unwrap();
    assert!(local.contains(" local "), "{local}");
    let project_rows = stdout.lines().filter(|l| l.contains(" project ")).count();
    assert_eq!(project_rows, 6, "{stdout}");
}

#[test]
fn grading_skips_what_cannot_run_and_never_starts_project_servers() {
    let home = fake_home("scan-grade-home");
    let cwd = fake_project("scan-grade-cwd");
    let results = scratch("scan-grade-out");
    let output = scan(
        &cwd,
        &[
            "--home",
            home.to_str().unwrap(),
            "--grade",
            "--out",
            results.to_str().unwrap(),
        ],
    );
    // The https://127.0.0.1:9 servers cannot be reached.
    assert_eq!(code(&output), 2, "{}", err(&output));
    let (stdout, stderr) = (out(&output), err(&output));
    no_secrets(&stdout);
    no_secrets(&stderr);
    no_secrets(&all_text(&results));
    let cwd_name = cwd.file_name().unwrap().to_str().unwrap();
    // The project files repeat the user-level alpha servers: each target is graded once.
    assert!(
        stderr.contains(&format!(
            "grading alpha: claude-desktop, {cwd_name}/.mcp.json ("
        )),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!(
            "grading alpha: cursor, {cwd_name}/.cursor/mcp.json ("
        )),
        "{stderr}"
    );
    assert_eq!(stderr.matches("grading alpha").count(), 2, "{stderr}");
    assert!(
        stderr.contains("grading app-server: claude-code (local app) ("),
        "{stderr}"
    );
    assert!(!stderr.contains("grading vs-"), "{stderr}");
    assert!(stderr.contains("project-level server(s)"), "{stderr}");
    // One line per server and a totals line; no table header and no multi-line detail.
    let summary = stdout.lines().last().unwrap();
    assert!(
        summary.contains(" graded ")
            && summary.contains(" failed ")
            && summary.contains(['\u{b7}', '|']),
        "{stdout}"
    );
    assert!(summary.contains("skipped"), "{stdout}");
    assert!(
        stdout.lines().all(|line| line.chars().count() < 200),
        "{stdout}"
    );

    let index = index(&results);
    // Graded, with files: the same alpha server in two clients keeps both.
    for name in ["alpha-claude-desktop", "alpha-cursor", "app-server"] {
        assert!(row(&index, name)["grade"].is_string(), "{name}");
        assert!(results.join(name).join("report.json").is_file());
        assert!(results.join(name).join("snapshot.json").is_file());
    }
    // Failed probes count as failures.
    for name in ["remote", "wind"] {
        assert!(row(&index, name)["error"].is_string(), "{name}");
    }
    // Skipped: a note, no directory, no failure.
    let note = |name: &str| row(&index, name)["note"].as_str().unwrap().to_string();
    assert_eq!(
        note("needs-token"),
        "needs input the client provides interactively"
    );
    assert_eq!(
        note("legacy"),
        "legacy HTTP+SSE transport is not supported (deprecated); MIG009"
    );
    let tried = note("maybe-legacy");
    assert!(
        tried.starts_with("legacy HTTP+SSE transport is not supported (deprecated); MIG009. Tried Streamable HTTP once: "),
        "{tried}"
    );
    assert!(row(&index, "maybe-legacy")["error"].is_null());
    assert!(!results.join("legacy").exists());
    assert!(!results.join("maybe-legacy").exists());
    let places = row(&index, "alpha-claude-desktop")["sources"].clone();
    assert_eq!(
        places,
        serde_json::json!(["claude-desktop", format!("{cwd_name}/.mcp.json")])
    );
    // Project-level entries are listed, not run.
    for name in ["vs-local", "vs-remote", "vs-env"] {
        assert!(
            row(&index, name)["note"]
                .as_str()
                .unwrap()
                .contains("without --project"),
            "{name}"
        );
        assert!(!results.join(name).exists(), "{name} was started");
    }
    assert!(index.iter().all(|row| row["name"] != "off"));
    assert!(!stdout.contains(home.to_str().unwrap()), "{stdout}");
    assert!(!all_text(&results).contains(home.to_str().unwrap()));
}

#[test]
fn everything_graded_or_skipped_exits_0_and_project_needs_the_flag() {
    let cwd = fake_project("scan-ok-cwd");
    let files = scratch("scan-ok-files");
    let file = files.join("desktop.json");
    install("claude_desktop_config.json", &file);
    let file = file.to_str().unwrap();

    let output = scan(&cwd, &["--source", file, "--grade"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(out(&output).contains("alpha"), "{}", out(&output));
    assert!(out(&output).contains("skipped"), "{}", out(&output));

    // --source never reads the project files, with or without --project.
    let output = scan(&cwd, &["--source", file, "--grade", "--project"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(!err(&output).contains("project-level"), "{}", err(&output));

    // With --project the project servers that can run are started.
    let home = scratch("scan-ok-home");
    let output = scan(
        &cwd,
        &["--home", home.to_str().unwrap(), "--grade", "--project"],
    );
    assert_eq!(code(&output), 0, "{}", err(&output));
    let stderr = err(&output);
    no_secrets(&stderr);
    no_secrets(&out(&output));
    let cwd_name = cwd.file_name().unwrap().to_str().unwrap();
    assert!(
        stderr.contains(&format!("grading alpha: {cwd_name}/.mcp.json (")),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("grading vs-local: {cwd_name}/.vscode/mcp.json (")),
        "{stderr}"
    );
    let stdout = out(&output);
    let line = |name: &str| {
        stdout
            .lines()
            .find(|l| l.contains(name))
            .unwrap_or_default()
    };
    // The summary names a server and where it is configured, and a skipped one gives its reason.
    assert!(
        line(&format!("vs-remote: {cwd_name}/.vscode/mcp.json")).contains("needs input"),
        "{stdout}"
    );
    assert!(
        line("vs-env").contains("needs input the client provides interactively"),
        "{stdout}"
    );
    assert!(
        stdout.lines().last().unwrap().contains("skipped"),
        "{stdout}"
    );
}

#[test]
fn usage_mistakes() {
    let cwd = scratch("scan-usage-cwd");
    assert_eq!(code(&scan(&cwd, &["--project"])), 3);
    assert_eq!(code(&scan(&cwd, &["--out", "x"])), 3);
    assert_eq!(
        code(&scan(
            &cwd,
            &["--source", cwd.join("missing.json").to_str().unwrap()]
        )),
        3
    );
    let missing = cwd.join("missing.json");
    let output = scan(&cwd, &["--source", missing.to_str().unwrap()]);
    assert_eq!(err(&output).trim(), "error: cannot read missing.json");
    let output = scan(&cwd, &["--home", cwd.to_str().unwrap()]);
    assert_eq!(code(&output), 0);
    assert_eq!(out(&output).lines().count(), 1);
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Like `scan`, but fails the test instead of hanging.
fn scan_within(cwd: &Path, args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .current_dir(cwd)
        .arg("scan")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run mcpgrader");
    let deadline = Instant::now() + Duration::from_secs(30);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("mcpgrader scan did not finish");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

#[cfg(unix)]
#[test]
fn secrets_in_command_args_never_reach_any_output() {
    let cwd = scratch("scan-args-cwd");
    let file = cwd.join("args.json");
    install("secret_args.json", &file);
    let file = file.to_str().unwrap();

    let output = scan(&cwd, &["--source", file]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    no_secrets(&out(&output));
    no_secrets(&err(&output));

    let output = scan(&cwd, &["--source", file, "--format", "json"]);
    no_secrets(&out(&output));
    no_secrets(&err(&output));

    let results = scratch("scan-args-out");
    let output = scan(
        &cwd,
        &[
            "--source",
            file,
            "--grade",
            "--out",
            results.to_str().unwrap(),
        ],
    );
    assert_eq!(code(&output), 0, "{}", err(&output));
    no_secrets(&out(&output));
    no_secrets(&err(&output));
    let text = all_text(&results);
    assert!(text.contains("<redacted>"), "no graded files");
    no_secrets(&text);
}

#[cfg(unix)]
#[test]
fn secrets_in_command_args_stay_out_of_a_plain_run() {
    let output = Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .args([
            "--format",
            "json",
            "--",
            "sh",
            "-c",
            "exec \"$0\" --tools \"$1\"",
        ])
        .arg(fixture_server())
        .arg(root().join("fixtures/snapshots/good.json"))
        .args([
            "--token",
            "SENTINEL_PLAIN_FLAG",
            "--password=SENTINEL_PLAIN_ASSIGN",
        ])
        .output()
        .unwrap();
    assert!(!out(&output).is_empty(), "no report: {}", err(&output));
    no_secrets(&out(&output));
    no_secrets(&err(&output));
    assert!(out(&output).contains("<redacted>"), "{}", out(&output));
}

#[cfg(unix)]
#[test]
fn project_files_that_are_not_plain_files_are_skipped() {
    let cwd = scratch("scan-special-cwd");
    let fifo = Command::new("mkfifo").arg(cwd.join(".mcp.json")).status();
    assert!(fifo.is_ok_and(|status| status.success()), "mkfifo failed");
    std::fs::create_dir(cwd.join(".cursor")).unwrap();
    std::fs::create_dir(cwd.join(".cursor/mcp.json")).unwrap();
    let real = cwd.join("real.json");
    install("cursor_mcp.json", &real);
    std::fs::create_dir(cwd.join(".vscode")).unwrap();
    std::os::unix::fs::symlink(&real, cwd.join(".vscode/mcp.json")).unwrap();
    let home = scratch("scan-special-home");

    let output = scan_within(&cwd, &["--home", home.to_str().unwrap()]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let stderr = err(&output);
    assert!(
        stderr.contains("scan-special-cwd/.mcp.json: not a regular file"),
        "{stderr}"
    );
    assert!(
        stderr.contains("scan-special-cwd/.cursor/mcp.json: not a regular file"),
        "{stderr}"
    );
    assert!(
        stderr.contains("scan-special-cwd/.vscode/mcp.json: is a symbolic link"),
        "{stderr}"
    );
    assert_eq!(out(&output).lines().count(), 1, "{}", out(&output));
}

#[test]
fn oversized_config_files_are_skipped() {
    let cwd = scratch("scan-big-cwd");
    let big = std::fs::File::create(cwd.join(".mcp.json")).unwrap();
    big.set_len(17 * 1024 * 1024).unwrap();
    let home = scratch("scan-big-home");
    let output = scan_within(&cwd, &["--home", home.to_str().unwrap()]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(
        err(&output).contains("larger than 16 MiB, skipped"),
        "{}",
        err(&output)
    );
    assert_eq!(out(&output).lines().count(), 1);

    let output = scan_within(&cwd, &["--source", cwd.join(".mcp.json").to_str().unwrap()]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(
        err(&output).contains("larger than 16 MiB, skipped"),
        "{}",
        err(&output)
    );
}

#[cfg(unix)]
#[test]
fn user_level_symlinks_are_followed() {
    let home = scratch("scan-link-home");
    let target = home.join("dotfiles/cursor.json");
    install("cursor_mcp.json", &target);
    std::fs::create_dir_all(home.join(".cursor")).unwrap();
    std::os::unix::fs::symlink(&target, home.join(".cursor/mcp.json")).unwrap();
    let cwd = scratch("scan-link-cwd");
    let output = scan(&cwd, &["--home", home.to_str().unwrap()]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(out(&output).contains("cursor"), "{}", out(&output));
    assert_eq!(err(&output), "");
}

#[test]
fn the_user_level_vscode_file_is_read() {
    let home = scratch("scan-vscode-home");
    let path = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Code/User/mcp.json")
    } else if cfg!(windows) {
        home.join("AppData/Roaming/Code/User/mcp.json")
    } else {
        home.join(".config/Code/User/mcp.json")
    };
    install("vscode_mcp.json", &path);
    let cwd = scratch("scan-vscode-cwd");
    let output = scan(&cwd, &["--home", home.to_str().unwrap()]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let stdout = out(&output);
    no_secrets(&stdout);
    assert_eq!(stdout.lines().count(), 1 + 3, "{stdout}");
    assert!(
        stdout
            .lines()
            .skip(1)
            // The macOS path is long enough to be cut from the front; the Linux one fits.
            .all(|l| (l.starts_with('…') || l.starts_with("~/"))
                && l.contains("mcp.json")
                && l.contains(" user ")),
        "{stdout}"
    );
    assert!(!stdout.contains(home.to_str().unwrap()), "{stdout}");
}

#[test]
fn entries_are_skipped_for_the_right_reasons() {
    let cwd = scratch("scan-skips-cwd");
    let file = cwd.join("skips.json");
    write(
        &file,
        r#"{
          "mcpServers": {
            "weird": { "type": "carrier-pigeon", "url": "https://h.test/mcp" },
            "off": { "command": "x", "enabled": false },
            "on": { "command": "x", "enabled": true },
            "envf": { "command": "x", "envFile": "/p/.env" },
            "untyped-sse": { "url": "https://h.test/sse" },
            "untyped": { "url": "https://h.test/mcp" },
            "userinfo": { "url": "https://u:SENTINEL_USERINFO@h.test/mcp" },
            "Camel": { "type": "streamableHttp", "url": "https://h.test/mcp" }
          },
          "projects": {
            "/p": {
              "disabledMcpServers": ["muted"],
              "mcpServers": { "muted": { "command": "x" }, "loud": { "command": "x" } }
            }
          }
        }"#,
    );
    let file = file.to_str().unwrap();
    let output = scan(&cwd, &["--source", file, "--format", "json"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    no_secrets(&out(&output));
    no_secrets(&err(&output));
    assert!(
        err(&output).contains("server `weird` has an unknown transport type, skipped"),
        "{}",
        err(&output)
    );
    let list: Vec<Value> = serde_json::from_str(&out(&output)).unwrap();
    let names: Vec<&str> = list.iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "Camel",
            "envf",
            "on",
            "untyped",
            "untyped-sse",
            "userinfo",
            "loud"
        ]
    );
    let transport =
        |name: &str| list.iter().find(|s| s["name"] == name).unwrap()["transport"].clone();
    assert_eq!(transport("untyped-sse"), "sse");
    assert_eq!(transport("untyped"), "http");

    let results = scratch("scan-skips-out");
    let output = scan(
        &cwd,
        &[
            "--source",
            file,
            "--grade",
            "--out",
            results.to_str().unwrap(),
        ],
    );
    no_secrets(&out(&output));
    no_secrets(&err(&output));
    no_secrets(&all_text(&results));
    let index = index(&results);
    let note = |name: &str| row(&index, name)["note"].as_str().unwrap().to_string();
    assert_eq!(
        note("envf"),
        "uses envFile; values come from a file the client loads"
    );
    assert_eq!(
        note("untyped-sse"),
        "legacy HTTP+SSE transport is not supported (deprecated); MIG009"
    );
    assert_eq!(
        note("userinfo"),
        "invalid server entry: credentials in the URL are not supported"
    );
}

/// Names of the folders of a path, as slugs of four characters or more.
fn path_segments(path: &Path) -> Vec<String> {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
        .filter(|c| c.len() >= 4)
        .collect()
}

#[test]
fn a_project_file_that_is_a_user_file_is_listed_once() {
    let home = fake_home("scan-dup-home");
    install("claude_desktop_config.json", &home.join(".mcp.json"));
    let output = scan(&home, &["--home", home.to_str().unwrap()]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let stdout = out(&output);
    no_secrets(&stdout);
    let cursor_rows: Vec<_> = stdout
        .lines()
        .filter(|l| l.contains(".cursor/mcp.json"))
        .collect();
    assert_eq!(cursor_rows.len(), 1, "{stdout}");
    assert!(cursor_rows[0].starts_with("~/.cursor/mcp.json"), "{stdout}");
    assert!(cursor_rows[0].contains(" user "), "{stdout}");
    // `.mcp.json` is only a project file: shown below `~`, never as the home folder's name.
    let project_rows: Vec<_> = stdout.lines().filter(|l| l.contains(" project ")).collect();
    assert_eq!(project_rows.len(), 2, "{stdout}");
    assert!(
        project_rows.iter().all(|l| l.starts_with("~/.mcp.json")),
        "{stdout}"
    );
    assert!(!stdout.contains(home.file_name().unwrap().to_str().unwrap()));
}

#[test]
fn listings_never_show_the_home_directory_and_stay_narrow() {
    let home = fake_home("scan-private-home");
    let long = home.join(".cursor/mcp.json");
    write(
        &long,
        &format!(
            r#"{{"mcpServers":{{"long":{{"command":"npx","args":["-y","@some-scope/a-very-long-package-name-for-a-server","--flag","{}"]}}}}}}"#,
            "x".repeat(120)
        ),
    );
    let cwd = fake_project("scan-private-cwd");
    let home_text = home.to_str().unwrap();
    let output = scan(&cwd, &["--home", home_text]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let stdout = out(&output);
    assert!(!stdout.contains(home_text), "{stdout}");
    assert!(!stdout.contains("Users"), "{stdout}");
    assert!(stdout.lines().all(|l| l.chars().count() <= 120), "{stdout}");
    assert!(stdout.contains('…'), "{stdout}");
    assert!(stdout.contains("~/.claude.json"), "{stdout}");

    let output = scan(&cwd, &["--home", home_text, "--format", "json"]);
    let json = out(&output);
    assert!(
        !json.contains(home_text) && !json.contains("Users"),
        "{json}"
    );
    let list: Vec<Value> = serde_json::from_str(&json).unwrap();
    let app = list.iter().find(|s| s["name"] == "app-server").unwrap();
    assert_eq!(app["level"], "local");
    assert_eq!(app["scope"], "app");
    assert_eq!(app["source"], "~/.claude.json");
}

fn shared_home(name: &str) -> PathBuf {
    let home = scratch(name);
    install("shared_claude.json", &home.join(".claude.json"));
    install("shared_cursor.json", &home.join(".cursor/mcp.json"));
    home
}

#[test]
fn the_same_server_in_two_clients_is_graded_once_with_readable_names() {
    let home = shared_home("scan-shared-home");
    let cwd = scratch("scan-shared-cwd");
    let results = scratch("scan-shared-out");
    let output = scan(
        &cwd,
        &[
            "--home",
            home.to_str().unwrap(),
            "--grade",
            "--out",
            results.to_str().unwrap(),
        ],
    );
    assert_eq!(code(&output), 0, "{}", err(&output));
    let (stdout, stderr) = (out(&output), err(&output));
    no_secrets(&stdout);
    no_secrets(&stderr);
    no_secrets(&all_text(&results));
    assert_eq!(stderr.matches("grading medusa").count(), 1, "{stderr}");
    assert!(
        stdout.contains("medusa: claude-code (local kensingtongifts), cursor"),
        "{stdout}"
    );
    // Two memory servers that differ get `<name>-<source>`; a unique name stands alone.
    assert!(stdout.contains("memory: claude-code"), "{stdout}");
    assert!(stdout.contains("memory: cursor"), "{stdout}");
    assert!(stdout.contains("3 graded"), "{stdout}");
    assert!(!stdout.contains(" failed "), "{stdout}");

    let index = index(&results);
    assert_eq!(index.len(), 3, "{index:?}");
    assert_eq!(
        row(&index, "medusa")["sources"],
        serde_json::json!(["claude-code (local kensingtongifts)", "cursor"])
    );
    assert!(row(&index, "memory-cursor")["grade"].is_string());
    assert!(row(&index, "memory-claude-code")["grade"].is_string());
    assert!(results.join("medusa/report.json").is_file());

    // No name carries the home directory's folders or a user name.
    let segments = path_segments(&home);
    for entry in &index {
        let name = entry["name"].as_str().unwrap();
        assert!(!name.contains("users"), "{name}");
        for segment in &segments {
            assert!(!name.contains(segment.as_str()), "{name} has {segment}");
        }
    }
    assert!(!all_text(&results).contains(home.to_str().unwrap()));
}

#[test]
fn a_duplicate_target_is_not_a_second_failure() {
    let home = scratch("scan-shared-fail-home");
    let broken = r#"{"mcpServers":{"gone":{"command":"mcpgrader-no-such-command"}}}"#;
    write(&home.join(".cursor/mcp.json"), broken);
    write(
        &home.join(".claude.json"),
        r#"{"projects":{"/work/shop":{"mcpServers":{"gone":{"command":"mcpgrader-no-such-command"}}}}}"#,
    );
    let cwd = scratch("scan-shared-fail-cwd");
    let output = scan(&cwd, &["--home", home.to_str().unwrap(), "--grade"]);
    assert_eq!(code(&output), 2, "{}", err(&output));
    let stdout = out(&output);
    assert!(stdout.contains("1 failed"), "{stdout}");
    assert_eq!(stdout.lines().count(), 2, "{stdout}");
    assert!(
        stdout.contains("gone: claude-code (local shop), cursor"),
        "{stdout}"
    );
}
