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
        "about.html",
        "assets/site.css",
        "assets/site.js",
        "assets/fonts/geist-latin.woff2",
        "assets/favicon.svg",
        "data/index.json",
        "servers/good.html",
        "servers/sloppy.html",
    ] {
        assert!(out.join(path).is_file(), "{path} missing");
    }
    assert!(!out.join("servers/broken.html").exists());
    let source: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(batch.join("index.json")).unwrap()).unwrap();
    let copied: Vec<Value> = serde_json::from_str(&read(&out, "data/index.json")).unwrap();
    for (from, to) in source.iter().zip(&copied) {
        let mut expected = from.clone();
        if !from["grade"].is_null() {
            let report: Value = serde_json::from_str(&read(
                &batch,
                &format!("{}/report.json", from["name"].as_str().unwrap()),
            ))
            .unwrap();
            expected["scoreExact"] = report["scoreExact"].clone();
            expected["findingCounts"] = to["findingCounts"].clone();
            assert!(to["findingCounts"]["error"].is_u64());
        }
        assert_eq!(to, &expected);
    }

    let index = read(&out, "index.html");
    let good = index.find("servers/good.html").unwrap();
    let sloppy = index.find("servers/sloppy.html").unwrap();
    let broken = index.find("broken").unwrap();
    assert!(good < sloppy && sloppy < broken);
    assert!(index.contains("4 servers tracked"));
    assert!(index.contains("Not graded"));
    assert!(index.contains("legacy SSE server"));
    assert!(index.contains("&lt;i&gt;timed out&lt;/i&gt;"));
    assert!(index.contains("2026-12-07"));
    assert!(read(&out, "about.html").contains("never calls a tool"));
    assert!(!index.contains("template="));

    let page = read(&out, "servers/sloppy.html");
    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(batch.join("sloppy/report.json")).unwrap())
            .unwrap();
    let finding = &report["findings"][0];
    assert!(page.contains(finding["id"].as_str().unwrap()));
    assert!(page.contains(">Fix</h4>"));
    assert!(page.contains("../assets/site.css"));
    assert!(page.contains("../assets/site.js"));
    assert!(page.contains("../assets/favicon.svg"));
    assert!(!page.contains("template="));
}

#[test]
fn flags_shape_the_links() {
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
            "--site-url",
            "https://o.github.io/lb/",
            "--policy-url",
            "https://github.com/o/r/blob/main/POLICY.md",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let index = read(&out, "index.html");
    let links = hrefs(&index);
    assert!(links.contains(&"/lb/servers/good.html".to_string()));
    assert!(links.contains(&"/lb/assets/site.css".to_string()));
    assert!(links.contains(&"/lb/assets/favicon.svg".to_string()));
    assert!(links.contains(&"https://github.com/o/r/blob/main/POLICY.md".to_string()));
    // The canonical link of the home page is the folder, as in the sitemap.
    assert!(links.contains(&"https://o.github.io/lb/".to_string()));
    let sitemap = read(&out, "sitemap.xml");
    assert!(sitemap.contains("<loc>https://o.github.io/lb/servers/good.html</loc>"));

    let page = read(&out, "servers/good.html");
    let links = hrefs(&page);
    for form in ["regrade.yml", "false-positive.yml", "maintainer.yml"] {
        let link = format!("https://github.com/o/r/issues/new?template={form}&amp;server=good");
        assert!(links.contains(&link), "{form}");
    }
    assert!(page.contains("content=\"https://o.github.io/lb/og/good.png\""));
    assert!(read(&out, "about.html").contains("https://github.com/o/r/blob/main/POLICY.md"));

    for bad in [
        ["--issues-url", "javascript:alert(1)"],
        ["--issues-url", "https://h.io/a\"b"],
        ["--site-url", "ftp://h.io/"],
        ["--site-url", "https://u:p@h.io/"],
        ["--site-url", "https://h.io/ x"],
        ["--policy-url", "javascript:alert(1)"],
        ["--policy-url", "https://h.io/'x"],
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
        assert_eq!(html.matches("<script").count(), 2, "{path}: script tags");
        assert!(
            !html.contains("\"onmouseover="),
            "{path}: attribute break out"
        );
        assert!(!html.contains("</td>\""), "{path}");
        assert!(html.contains("&lt;/td&gt;"), "{path}");
        assert!(
            html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{path}"
        );
        for link in hrefs(&html) {
            let ours = link.starts_with("servers/")
                || link.starts_with("../")
                || link.starts_with("assets/")
                || link.starts_with("https://github.com/mcpgrader/mcpgrader")
                || link.starts_with("https://h.io/i?template=")
                || link.starts_with("#")
                || link == "index.html"
                || link == "about.html"
                || link == "data/index.json"
                || link.starts_with("about.html#")
                || link.starts_with("../about.html#");
            assert!(ours, "{path}: unexpected link {link}");
        }
        assert!(!html.contains(" onmouseover"));
        assert!(!html.contains("\u{1b}"));
    }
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
        "about.html",
        "assets/site.css",
        "assets/site.js",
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
    std::fs::write(out.join("og/default.png"), "mine").unwrap();
    std::fs::write(out.join("servers/Hand-Made.html"), "mine").unwrap();
    assert_eq!(site(&batch, &out, &[]).status.code(), Some(0));
    // Not listed in the previous index: left alone.
    assert!(out.join("servers/gone.html").is_file());
    assert!(out.join("og/default.png").is_file());
    assert!(out.join("servers/Hand-Made.html").is_file());
    assert!(out.join("servers/good.html").is_file());
    assert!(out.join("servers/sloppy.html").is_file());
    assert!(out.join("servers/notes.txt").is_file());

    let other = scratch("site-unknown-out");
    std::fs::create_dir_all(other.join("servers")).unwrap();
    std::fs::write(other.join("servers/mine.html"), "mine").unwrap();
    assert_eq!(site(&batch, &other, &[]).status.code(), Some(0));
    assert!(other.join("servers/mine.html").is_file());
}

#[test]
fn only_pages_of_servers_that_left_the_index_are_removed() {
    let batch = batch("site-prune-batch");
    let out = scratch("site-prune-out");
    assert_eq!(site(&batch, &out, &[]).status.code(), Some(0));
    assert!(out.join("servers/sloppy.html").is_file());
    assert!(out.join("og/sloppy.png").is_file());
    std::fs::write(out.join("og/default.png"), "mine").unwrap();

    let good = report(&batch, "good", &fixture("good.json"));
    write_index(&batch, &[entry("good", &good)]);
    assert_eq!(site(&batch, &out, &[]).status.code(), Some(0));
    assert!(out.join("servers/good.html").is_file());
    assert!(!out.join("servers/sloppy.html").exists());
    assert!(!out.join("og/sloppy.png").exists());
    assert!(out.join("og/default.png").is_file());
}

#[cfg(unix)]
#[test]
fn a_symlinked_servers_directory_is_not_pruned() {
    let batch = batch("site-symlink-batch");
    let out = scratch("site-symlink-out");
    assert_eq!(site(&batch, &out, &[]).status.code(), Some(0));
    let elsewhere = scratch("site-symlink-elsewhere");
    std::fs::write(elsewhere.join("sloppy.html"), "outside").unwrap();
    std::fs::remove_dir_all(out.join("servers")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, out.join("servers")).unwrap();

    let good = report(&batch, "good", &fixture("good.json"));
    write_index(&batch, &[entry("good", &good)]);
    let _ = site(&batch, &out, &[]);
    assert!(elsewhere.join("sloppy.html").is_file());
}

#[test]
fn extra_pages_and_the_notice_are_written_in_order() {
    let batch = batch("site-pages-batch");
    let dir = scratch("site-pages-files");
    let privacy = dir.join("privacy.md");
    let terms = dir.join("terms.md");
    std::fs::write(&privacy, "# Privacy\n\nNothing is kept.\n").unwrap();
    std::fs::write(&terms, "# Terms\n\n<script>x</script>\n").unwrap();
    let out = scratch("site-pages-out");
    let privacy_arg = format!("privacy={}", privacy.display());
    let terms_arg = format!("terms-of-use={}", terms.display());
    let output = site(
        &batch,
        &out,
        &[
            "--page",
            &privacy_arg,
            "--page",
            &terms_arg,
            "--notice",
            "Down <b>soon</b>",
            "--date",
            "2026-12-07",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(read(&out, "privacy.html").contains("Nothing is kept."));
    assert!(!read(&out, "terms-of-use.html").contains("<script>x"));
    for path in ["index.html", "servers/good.html", "privacy.html"] {
        let html = read(&out, path);
        assert!(html.contains("Down &lt;b&gt;soon&lt;/b&gt;"), "{path}");
        let privacy = html.find("privacy.html\">Privacy</a>").unwrap();
        let terms = html.find("terms-of-use.html\">Terms</a>").unwrap();
        assert!(privacy < terms, "{path}");
    }
}

#[test]
fn bad_page_and_notice_arguments_are_usage_errors() {
    let batch = batch("site-pages-bad-batch");
    let dir = scratch("site-pages-bad-files");
    let ok = dir.join("ok.md");
    let no_title = dir.join("no-title.md");
    let big = dir.join("big.md");
    std::fs::write(&ok, "# Ok\n").unwrap();
    std::fs::write(&no_title, "just text\n").unwrap();
    std::fs::write(&big, format!("# Big\n{}", "x".repeat(256 * 1024))).unwrap();
    let missing = dir.join("missing.md");
    let arg = |slug: &str, path: &Path| format!("{slug}={}", path.display());
    let cases = [
        (vec![arg("Bad_Slug", &ok)], "slug"),
        (vec![arg("about", &ok)], "reserved"),
        (vec![arg("a", &ok), arg("a", &ok)], "twice"),
        (vec![arg("a", &missing)], "cannot read"),
        (vec![arg("a", &big)], "larger"),
        (vec![arg("a", &no_title)], "heading"),
        (vec!["no-equals-sign".to_string()], "SLUG=FILE"),
    ];
    for (n, (pages, expect)) in cases.iter().enumerate() {
        let out = scratch(&format!("site-pages-bad-out-{n}"));
        let mut extra: Vec<&str> = Vec::new();
        for page in pages {
            extra.push("--page");
            extra.push(page);
        }
        let output = site(&batch, &out, &extra);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(3), "{expect}: {stderr}");
        assert!(stderr.contains(expect), "{expect}: {stderr}");
    }
    for notice in ["x".repeat(301), "a\nb".to_string()] {
        let out = scratch("site-pages-bad-notice");
        let output = site(&batch, &out, &["--notice", &notice]);
        assert_eq!(output.status.code(), Some(3), "{output:?}");
    }
}

#[test]
fn a_dropped_page_is_removed_and_other_files_stay() {
    let batch = batch("site-pages-drop-batch");
    let dir = scratch("site-pages-drop-files");
    let md = dir.join("p.md");
    std::fs::write(&md, "# P\n").unwrap();
    let out = scratch("site-pages-drop-out");
    let arg = format!("privacy={}", md.display());
    let first = site(&batch, &out, &["--page", &arg, "--date", "2026-12-07"]);
    assert_eq!(first.status.code(), Some(0), "{first:?}");
    assert!(out.join("privacy.html").is_file());
    std::fs::write(out.join("extra.html"), "mine").unwrap();
    let second = site(&batch, &out, &["--date", "2026-12-07"]);
    assert_eq!(second.status.code(), Some(0), "{second:?}");
    assert!(!out.join("privacy.html").exists());
    assert_eq!(read(&out, "extra.html"), "mine");
    assert_eq!(read(&out, "data/pages.json"), "[\"about\"]");
}

#[test]
fn a_methodology_page_replaces_about_and_a_stale_about_is_removed() {
    let batch = batch("site-methodology-batch");
    let dir = scratch("site-methodology-files");
    let md = dir.join("m.md");
    std::fs::write(&md, "# How we grade\n").unwrap();
    let out = scratch("site-methodology-out");
    let first = site(&batch, &out, &["--date", "2026-12-07"]);
    assert_eq!(first.status.code(), Some(0), "{first:?}");
    assert!(out.join("about.html").is_file());
    let arg = format!("methodology={}", md.display());
    let second = site(&batch, &out, &["--page", &arg, "--date", "2026-12-07"]);
    assert_eq!(second.status.code(), Some(0), "{second:?}");
    assert!(!out.join("about.html").exists());
    assert!(out.join("methodology.html").is_file());
    assert!(read(&out, "index.html").contains("href=\"methodology.html\""));
    assert!(!read(&out, "index.html").contains("about.html"));
    assert_eq!(read(&out, "data/pages.json"), "[\"methodology\"]");
    // A build that has no methodology page writes about.html again.
    let third = site(&batch, &out, &["--date", "2026-12-07"]);
    assert_eq!(third.status.code(), Some(0), "{third:?}");
    assert!(out.join("about.html").is_file());
    assert!(!out.join("methodology.html").exists());
}

#[test]
fn an_about_file_in_a_built_site_is_removed_even_when_the_manifest_lacks_it() {
    let batch = batch("site-methodology-old-batch");
    let dir = scratch("site-methodology-old-files");
    let md = dir.join("m.md");
    std::fs::write(&md, "# M\n").unwrap();
    let out = scratch("site-methodology-old-out");
    let arg = format!("methodology={}", md.display());
    assert_eq!(site(&batch, &out, &["--page", &arg]).status.code(), Some(0));
    // A site from before the manifest listed `about`.
    std::fs::write(out.join("about.html"), "old").unwrap();
    std::fs::write(out.join("data/pages.json"), "[]").unwrap();
    assert_eq!(site(&batch, &out, &["--page", &arg]).status.code(), Some(0));
    assert!(!out.join("about.html").exists());
}

#[test]
fn about_html_is_left_alone_in_a_directory_the_tool_did_not_build() {
    let batch = batch("site-methodology-hand-batch");
    let dir = scratch("site-methodology-hand-files");
    let md = dir.join("m.md");
    std::fs::write(&md, "# M\n").unwrap();
    let out = scratch("site-methodology-hand-out");
    std::fs::write(out.join("about.html"), "mine").unwrap();
    let arg = format!("methodology={}", md.display());
    assert_eq!(site(&batch, &out, &["--page", &arg]).status.code(), Some(0));
    assert_eq!(read(&out, "about.html"), "mine");
}

#[test]
fn hide_distribution_drops_the_grade_summary() {
    let batch = batch("site-hide-distribution-batch");
    let out = scratch("site-hide-distribution-out");
    let shown = site(&batch, &out, &["--date", "2026-12-07"]);
    assert_eq!(shown.status.code(), Some(0), "{shown:?}");
    assert!(read(&out, "index.html").contains("Grade distribution"));
    let hidden = site(
        &batch,
        &out,
        &["--hide-distribution", "--date", "2026-12-07"],
    );
    assert_eq!(hidden.status.code(), Some(0), "{hidden:?}");
    let index = read(&out, "index.html");
    assert!(!index.contains("Grade distribution"));
    assert!(index.contains("id=\"lb-table\""));
}

/// Every `.html` file under `dir`, as paths relative to it.
fn html_files(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, at: &Path, found: &mut Vec<String>) {
        let mut entries: Vec<_> = std::fs::read_dir(at).unwrap().flatten().collect();
        entries.sort_by_key(|entry| entry.path());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, found);
            } else if path.extension().is_some_and(|ext| ext == "html") {
                let relative = path.strip_prefix(root).unwrap();
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, dir, &mut found);
    found
}

/// The values of every `href`, `src` and `content` attribute of a page that point
/// at a file of the site: not an absolute URL, an anchor, a `mailto:` or a `data:`.
fn local_references(html: &str) -> Vec<String> {
    ["href=\"", "src=\""]
        .iter()
        .flat_map(|attribute| {
            html.split(attribute)
                .skip(1)
                .map(|rest| rest.split('"').next().unwrap().to_string())
                .collect::<Vec<_>>()
        })
        .filter(|value| {
            !(value.contains("://")
                || value.starts_with('#')
                || value.starts_with("mailto:")
                || value.starts_with("data:")
                || value.is_empty())
        })
        .collect()
}

/// Resolve a link found on `page` against the site in `out`. A link is relative
/// to the page, or, with a base URL, an absolute path that starts with it.
fn resolve(out: &Path, page: &str, link: &str, base: Option<&str>) -> PathBuf {
    let link = link.split(['#', '?']).next().unwrap();
    let mut parts: Vec<&str> = match base {
        Some(base) => {
            let base = format!("/{}/", base.trim_matches('/'));
            let rest = link
                .strip_prefix(&base)
                .unwrap_or_else(|| panic!("{page}: {link:?} does not start with {base}"));
            rest.split('/').collect()
        }
        None => {
            assert!(
                !link.starts_with('/'),
                "{page}: {link:?} is absolute, but no base URL was given"
            );
            let mut parts: Vec<&str> = page.split('/').collect();
            parts.pop();
            parts.extend(link.split('/'));
            parts
        }
    };
    let mut resolved: Vec<&str> = Vec::new();
    for part in parts.drain(..) {
        match part {
            "" | "." => {}
            ".." => {
                assert!(resolved.pop().is_some(), "{page}: {link:?} leaves the site");
            }
            part => resolved.push(part),
        }
    }
    let mut path = out.to_path_buf();
    path.extend(&resolved);
    if resolved.is_empty() || link.ends_with('/') {
        path.push("index.html");
    }
    path
}

fn assert_every_link_resolves(out: &Path, base: Option<&str>) -> usize {
    let pages = html_files(out);
    assert!(pages.len() >= 5, "pages found: {pages:?}");
    let mut checked = 0;
    for page in &pages {
        for link in local_references(&read(out, page)) {
            let target = resolve(out, page, &link, base);
            assert!(
                target.is_file(),
                "{page}: link {link:?} points at {}, which was not generated",
                target.display()
            );
            checked += 1;
        }
    }
    checked
}

/// A batch of the usual servers, the site built with two extra pages and a notice.
/// The pages link to site files with relative links only when `author_links` is
/// set: the author writes those, and `--base-url` does not rewrite them.
fn site_with_pages(name: &str, author_links: bool, extra: &[&str]) -> PathBuf {
    let batch = batch(&format!("{name}-batch"));
    let files = scratch(&format!("{name}-files"));
    let privacy = files.join("privacy.md");
    let terms = files.join("terms.md");
    let (to_index, to_about) = if author_links {
        ("[the grades](index.html)", "[about page](about.html)")
    } else {
        ("the grades", "about page")
    };
    std::fs::write(&privacy, format!("# Privacy\n\nSee {to_index}.\n")).unwrap();
    std::fs::write(&terms, format!("# Terms\n\nBack to the {to_about}.\n")).unwrap();
    let out = scratch(&format!("{name}-out"));
    let privacy_arg = format!("privacy={}", privacy.display());
    let terms_arg = format!("terms-of-use={}", terms.display());
    let mut args = vec![
        "--page",
        privacy_arg.as_str(),
        "--page",
        terms_arg.as_str(),
        "--notice",
        "Planned downtime",
        "--date",
        "2026-12-07",
        "--site-url",
        "https://o.github.io/lb/",
    ];
    args.extend_from_slice(extra);
    let output = site(&batch, &out, &args);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    out
}

#[test]
fn relative_links_on_every_page_resolve_to_generated_files() {
    let out = site_with_pages("site-rel-links", true, &[]);
    let pages = html_files(&out);
    for expected in [
        "index.html",
        "about.html",
        "privacy.html",
        "terms-of-use.html",
        "servers/good.html",
        "servers/sloppy.html",
    ] {
        assert!(
            pages.contains(&expected.to_string()),
            "{expected}: {pages:?}"
        );
    }
    let checked = assert_every_link_resolves(&out, None);
    assert!(checked > 30, "only {checked} links were checked");
    // Pages in the servers directory reach the assets one level up.
    let links = local_references(&read(&out, "servers/good.html"));
    assert!(
        links.contains(&"../assets/site.css".to_string()),
        "{links:?}"
    );
    assert!(links.contains(&"../privacy.html".to_string()), "{links:?}");
}

#[test]
fn base_url_links_on_every_page_resolve_with_and_without_a_trailing_slash() {
    for base in ["/lb", "/lb/", "/a/b/c"] {
        let name = format!("site-base-links-{}", base.replace('/', "_"));
        let out = site_with_pages(&name, false, &["--base-url", base]);
        let checked = assert_every_link_resolves(&out, Some(base));
        assert!(checked > 30, "{base}: only {checked} links were checked");
        for page in html_files(&out) {
            for link in local_references(&read(&out, &page)) {
                assert!(
                    link.starts_with('/'),
                    "{page}: with --base-url {base} every link is absolute, got {link:?}"
                );
            }
        }
    }
}

#[test]
fn the_favicon_is_linked_from_every_page_and_is_a_plain_svg() {
    let out = site_with_pages("site-favicon", false, &[]);
    for page in html_files(&out) {
        let html = read(&out, &page);
        let icon = html
            .split("<link rel=\"icon\" href=\"")
            .nth(1)
            .unwrap_or_else(|| panic!("{page}: no favicon link"))
            .split('"')
            .next()
            .unwrap();
        let target = resolve(&out, &page, icon, None);
        assert!(target.is_file(), "{page}: {icon} -> {}", target.display());
        assert!(icon.ends_with("assets/favicon.svg"), "{page}: {icon}");
    }
    let svg = read(&out, "assets/favicon.svg");
    assert!(svg.trim_start().starts_with("<svg"), "{svg}");
    for banned in ["<script", "onload", "<foreignObject", "xlink:href=\"http"] {
        assert!(!svg.contains(banned), "the favicon contains {banned}");
    }
}

#[test]
fn a_rebuild_with_fewer_servers_leaves_no_link_to_a_removed_page() {
    let batch = batch("site-rebuild-links-batch");
    let out = scratch("site-rebuild-links-out");
    assert_eq!(site(&batch, &out, &[]).status.code(), Some(0));
    assert!(read(&out, "index.html").contains("servers/sloppy.html"));
    assert_every_link_resolves_some(&out);

    let good = report(&batch, "good", &fixture("good.json"));
    write_index(&batch, &[entry("good", &good)]);
    assert_eq!(site(&batch, &out, &[]).status.code(), Some(0));
    assert!(!out.join("servers/sloppy.html").exists());
    assert!(!out.join("og/sloppy.png").exists());
    // The data file follows the new index: the same servers, in the same order. The site adds
    // derived fields (such as finding counts), so compare the names, not the whole text.
    let names = |text: &str| -> Vec<String> {
        serde_json::from_str::<serde_json::Value>(text)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap_or_default().to_string())
            .collect()
    };
    assert_eq!(
        names(&read(&out, "data/index.json")),
        names(&std::fs::read_to_string(batch.join("index.json")).unwrap()),
        "the data file follows the new index"
    );
    for page in html_files(&out) {
        let html = read(&out, &page);
        assert!(
            !html.contains("sloppy"),
            "{page} still mentions the removed server"
        );
    }
    assert_every_link_resolves_some(&out);
}

/// Like [`assert_every_link_resolves`], for a site with fewer pages.
fn assert_every_link_resolves_some(out: &Path) {
    let pages = html_files(out);
    assert!(!pages.is_empty());
    for page in &pages {
        for link in local_references(&read(out, page)) {
            let target = resolve(out, page, &link, None);
            assert!(
                target.is_file(),
                "{page}: link {link:?} points at {}",
                target.display()
            );
        }
    }
}

/// Text with markup, quotes, an escape sequence and bidi controls in it.
const HOSTILE: &str = "<script>alert(1)</script><img src=x onerror=alert(1)>\"'`\u{1b}[31m\u{202e}evil\u{2066}\u{200b}\u{7}";

/// The part of [`HOSTILE`] that is allowed in a notice.
const MARKUP: &str = "<script>alert(1)</script><img src=x onerror=alert(1)>\"'`";

fn assert_no_raw_hostile_text(out: &Path) {
    for page in html_files(out) {
        let html = read(out, &page);
        assert_eq!(
            html.matches("<script").count(),
            2,
            "{page}: only the two scripts of the site may be present"
        );
        for needle in [
            "<img",
            "\u{1b}",
            "\u{202e}",
            "\u{2066}",
            "\u{7}",
            "\"onmouseover",
        ] {
            assert!(!html.contains(needle), "{page}: contains {needle:?}");
        }
        for link in hrefs(&html) {
            assert!(
                !link.to_lowercase().starts_with("javascript:"),
                "{page}: {link}"
            );
        }
    }
}

#[test]
fn hostile_names_notes_titles_pages_and_notice_are_escaped_on_every_page() {
    let batch = scratch("site-hostile-all-batch");
    let good = report(&batch, "good", &fixture("good.json"));
    write_index(
        &batch,
        &[
            entry("good", &good),
            json!({"name": HOSTILE, "target": {"type": "stdio", "command": [HOSTILE, "--flag"]},
                   "grade": null, "error": HOSTILE}),
            json!({"name": "noted", "target": {"type": "http", "url": "https://h.io/sse"},
                   "grade": null, "note": HOSTILE}),
        ],
    );
    let files = scratch("site-hostile-all-files");
    let page = files.join("p.md");
    std::fs::write(
        &page,
        format!(
            "# {MARKUP}\n\n{MARKUP}\n\n<script>alert(2)</script>\n\n\
             [click](javascript:alert(3)) [data](data:text/html,x) ![i](javascript:alert(4))\n"
        ),
    )
    .unwrap();
    let out = scratch("site-hostile-all-out");
    let page_arg = format!("policy={}", page.display());
    let output = site(
        &batch,
        &out,
        &[
            "--title",
            HOSTILE,
            "--notice",
            MARKUP,
            "--page",
            &page_arg,
            "--date",
            "2026-12-07",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_no_raw_hostile_text(&out);
    let pages = html_files(&out);
    assert!(pages.contains(&"policy.html".to_string()), "{pages:?}");
    assert!(pages.contains(&"about.html".to_string()), "{pages:?}");
    for page in &pages {
        let html = read(&out, page);
        assert!(
            html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{page}: the notice or title is not shown escaped"
        );
    }
    let policy = read(&out, "policy.html");
    assert!(!policy.contains("javascript:"), "{policy}");
    assert!(!policy.contains("data:text/html"), "{policy}");
    assert!(!policy.contains("<script>alert(2)"), "{policy}");
}

#[test]
fn a_notice_with_control_or_invisible_characters_is_a_usage_error() {
    let batch = batch("site-notice-control-batch");
    for notice in [
        "bell\u{7}",
        "esc\u{1b}[31m",
        "flip\u{202e}text",
        "zero\u{200b}width",
    ] {
        let out = scratch("site-notice-control-out");
        let output = site(&batch, &out, &["--notice", notice]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(3), "{notice:?}: {stderr}");
        assert!(stderr.contains("notice"), "{notice:?}: {stderr}");
        assert!(
            !out.join("index.html").exists(),
            "{notice:?}: nothing is written after a usage error"
        );
    }
}

#[test]
fn a_server_name_with_path_characters_never_writes_outside_the_site() {
    let batch = scratch("site-traversal-batch");
    let good = report(&batch, "good", &fixture("good.json"));
    let outside = scratch("site-traversal-outside");
    let out = outside.join("site");
    for name in ["../escaped", "a/b", "..", "x\\y"] {
        let mut hostile = entry("good", &good);
        hostile["name"] = json!(name);
        write_index(&batch, &[entry("good", &good), hostile]);
        let output = site(&batch, &out, &["--date", "2026-12-07"]);
        assert_eq!(output.status.code(), Some(0), "{name}: {output:?}");
        let pages: Vec<_> = std::fs::read_dir(out.join("servers"))
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            pages,
            ["good.html"],
            "{name}: only the real server has a page"
        );
        assert!(
            !outside.join("escaped.html").exists() && !outside.join("escaped").exists(),
            "{name}: a file was written next to the site"
        );
        assert!(
            !out.join("servers/a/b.html").exists() && !out.join("a").exists(),
            "{name}: a nested path was created"
        );
        let mut entries: Vec<_> = std::fs::read_dir(&outside)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        entries.sort();
        assert_eq!(
            entries,
            ["site"],
            "{name}: something else is next to the site"
        );
    }
}
