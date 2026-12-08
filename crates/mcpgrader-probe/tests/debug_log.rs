//! With `-v` and `-vv` the CLI logs the probe's `debug!` and `trace!` events to stderr. Header
//! values and URL query strings are secrets and must never reach that log. These tests install
//! the same filter the CLI uses (everything on, `rmcp` off), capture what is logged while a
//! probe runs, and look for the secrets. Everything runs on 127.0.0.1.

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use common::{HttpFixture, Stub, good_tools, redirect, response};
use mcpgrader_probe::{ProbeOptions, probe_http};
use tracing::level_filters::LevelFilter;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::prelude::*;

const QUERY_SECRET: &str = "QUERYSECRET-5c0e";
const HEADER_SECRET: &str = "HEADERSECRET-b81d";

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Captured {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

/// Log at `level` the way `init_tracing` in the CLI does (`-v` is DEBUG, `-vv` is TRACE, and
/// `rmcp` stays silent below `-vvv`). The subscriber is per thread, and `#[tokio::test]` runs
/// the whole test on one thread, so tests do not see each other's logs.
fn capture(level: LevelFilter) -> (Captured, tracing::subscriber::DefaultGuard) {
    let captured = Captured::default();
    let sink = captured.clone();
    let filter = Targets::new()
        .with_default(level)
        .with_target("rmcp", LevelFilter::OFF);
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .with_writer(move || sink.clone())
            .with_ansi(false)
            .with_filter(filter),
    );
    (captured, tracing::subscriber::set_default(subscriber))
}

fn credentials() -> ProbeOptions {
    ProbeOptions {
        headers: vec![
            ("Authorization".into(), format!("Bearer {HEADER_SECRET}")),
            ("X-Api-Key".into(), HEADER_SECRET.into()),
        ],
        ..ProbeOptions::default()
    }
}

#[tokio::test]
async fn a_successful_probe_logs_neither_header_values_nor_the_query_at_debug_and_trace() {
    for (name, level) in [("-v", LevelFilter::DEBUG), ("-vv", LevelFilter::TRACE)] {
        let server = HttpFixture::start(&good_tools(), &["--redirect-hops", "2"]);
        let url = format!("http://{}/hop/0?access_token={QUERY_SECRET}", server.addr);
        let (log, _guard) = capture(level);

        probe_http(&url, credentials())
            .await
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));

        let text = log.text();
        // Without these the checks below would pass on an empty log.
        assert!(
            text.contains("following same-origin redirect"),
            "{name}: log was {text:?}"
        );
        assert!(text.contains("connected"), "{name}: log was {text:?}");
        assert!(
            !text.contains(HEADER_SECRET),
            "{name}: a header value was logged:\n{text}"
        );
        assert!(
            !text.contains(QUERY_SECRET),
            "{name}: the URL query was logged:\n{text}"
        );
        assert!(
            !text.contains("access_token"),
            "{name}: the query parameter name was logged:\n{text}"
        );
    }
}

#[tokio::test]
async fn a_failed_probe_logs_neither_header_values_nor_the_query() {
    for (name, level) in [("-v", LevelFilter::DEBUG), ("-vv", LevelFilter::TRACE)] {
        // The stub redirects once, then rejects, and echoes the secrets back in its answer.
        let echo = format!("token={QUERY_SECRET} auth={HEADER_SECRET}");
        let stub = Stub::start(move |request| {
            if request.target.starts_with("/start") {
                redirect(
                    "307 Temporary Redirect",
                    &format!("/final?{QUERY_SECRET}=1"),
                )
            } else {
                response(
                    "401 Unauthorized",
                    "www-authenticate: Bearer realm=\"x\"\r\n",
                    &echo,
                )
            }
        });
        let url = stub.url(&format!("/start?access_token={QUERY_SECRET}"));
        let (log, _guard) = capture(level);

        let error = probe_http(&url, credentials())
            .await
            .expect_err("the stub rejects every request");

        let text = log.text();
        assert!(
            text.contains("following same-origin redirect"),
            "{name}: log was {text:?}"
        );
        for (what, haystack) in [
            ("log", text.as_str()),
            ("error", &format!("{error} {error:?}")),
        ] {
            assert!(
                !haystack.contains(HEADER_SECRET),
                "{name}: header value in the {what}:\n{haystack}"
            );
            assert!(
                !haystack.contains(QUERY_SECRET),
                "{name}: query in the {what}:\n{haystack}"
            );
        }
    }
}
