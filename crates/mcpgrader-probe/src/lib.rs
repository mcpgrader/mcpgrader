//! Connects to an MCP server and collects a [`Snapshot`].
//!
//! The server is either a local command (stdio) or a Streamable HTTP endpoint.
//!
//! This crate does all the I/O. Checks never talk to a server; they only read
//! the snapshot produced here.
//!
//! The probe is read-only: it never sends `tools/call` unless the config file
//! listed call fixtures, and then only in `call::call_fixtures`, under the rules
//! documented there. Without fixtures it cannot trigger side effects in the server.

mod call;
mod classify;
mod cli;
mod collect;
mod error;
mod http;
mod options;
mod progress;
mod raw;
mod scrub;
mod signals;
mod stderr;
mod stdio;

pub use cli::{
    CliProbeError, CliProbeOptions, UNKNOWN_FLAG, is_risky, parse_help, probe_cli,
    rebuild_cli_snapshot, valid_name,
};
pub use error::{DETAIL_CHARS, Failure, FailureKind, ProbeError};
pub use options::{CallFixture, ProbeOptions};
pub use progress::{Phase, Progress};
pub use signals::request_shutdown;
pub use stderr::{STDERR_TAIL_BYTES, TailBuffer};

use std::time::{Duration, Instant};

use mcpgrader_core::{LIST_BASELINE_CAP_MS, RawProbe, Snapshot, Target, redact_args, redact_url};
use tracing::debug;

use crate::error::Subject;
use crate::scrub::scrub;
use crate::signals::ShutdownSignals;
use url::Url;

/// Spawn `cmd` as an MCP server over stdio, probe it and return a [`Snapshot`].
///
/// The child always gets a clean environment (only `PATH` and `HOME` from this
/// process, plus `opts.env`) and runs in its own process group.
///
/// The server's process group is killed before this returns on success, on
/// error, on timeout, and when Ctrl-C or SIGTERM arrives (that case returns
/// [`ProbeError::Interrupted`]). Not covered: SIGKILL of this process, an abort,
/// or a panic. Catching those needs `unsafe` code (which this workspace
/// forbids), and the `kill_on_drop` safety net only kills the direct child, not
/// the rest of its group, so grandchildren may survive.
///
/// A package-manager command (`npx`, `uvx`, `bunx`, `pipx run`, `pnpm dlx`, `yarn dlx`) is
/// started once first and stopped after its first reply (or a timeout), so the measured
/// startup leaves out download time (`opts.warmup`). The warm-up counts toward
/// `opts.total_timeout`. A command with an `mcp-remote` argument is never warmed up (its
/// startup opens OAuth flows), and neither is any other command, because a server can have
/// startup side effects. It gets no raw probe session either, for the same reason.
pub async fn probe_stdio(cmd: Vec<String>, opts: ProbeOptions) -> Result<Snapshot, ProbeError> {
    let mut signals = ShutdownSignals::install().map_err(ProbeError::Signals)?;
    let overall = Instant::now();
    Progress::report(&opts.progress, Phase::Starting);
    let package_runner = stdio::is_package_runner(&cmd);
    let warm = package_runner
        && opts.warmup
        && !stdio::is_mcp_remote(&cmd)
        && warm_up(&cmd, &opts, &mut signals).await?;
    let started = Instant::now();
    // The warm-up spent part of the budget; the measured start gets what is left.
    let collect_total = opts.total_timeout.saturating_sub(overall.elapsed());
    let (connect_timeout, reported_timeout) = stdio_connect_timeout(&cmd, &opts, collect_total);
    let login_hint = stdio::is_mcp_remote(&cmd);
    if login_hint {
        Progress::report(
            &opts.progress,
            Phase::WaitingForLogin {
                secs: reported_timeout.as_secs(),
            },
        );
    }
    let collect_opts = ProbeOptions {
        total_timeout: collect_total,
        connect_timeout: Some(connect_timeout),
        ..opts.clone()
    };
    let mut server = stdio::spawn(&cmd, &opts.env)?;
    let stderr = server.take_stderr();
    let io = server.take_io();

    // The whole probe is bounded, and a signal can end it early. Whichever
    // branch loses is dropped; the child is still ours to clean up below.
    // `outcome` is `None` when a signal arrived.
    let outcome = tokio::select! {
        result = tokio::time::timeout(collect_opts.total_timeout, collect::collect((io.stdout, io.stdin), &collect_opts, started, 1)) => {
            Some(result)
        }
        () = signals.recv() => None,
    };

    let exit = server.shutdown().await;
    let stderr_tail = match stderr {
        Some(capture) => capture.finish().await,
        None => String::new(),
    };
    if !stderr_tail.is_empty() {
        debug!("server stderr tail:\n{stderr_tail}");
    }

    let Some(outcome) = outcome else {
        return Err(ProbeError::Interrupted);
    };

    // `?` on a Result with a different error type converts it using `From`.
    let mut collected = match outcome.map_err(|_| ProbeError::TotalTimeout(opts.total_timeout))? {
        Ok(collected) => collected,
        Err(ProbeError::Connect(failure)) => {
            let failure = match exit {
                Some(status) if failure.kind_is_closed_other() => Failure::process_exited(
                    status.code(),
                    &stderr_tail,
                    failure.detail().to_string(),
                ),
                _ => failure.finish(
                    &Subject::Stdio { login_hint },
                    reported_timeout,
                    false,
                    str::to_string,
                ),
            };
            return Err(ProbeError::Connect(failure));
        }
        Err(ProbeError::ConnectTimeout(_)) => {
            return Err(ProbeError::StartTimeout(reported_timeout, login_hint));
        }
        Err(other) => return Err(other),
    };
    collected.set_startup_context(warm, package_runner && !warm);
    if opts.raw {
        Progress::report(&opts.progress, Phase::RawProbes);
        let (raw, notes) = raw_stdio(&cmd, &opts, &collected, overall, &mut signals).await?;
        collected.set_raw(raw, notes);
    }
    Ok(collected.into_snapshot(
        Target::Stdio {
            command: redact_args(&cmd),
        },
        stderr_tail,
    ))
}

/// Probe a Streamable HTTP MCP server at `url` and return a [`Snapshot`].
///
/// `opts.headers` are sent on every request, and `opts.user_agent` (or the default) as the `User-Agent`
/// unless a header of that name is among them. Same-origin 307/308 redirects are
/// followed (at most 3); the final URL is recorded in a note when it differs.
/// There is no process to kill: the HTTP session is closed on success and
/// dropped on error, timeout, or when Ctrl-C or SIGTERM arrives
/// ([`ProbeError::Interrupted`]).
pub async fn probe_http(url: &str, opts: ProbeOptions) -> Result<Snapshot, ProbeError> {
    let started = Instant::now();
    let url = Url::parse(url).map_err(|_| ProbeError::InvalidUrl)?;
    let mut signals = ShutdownSignals::install().map_err(ProbeError::Signals)?;
    Progress::report(&opts.progress, Phase::Connecting);
    let (transport, redirects) = http::connect(&url, &opts.headers, opts.user_agent.as_deref())?;

    let outcome = tokio::select! {
        result = tokio::time::timeout(
            opts.total_timeout,
            collect::collect(transport, &opts, started, HTTP_LIST_SAMPLES),
        ) => Some(result),
        () = signals.recv() => None,
    };
    let Some(outcome) = outcome else {
        return Err(ProbeError::Interrupted);
    };

    // reqwest and rmcp errors embed the full URL, query included.
    let mut collected = outcome
        .map_err(|_| ProbeError::TotalTimeout(opts.total_timeout))?
        .map_err(|error| match error {
            ProbeError::Connect(failure) => ProbeError::Connect(failure.finish(
                &Subject::Http(&url),
                opts.connect_timeout_or_default(),
                http::has_auth_header(&opts.headers),
                |text| scrub(text, &url),
            )),
            other => other,
        })?;
    if collected.has_list_timing() {
        let baseline = tokio::select! {
            baseline = http_baseline_ms(&url, &opts, started) => baseline,
            () = signals.recv() => return Err(ProbeError::Interrupted),
        };
        if let Some(ms) = baseline {
            collected.set_list_baseline(ms);
        }
    }
    if opts.raw {
        Progress::report(&opts.progress, Phase::RawProbes);
        let (raw, notes) = raw_http(&url, &opts, &collected, started, &mut signals).await?;
        collected.set_raw(raw, notes);
    }
    collected.scrub(|text| scrub(text, &url));
    if let Some(final_url) = redirects.final_url() {
        collected.add_note(format!("followed redirect to {final_url}"));
    }
    Ok(collected.into_snapshot(
        Target::Http {
            url: redact_url(&url),
        },
        String::new(),
    ))
}

/// A stdio connect timeout is kept this much (at most a tenth of the total) under the total
/// timeout, so it is reported as a connect timeout and not as the total running out.
const CONNECT_MARGIN: Duration = Duration::from_millis(100);
/// An `mcp-remote` command may wait for a login until the total runs low. This much (at most
/// a quarter of the total) is kept for `tools/list` and the rest of the probe.
const LOGIN_RESERVE: Duration = Duration::from_secs(10);

/// The connect timeout to enforce for a stdio command, and the one to name in an error: the
/// configured value, cut to the time that is left, without the margins.
fn stdio_connect_timeout(
    cmd: &[String],
    opts: &ProbeOptions,
    total: Duration,
) -> (Duration, Duration) {
    let configured = opts.connect_timeout_for_command(cmd).min(total);
    let mut reserve = CONNECT_MARGIN.min(total / 10);
    if stdio::is_mcp_remote(cmd) {
        reserve = reserve.max(LOGIN_RESERVE.min(total / 4));
    }
    (configured.min(total - reserve), configured)
}
/// `tools/list` runs timed per HTTP probe. The median is kept.
const HTTP_LIST_SAMPLES: usize = 5;
/// Requests timed for the HTTP network baseline. The fastest is kept.
const BASELINE_SAMPLES: usize = 5;
/// The whole baseline series gets this long.
const BASELINE_TIMEOUT: Duration = Duration::from_secs(5);

/// Start `cmd` once and stop it after its first reply or `connect_timeout`, so the
/// package manager has downloaded and cached what it needs. Whether a reply came back.
async fn warm_up(
    cmd: &[String],
    opts: &ProbeOptions,
    signals: &mut ShutdownSignals,
) -> Result<bool, ProbeError> {
    let Ok(mut server) = stdio::spawn(cmd, &opts.env) else {
        return Ok(false);
    };
    let stderr = server.take_stderr();
    let io = server.take_io();
    let timeout = opts
        .connect_timeout_for_command(cmd)
        .min(opts.total_timeout);
    let mut session = raw::Session::stdio(io.stdout, io.stdin, timeout, timeout);
    let replied = tokio::select! {
        replied = raw::first_reply(&mut session) => Some(replied),
        () = signals.recv() => None,
    };
    // Closes the child's stdin so it can exit by itself.
    drop(session);
    server.shutdown().await;
    if let Some(capture) = stderr {
        capture.finish().await;
    }
    replied.ok_or(ProbeError::Interrupted)
}

/// The round trip of a request that costs the server nothing: an HTTP `OPTIONS` to the
/// endpoint, with the same headers (the user's, like every other request), redirect policy
/// and a fresh connection per request as the `tools/list` requests. Any HTTP status counts.
/// It is the network distance (connect, TLS, one round trip), which PERF002 subtracts from
/// `tools/list`. No JSON-RPC is sent. The fastest request that got an answer, capped at
/// `LIST_BASELINE_CAP_MS`, or `None`. The whole series shares one `BASELINE_TIMEOUT` (and
/// what is left of `total_timeout`) and stops at the first request that times out.
async fn http_baseline_ms(url: &Url, opts: &ProbeOptions, started: Instant) -> Option<u64> {
    let headers = http::parse_headers(&opts.headers).ok()?;
    let client = http::build_client(
        opts.user_agent.as_deref(),
        Some(&headers),
        &http::RedirectLog::default(),
    )
    .ok()?;
    let budget = BASELINE_TIMEOUT.min(opts.total_timeout.saturating_sub(started.elapsed()));
    let mut samples = Vec::new();
    let series = async {
        for _ in 0..BASELINE_SAMPLES {
            let sent = Instant::now();
            let sent_request = client.request(reqwest::Method::OPTIONS, url.clone()).send();
            match tokio::time::timeout(opts.raw_request_timeout, sent_request).await {
                Ok(Ok(_)) => {
                    samples.push(u64::try_from(sent.elapsed().as_millis()).unwrap_or(u64::MAX));
                }
                Ok(Err(_)) => {}
                Err(_) => break,
            }
        }
    };
    let _ = tokio::time::timeout(budget, series).await;
    samples
        .into_iter()
        .min()
        .map(|ms| ms.min(LIST_BASELINE_CAP_MS))
}

/// The raw probes for a stdio server: a fresh child, killed (with its group) when done.
async fn raw_stdio(
    cmd: &[String],
    opts: &ProbeOptions,
    collected: &collect::Collected,
    started: Instant,
    signals: &mut ShutdownSignals,
) -> Result<(RawProbe, Vec<String>), ProbeError> {
    let mut probe = RawProbe::default();
    let mut notes = Vec::new();
    if stdio::is_mcp_remote(cmd) {
        notes.push(
            "raw probes skipped: mcp-remote opens a new login session for each start".to_string(),
        );
        return Ok((probe, notes));
    }
    let mut server = match stdio::spawn(cmd, &opts.env) {
        Ok(server) => server,
        Err(error) => {
            notes.push(format!("raw probes skipped: {error}"));
            return Ok((probe, notes));
        }
    };
    let stderr = server.take_stderr();
    let io = server.take_io();
    // The first request also waits for the server to start, which the main probe has timed.
    let first_timeout = opts
        .raw_request_timeout
        .max(Duration::from_millis(collected.startup_ms()).saturating_mul(2))
        .min(opts.request_timeout);
    let mut session =
        raw::Session::stdio(io.stdout, io.stdin, opts.raw_request_timeout, first_timeout);

    let interrupted = run_raw(
        &mut session,
        opts,
        collected,
        started,
        signals,
        &mut probe,
        &mut notes,
    )
    .await;
    // Closes the child's stdin so it can exit by itself.
    drop(session);
    server.shutdown().await;
    if let Some(capture) = stderr {
        capture.finish().await;
    }
    if interrupted {
        return Err(ProbeError::Interrupted);
    }
    Ok((probe, notes))
}

/// The raw probes for an HTTP server: plain POSTs with the same headers and redirect policy.
async fn raw_http(
    url: &Url,
    opts: &ProbeOptions,
    collected: &collect::Collected,
    started: Instant,
    signals: &mut ShutdownSignals,
) -> Result<(RawProbe, Vec<String>), ProbeError> {
    let mut probe = RawProbe::default();
    let mut notes = Vec::new();
    let client = http::parse_headers(&opts.headers).and_then(|headers| {
        http::build_client(
            opts.user_agent.as_deref(),
            Some(&headers),
            &http::RedirectLog::default(),
        )
    });
    let client = match client {
        Ok(client) => client,
        Err(error) => {
            notes.push(format!("raw probes skipped: {error}"));
            return Ok((probe, notes));
        }
    };
    let mut session = raw::Session::http(client, url.clone(), opts.raw_request_timeout);
    let interrupted = run_raw(
        &mut session,
        opts,
        collected,
        started,
        signals,
        &mut probe,
        &mut notes,
    )
    .await;
    session.close().await;
    if interrupted {
        return Err(ProbeError::Interrupted);
    }
    Ok((probe, notes))
}

/// Run the raw sequence within what is left of the overall budget. Returns
/// whether a signal cut it short.
async fn run_raw(
    session: &mut raw::Session,
    opts: &ProbeOptions,
    collected: &collect::Collected,
    started: Instant,
    signals: &mut ShutdownSignals,
    probe: &mut RawProbe,
    notes: &mut Vec<String>,
) -> bool {
    let remaining = opts.total_timeout.saturating_sub(started.elapsed());
    let run = raw::run(
        session,
        collected.era(),
        collected.capabilities(),
        probe,
        notes,
    );
    tokio::select! {
        result = tokio::time::timeout(remaining, run) => {
            if result.is_err() {
                notes.push("raw probes stopped: overall timeout reached".to_string());
            }
            false
        }
        () = signals.recv() => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn the_stdio_connect_timeout_leaves_room_and_reports_the_configured_value() {
        let opts = ProbeOptions::default();
        let secs = Duration::from_secs;
        let remote = cmd(&["npx", "mcp-remote", "https://x"]);
        let other = cmd(&["npx", "other"]);
        assert_eq!(
            stdio_connect_timeout(&remote, &opts, secs(120)),
            (secs(110), secs(120))
        );
        assert_eq!(
            stdio_connect_timeout(&remote, &opts, secs(8)),
            (secs(6), secs(8))
        );
        assert_eq!(
            stdio_connect_timeout(&other, &opts, secs(120)),
            (secs(15), secs(15))
        );
        // A total under 15 s is the reported value, and the margin never makes it zero.
        let (enforced, reported) = stdio_connect_timeout(&other, &opts, secs(2));
        assert_eq!(reported, secs(2));
        assert_eq!(enforced, Duration::from_millis(1900));
        let (enforced, _) = stdio_connect_timeout(&other, &opts, Duration::from_millis(20));
        assert_eq!(enforced, Duration::from_millis(18));
    }
}
