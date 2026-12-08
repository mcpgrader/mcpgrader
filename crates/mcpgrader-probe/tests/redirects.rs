//! The HTTP redirect policy (`http.rs`): only 307 and 308, only to the same origin, at most
//! three hops, and credentials never leave the origin the user named. Everything runs on
//! 127.0.0.1 against the fixture server or a recording stub. No external network.

mod common;

use common::{HttpFixture, Stub, good_tools, redirect, response};
use mcpgrader_probe::{ProbeError, ProbeOptions, probe_http};

const QUERY_SECRET: &str = "QUERYSECRET-7d1f";
const HEADER_SECRET: &str = "HEADERSECRET-93ab";

fn credentials() -> ProbeOptions {
    ProbeOptions {
        headers: vec![("Authorization".into(), format!("Bearer {HEADER_SECRET}"))],
        // Raw probes would repeat the redirect walk; these tests are about the main probe.
        raw: false,
        ..ProbeOptions::default()
    }
}

/// The text a user could see for `error`: its message and its verbose detail.
fn visible(error: &ProbeError) -> String {
    format!("{error} {}", error.detail().unwrap_or_default())
}

#[tokio::test]
async fn same_origin_307_and_308_redirects_up_to_three_hops_are_followed() {
    for status in ["307", "308"] {
        let server = HttpFixture::start(
            &good_tools(),
            &["--redirect-hops", "3", "--redirect-status", status],
        );
        let url = format!("http://{}/hop/0?key={QUERY_SECRET}", server.addr);

        let snapshot = probe_http(&url, credentials())
            .await
            .unwrap_or_else(|error| panic!("{status}: three hops must work: {error:?}"));

        assert!(
            !snapshot.tools.is_empty(),
            "{status}: no tools after the redirects"
        );
        // The note names the final URL with its query redacted.
        let followed = format!(
            "followed redirect to http://{}/hop/3?<redacted>",
            server.addr
        );
        assert!(
            snapshot.notes.contains(&followed),
            "{status}: expected note {followed:?} in {:?}",
            snapshot.notes
        );
        let stored = serde_json::to_string(&snapshot).unwrap();
        assert!(
            !stored.contains(QUERY_SECRET),
            "{status}: query leaked: {stored}"
        );
        assert!(
            !stored.contains(HEADER_SECRET),
            "{status}: header leaked: {stored}"
        );
    }
}

#[tokio::test]
async fn a_fourth_redirect_is_an_error_and_the_fourth_target_is_never_requested() {
    let server = HttpFixture::start(&good_tools(), &["--redirect-hops", "4"]);
    let url = format!("http://{}/hop/0?key={QUERY_SECRET}", server.addr);

    let error = probe_http(&url, credentials())
        .await
        .expect_err("four redirects are one too many");

    let text = visible(&error);
    assert!(
        text.contains("redirect"),
        "the error should mention redirects: {text}"
    );
    assert!(
        !text.contains(QUERY_SECRET),
        "query leaked in the error: {text}"
    );
    assert!(
        !text.contains(HEADER_SECRET),
        "header leaked in the error: {text}"
    );
    let paths = server.requested_paths();
    assert!(
        paths.iter().any(|path| path == "POST /hop/3"),
        "the third hop should have been reached: {paths:?}"
    );
    assert!(
        !paths.iter().any(|path| path.ends_with("/hop/4")),
        "the fourth redirect must not be followed: {paths:?}"
    );
}

#[tokio::test]
async fn redirects_that_turn_a_post_into_a_get_are_not_followed() {
    for status in ["301", "302", "303"] {
        let server = HttpFixture::start(
            &good_tools(),
            &["--redirect-hops", "1", "--redirect-status", status],
        );
        let url = format!("http://{}/hop/0?key={QUERY_SECRET}", server.addr);

        let error = probe_http(&url, credentials())
            .await
            .expect_err("a 301, 302 or 303 answer is returned as is, so the probe fails");

        let paths = server.requested_paths();
        assert!(
            !paths.iter().any(|path| path.ends_with("/hop/1")),
            "{status} was followed: {paths:?}"
        );
        let text = visible(&error);
        assert!(
            !text.contains(QUERY_SECRET),
            "{status}: query leaked: {text}"
        );
        assert!(
            !text.contains(HEADER_SECRET),
            "{status}: header leaked: {text}"
        );
    }
}

#[tokio::test]
async fn a_redirect_to_another_origin_is_not_followed_and_sends_nothing_there() {
    for status in ["307", "308"] {
        let elsewhere = Stub::start(|_| response("200 OK", "", "{}"));
        let target = elsewhere.url("/collect");
        let server = HttpFixture::start(
            &good_tools(),
            &["--redirect-to", &target, "--redirect-status", status],
        );
        let url = format!("http://{}/hop/0?key={QUERY_SECRET}", server.addr);
        let opts = ProbeOptions {
            headers: vec![
                ("Authorization".into(), format!("Bearer {HEADER_SECRET}")),
                ("User-Agent".into(), "user-supplied/1".into()),
                ("X-Api-Key".into(), HEADER_SECRET.into()),
            ],
            raw: false,
            ..ProbeOptions::default()
        };

        let error = probe_http(&url, opts)
            .await
            .expect_err("a redirect to another origin must not be followed");

        // A different port is a different origin. Give a wrongly followed request time to land.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert!(
            elsewhere.requests().is_empty(),
            "{status}: the other origin got {:?}",
            elsewhere.requests()
        );
        let text = visible(&error);
        assert!(
            !text.contains(HEADER_SECRET),
            "{status}: header leaked: {text}"
        );
        assert!(
            !text.contains(QUERY_SECRET),
            "{status}: query leaked: {text}"
        );
    }
}

#[tokio::test]
async fn a_followed_redirect_repeats_the_post_with_its_body_and_headers() {
    let stub = Stub::start(|request| {
        if request.target == "/start" {
            redirect("307 Temporary Redirect", "/final")
        } else {
            response("401 Unauthorized", "", "")
        }
    });

    let error = probe_http(&stub.url("/start"), credentials())
        .await
        .expect_err("the stub rejects the request at the end of the redirect");

    assert!(
        error.to_string().contains("rejected the credentials"),
        "the 401 at the final URL should reach the user: {error}"
    );
    let seen = stub.requests();
    let first = seen
        .iter()
        .find(|request| request.target == "/start" && request.method == "POST")
        .expect("the first POST");
    let again = seen
        .iter()
        .find(|request| request.target == "/final" && request.method == "POST")
        .unwrap_or_else(|| panic!("the redirected POST never arrived: {seen:?}"));
    assert_eq!(
        again.body, first.body,
        "a 307 must repeat the same POST body"
    );
    assert!(
        again.body.contains("jsonrpc"),
        "not a JSON-RPC body: {}",
        again.body
    );
    assert_eq!(
        again.header("authorization"),
        Some(format!("Bearer {HEADER_SECRET}").as_str()),
        "same-origin redirects keep the user's headers"
    );
}
