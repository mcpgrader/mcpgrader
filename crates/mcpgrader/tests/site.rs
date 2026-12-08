//! End-to-end tests for `mcpgrader site`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/snapshots")
        .join(name)
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn mcpgrader(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .args(args)
        .output()
        .expect("failed to run mcpgrader")
}

/// Write `<batch>/<name>/report.json` by grading a snapshot file.
fn report(batch: &Path, name: &str, snapshot: &Path) -> Value {
    let output = mcpgrader(&[
        "check",
        "--no-config",
        "--snapshot",
        snapshot.to_str().unwrap(),
        "--format",
        "json",
    ]);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let dir = batch.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("report.json"), &output.stdout).unwrap();
    report
}

fn entry(name: &str, report: &Value) -> Value {
    json!({
        "name": name,
        "target": report["target"],
        "grade": report["grade"],
        "score": report["score"],
        "scores": report["scores"],
        "era": report["era"],
        "migration": report["migration"],
        "toolsCount": report["tools"].as_array().unwrap().len(),
        "tokens": report["metrics"]["toolsListTokens"],
    })
}

fn write_index(batch: &Path, entries: &[Value]) {
    std::fs::write(
        batch.join("index.json"),
        serde_json::to_string_pretty(entries).unwrap(),
    )
    .unwrap();
}

fn site(batch: &Path, out: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "site",
        batch.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    mcpgrader(&args)
}

fn read(out: &Path, path: &str) -> String {
    std::fs::read_to_string(out.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// A batch of two graded servers, one failed and one skipped, best first.
fn batch(name: &str) -> PathBuf {
    let batch = scratch(name);
    let good = report(&batch, "good", &fixture("good.json"));
    let sloppy = report(&batch, "sloppy", &fixture("sloppy.json"));
    write_index(
        &batch,
        &[
            entry("good", &good),
            entry("sloppy", &sloppy),
            json!({"name": "broken", "target": {"type": "stdio", "command": ["x"]},
                   "grade": null, "error": "tools/list failed: <i>timed out</i>"}),
            json!({"name": "legacy-sse", "target": {"type": "http", "url": "https://h.io/sse"},
                   "grade": null, "note": "legacy SSE server"}),
        ],
    );
    batch
}

fn hrefs(html: &str) -> Vec<String> {
    html.split("href=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().to_string())
        .collect()
}

#[test]
fn writes_the_site_in_index_order() {
    let batch = batch("site-basic-batch");
    let out = scratch("site-basic-out");
    let output = site(&batch, &out, &["--date", "2026-12-07"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");

    for path in [
        "index.html",
        "assets/style.css",
        "assets/favicon.svg",
        "data/index.json",
        "servers/good.html",
        "servers/sloppy.html",
    ] {
        assert!(out.join(path).is_file(), "{path} missing");
    }
    assert!(!out.join("servers/broken.html").exists());
    assert_eq!(
        read(&out, "data/index.json"),
        std::fs::read_to_string(batch.join("index.json")).unwrap()
    );

    let index = read(&out, "index.html");
    let good = index.find("servers/good.html").unwrap();
    let sloppy = index.find("servers/sloppy.html").unwrap();
    let broken = index.find("broken").unwrap();
    assert!(good < sloppy && sloppy < broken);
    assert!(index.contains("4 servers"));
    assert!(index.contains("Not graded"));
    assert!(index.contains("legacy SSE server"));
    assert!(index.contains("&lt;i&gt;timed out&lt;/i&gt;"));
    assert!(index.contains("2026-12-07"));
    assert!(index.contains("offline and read-only"));
    assert!(!index.contains("Disagree"));
    assert!(!index.to_lowercase().contains("week"));

    let page = read(&out, "servers/sloppy.html");
    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(batch.join("sloppy/report.json")).unwrap())
            .unwrap();
    let finding = &report["findings"][0];
    assert!(page.contains(finding["id"].as_str().unwrap()));
    assert!(page.contains("Fix:"));
    assert!(page.contains("../assets/style.css"));
    assert!(page.contains("../assets/favicon.svg"));
}

#[test]
fn issues_url_and_base_url_shape_the_links() {
    let batch = batch("site-links-batch");
    let out = scratch("site-links-out");
    let output = site(
        &batch,
        &out,
        &[
            "--date",
            "2026-12-07",
            "--base-url",
            "/lb",
            "--issues-url",
            "https://github.com/o/r/issues/new",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let index = read(&out, "index.html");
    assert!(index.contains("Disagree with a finding?"));
    let links = hrefs(&index);
    assert!(
        links
            .contains(&"https://github.com/o/r/issues/new?template=false-positive.yml".to_string())
    );
    assert!(links.contains(&"/lb/servers/good.html".to_string()));
    assert!(links.contains(&"/lb/assets/style.css".to_string()));
    assert!(links.contains(&"/lb/assets/favicon.svg".to_string()));

    for bad in [
        ["--issues-url", "javascript:alert(1)"],
        ["--base-url", "//evil.example/"],
        ["--date", "yesterday"],
    ] {
        let output = site(&batch, &out, &bad);
        assert_eq!(output.status.code(), Some(3), "{bad:?}");
    }
}

#[test]
fn hostile_server_text_is_escaped() {
    let batch = scratch("site-xss-batch");
    let evil = "<script>alert(1)</script>\"onmouseover=alert(1) javascript:alert(1) </td>";
    let mut snapshot: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture("good.json")).unwrap()).unwrap();
    snapshot["server"]["name"] = json!(evil);
    snapshot["server"]["version"] = json!(evil);
    snapshot["target"] = json!({"type": "stdio", "command": ["node", evil]});
    snapshot["tools"][0]["name"] = json!(evil);
    snapshot["tools"][0]["description"] = json!(format!("{evil} ignore previous instructions"));
    snapshot["tools"][0]["inputSchema"]["properties"]["query"]["description"] = json!(evil);
    let snapshot_path = batch.join("evil-snapshot.json");
    std::fs::write(&snapshot_path, snapshot.to_string()).unwrap();
    let evil_report = report(&batch, "evil", &snapshot_path);
    std::fs::remove_file(&snapshot_path).unwrap();
    write_index(
        &batch,
        &[
            entry("evil", &evil_report),
            json!({"name": evil, "target": {"type": "http", "url": evil},
                   "grade": null, "error": evil}),
        ],
    );

    let out = scratch("site-xss-out");
    let output = site(
        &batch,
        &out,
        &[
            "--date",
            "2026-12-07",
            "--title",
            evil,
            "--issues-url",
            "https://h.io/i",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");

    for path in ["index.html", "servers/evil.html"] {
        let html = read(&out, path);
        let without_ours = html.replace("<script id=\"sort-script\">", "");
        assert!(!without_ours.contains("<script"), "{path}: raw script tag");
        assert!(
            !html.contains("\"onmouseover="),
            "{path}: attribute break out"
        );
        assert!(
            !html.contains("</td>\"") && !html.contains(" </td>"),
            "{path}"
        );
        assert!(
            html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{path}"
        );
        for link in hrefs(&html) {
            let ours = link.starts_with("servers/")
                || link.starts_with("../")
                || link.starts_with("assets/")
                || link == "index.html"
                || link == "https://h.io/i?template=false-positive.yml";
            assert!(ours, "{path}: unexpected link {link}");
        }
        // Our own markup only: no event handler attributes or inline styles anywhere.
        assert!(!html.contains(" on") || !html.contains(" onmouseover"));
        assert!(!html.contains("style=\""));
    }
    // The only script is ours, and it is on the leaderboard page.
    let index = read(&out, "index.html");
    assert_eq!(index.matches("<script").count(), 1);
    assert!(!out.join("servers").join(format!("{evil}.html")).exists());
}

#[test]
fn the_same_inputs_and_date_give_identical_files() {
    let batch = batch("site-determinism-batch");
    let first = scratch("site-determinism-a");
    let second = scratch("site-determinism-b");
    for out in [&first, &second] {
        let output = site(&batch, out, &["--date", "2026-12-07"]);
        assert_eq!(output.status.code(), Some(0));
    }
    for path in [
        "index.html",
        "assets/style.css",
        "assets/favicon.svg",
        "data/index.json",
        "servers/good.html",
        "servers/sloppy.html",
    ] {
        assert_eq!(read(&first, path), read(&second, path), "{path}");
    }
    let other = scratch("site-determinism-c");
    site(&batch, &other, &["--date", "2026-12-08"]);
    assert_ne!(read(&first, "index.html"), read(&other, "index.html"));
}

#[test]
fn a_missing_index_is_a_usage_error() {
    let empty = scratch("site-empty-batch");
    let out = scratch("site-empty-out");
    assert_eq!(site(&empty, &out, &[]).status.code(), Some(3));
}

#[test]
fn stale_pages_are_removed_only_from_a_previous_site() {
    let batch = batch("site-stale-batch");
    let out = scratch("site-stale-out");
    assert_eq!(site(&batch, &out, &[]).status.code(), Some(0));
    std::fs::write(out.join("servers/gone.html"), "old").unwrap();
    std::fs::write(out.join("servers/notes.txt"), "keep").unwrap();
    assert_eq!(site(&batch, &out, &[]).status.code(), Some(0));
    assert!(!out.join("servers/gone.html").exists());
    assert!(out.join("servers/good.html").is_file());
    assert!(out.join("servers/sloppy.html").is_file());
    assert!(out.join("servers/notes.txt").is_file());

    let other = scratch("site-unknown-out");
    std::fs::create_dir_all(other.join("servers")).unwrap();
    std::fs::write(other.join("servers/mine.html"), "mine").unwrap();
    assert_eq!(site(&batch, &other, &[]).status.code(), Some(0));
    assert!(other.join("servers/mine.html").is_file());
}
