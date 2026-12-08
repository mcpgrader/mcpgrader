//! SIGTERM stops a running probe like Ctrl-C does: the server's process group is killed and
//! the probe returns `Interrupted`. Unix only.
//!
//! This is its own test binary with one test, because the signal goes to the whole test
//! process: any other probe running at the same moment would be interrupted too.
#![cfg(unix)]

mod common;

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use common::{HttpFixture, gone_soon, good_tools, silent_server};
use mcpgrader_probe::{ProbeError, ProbeOptions, probe_http, probe_stdio};

fn sigterm_this_process() {
    let status = Command::new("kill")
        .args(["-TERM", &std::process::id().to_string()])
        .status()
        .expect("failed to run kill");
    assert!(status.success(), "kill -TERM failed");
}

fn opts() -> ProbeOptions {
    // A bound, so a regression fails the test instead of hanging it.
    ProbeOptions {
        total_timeout: Duration::from_secs(20),
        ..ProbeOptions::default()
    }
}

/// Send SIGTERM once `ready` says the probe is under way. The handlers are installed before
/// the server starts, so a signal sent after the server exists is always caught.
fn terminate_when(ready: impl Fn() -> bool + Send + 'static) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        for _ in 0..100 {
            if ready() {
                sigterm_this_process();
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the probe never got under way");
    })
}

#[tokio::test]
async fn sigterm_interrupts_stdio_and_http_probes_and_kills_the_server_group() {
    // stdio: a server that never speaks, with a child of its own in its group.
    let pid_file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sigterm-stdio.pid");
    let _ = std::fs::remove_file(&pid_file);
    let waiting_for = pid_file.clone();
    let signaller = terminate_when(move || waiting_for.exists());
    let started = Instant::now();

    let result = probe_stdio(silent_server(&pid_file, (40751, 40752)), opts()).await;

    signaller.await.unwrap();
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
        gone_soon("sleep 40751"),
        "the server's child survived SIGTERM"
    );
    assert!(
        gone_soon("sleep 40752"),
        "the server's child survived SIGTERM"
    );

    // HTTP: a server that accepts the request and never answers.
    let server = HttpFixture::start(&good_tools(), &["--hang"]);
    let logged = server.log_probe();
    let signaller = terminate_when(move || logged().contains("request POST"));
    let started = Instant::now();

    let result = probe_http(&server.url, opts()).await;

    signaller.await.unwrap();
    assert!(
        matches!(result, Err(ProbeError::Interrupted)),
        "expected Interrupted, got {result:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the HTTP probe took {:?} to react",
        started.elapsed()
    );
}
