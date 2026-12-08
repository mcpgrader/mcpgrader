//! Live `tools/list`, `prompts/list` and `resources/list` against the fixture server:
//! pagination (`nextCursor`), the 100-page cap, and what a probe records for prompts and
//! resources. Everything runs on 127.0.0.1. No external network.

mod common;

use common::{HttpFixture, fixture_server, tools_file};
use mcpgrader_probe::{ProbeOptions, probe_http, probe_stdio};
use serde_json::{Value, json};

fn numbered_tools(count: usize) -> Vec<Value> {
    (0..count)
        .map(|n| {
            json!({
                "name": format!("tool_{n}"),
                "description": format!("Looks up record number {n} for the caller."),
                "inputSchema": { "type": "object" }
            })
        })
        .collect()
}

fn stdio_command(file: &std::path::Path, extra: &[&str]) -> Vec<String> {
    let mut command = vec![
        fixture_server().to_str().unwrap().to_string(),
        "--tools".to_string(),
        file.to_str().unwrap().to_string(),
    ];
    command.extend(extra.iter().map(ToString::to_string));
    command
}

fn names(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| item["name"].as_str().unwrap_or("?").to_string())
        .collect()
}

fn quick() -> ProbeOptions {
    ProbeOptions {
        raw: false,
        ..ProbeOptions::default()
    }
}

// ----- pagination -----

#[tokio::test]
async fn pages_are_merged_in_order_for_totals_that_do_and_do_not_fill_the_last_page() {
    // 250 tools in pages of 40 leaves a short last page; 250 in pages of 50 fills the last
    // one exactly and must not cost an extra empty page.
    for page_size in ["40", "50"] {
        let file = tools_file(
            &format!("lists-merge-{page_size}"),
            &json!(numbered_tools(250)),
        );
        let snapshot = probe_stdio(stdio_command(&file, &["--page-size", page_size]), quick())
            .await
            .unwrap_or_else(|error| panic!("page size {page_size}: {error:?}"));

        assert_eq!(
            names(&snapshot.tools),
            names(&numbered_tools(250)),
            "page size {page_size}: tools missing or out of order"
        );
        assert_eq!(
            snapshot.tools_second_list.as_ref(),
            Some(&snapshot.tools),
            "page size {page_size}: the second pass should merge the same pages"
        );
        assert!(
            snapshot.errors.is_empty() && snapshot.notes.is_empty(),
            "page size {page_size}: {:?} {:?}",
            snapshot.errors,
            snapshot.notes
        );
    }
}

#[tokio::test]
async fn a_single_item_per_page_and_an_empty_list_both_work() {
    let file = tools_file("lists-one-per-page", &json!(numbered_tools(3)));
    let snapshot = probe_stdio(stdio_command(&file, &["--page-size", "1"]), quick())
        .await
        .unwrap();
    assert_eq!(names(&snapshot.tools), ["tool_0", "tool_1", "tool_2"]);

    let empty = tools_file("lists-empty", &json!([]));
    let snapshot = probe_stdio(stdio_command(&empty, &["--page-size", "5"]), quick())
        .await
        .unwrap();
    assert!(snapshot.tools.is_empty());
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
}

#[tokio::test]
async fn pages_are_merged_over_http_and_for_a_modern_server_too() {
    let file = tools_file("lists-http", &json!(numbered_tools(25)));
    let server = HttpFixture::start(&file, &["--page-size", "10"]);
    let snapshot = probe_http(&server.url, quick()).await.unwrap();
    assert_eq!(names(&snapshot.tools), names(&numbered_tools(25)));

    let snapshot = probe_stdio(
        stdio_command(&file, &["--modern", "--page-size", "10"]),
        quick(),
    )
    .await
    .unwrap();
    assert_eq!(names(&snapshot.tools), names(&numbered_tools(25)));
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
}

#[tokio::test]
async fn an_endless_cursor_stops_after_100_pages_with_an_error_instead_of_hanging() {
    let file = tools_file("lists-endless", &json!(numbered_tools(3)));
    let started = std::time::Instant::now();

    let snapshot = probe_stdio(stdio_command(&file, &["--endless-cursor"]), quick())
        .await
        .expect("an endless list is a recorded error, not a failed probe");

    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "the walk took {:?}",
        started.elapsed()
    );
    assert_eq!(
        snapshot.tools.len(),
        100,
        "one tool per page, and exactly 100 pages are read"
    );
    assert!(
        snapshot
            .errors
            .iter()
            .any(|error| error.contains("tools/list") && error.contains("more than 100 pages")),
        "expected a page-cap error, got {:?}",
        snapshot.errors
    );
    assert!(
        snapshot.tools_second_list.is_none(),
        "a failed first pass gets no second pass"
    );
}

#[tokio::test]
async fn a_cursor_that_repeats_forever_hits_the_same_cap() {
    let file = tools_file("lists-repeat", &json!(numbered_tools(2)));

    let snapshot = probe_stdio(stdio_command(&file, &["--repeat-cursor"]), quick())
        .await
        .expect("a repeated cursor is a recorded error, not a failed probe");

    assert_eq!(snapshot.tools.len(), 200, "two tools on each of 100 pages");
    assert!(
        snapshot
            .errors
            .iter()
            .any(|error| error.contains("more than 100 pages")),
        "{:?}",
        snapshot.errors
    );
}

// ----- prompts and resources -----

fn rich_file(name: &str) -> std::path::PathBuf {
    tools_file(
        name,
        &json!({
            "tools": numbered_tools(1),
            "fixturePrompts": [
                {
                    "name": "summarize",
                    "description": "Summarize a document.",
                    "arguments": [
                        { "name": "text", "description": "The text to summarize." },
                        { "name": "style" },
                        { "name": "length", "description": "  " }
                    ]
                },
                { "name": "greet", "description": "Say hello." }
            ],
            "fixtureResources": [
                { "uri": "file:///notes.txt", "name": "notes" },
                { "uri": "file:///todo.txt", "name": "todo" }
            ],
            "fixtureResourceTemplates": [
                { "uriTemplate": "file:///{path}", "name": "any-file" }
            ]
        }),
    )
}

#[tokio::test]
async fn a_live_probe_records_prompts_resources_and_templates_and_their_capabilities() {
    let file = rich_file("lists-rich");
    let snapshot = probe_stdio(stdio_command(&file, &[]), quick())
        .await
        .unwrap();

    assert_eq!(names(&snapshot.prompts), ["summarize", "greet"]);
    assert_eq!(names(&snapshot.resources), ["notes", "todo"]);
    assert_eq!(names(&snapshot.resource_templates), ["any-file"]);
    assert!(snapshot.capabilities.get("prompts").is_some());
    assert!(snapshot.capabilities.get("resources").is_some());
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);

    // The same content through a modern server and over HTTP, with paging.
    let modern = probe_stdio(
        stdio_command(&file, &["--modern", "--page-size", "1"]),
        quick(),
    )
    .await
    .unwrap();
    assert_eq!(names(&modern.prompts), ["summarize", "greet"]);
    assert_eq!(names(&modern.resources), ["notes", "todo"]);

    let server = HttpFixture::start(&file, &["--page-size", "1"]);
    let over_http = probe_http(&server.url, quick()).await.unwrap();
    assert_eq!(names(&over_http.prompts), ["summarize", "greet"]);
    assert_eq!(names(&over_http.resources), ["notes", "todo"]);
}

#[tokio::test]
async fn a_server_that_does_not_advertise_prompts_or_resources_is_not_asked() {
    let file = tools_file("lists-plain", &json!(numbered_tools(1)));
    let snapshot = probe_stdio(stdio_command(&file, &[]), quick())
        .await
        .unwrap();

    assert!(
        snapshot.stderr_tail.contains("received tools/list"),
        "the fixture's request log is empty, so the checks below prove nothing: {}",
        snapshot.stderr_tail
    );
    assert!(snapshot.prompts.is_empty() && snapshot.resources.is_empty());
    assert!(snapshot.capabilities.get("prompts").is_none());
    assert!(
        !snapshot.stderr_tail.contains("received prompts/list")
            && !snapshot.stderr_tail.contains("received resources/list"),
        "lists the server never advertised were requested: {}",
        snapshot.stderr_tail
    );
}

#[tokio::test]
async fn qual014_comes_from_prompts_a_live_probe_collected() {
    let file = rich_file("lists-qual014");
    let snapshot = probe_stdio(stdio_command(&file, &[]), quick())
        .await
        .unwrap();

    let findings = mcpgrader_checks::run_checks(&snapshot, &[]);
    let qual014: Vec<_> = findings.iter().filter(|f| f.id == "QUAL014").collect();
    assert_eq!(qual014.len(), 1, "{findings:#?}");
    let text = format!("{qual014:?}");
    assert!(
        text.contains("style") && text.contains("length") && !text.contains("\"text\""),
        "the finding should name the two undescribed arguments only: {text}"
    );
}

#[tokio::test]
async fn spec006_comes_from_a_live_list_that_failed_and_the_probe_still_succeeds() {
    let file = rich_file("lists-spec006");
    let snapshot = probe_stdio(
        stdio_command(&file, &["--fail-list", "prompts/list"]),
        quick(),
    )
    .await
    .expect("a failed prompts list does not fail the probe");

    assert!(snapshot.prompts.is_empty());
    assert_eq!(
        names(&snapshot.resources),
        ["notes", "todo"],
        "other lists still run"
    );
    assert!(
        snapshot
            .errors
            .iter()
            .any(|error| error.contains("prompts/list")),
        "{:?}",
        snapshot.errors
    );
    let findings = mcpgrader_checks::run_checks(&snapshot, &[]);
    let spec006: Vec<_> = findings.iter().filter(|f| f.id == "SPEC006").collect();
    assert_eq!(spec006.len(), 1, "{findings:#?}");
    assert!(
        spec006[0].message.contains("prompts/list"),
        "{:?}",
        spec006[0]
    );

    let healthy = probe_stdio(stdio_command(&file, &[]), quick())
        .await
        .unwrap();
    let findings = mcpgrader_checks::run_checks(&healthy, &[]);
    assert!(
        findings.iter().all(|f| f.id != "SPEC006"),
        "SPEC006 fired for a server whose lists all worked: {findings:#?}"
    );
}
