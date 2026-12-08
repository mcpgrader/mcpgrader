//! The warm-up start for package-manager commands, with a fake `npx` on `PATH`.
//! Unix only: the fake is a shell script.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use mcpgrader_probe::{ProbeOptions, probe_stdio};

fn fixture_server() -> PathBuf {
    // Tests run in parallel; build once so they do not race each other.
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(build_fixture_server).clone()
}

fn build_fixture_server() -> PathBuf {
    // Always run the build: it is a no-op when up to date, and it avoids testing a stale binary.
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

/// A directory holding an executable `name` that sleeps 2 s on its first run only (a marker
/// file remembers it), then runs the fixture server like a package manager would.
fn fake_runner(name: &str) -> PathBuf {
    // Tests share a process, so each fake gets its own directory.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mcpgrader-warmup-{name}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join(name);
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nmarker=\"{dir}/started\"\nif [ ! -e \"$marker\" ]; then touch \"$marker\"; sleep 2; fi\nexec \"{server}\" --tools \"{tools}\"\n",
            dir = dir.display(),
            server = fixture_server().display(),
            tools = good_tools().display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

fn opts_with_path(dir: &Path) -> ProbeOptions {
    let path = format!(
        "{}:{}",
        dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    ProbeOptions {
        env: vec![("PATH".into(), path)],
        raw: false,
        ..ProbeOptions::default()
    }
}

#[tokio::test]
async fn npx_startup_is_measured_after_a_warm_up_start() {
    let dir = fake_runner("npx");
    let snapshot = probe_stdio(
        vec!["npx".into(), "-y".into(), "some-package".into()],
        opts_with_path(&dir),
    )
    .await
    .expect("probe should succeed");

    let timings = &snapshot.timings;
    assert!(timings.startup_warm);
    assert!(!timings.startup_includes_package_manager);
    assert!(timings.startup_ms < 1_500, "{} ms", timings.startup_ms);
    assert_eq!(timings.list_samples, Some(1));
    assert!(dir.join("started").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn without_the_warm_up_the_download_time_is_counted_and_labelled() {
    let dir = fake_runner("npx");
    let opts = ProbeOptions {
        warmup: false,
        ..opts_with_path(&dir)
    };
    let snapshot = probe_stdio(vec!["npx".into(), "some-package".into()], opts)
        .await
        .expect("probe should succeed");

    let timings = &snapshot.timings;
    assert!(!timings.startup_warm);
    assert!(timings.startup_includes_package_manager);
    assert!(timings.startup_ms >= 1_900, "{} ms", timings.startup_ms);
    let findings = mcpgrader_checks::run_checks(&snapshot, &[]);
    let perf001: Vec<_> = findings.iter().filter(|f| f.id == "PERF001").collect();
    assert_eq!(perf001.len(), 1, "{findings:#?}");
    assert!(perf001[0].message.contains("includes package-manager time"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn other_commands_are_started_once() {
    // A wrapper under another name sleeps on its first start, so a warm-up would hide it.
    let dir = fake_runner("my-server");
    let snapshot = probe_stdio(vec!["my-server".into()], opts_with_path(&dir))
        .await
        .expect("probe should succeed");

    let timings = &snapshot.timings;
    assert!(!timings.startup_warm);
    assert!(!timings.startup_includes_package_manager);
    assert!(timings.startup_ms >= 1_900, "{} ms", timings.startup_ms);
    let _ = std::fs::remove_dir_all(&dir);
}

fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[tokio::test]
async fn a_warm_up_that_times_out_leaves_no_process_behind() {
    // The first start spawns a grandchild and never replies; later starts run the fixture.
    let dir = std::env::temp_dir().join(format!("mcpgrader-warmup-hang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("npx");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nmarker=\"{dir}/started\"\nif [ ! -e \"$marker\" ]; then\n  touch \"$marker\"\n  echo $$ > \"{dir}/parent.pid\"\n  sleep 300 &\n  echo $! > \"{dir}/child.pid\"\n  wait\nfi\nexec \"{server}\" --tools \"{tools}\"\n",
            dir = dir.display(),
            server = fixture_server().display(),
            tools = good_tools().display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let opts = ProbeOptions {
        connect_timeout: Some(std::time::Duration::from_millis(500)),
        ..opts_with_path(&dir)
    };
    let snapshot = probe_stdio(vec!["npx".into(), "some-package".into()], opts)
        .await
        .expect("probe should succeed after the warm-up gives up");
    assert!(!snapshot.timings.startup_warm);

    let pids: Vec<String> = ["parent.pid", "child.pid"]
        .iter()
        .map(|name| {
            std::fs::read_to_string(dir.join(name))
                .unwrap()
                .trim()
                .to_string()
        })
        .collect();
    for _ in 0..40 {
        if !pids.iter().any(|pid| alive(pid)) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    for pid in &pids {
        assert!(!alive(pid), "process {pid} outlived the warm-up");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn mcp_remote_is_never_warmed_up() {
    let dir = fake_runner("npx");
    let snapshot = probe_stdio(
        vec![
            "npx".into(),
            "-y".into(),
            "mcp-remote".into(),
            "https://x".into(),
        ],
        opts_with_path(&dir),
    )
    .await
    .expect("probe should succeed");

    let timings = &snapshot.timings;
    assert!(!timings.startup_warm);
    assert!(timings.startup_includes_package_manager);
    assert!(timings.startup_ms >= 1_900, "{} ms", timings.startup_ms);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn the_warm_up_counts_toward_the_total_timeout() {
    // The first start sleeps 2 s, so the warm-up alone uses the whole 1 s budget.
    let dir = fake_runner("npx");
    let opts = ProbeOptions {
        total_timeout: std::time::Duration::from_secs(1),
        connect_timeout: Some(std::time::Duration::from_secs(5)),
        ..opts_with_path(&dir)
    };
    let result = probe_stdio(vec!["npx".into(), "some-package".into()], opts).await;
    assert!(result.is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn mcp_remote_gets_no_raw_probe_session() {
    // Each start of the fake appends a line, so the count is the number of sessions.
    let dir = fake_runner("npx");
    let log = dir.join("starts");
    let wrapper = dir.join("counting-wrapper");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\necho start >> \"{log}\"\nexec \"{server}\" --tools \"{tools}\"\n",
            log = log.display(),
            server = fixture_server().display(),
            tools = good_tools().display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();

    let cmd = |name: &str| vec![wrapper.display().to_string(), name.to_string()];
    let opts = ProbeOptions {
        raw: true,
        warmup: false,
        ..opts_with_path(&dir)
    };

    let snapshot = probe_stdio(cmd("mcp-remote"), opts.clone())
        .await
        .expect("probe should succeed");
    let starts = std::fs::read_to_string(&log).unwrap().lines().count();
    assert_eq!(starts, 1, "mcp-remote must be started once");
    assert!(
        snapshot
            .notes
            .iter()
            .any(|note| note.starts_with("raw probes skipped: mcp-remote")),
        "{:?}",
        snapshot.notes
    );
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);

    // Any other command still gets its raw session: a second start.
    std::fs::remove_file(&log).unwrap();
    probe_stdio(cmd("other"), opts)
        .await
        .expect("probe should succeed");
    let starts = std::fs::read_to_string(&log).unwrap().lines().count();
    assert_eq!(starts, 2, "other commands get a raw session");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_long_mcp_remote_startup_still_honours_a_short_total_timeout() {
    // A fake `npx` that never starts a server (like `mcp-remote` waiting for a login). It
    // counts its starts and leaves a grandchild in its group.
    let dir = std::env::temp_dir().join(format!("mcpgrader-remote-hang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("npx");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho start >> \"{dir}/starts\"\necho $$ > \"{dir}/parent.pid\"\nsleep 300 &\necho $! > \"{dir}/child.pid\"\nwait\n",
            dir = dir.display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Without a total timeout `mcp-remote` may wait for the whole total, so a short total
    // must be what ends this.
    let opts = ProbeOptions {
        total_timeout: std::time::Duration::from_secs(2),
        ..opts_with_path(&dir)
    };

    let started = std::time::Instant::now();
    let error = probe_stdio(
        vec![
            "npx".into(),
            "-y".into(),
            "mcp-remote".into(),
            "https://x".into(),
        ],
        opts,
    )
    .await
    .expect_err("a server that never starts cannot be probed");

    assert!(
        matches!(error, mcpgrader_probe::ProbeError::StartTimeout(_, true)),
        "expected a start timeout with the login hint, got {error:?}"
    );
    let message = error.to_string();
    assert!(
        // "2.0s": the time before the spawn is taken off the total, so it is a hair under 2 s.
        message.starts_with("timed out after 2")
            && message.contains("s waiting for the server to start")
            && message.contains("mcp-remote"),
        "the message should name the 2 s total and the login: {message}"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "took {:?} for a 2 s total",
        started.elapsed()
    );
    let starts = std::fs::read_to_string(dir.join("starts")).unwrap();
    assert_eq!(
        starts.lines().count(),
        1,
        "mcp-remote must not be warmed up"
    );
    let pids: Vec<String> = ["parent.pid", "child.pid"]
        .iter()
        .map(|name| {
            std::fs::read_to_string(dir.join(name))
                .unwrap()
                .trim()
                .to_string()
        })
        .collect();
    for _ in 0..40 {
        if !pids.iter().any(|pid| alive(pid)) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    for pid in &pids {
        assert!(!alive(pid), "process {pid} outlived the timeout");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
