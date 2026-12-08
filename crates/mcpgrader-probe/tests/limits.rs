//! Size caps: a response over 10 MiB over HTTP (main probe and raw probes) and
//! `structuredContent` over 64 KiB from a fixture call. Everything runs on 127.0.0.1.
//! The 10 MiB cases move about 11 MiB each through the loopback interface.

mod common;

use common::{HttpFixture, Stub, fixture_server, good_tools, response, tools_file};
use mcpgrader_probe::{CallFixture, ProbeError, ProbeOptions, probe_http, probe_stdio};
use serde_json::{Value, json};

const OVER_THE_CAP: usize = 11 * 1024 * 1024;
const FILLER: &str = "FILLERFILLERFILLER";

/// What a user could see of `error`, which must be short whatever the server sent.
fn visible(error: &ProbeError) -> String {
    format!("{error} | {}", error.detail().unwrap_or_default())
}

fn assert_short_and_clean(text: &str) {
    assert!(
        text.len() < 2_000,
        "{} bytes of error text: {}...",
        text.len(),
        &text[..200]
    );
    assert!(!text.contains(FILLER), "server text was echoed: {text}");
}

fn quick() -> ProbeOptions {
    ProbeOptions {
        raw: false,
        total_timeout: std::time::Duration::from_secs(30),
        ..ProbeOptions::default()
    }
}

#[tokio::test]
async fn a_json_body_over_10_mib_is_refused_with_a_short_error() {
    let body = FILLER.repeat(OVER_THE_CAP / FILLER.len() + 1);
    let stub =
        Stub::start(move |_| response("200 OK", "content-type: application/json\r\n", &body));

    let error = probe_http(&stub.url("/mcp"), quick())
        .await
        .expect_err("an 11 MiB reply is over the cap");

    let text = visible(&error);
    assert_short_and_clean(&text);
    assert!(
        text.contains("exceeded the maximum size of 10485760 bytes"),
        "the error should name the cap: {text}"
    );
    assert!(!stub.requests().is_empty(), "the stub was never asked");
}

#[tokio::test]
async fn an_sse_event_over_10_mib_is_refused_with_a_short_error() {
    let event = format!(
        "event: message\ndata: {}\n\n",
        FILLER.repeat(OVER_THE_CAP / FILLER.len() + 1)
    );
    let stub =
        Stub::start(move |_| response("200 OK", "content-type: text/event-stream\r\n", &event));

    let error = probe_http(&stub.url("/mcp"), quick())
        .await
        .expect_err("an 11 MiB event is over the cap");

    assert_short_and_clean(&visible(&error));
}

#[tokio::test]
async fn an_oversized_tools_list_reply_is_a_recorded_error_without_the_padding() {
    let server = HttpFixture::start(&good_tools(), &["--oversize-reply", "tools/list"]);

    let snapshot = probe_http(&server.url, quick()).await;

    let snapshot = snapshot.expect("a failed tools/list is recorded in the snapshot");
    assert!(
        snapshot.tools.is_empty(),
        "no tools should survive the cap: {}",
        snapshot.tools.len()
    );
    assert_eq!(snapshot.errors.len(), 1, "{:?}", snapshot.errors);
    let error = &snapshot.errors[0];
    assert!(
        error.starts_with("tools/list failed:")
            && error.contains("exceeded the maximum size of 10485760 bytes"),
        "{error}"
    );
    assert_short_and_clean(error);
    let stored = serde_json::to_string(&snapshot).unwrap();
    assert!(stored.len() < 100_000, "{} bytes stored", stored.len());
}

#[tokio::test]
async fn a_raw_probe_reply_over_10_mib_is_a_short_note_and_the_probe_still_succeeds() {
    // Only the raw `resources/read` probe sends that method, so the main probe is unaffected.
    let server = HttpFixture::start(
        &good_tools(),
        &["--resources", "--oversize-reply", "resources/read"],
    );

    let snapshot = probe_http(&server.url, ProbeOptions::default())
        .await
        .expect("the raw probes are optional extras");

    assert!(
        !snapshot.tools.is_empty(),
        "the main probe should be unaffected"
    );
    let stored = serde_json::to_string(&snapshot).unwrap();
    assert!(
        stored.len() < 200_000,
        "{} bytes in the snapshot: the oversized body was kept",
        stored.len()
    );
    assert!(
        !stored.contains("xxxxxxxxxxxxxxxx"),
        "padding reached the snapshot"
    );
    assert!(
        snapshot
            .notes
            .iter()
            .any(|note| note == "raw probe: resources/read failed: response too large"),
        "the oversized raw reply should leave a short note: {:?}",
        snapshot.notes
    );
    let raw = snapshot.raw.as_ref().expect("raw probes ran");
    assert!(
        raw.resource_read_error.is_none(),
        "an oversized reply must not be recorded as a result"
    );
    assert!(
        !raw.tools_lists.is_empty(),
        "the other raw probes still ran"
    );
}

// ----- structured content -----

/// A tool whose fixture reply carries `structuredContent` that serializes to `bytes` bytes
/// (a JSON string and its two quotes).
fn tool_with_structured_bytes(bytes: usize) -> Value {
    json!({
        "name": "report",
        "description": "Builds the report.",
        "inputSchema": { "type": "object" },
        "annotations": { "readOnlyHint": true },
        "fixtureStructuredContent": "a".repeat(bytes - 2)
    })
}

async fn structured_content_for(name: &str, bytes: usize) -> mcpgrader_core::CallResult {
    let file = tools_file(name, &json!([tool_with_structured_bytes(bytes)]));
    let opts = ProbeOptions {
        fixtures: vec![CallFixture {
            tool: "report".into(),
            args: serde_json::Map::new(),
            calls: 1,
        }],
        raw: false,
        ..ProbeOptions::default()
    };
    let cmd = vec![
        fixture_server().to_str().unwrap().to_string(),
        "--tools".into(),
        file.to_str().unwrap().into(),
        "--callable".into(),
    ];
    let snapshot = probe_stdio(cmd, opts).await.expect("probe should succeed");
    assert_eq!(snapshot.calls.len(), 1, "{:?}", snapshot.notes);
    snapshot.calls.into_iter().next().unwrap()
}

#[tokio::test]
async fn structured_content_of_exactly_64_kib_is_kept() {
    let call = structured_content_for("limits-sc-exact", 64 * 1024).await;

    assert!(!call.structured_content_truncated);
    let kept = call.structured_content.expect("64 KiB is within the cap");
    assert_eq!(kept.as_str().map(str::len), Some(64 * 1024 - 2));
    assert_eq!(call.durations_ms.len(), 1);
}

#[tokio::test]
async fn structured_content_one_byte_over_64_kib_is_dropped_whole_and_flagged() {
    let call = structured_content_for("limits-sc-over", 64 * 1024 + 1).await;

    assert!(
        call.structured_content_truncated,
        "the drop must be recorded"
    );
    assert!(
        call.structured_content.is_none(),
        "a value over the cap must be dropped, not cut"
    );
    assert_eq!(
        call.durations_ms.len(),
        1,
        "the call itself still counts as a latency sample"
    );
}
