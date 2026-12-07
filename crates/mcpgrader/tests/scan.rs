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
    assert!(stdout.contains("c.json (project /work/app)"), "{stdout}");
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
    for source in [
        "claude-desktop",
        "claude-code",
        "claude-code (project /work/app)",
        "cursor",
        "windsurf",
        "project .mcp.json",
        "project .cursor/mcp.json",
        "project .vscode/mcp.json",
    ] {
        assert!(stdout.contains(source), "{source} missing:\n{stdout}");
    }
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
    assert!(
        stderr.contains("grading claude-desktop/alpha: "),
        "{stderr}"
    );
    assert!(stderr.contains("grading cursor/alpha: "), "{stderr}");
    assert!(
        stderr.contains("grading claude-code (project /work/app)/app-server: "),
        "{stderr}"
    );
    assert!(!stderr.contains("grading project"), "{stderr}");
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
    for name in [
        "claude-desktop-alpha",
        "cursor-alpha",
        "claude-code-project-work-app-app-server",
    ] {
        assert!(row(&index, name)["grade"].is_string(), "{name}");
        assert!(results.join(name).join("report.json").is_file());
        assert!(results.join(name).join("snapshot.json").is_file());
    }
    // Failed probes count as failures.
    for name in ["claude-code-remote", "windsurf-wind"] {
        assert!(row(&index, name)["error"].is_string(), "{name}");
    }
    // Skipped: a note, no directory, no failure.
    let note = |name: &str| row(&index, name)["note"].as_str().unwrap().to_string();
    assert_eq!(
        note("claude-desktop-needs-token"),
        "needs input the client provides interactively"
    );
    assert_eq!(
        note("claude-code-legacy"),
        "legacy HTTP+SSE transport is not supported (deprecated); MIG009"
    );
    let tried = note("claude-code-maybe-legacy");
    assert!(
        tried.starts_with("legacy HTTP+SSE transport is not supported (deprecated); MIG009. Tried Streamable HTTP once: "),
        "{tried}"
    );
    assert!(row(&index, "claude-code-maybe-legacy")["error"].is_null());
    assert!(!results.join("claude-code-legacy").exists());
    assert!(!results.join("claude-code-maybe-legacy").exists());
    // Project-level entries are listed, not run.
    for name in [
        "project-mcp-json-alpha",
        "project-cursor-mcp-json-alpha",
        "project-vscode-mcp-json-vs-local",
    ] {
        assert!(
            row(&index, name)["note"]
                .as_str()
                .unwrap()
                .contains("without --project"),
            "{name}"
        );
        assert!(!results.join(name).exists(), "{name} was started");
    }
    assert!(index.iter().all(|row| row["name"] != "claude-desktop-off"));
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
    assert!(
        stderr.contains("grading project .mcp.json/alpha: "),
        "{stderr}"
    );
    assert!(
        stderr.contains("grading project .vscode/mcp.json/vs-local: "),
        "{stderr}"
    );
    let stdout = out(&output);
    let line = |name: &str| {
        stdout
            .lines()
            .find(|l| l.contains(name))
            .unwrap_or_default()
    };
    // The summary names a server as `<source>/<name>`, and a skipped one gives its reason.
    assert!(
        line("project .vscode/mcp.json/vs-remote").contains("needs input"),
        "{stdout}"
    );
    assert!(
        line("project .vscode/mcp.json/vs-env")
            .contains("needs input the client provides interactively"),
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
        stderr.contains("project .mcp.json: not a regular file"),
        "{stderr}"
    );
    assert!(
        stderr.contains("project .cursor/mcp.json: not a regular file"),
        "{stderr}"
    );
    assert!(
        stderr.contains("project .vscode/mcp.json: is a symbolic link"),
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
            .all(|l| l.starts_with("vscode") && l.contains(" user ")),
        "{stdout}"
    );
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
        note("skips-json-envf"),
        "uses envFile; values come from a file the client loads"
    );
    assert_eq!(
        note("skips-json-untyped-sse"),
        "legacy HTTP+SSE transport is not supported (deprecated); MIG009"
    );
    assert_eq!(
        note("skips-json-userinfo"),
        "invalid server entry: credentials in the URL are not supported"
    );
}
