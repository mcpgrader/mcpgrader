//! `request_shutdown` stops running probes like Ctrl-C does, and it is sticky: every later
//! probe in the process is interrupted at once. Unix only (it looks for leftover processes).
//!
//! This is its own test binary with one test, because the request can never be withdrawn:
//! any probe that starts afterwards, in this process, is interrupted.
#![cfg(unix)]

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{fixture_server, gone_soon, good_tools, silent_server, tools_file, wait_for_file};
use mcpgrader_probe::{ProbeError, ProbeOptions, probe_http, probe_stdio, request_shutdown};

fn opts() -> ProbeOptions {
    ProbeOptions {
        total_timeout: Duration::from_secs(20),
        ..ProbeOptions::default()
    }
}

fn good_tools_json() -> serde_json::Value {
    let text = std::fs::read_to_string(good_tools()).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn request_shutdown_interrupts_a_running_probe_and_every_later_one() {
    let pid_file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shutdown-stdio.pid");
    let _ = std::fs::remove_file(&pid_file);
    let waiting_for = pid_file.clone();
    let requester = tokio::spawn(async move {
        wait_for_file(&waiting_for).await;
        request_shutdown();
    });
    let started = Instant::now();

    let result = probe_stdio(silent_server(&pid_file, (40761, 40762)), opts()).await;

    requester.await.unwrap();
    assert!(
        matches!(result, Err(ProbeError::Interrupted)),
        "expected Interrupted, got {result:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the probe took {:?} to react",
        started.elapsed()
    );
    assert!(
        gone_soon("sleep 40761"),
        "the server's child survived the request"
    );
    assert!(
        gone_soon("sleep 40762"),
        "the server's child survived the request"
    );

    // Sticky: a healthy server is not probed any more, and nothing of it is left running.
    // A file name no other test uses, so `pgrep` finds only this server.
    let tools = tools_file(
        "request-shutdown-later-probe-4b7e",
        &serde_json::json!(good_tools_json()),
    );
    let cmd = vec![
        fixture_server().to_str().unwrap().to_string(),
        "--tools".to_string(),
        tools.to_str().unwrap().to_string(),
    ];
    let started = Instant::now();
    let later = probe_stdio(cmd, opts()).await;
    assert!(
        matches!(later, Err(ProbeError::Interrupted)),
        "a probe started after request_shutdown must be interrupted, got {later:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the later probe took {:?}",
        started.elapsed()
    );
    assert!(
        gone_soon("request-shutdown-later-probe-4b7e"),
        "the later probe left its server running"
    );

    let later = probe_http("http://127.0.0.1:9/mcp", opts()).await;
    assert!(
        matches!(later, Err(ProbeError::Interrupted)),
        "an HTTP probe started after request_shutdown must be interrupted, got {later:?}"
    );
}
