//! Snapshot tests of the generated site, built from `tests/fixtures/site-batch`.
//!
//! Review changes with `cargo insta review`, or accept with `INSTA_UPDATE=always`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use mcpgrader_report::{
    PageSource, Site, SiteInput, SiteOptions, SiteSettings, build_site, load_batch,
};

const CLASSES: &str = include_str!("../site/classes.txt");
const INPUT_CSS: &str = include_str!("../site/input.css");

fn fixture() -> SiteInput {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site-batch");
    load_batch(&dir, &mut |warning| panic!("unexpected warning: {warning}")).unwrap()
}

/// The MCP fixture batch with the CLI fixture batch (`site-batch-cli`) added to it.
fn mixed_fixture() -> SiteInput {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site-batch-cli");
    let cli = load_batch(&dir, &mut |warning| panic!("unexpected warning: {warning}")).unwrap();
    let mut input = fixture();
    input.index.extend(cli.index);
    input.reports.extend(cli.reports);
    input.index_bytes = serde_json::to_vec(&input.index).unwrap();
    input
}

fn mixed() -> Site {
    build_site(&options(true), &mixed_fixture())
}

fn options(full: bool) -> SiteOptions {
    SiteOptions::new(SiteSettings {
        title: "MCP server leaderboard",
        base_url: None,
        issues_url: full.then_some("https://github.com/o/leaderboard/issues/new"),
        site_url: full.then_some("https://o.github.io/leaderboard/"),
        policy_url: full.then_some("https://github.com/o/leaderboard/blob/main/POLICY.md"),
        date: "2026-12-08",
        notice: None,
        pages: &[],
        hide_distribution: false,
    })
    .unwrap()
}

fn built(full: bool) -> Site {
    build_site(&options(full), &fixture())
}

const PRIVACY: &str = "# Privacy & data\n\nWe keep **nothing**. See [the methodology](about.html#policy), [home](index.html), [jump](#details) or [site](https://example.org/a?b=1&c=2).\n\n## Details\n\n| a | b |\n|---|---|\n| 1 | ~~2~~ |\n\n- one\n- two\n\n```\ncode\n```\n";

const NOTICE: &str = "Scheduled maintenance on 2026-12-20.";

fn extras<'a>(pages: &'a [PageSource<'a>], notice: Option<&'a str>) -> SiteOptions {
    SiteOptions::new(SiteSettings {
        title: "MCP server leaderboard",
        base_url: None,
        issues_url: Some("https://github.com/o/leaderboard/issues/new"),
        site_url: Some("https://o.github.io/leaderboard/"),
        policy_url: Some("https://github.com/o/leaderboard/blob/main/POLICY.md"),
        date: "2026-12-08",
        notice,
        pages,
        hide_distribution: false,
    })
    .unwrap()
}

fn with_privacy() -> Site {
    let pages = [
        PageSource {
            slug: "privacy",
            markdown: PRIVACY,
        },
        PageSource {
            slug: "terms-of-use",
            markdown: "# Terms\n\nBe nice.\n",
        },
    ];
    build_site(&extras(&pages, Some(NOTICE)), &fixture())
}

fn page<'a>(site: &'a Site, path: &str) -> &'a str {
    site.files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("{path} missing"))
        .text()
}

#[test]
fn index_page() {
    insta::assert_snapshot!(page(&built(true), "index.html"));
}

#[test]
fn server_page() {
    insta::assert_snapshot!(page(&built(true), "servers/github.html"));
}

#[test]
fn about_page() {
    insta::assert_snapshot!(page(&built(true), "about.html"));
}

#[test]
fn extra_page() {
    insta::assert_snapshot!(page(&with_privacy(), "privacy.html"));
}

#[test]
fn notice_and_footer_links_are_on_every_page() {
    let site = with_privacy();
    let paths = [
        "index.html",
        "about.html",
        "servers/github.html",
        "privacy.html",
        "terms-of-use.html",
    ];
    for path in paths {
        let html = page(&site, path);
        assert!(html.contains(NOTICE), "{path}: notice");
        let prefix = if path.starts_with("servers/") {
            "../"
        } else {
            ""
        };
        for link in ["privacy.html", "terms-of-use.html"] {
            assert!(
                html.contains(&format!("href=\"{prefix}{link}\"")),
                "{path}: {link}"
            );
        }
        assert!(html.contains(">Privacy &amp; data</a>"), "{path}: title");
    }
    assert!(page(&site, "servers/github.html").contains("About this leaderboard"));
    let plain = built(true);
    for path in ["index.html", "servers/github.html"] {
        assert!(!page(&plain, path).contains("role=\"status\""), "{path}");
    }
}

#[test]
fn extra_pages_follow_the_base_url() {
    let pages = [PageSource {
        slug: "privacy",
        markdown: PRIVACY,
    }];
    let options = SiteOptions::new(SiteSettings {
        title: "t",
        base_url: Some("/lb/"),
        issues_url: None,
        site_url: None,
        policy_url: None,
        date: "2026-12-08",
        notice: None,
        pages: &pages,
        hide_distribution: false,
    })
    .unwrap();
    let site = build_site(&options, &fixture());
    for path in ["index.html", "servers/github.html", "privacy.html"] {
        assert!(
            page(&site, path).contains("href=\"/lb/privacy.html\""),
            "{path}"
        );
    }
}

#[test]
fn markdown_is_sanitized() {
    let md = "# T\n\n<script>alert(1)</script>\n\n<div onclick=\"x()\">raw</div>\n\ninline <img src=x onerror=y> done\n\n[js](javascript:alert(1)) [JS](JaVaScript:alert(1)) [data](data:text/html;base64,AAA) [mail](mailto:a@b.io) <mailto:c@d.io> <a@b.io> [ent](&#106;avascript:alert(1)) [web](https://h.io/p) [rel](other.html) [anchor](#t)\n\n![alt words](https://h.io/i.png) ![x](javascript:alert(1))\n\n## <script>x</script> \"q\"\n";
    let pages = [PageSource {
        slug: "hostile",
        markdown: md,
    }];
    let site = build_site(&extras(&pages, None), &fixture());
    let html = page(&site, "hostile.html");
    let body = html.split("<main").nth(1).unwrap();
    assert!(!body.contains("<script"), "{body}");
    assert!(!body.contains("<div onclick"));
    assert!(!body.contains("<img"));
    assert!(!body.contains("onerror=y>"));
    for bad in ["javascript:", "data:", "mailto:", "JaVaScript"] {
        assert!(!body.contains(&format!("href=\"{bad}")), "{bad}");
    }
    assert!(body.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(body.contains("alt words"));
    assert!(body.contains("mail mailto:c@d.io"));
    assert!(body.contains("href=\"https://h.io/p\""));
    assert!(body.contains("href=\"other.html\""));
    assert!(body.contains("href=\"#t\""));
}

#[test]
fn a_hostile_notice_is_escaped() {
    let notice = "<script>alert(1)</script> \"x\" & <img src=x>";
    let site = build_site(&extras(&[], Some(notice)), &fixture());
    for file in site.files.iter().filter(|f| f.path.ends_with(".html")) {
        assert!(!file.text().contains("<script>alert"), "{}", file.path);
        assert!(!file.text().contains("<img src=x>"), "{}", file.path);
        assert!(
            file.text().contains(
                "&lt;script&gt;alert(1)&lt;/script&gt; &quot;x&quot; &amp; &lt;img src=x&gt;"
            ),
            "{}",
            file.path
        );
    }
}

#[test]
fn notice_and_page_options_are_validated() {
    let try_with = |notice: Option<&str>, pages: &[PageSource]| {
        SiteOptions::new(SiteSettings {
            title: "t",
            base_url: None,
            issues_url: None,
            site_url: None,
            policy_url: None,
            date: "2026-12-08",
            notice,
            pages,
            hide_distribution: false,
        })
        .err()
    };
    let md = "# T\n";
    let page = |slug| PageSource { slug, markdown: md };
    assert!(try_with(Some(&"a".repeat(300)), &[]).is_none());
    assert!(try_with(Some(&"a".repeat(301)), &[]).is_some());
    assert!(try_with(Some("a\nb"), &[]).is_some());
    assert!(try_with(Some("a\u{7}b"), &[]).is_some());
    assert!(try_with(Some("  "), &[]).is_some());
    for c in ["\u{202E}", "\u{2066}", "\u{200B}", "\u{FEFF}", "\u{200F}"] {
        assert!(try_with(Some(&format!("a{c}b")), &[]).is_some(), "{c:?}");
    }
    let long = "a".repeat(41);
    for slug in [
        "", "Bad", "a_b", "-a", "a-", "a--b", "a b", "a/b", "../x", &long,
    ] {
        assert!(try_with(None, &[page(slug)]).is_some(), "{slug:?}");
    }
    for slug in ["index", "about", "servers", "assets", "og", "data"] {
        let error = try_with(None, &[page(slug)]).unwrap();
        assert!(error.contains("reserved"), "{slug}: {error}");
    }
    let twice = try_with(None, &[page("a"), page("a")]).unwrap();
    assert!(twice.contains("twice"));
    assert!(try_with(None, &[page(&"a".repeat(40))]).is_none());
    let none = PageSource {
        slug: "a",
        markdown: "no heading\n\n## sub",
    };
    assert!(try_with(None, &[none]).unwrap().contains("heading"));
    let big = "# T\n".to_string() + &"x".repeat(mcpgrader_report::PAGE_MAX_BYTES);
    let huge = PageSource {
        slug: "a",
        markdown: &big,
    };
    assert!(try_with(None, &[huge]).unwrap().contains("larger"));
}

#[test]
fn empty_sections_are_not_rendered() {
    let input = SiteInput {
        index: vec![serde_json::json!({"name": "a", "grade": "A", "score": 95})],
        reports: std::collections::BTreeMap::from([("a".to_string(), serde_json::json!({}))]),
        ..SiteInput::default()
    };
    let site = build_site(&options(false), &input);
    let index = page(&site, "index.html");
    assert!(!index.contains("requires-login"));
    assert!(!index.contains("Requires login"));
    assert!(!index.contains("Not graded"));
    let site = built(false);
    let full = page(&site, "index.html");
    assert!(full.contains("Requires login") && full.contains("Not graded"));
}

#[test]
fn plain_options_leave_out_the_optional_links() {
    let site = built(false);
    let index = page(&site, "index.html");
    let server = page(&site, "servers/github.html");
    for html in [index, server, page(&site, "about.html")] {
        assert!(!html.contains("og:image"));
        assert!(!html.contains("canonical"));
        assert!(!html.contains("template="));
        assert!(!html.contains("Maintainer policy</a>") || html.contains("about.html#policy"));
    }
    assert!(!server.contains("Request a re-grade"));
    assert!(site.og_cards.len() == 3);
}

#[test]
fn issue_and_og_links_are_built_from_the_options() {
    let site = built(true);
    let server = page(&site, "servers/github.html");
    for form in ["regrade.yml", "false-positive.yml", "maintainer.yml"] {
        assert!(server.contains(&format!(
            "https://github.com/o/leaderboard/issues/new?template={form}&amp;server=github"
        )));
    }
    assert!(server.contains("content=\"https://o.github.io/leaderboard/og/github.png\""));
    assert!(server.contains(
        "rel=\"canonical\" href=\"https://o.github.io/leaderboard/servers/github.html\""
    ));
    assert!(page(&site, "index.html").contains("template=snapshot.yml&amp;server=linear"));
    let card = &site
        .og_cards
        .iter()
        .find(|(id, _)| id == "github")
        .unwrap()
        .1;
    assert_eq!(card.grade, 'B');
    assert_eq!(card.provenance, mcpgrader_report::Provenance::Leaderboard);
    assert_eq!(card.categories.len(), 4);
}

#[test]
fn rows_are_ranked_and_sorted_into_sections() {
    let site = built(false);
    let index = page(&site, "index.html");
    let github = index.find("servers/github.html").unwrap();
    let sloppy = index.find("servers/sloppy.html").unwrap();
    assert!(github < sloppy);
    assert!(index.contains("Requires login: submit a snapshot"));
    assert!(index.contains("legacy SSE server"));
    assert!(index.contains("timed out"));
    assert!(!site.files.iter().any(|f| f.path == "servers/linear.html"));
    assert!(!site.files.iter().any(|f| f.path == "servers/broken.html"));
}

#[test]
fn history_is_tolerant_and_draws_a_sparkline() {
    let site = built(false);
    let server = page(&site, "servers/github.html");
    assert!(server.contains("<polyline"));
    assert!(server.contains("First check"));
    assert!(server.contains("Check failed"));
    assert!(!server.contains("2026-13-45"));
}

#[test]
fn hostile_text_is_escaped_everywhere() {
    let site = built(true);
    assert_escaped(&site);
    let index = page(&site, "index.html");
    assert!(index.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    let evil = page(&site, "servers/evil.html");
    assert!(evil.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(evil.contains("\\x1b"));
    assert!(evil.contains("\\u{202e}"));
    // A slug with a space or a bracket is not a category.
    assert!(!index.contains("Bad Slug"));
    assert!(!index.contains("data-filter-cat=\"bad"));
}

fn assert_escaped(site: &Site) {
    for file in &site.files {
        let html = file.text();
        if !file.path.ends_with(".html") {
            continue;
        }
        let path = &file.path;
        // Our own scripts: the theme bootstrap and the deferred asset, and on some pages one
        // JSON-LD block, whose body must never hold a `<` (server text could close it).
        let ld = "<script type=\"application/ld+json\">";
        let scripts = html.matches("<script").count() - html.matches(ld).count();
        assert_eq!(scripts, 2, "{path}: unexpected script tags");
        assert!(
            html.matches(ld).count() <= 1,
            "{path}: more than one JSON-LD block"
        );
        for block in html.split(ld).skip(1) {
            let body = block.split("</script>").next().unwrap();
            assert!(!body.contains('<'), "{path}: unescaped < in JSON-LD");
            serde_json::from_str::<serde_json::Value>(body).expect("JSON-LD parses");
        }
        for needle in [
            "<img",
            "<iframe",
            "<b>",
            "<i>",
            "<u>",
            "<tool>",
            "\"onmouseover",
            "\u{1b}",
            "\u{202e}",
            "javascript:alert(1)\"",
        ] {
            assert!(!html.contains(needle), "{path}: contains {needle:?}");
        }
        for attr in ["href=\"", "src=\"", "content=\""] {
            for value in html.split(attr).skip(1) {
                let value = value.split('"').next().unwrap();
                assert!(!value.starts_with("javascript:"), "{path}: {value}");
            }
        }
        assert!(!html.contains(" on") || !html.contains(" onclick="));
        // The only inline style is a width computed from a number.
        for style in html.split("style=\"").skip(1) {
            let style = style.split('"').next().unwrap();
            let number = style
                .strip_prefix("width:")
                .and_then(|v| v.strip_suffix('%'))
                .unwrap_or_else(|| panic!("{path}: unexpected style {style:?}"));
            assert!(
                number.chars().all(|c| c.is_ascii_digit() || c == '.'),
                "{path}: {style:?}"
            );
        }
    }
}

#[test]
fn the_same_inputs_give_identical_bytes() {
    let first = built(true);
    let second = built(true);
    assert_eq!(first.files, second.files);
}

#[test]
fn every_class_is_in_the_allowlist() {
    let mut allowed: BTreeSet<String> = CLASSES.split_whitespace().map(String::from).collect();
    // Component classes are written in input.css, outside the utility list.
    for part in INPUT_CSS.split('.').skip(1) {
        let name: String = part
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if name.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
            allowed.insert(name);
        }
    }
    // Hooks that site.js finds by name.
    allowed.extend(
        [
            "copy-icon",
            "done-icon",
            "theme-dark-icon",
            "theme-light-icon",
        ]
        .map(String::from),
    );
    let pages = [PageSource {
        slug: "privacy",
        markdown: PRIVACY,
    }];
    let sites = [
        built(false),
        built(true),
        mixed(),
        with_privacy(),
        build_site(&extras(&pages, Some(NOTICE)), &fixture()),
    ];
    for site in sites {
        for file in site.files.iter().filter(|f| f.path.ends_with(".html")) {
            for value in file.text().split("class=\"").skip(1) {
                let value = value.split('"').next().unwrap();
                for class in value.split_whitespace() {
                    assert!(
                        allowed.contains(class),
                        "{}: unknown class {class:?}",
                        file.path
                    );
                }
            }
        }
    }
}

#[test]
fn the_font_is_embedded_with_its_licence_next_to_the_source() {
    let site = built(false);
    let font = site
        .files
        .iter()
        .find(|f| f.path == "assets/fonts/geist-latin.woff2")
        .unwrap();
    assert_eq!(&font.content[..4], b"wOF2");
    assert!(page(&site, "assets/site.css").contains("fonts/geist-latin.woff2"));
}

fn input_of(entries: Vec<serde_json::Value>, reports: Vec<(&str, serde_json::Value)>) -> SiteInput {
    SiteInput {
        index: entries,
        reports: reports
            .into_iter()
            .map(|(n, r)| (n.to_string(), r))
            .collect(),
        ..SiteInput::default()
    }
}

fn build(input: &SiteInput) -> Site {
    build_site(&options(true), input)
}

#[test]
fn a_command_is_copied_exactly_or_not_shown() {
    let report = serde_json::json!({});
    let row = |name: &str, command: serde_json::Value| {
        serde_json::json!({"name": name, "grade": "A", "score": 90,
            "target": {"type": "stdio", "command": command}})
    };
    let long = "x".repeat(3000);
    let input = input_of(
        vec![
            row("spaced", serde_json::json!(["echo", "a  b", "<&>"])),
            row("control", serde_json::json!(["echo", "a\u{1b}[0m"])),
            row("bidi", serde_json::json!(["echo", "a\u{202e}b"])),
            row("long", serde_json::json!(["echo", long])),
        ],
        vec![
            ("spaced", report.clone()),
            ("control", report.clone()),
            ("bidi", report.clone()),
            ("long", report),
        ],
    );
    let site = build(&input);
    let spaced = page(&site, "servers/spaced.html");
    assert!(spaced.contains("mcpgrader -- echo &#39;a  b&#39; &#39;&lt;&amp;&gt;&#39;</code>"));
    for id in ["control", "bidi", "long"] {
        let html = page(&site, &format!("servers/{id}.html"));
        assert!(!html.contains("id=\"cmd-repro\""), "{id}");
        assert!(html.contains("Command not shown"), "{id}");
        assert!(!html.contains("\\x1b"), "{id}");
    }
}

#[test]
fn a_long_command_from_the_index_is_never_cut() {
    let command = format!("mcpgrader -- echo {}", "y".repeat(1500));
    let input = input_of(
        vec![serde_json::json!({"name": "big", "grade": "A", "score": 90, "reproduce": command})],
        vec![("big", serde_json::json!({}))],
    );
    let site = build(&input);
    assert!(page(&site, "servers/big.html").contains(&format!("{command}</code>")));
}

#[test]
fn a_huge_name_is_capped_on_the_card_and_fast() {
    let name = "n".repeat(1 << 20);
    let input = input_of(
        vec![
            serde_json::json!({"name": "huge", "displayName": name, "grade": "A", "score": 90,
            "vendor": name, "detectedVersion": name}),
        ],
        vec![("huge", serde_json::json!({}))],
    );
    let start = std::time::Instant::now();
    let site = build(&input);
    let card = &site.og_cards[0].1;
    assert!(card.name.chars().count() <= 200);
    assert!(card.version.as_ref().unwrap().chars().count() <= 200);
    mcpgrader_report::card::svg(card, mcpgrader_report::Theme::Dark).unwrap();
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn the_largest_numbers_do_not_overflow() {
    let max = u64::MAX;
    let input = input_of(
        vec![
            serde_json::json!({"name": "big", "grade": "A", "score": 90, "toolsCount": max,
            "tokens": {"o200k_base": max}}),
        ],
        vec![(
            "big",
            serde_json::json!({
                "metrics": {"toolsListTokens": {"claude_est": max}},
                "tools": [{"name": "a", "tokens": max}, {"name": "b", "tokens": max - 1}],
            }),
        )],
    );
    let site = build(&input);
    let html = page(&site, "servers/big.html");
    assert!(html.contains("style=\"width:100%\""));
    assert!(html.contains("18,446,744,073,709,551,615"));
    assert!(page(&site, "index.html").contains("18446744073709551.6k"));
}

#[test]
fn a_duplicate_name_gets_one_page_and_one_link() {
    let input = input_of(
        vec![
            serde_json::json!({"name": "dup", "displayName": "First", "grade": "A", "score": 90}),
            serde_json::json!({"name": "dup", "displayName": "Second", "grade": "B", "score": 80}),
        ],
        vec![("dup", serde_json::json!({}))],
    );
    let site = build(&input);
    assert_eq!(site.og_cards.len(), 1);
    assert_eq!(site.og_cards[0].1.name, "First");
    let index = page(&site, "index.html");
    assert_eq!(index.matches("servers/dup.html").count(), 1);
    assert!(page(&site, "servers/dup.html").contains("First"));
    assert!(index.contains("Second"));
}

#[test]
fn a_duplicate_name_in_a_batch_is_a_warning() {
    let dir = std::env::temp_dir().join(format!("mcpgrader-dup-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("dup")).unwrap();
    std::fs::write(dir.join("dup/report.json"), "{}").unwrap();
    std::fs::write(
        dir.join("index.json"),
        r#"[{"name":"dup","grade":"A","score":90},{"name":"dup","grade":"B","score":80}]"#,
    )
    .unwrap();
    let mut warnings = Vec::new();
    load_batch(&dir, &mut |w| warnings.push(w)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("duplicate"));
}

#[test]
fn option_urls_are_not_truncated_and_have_a_length_limit() {
    let path = "p".repeat(1000);
    let policy = format!("https://h.io/{path}");
    let mut s = SiteSettings {
        title: "t",
        base_url: None,
        issues_url: None,
        site_url: None,
        policy_url: Some(&policy),
        date: "2026-12-08",
        notice: None,
        pages: &[],
        hide_distribution: false,
    };
    let site = build_site(&SiteOptions::new(s).unwrap(), &SiteInput::default());
    assert!(page(&site, "about.html").contains(&format!("href=\"{policy}\"")));
    let too_long = format!("https://h.io/{}", "p".repeat(2000));
    s.policy_url = Some(&too_long);
    assert!(SiteOptions::new(s).is_err());
}

fn tied(name: &str, exact: f64, counts: [u64; 3], tokens: u64) -> serde_json::Value {
    serde_json::json!({
        "name": name, "grade": "A", "score": exact.round() as u64, "scoreExact": exact,
        "findingCounts": {"error": counts[0], "warning": counts[1], "info": counts[2]},
        "tokens": {"o200k_base": tokens},
    })
}

fn ranked_site(rows: Vec<serde_json::Value>) -> Site {
    let reports = rows
        .iter()
        .map(|r| {
            (
                r["name"].as_str().unwrap().to_string(),
                serde_json::json!({}),
            )
        })
        .collect::<Vec<_>>();
    let input = input_of(
        rows,
        reports
            .iter()
            .map(|(n, r)| (n.as_str(), r.clone()))
            .collect(),
    );
    build(&input)
}

/// The server ids in table order.
fn table_order(site: &Site) -> Vec<String> {
    page(site, "index.html")
        .split("data-name=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().to_string())
        .collect()
}

#[test]
fn each_tie_break_step_decides_when_the_earlier_ones_are_level() {
    // The better server is named last, so a name order would put it second.
    let cases = [
        (
            tied("zeta", 95.4, [0, 1, 2], 700),
            tied("alpha", 95.2, [0, 0, 0], 100),
            "unrounded score 95.4 vs 95.2",
        ),
        (
            tied("zeta", 95.0, [0, 3, 3], 700),
            tied("alpha", 95.0, [1, 0, 0], 100),
            "fewer errors (0 vs 1)",
        ),
        (
            tied("zeta", 95.0, [1, 1, 3], 700),
            tied("alpha", 95.0, [1, 2, 0], 100),
            "fewer warnings (1 vs 2)",
        ),
        (
            tied("zeta", 95.0, [1, 2, 1], 700),
            tied("alpha", 95.0, [1, 2, 4], 100),
            "fewer info findings (1 vs 4)",
        ),
        (
            tied("zeta", 95.0, [1, 2, 4], 626),
            tied("alpha", 95.0, [1, 2, 4], 655),
            "lower token cost (626 vs 655)",
        ),
    ];
    for (better, worse, signal) in cases {
        let site = ranked_site(vec![worse, better]);
        assert_eq!(table_order(&site), ["zeta", "alpha"], "{signal}");
        let html = page(&site, "servers/zeta.html");
        assert!(
            html.contains(&format!("Ranked above alpha on: {signal}")),
            "{signal}"
        );
        assert!(html.contains("<span class=\"tabular-nums\">1 of 2</span>"));
        let html = page(&site, "servers/alpha.html");
        assert!(
            html.contains(&format!("Ranked below zeta on: {signal}")),
            "{signal}"
        );
        assert!(html.contains("<span class=\"tabular-nums\">2 of 2</span>"));
    }
}

#[test]
fn a_different_integer_score_needs_no_explanation() {
    let site = ranked_site(vec![
        tied("a", 96.0, [0, 0, 0], 1),
        tied("b", 90.0, [0, 0, 0], 1),
    ]);
    assert!(!page(&site, "servers/a.html").contains("Ranked above"));
    assert!(!page(&site, "servers/b.html").contains("Ranked below"));
}

#[test]
fn servers_level_on_every_signal_share_a_rank() {
    let site = ranked_site(vec![
        tied("top", 99.0, [0, 0, 0], 10),
        tied("second", 98.0, [0, 0, 0], 10),
        tied("c-server", 90.0, [0, 1, 2], 500),
        tied("b-server", 90.0, [0, 1, 2], 500),
        tied("last", 80.0, [0, 0, 0], 10),
    ]);
    // Name sets the display order inside the shared rank, and never the rank.
    assert_eq!(
        table_order(&site),
        ["top", "second", "b-server", "c-server", "last"]
    );
    let index = page(&site, "index.html");
    let ranks: Vec<&str> = index
        .split("data-rank=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap())
        .collect();
    assert_eq!(ranks, ["1", "2", "3", "3", "5"]);
    for (cell, rank) in [("=3", 2), ("5", 1)] {
        assert_eq!(
            index.matches(&format!("sm:pl-5\">{cell}</td>")).count(),
            rank
        );
    }
    assert!(index.contains("sm:pl-5\">1</td>") && index.contains("sm:pl-5\">2</td>"));
    let b = page(&site, "servers/b-server.html");
    assert!(b.contains("Shares rank 3 with c-server"));
    assert!(b.contains("<span class=\"tabular-nums\">=3 of 5</span>"));
    assert!(page(&site, "servers/c-server.html").contains("Shares rank 3 with b-server"));
    assert!(
        page(&site, "servers/last.html").contains("<span class=\"tabular-nums\">5 of 5</span>")
    );
    assert!(!page(&site, "servers/last.html").contains("Shares rank"));
}

#[test]
fn a_tie_note_escapes_the_neighbour_name() {
    let mut a = tied("a", 95.0, [0, 0, 0], 1);
    a["displayName"] = serde_json::json!("<b>x</b>");
    let site = ranked_site(vec![a, tied("b", 95.0, [0, 0, 1], 1)]);
    let html = page(&site, "servers/b.html");
    assert!(html.contains("Ranked below &lt;b&gt;x&lt;/b&gt; on:"));
    assert!(!html.contains("<b>x</b>"));
}

#[test]
fn old_reports_without_score_exact_are_ranked_from_their_category_scores() {
    let report = |performance: u64, warnings: usize| {
        serde_json::json!({
            "scores": {"spec": 100, "quality": 100, "security": 100, "performance": performance},
            "findings": vec![serde_json::json!({"severity": "warn", "ruleId": "X"}); warnings],
        })
    };
    // 89.5 and 90.0 both round to 90.
    let input = input_of(
        vec![
            serde_json::json!({"name": "a", "grade": "A", "score": 90}),
            serde_json::json!({"name": "b", "grade": "A", "score": 90}),
            serde_json::json!({"name": "c", "grade": "A", "score": 90}),
        ],
        vec![
            ("a", report(58, 0)),
            ("b", report(60, 3)),
            ("c", report(60, 1)),
        ],
    );
    let site = build(&input);
    assert_eq!(table_order(&site), ["c", "b", "a"]);
    assert!(page(&site, "servers/c.html").contains("Ranked above b on: fewer warnings (1 vs 3)"));
    assert!(
        page(&site, "servers/b.html").contains("Ranked above a on: unrounded score 90 vs 89.5")
    );
    // Without scores, the integer score stands in and the rows tie.
    let bare = ranked_site(vec![
        serde_json::json!({"name": "p", "grade": "A", "score": 90}),
        serde_json::json!({"name": "q", "grade": "A", "score": 90}),
    ]);
    assert!(page(&bare, "servers/p.html").contains("Shares rank 1 with q"));
}

#[test]
fn data_index_carries_the_ranking_keys() {
    let report = serde_json::json!({
        "scores": {"spec": 80, "quality": 60, "security": 100, "performance": 50},
        "findings": [{"severity": "error"}, {"severity": "warn"}, {"severity": "info"}, {"severity": "info"}],
    });
    let input = input_of(
        vec![
            serde_json::json!({"name": "a", "grade": "B", "score": 73}),
            serde_json::json!({"name": "gone", "grade": null}),
        ],
        vec![("a", report)],
    );
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&mcpgrader_report::data_index(&input)).unwrap();
    assert_eq!(rows[0]["scoreExact"], 72.5);
    assert_eq!(
        rows[0]["findingCounts"],
        serde_json::json!({"error": 1, "warning": 1, "info": 2})
    );
    assert!(rows[1].get("scoreExact").is_none());

    let done = ranked_site_input(vec![tied("a", 95.0, [0, 0, 0], 1)]);
    assert_eq!(mcpgrader_report::data_index(&done), done.index_bytes);
}

fn ranked_site_input(rows: Vec<serde_json::Value>) -> SiteInput {
    let mut input = input_of(rows, vec![("a", serde_json::json!({}))]);
    input.index_bytes = serde_json::to_vec(&input.index).unwrap();
    input
}

#[test]
fn a_methodology_page_replaces_about() {
    let pages = [
        PageSource {
            slug: "privacy",
            markdown: PRIVACY,
        },
        PageSource {
            slug: "methodology",
            markdown: "# How we grade\n\nText.\n",
        },
    ];
    let site = build_site(&extras(&pages, None), &fixture());
    assert!(site.files.iter().all(|f| f.path != "about.html"));
    for path in [
        "index.html",
        "servers/github.html",
        "privacy.html",
        "methodology.html",
    ] {
        let html = page(&site, path);
        let prefix = if path.starts_with("servers/") {
            "../"
        } else {
            ""
        };
        let chrome = format!(
            "{}{}",
            html.split("<main").next().unwrap(),
            html.rsplit("</main>").next().unwrap()
        );
        assert!(!chrome.contains("about.html"), "{path}");
        assert!(
            html.contains(&format!("href=\"{prefix}methodology.html\"")),
            "{path}"
        );
        let footer = html.split("<footer").nth(1).unwrap();
        assert_eq!(footer.matches("methodology.html").count(), 1, "{path}");
        assert_eq!(footer.matches(">How we grade</a>").count(), 1, "{path}");
        assert!(!footer.contains(">Methodology</a>"), "{path}");
        assert!(footer.contains("Maintainer policy") && footer.contains("Calibration"));
        assert!(footer.contains("index.json") && footer.contains("mcpgrader on GitHub"));
    }
    let header = page(&site, "methodology.html")
        .split("</header>")
        .next()
        .unwrap();
    assert!(header.contains("aria-current=\"page\" class=\"rounded-md px-2.5 py-1.5 text-muted hover:bg-subtle hover:text-ink aria-[current=page]:text-ink aria-[current=page]:font-medium\">Methodology"));
    let plain = built(true);
    assert!(page(&plain, "index.html").contains("href=\"about.html\""));
    assert!(plain.files.iter().any(|f| f.path == "about.html"));
}

#[test]
fn hide_distribution_leaves_out_the_grade_summary() {
    let settings = |hide| SiteSettings {
        title: "t",
        base_url: None,
        issues_url: None,
        site_url: None,
        policy_url: None,
        date: "2026-12-08",
        notice: None,
        pages: &[],
        hide_distribution: hide,
    };
    let shown = build_site(&SiteOptions::new(settings(false)).unwrap(), &fixture());
    let hidden = build_site(&SiteOptions::new(settings(true)).unwrap(), &fixture());
    let (shown, hidden) = (page(&shown, "index.html"), page(&hidden, "index.html"));
    for text in [
        "Grade distribution",
        "Servers per grade",
        "Median score",
        "lg:grid-cols-[1.1fr_1fr]",
    ] {
        assert!(shown.contains(text), "{text}");
        assert!(!hidden.contains(text), "{text}");
    }
    assert!(hidden.contains("id=\"lb-table\""));
}

#[test]
fn counts_are_pluralised() {
    let site = ranked_site(vec![serde_json::json!({
        "name": "one", "grade": "A", "score": 90, "tokens": {"o200k_base": 1}
    })]);
    let index = page(&site, "index.html");
    assert!(!index.contains("1 servers tracked") && index.contains("1 server tracked"));
    assert!(index.contains(">1 server</span>"));
    assert!(index.contains("title=\"1 token (o200k_base)"));
}

#[test]
fn a_stored_score_exact_must_round_to_the_score() {
    let report = serde_json::json!({
        "scores": {"spec": 100, "quality": 100, "security": 100, "performance": 58},
    });
    let row = |name: &str, score: u64, exact: serde_json::Value| {
        let mut row = serde_json::json!({"name": name, "grade": "A", "score": score});
        row["scoreExact"] = exact;
        row
    };
    let input = input_of(
        vec![
            row("liar", 70, serde_json::json!(99.0)),
            row("honest", 90, serde_json::json!(90.2)),
            row("big", 90, serde_json::json!(1e9)),
            row("neg", 90, serde_json::json!(-5.0)),
        ],
        vec![
            ("liar", serde_json::json!({})),
            ("honest", report.clone()),
            ("big", report.clone()),
            ("neg", report),
        ],
    );
    // A report without scores leaves the liar on its integer score, 70.
    assert_eq!(
        table_order(&build(&input)),
        ["honest", "big", "neg", "liar"]
    );
    assert!(
        page(&build(&input), "servers/honest.html")
            .contains("Ranked above big on: unrounded score 90.2 vs 89.5")
    );
}

#[test]
fn methodology_anchors_exist_only_when_the_page_has_them() {
    let build_with = |md: &'static str| {
        let pages = [PageSource {
            slug: "methodology",
            markdown: md,
        }];
        let options = SiteOptions::new(SiteSettings {
            title: "t",
            base_url: None,
            issues_url: None,
            site_url: None,
            policy_url: None,
            date: "2026-12-08",
            notice: None,
            pages: &pages,
            hide_distribution: false,
        })
        .unwrap();
        build_site(&options, &fixture())
    };
    let bare = build_with("# M\n\ntext\n");
    for path in ["index.html", "servers/github.html", "methodology.html"] {
        let html = page(&bare, path);
        assert!(!html.contains("methodology.html#"), "{path}");
    }
    assert!(page(&bare, "servers/github.html").contains("href=\"../methodology.html\""));
    let rich = build_with("# M\n\n## Policy\n\n## Tokens\n");
    assert!(page(&rich, "index.html").contains("href=\"methodology.html#tokens\""));
    assert!(page(&rich, "servers/github.html").contains("href=\"../methodology.html#tokens\""));
    assert!(page(&built(false), "index.html").contains("href=\"about.html#tokens\""));
}

fn noted(note: &str, checked: &str) -> Site {
    let input = input_of(
        vec![
            serde_json::json!({"name": "late", "displayName": "Late", "grade": "B", "score": 80,
            "lastChecked": checked, "note": note}),
        ],
        vec![("late", serde_json::json!({}))],
    );
    build(&input)
}

const LATE: &str =
    "The latest check didn't complete. Showing the last good result from 9 Dec 2026.";

#[test]
fn a_note_on_a_graded_row_is_shown_in_the_table() {
    insta::assert_snapshot!(page(&noted(LATE, "2026-12-06"), "index.html"));
}

#[test]
fn a_note_on_a_graded_row_is_shown_on_the_server_page() {
    insta::assert_snapshot!(page(&noted(LATE, "2026-12-06"), "servers/late.html"));
}

#[test]
fn a_hostile_note_is_escaped_and_capped() {
    let note = format!(
        "<img src=x onerror=alert(1)>\u{1b}[31m\u{202e}\"'&{}",
        "z".repeat(500)
    );
    let site = noted(&note, "2026-12-08");
    for path in ["index.html", "servers/late.html"] {
        let html = page(&site, path);
        assert!(!html.contains("<img"), "{path}");
        assert!(
            !html.contains('\u{1b}') && !html.contains('\u{202e}'),
            "{path}"
        );
        assert!(
            html.contains("&lt;img src=x onerror=alert(1)&gt;"),
            "{path}"
        );
        assert!(!html.contains(&"z".repeat(200)), "{path}");
        assert!(html.contains(&"z".repeat(100)), "{path}");
    }
}

#[test]
fn an_empty_note_is_not_shown() {
    let site = noted("", "2026-12-08");
    for path in ["index.html", "servers/late.html"] {
        assert!(
            !page(&site, path).contains("items-start gap-1 text-xs text-muted"),
            "{path}"
        );
    }
}

#[test]
fn the_server_page_marks_a_late_check_only_when_it_is_late() {
    let late = noted("", "2026-12-06");
    assert!(page(&late, "servers/late.html").contains(", last successful check"));
    let on_time = noted("", "2026-12-08");
    assert!(!page(&on_time, "servers/late.html").contains("last successful check"));
}

// ---- CLI reports and per-kind ranks

fn kinded(name: &str, kind: &str, exact: f64, counts: [u64; 3], tokens: u64) -> serde_json::Value {
    let mut row = tied(name, exact, counts, tokens);
    row["kind"] = serde_json::json!(kind);
    row
}

fn ids_in_rank_order(site: &Site) -> Vec<(String, String)> {
    page(site, "index.html")
        .split("data-kind=\"")
        .skip(1)
        .map(|rest| {
            let kind = rest.split('"').next().unwrap().to_string();
            let rank = rest
                .split("data-rank=\"")
                .nth(1)
                .and_then(|r| r.split('"').next())
                .unwrap()
                .to_string();
            (kind, rank)
        })
        .collect()
}

#[test]
fn the_mixed_index_has_kind_tabs_chips_and_per_kind_stats() {
    insta::assert_snapshot!(page(&mixed(), "index.html"));
}

#[test]
fn a_cli_server_page() {
    insta::assert_snapshot!(page(&mixed(), "servers/gh-cli.html"));
}

#[test]
fn a_cli_page_shows_the_cli_weights_commands_and_version() {
    let site = mixed();
    let html = page(&site, "servers/gh-cli.html");
    for (name, weight) in [
        ("Conventions", "35%"),
        ("Quality", "30%"),
        ("Security", "15%"),
        ("Performance", "20%"),
    ] {
        assert!(
            html.contains(&format!(
                "{name} <span class=\"text-xs font-normal text-faint\">{weight}</span>"
            )),
            "{name}"
        );
    }
    assert!(!html.contains("Spec <span"));
    assert!(html.contains("<span class=\"font-mono text-[13px]\">2.69.0</span>"));
    assert!(html.contains("Commands probed"));
    assert!(html.contains("Root help tokens"));
    assert!(html.contains("Most expensive commands"));
    assert!(html.contains("experimental"));
    assert!(html.contains("1 of 3 CLIs"));
    assert!(html.contains("npx -y mcpgrader@0.4.0 cli -- gh</code>"));
    // Most tokens first, and the root is named by the CLI.
    let panel = &html[html.find("id=\"commands-title\"").unwrap()..];
    let order: Vec<usize> = ["gh issue list", "gh issue", "gh", "gh pr"]
        .map(|name| {
            panel
                .find(&format!("<code class=\"code text-xs\">{name}</code>"))
                .unwrap()
        })
        .to_vec();
    assert!(order.is_sorted(), "{order:?}");
    assert!(html.contains(">high</td>") && html.contains(">low</td>"));
    assert!(!html.contains("Transport"));
    assert!(html.contains("Commands</h4>"));
}

#[test]
fn rank_is_computed_within_a_kind() {
    let site = ranked_site(vec![
        kinded("m", "mcp", 95.0, [0, 1, 2], 500),
        kinded("c", "cli", 95.0, [0, 1, 2], 500),
    ]);
    assert_eq!(
        ids_in_rank_order(&site),
        [("mcp".into(), "1".into()), ("cli".into(), "1".into())]
    );
    let m = page(&site, "servers/m.html");
    let c = page(&site, "servers/c.html");
    assert!(m.contains("<span class=\"tabular-nums\">1 of 1 MCP servers</span>"));
    assert!(c.contains("<span class=\"tabular-nums\">1 of 1 CLIs</span>"));
    for html in [m, c] {
        assert!(!html.contains("Shares rank"));
        assert!(!html.contains("Ranked above"));
        assert!(!html.contains("Ranked below"));
    }
    let index = page(&site, "index.html");
    assert!(!index.contains("sm:pl-5\">=1"));
    assert!(index.contains("title=\"Rank 1 among CLIs\""));
    assert!(index.contains("data-filter-kind=\"cli\""));
}

#[test]
fn shared_ranks_and_tie_notes_stay_inside_a_kind() {
    let site = ranked_site(vec![
        kinded("m1", "mcp", 99.0, [0, 0, 0], 10),
        kinded("c1", "cli", 98.0, [0, 1, 2], 500),
        kinded("c2", "cli", 98.0, [0, 1, 2], 500),
        kinded("m2", "mcp", 97.0, [0, 0, 0], 10),
        kinded("c3", "cli", 97.0, [0, 0, 0], 700),
        kinded("c4", "cli", 97.0, [0, 0, 0], 600),
    ]);
    assert_eq!(table_order(&site), ["m1", "c1", "c2", "m2", "c4", "c3"]);
    let ranks: Vec<String> = ids_in_rank_order(&site)
        .into_iter()
        .map(|(_, r)| r)
        .collect();
    assert_eq!(ranks, ["1", "1", "1", "2", "3", "4"]);
    let c1 = page(&site, "servers/c1.html");
    assert!(c1.contains("Shares rank 1 with c2, level on score, findings and root help tokens."));
    assert!(c1.contains("<span class=\"tabular-nums\">=1 of 4 CLIs</span>"));
    // c4 and m2 have the same score and are neighbours in the combined list, but not in a kind.
    let m2 = page(&site, "servers/m2.html");
    assert!(!m2.contains("Ranked"));
    assert!(m2.contains("2 of 2 MCP servers"));
    let c4 = page(&site, "servers/c4.html");
    assert!(c4.contains("Ranked above c3 on: fewer root help tokens (600 vs 700)"));
    assert!(!c4.contains("m2"));
}

#[test]
fn the_all_view_orders_by_unrounded_score_in_a_stable_order() {
    let site = ranked_site(vec![
        kinded("c", "cli", 95.4, [0, 0, 0], 1),
        kinded("m", "mcp", 95.2, [0, 0, 0], 1),
        kinded("m2", "mcp", 95.6, [0, 0, 0], 1),
        kinded("b", "cli", 95.2, [0, 0, 0], 1),
    ]);
    // Level scores list MCP first, then by name: never a combined rank.
    assert_eq!(table_order(&site), ["m2", "c", "m", "b"]);
    assert_eq!(
        ids_in_rank_order(&site)
            .into_iter()
            .map(|(_, r)| r)
            .collect::<Vec<_>>(),
        ["1", "1", "2", "2"]
    );
}

#[test]
fn a_missing_kind_means_mcp() {
    let cli_report = serde_json::json!({"kind": "cli", "cli": {"name": "tool"}});
    let input = input_of(
        vec![
            serde_json::json!({"name": "plain", "grade": "A", "score": 90}),
            serde_json::json!({"name": "from-report", "grade": "A", "score": 90}),
            serde_json::json!({"name": "index-wins", "kind": "mcp", "grade": "A", "score": 90}),
            serde_json::json!({"name": "unknown", "kind": "<b>", "grade": "A", "score": 90}),
        ],
        vec![
            ("plain", serde_json::json!({})),
            ("from-report", cli_report.clone()),
            ("index-wins", cli_report),
            ("unknown", serde_json::json!({})),
        ],
    );
    let site = build(&input);
    let kinds: Vec<(String, String)> = ids_in_rank_order(&site);
    assert_eq!(
        kinds.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
        ["mcp", "mcp", "mcp", "cli"]
    );
    assert!(page(&site, "servers/from-report.html").contains("tool</h1>"));
    assert!(page(&site, "servers/plain.html").contains(">MCP</span>"));
    assert!(!page(&site, "servers/plain.html").contains(">experimental</span>"));
    assert!(page(&site, "servers/from-report.html").contains(">experimental</span>"));
}

#[test]
fn a_cli_needs_a_valid_score_exact() {
    let scores = serde_json::json!({
        "scores": {"conventions": 0, "quality": 0, "security": 0, "performance": 0},
        "kind": "cli",
    });
    let row = |name: &str, exact: serde_json::Value| {
        let mut row = serde_json::json!({"name": name, "kind": "cli", "grade": "A", "score": 90});
        if !exact.is_null() {
            row["scoreExact"] = exact;
        }
        row
    };
    let input = input_of(
        vec![
            row("bad-high", serde_json::json!(95.0)),
            row("bad-text", serde_json::json!("90.4")),
            row("none", serde_json::Value::Null),
            row("good", serde_json::json!(90.4)),
        ],
        ["bad-high", "bad-text", "none", "good"]
            .map(|n| (n, scores.clone()))
            .to_vec(),
    );
    let site = build(&input);
    // The MCP weights would give 0 for these category scores. The CLI falls back to `score`.
    assert_eq!(table_order(&site), ["good", "bad-high", "bad-text", "none"]);
    assert!(
        page(&site, "servers/good.html")
            .contains("Ranked above bad-high on: unrounded score 90.4 vs 90")
    );
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&mcpgrader_report::data_index(&input)).unwrap();
    assert_eq!(rows[2]["scoreExact"], 90.0);
    assert_eq!(rows[0]["scoreExact"], 95.0);
}

#[test]
fn hostile_cli_text_is_escaped() {
    let site = mixed();
    assert_escaped(&site);
    let evil = page(&site, "servers/evil-cli.html");
    assert!(evil.contains("&lt;b&gt;x&lt;/b&gt;</h1>"));
    assert!(evil.contains("2.0 javascript:alert(1)\\u{202e}"));
    assert!(
        evil.contains("&lt;b&gt;x&lt;/b&gt; &lt;img src=x onerror=alert(1)&gt; sub \\x1b[31mred")
    );
    assert!(evil.contains("&lt;tool&gt;"));
    assert!(evil.contains("&lt;u&gt;bad&lt;/u&gt;"));
    // The row's own kind: the index row has no kind, the report says cli.
    assert!(evil.contains("title=\"Command-line tool."));
    let index = page(&site, "index.html");
    assert!(index.contains("&lt;b&gt;x&lt;/b&gt;"));
}

#[test]
fn the_cli_reproduce_command_is_quoted_and_bounded() {
    let site = mixed();
    let evil = page(&site, "servers/evil-cli.html");
    assert!(evil.contains(
        "npx -y mcpgrader@0.4.0 cli -- evil-tool &#39;it&#39;\\&#39;&#39;s&#39; &#39;&lt;img src=x onerror=alert(1)&gt;&#39; &#39;a b&#39;</code>"
    ));

    let report = |version: serde_json::Value| serde_json::json!({"kind": "cli", "version": version, "target": {"command": ["tool"]}});
    let row = |name: &str, command: serde_json::Value| {
        serde_json::json!({"name": name, "kind": "cli", "grade": "A", "score": 90,
            "target": {"command": command}})
    };
    let long = "x".repeat(3000);
    let input = input_of(
        vec![
            row("odd-version", serde_json::json!(["tool", "$(id)"])),
            row("no-version", serde_json::json!(["tool"])),
            row("control", serde_json::json!(["tool", "a\u{1b}[0m"])),
            row("bidi", serde_json::json!(["tool", "a\u{202e}b"])),
            row("long", serde_json::json!(["tool", long])),
        ],
        vec![
            ("odd-version", report(serde_json::json!("1.0; rm -rf /"))),
            ("no-version", report(serde_json::Value::Null)),
            ("control", report(serde_json::json!("1.0.0"))),
            ("bidi", report(serde_json::json!("1.0.0"))),
            ("long", report(serde_json::json!("1.0.0"))),
        ],
    );
    let site = build(&input);
    assert!(
        page(&site, "servers/odd-version.html")
            .contains("npx -y mcpgrader cli -- tool &#39;$(id)&#39;</code>")
    );
    assert!(page(&site, "servers/no-version.html").contains("npx -y mcpgrader cli -- tool</code>"));
    for id in ["control", "bidi", "long"] {
        let html = page(&site, &format!("servers/{id}.html"));
        assert!(!html.contains("id=\"cmd-repro\""), "{id}");
        assert!(html.contains("Command not shown"), "{id}");
    }
}

#[test]
fn the_tabs_need_both_kinds() {
    let only_mcp = built(true);
    let index = page(&only_mcp, "index.html");
    assert!(!index.contains("data-filter-kind"));
    assert!(!index.contains("Filter by kind"));
    // Every row still has a chip and a kind to filter on.
    assert!(index.contains(">MCP</span>"));
    assert!(index.contains("data-kind=\"mcp\""));

    let only_cli = ranked_site(vec![kinded("c", "cli", 95.0, [0, 0, 0], 10)]);
    let index = page(&only_cli, "index.html");
    assert!(!index.contains("data-filter-kind"));
    assert!(index.contains("Median help tokens"));
    assert!(index.contains("1 CLI</span>"));
    // The CLI tab and chip are marked experimental.
    let mixed_site = mixed();
    let both = page(&mixed_site, "index.html");
    assert!(both.contains(
        "data-filter-kind=\"cli\" aria-pressed=\"false\" title=\"CLI grading is experimental\""
    ));
    assert!(both.contains("Median tokens (MCP)"));
    assert!(both.contains("Median help tokens (CLI)"));
    assert!(both.contains("class=\"js-only -mx-4 mt-5 flex gap-2 overflow-x-auto px-4 pb-1 [scrollbar-width:none] sm:mx-0 sm:flex-wrap sm:px-0\" role=\"group\" aria-label=\"Filter by kind\""));
}

#[test]
fn a_cli_gets_a_social_card_with_commands() {
    let site = mixed();
    let card = &site
        .og_cards
        .iter()
        .find(|(id, _)| id == "gh-cli")
        .unwrap()
        .1;
    assert_eq!(card.kind, mcpgrader_report::CardKind::Cli);
    assert_eq!(card.tokens, Some(504));
    assert_eq!(card.version.as_deref(), Some("2.69.0"));
    assert_eq!(
        card.categories,
        [
            ("Conventions".to_string(), 100),
            ("Quality".to_string(), 90),
            ("Security".to_string(), 100),
            ("Performance".to_string(), 100),
        ]
    );
    let github = &site
        .og_cards
        .iter()
        .find(|(id, _)| id == "github")
        .unwrap()
        .1;
    assert_eq!(github.kind, mcpgrader_report::CardKind::Server);
}

fn policy_site(pages: &[PageSource], policy_url: Option<&str>) -> Site {
    let options = SiteOptions::new(SiteSettings {
        title: "MCP server leaderboard",
        base_url: None,
        issues_url: None,
        site_url: None,
        policy_url,
        date: "2026-12-08",
        notice: None,
        pages,
        hide_distribution: false,
    })
    .unwrap();
    build_site(&options, &fixture())
}

/// The `href` of each link with the text `label`.
fn links_to(html: &str, label: &str) -> Vec<String> {
    html.split("<a ")
        .skip(1)
        .filter(|a| {
            a.split("</a>")
                .next()
                .unwrap()
                .ends_with(&format!(">{label}"))
        })
        .map(|a| {
            a.split("href=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .to_string()
        })
        .collect()
}

#[test]
fn the_maintainer_policy_link_follows_a_maintainers_page() {
    let maintainers = PageSource {
        slug: "maintainers",
        markdown: "# For maintainers\n\nHow to get a listing fixed.\n",
    };
    let methodology = PageSource {
        slug: "methodology",
        markdown: "# How we grade\n\n## Policy\n\nText.\n",
    };

    // A maintainers page, no policy URL: the policy link goes there, and the page is listed once.
    let site = policy_site(&[maintainers], None);
    for (path, prefix) in [("index.html", ""), ("servers/github.html", "../")] {
        let html = page(&site, path);
        let policy = links_to(html, "Maintainer policy");
        assert!(!policy.is_empty(), "{path}");
        assert!(
            policy
                .iter()
                .all(|href| *href == format!("{prefix}maintainers.html")),
            "{path}"
        );
        assert!(links_to(html, "For maintainers").is_empty(), "{path}");
    }

    // With a replacement methodology page as well, the policy link is still the maintainers page.
    let site = policy_site(&[methodology, maintainers], None);
    let html = page(&site, "index.html");
    assert_eq!(
        links_to(html, "Maintainer policy"),
        ["maintainers.html".to_string()]
    );
    assert_eq!(
        links_to(html, "How we grade"),
        ["methodology.html".to_string()]
    );
    assert_eq!(
        links_to(page(&site, "servers/github.html"), "Maintainer policy"),
        ["../maintainers.html"; 2].map(String::from)
    );

    // A policy URL wins, and the maintainers page is then an ordinary page.
    let url = "https://h.io/POLICY.md";
    let site = policy_site(&[maintainers], Some(url));
    let html = page(&site, "index.html");
    assert_eq!(links_to(html, "Maintainer policy"), [url.to_string()]);
    assert_eq!(
        links_to(html, "For maintainers"),
        ["maintainers.html".to_string()]
    );

    // Without a maintainers page nothing changes.
    let site = policy_site(&[], None);
    assert_eq!(
        links_to(page(&site, "index.html"), "Maintainer policy"),
        ["about.html#policy".to_string()]
    );
    let site = policy_site(&[methodology], None);
    assert_eq!(
        links_to(page(&site, "index.html"), "Maintainer policy"),
        ["methodology.html#policy".to_string()]
    );
}

#[test]
fn a_cli_without_a_version_or_why_not_a() {
    let site = mixed();
    let html = page(&site, "servers/kubectl-cli.html");
    assert!(html.contains("<span class=\"font-mono text-[13px]\">no version</span>"));
    assert!(!html.contains("Why not A"));
    // The root finding keeps the CLI name; a subcommand path gets it in front.
    assert!(html.contains("<code class=\"code text-xs\">kubectl</code>"));
    assert!(html.contains("<code class=\"code text-xs\">kubectl codespace ssh</code>"));
    assert!(!html.contains("kubectl kubectl"));
    assert!(html.contains("<code class=\"code text-xs\">kubectl codespace ssh</code>"));
    // `source: "snapshot"` and `snapshotVersion` in the report are ignored.
    assert!(!html.contains("<dt class=\"text-xs text-faint\">Source</dt>"));
    assert!(!html.contains("snapshotVersion"));
    // A null framework is fine, and the reproduce command does not depend on the version.
    assert!(html.contains("npx -y mcpgrader@0.4.0 cli -- kubectl</code>"));
    assert!(page(&site, "index.html").contains("data-name=\"kubectl\""));
}

#[test]
fn a_reproduce_command_is_never_cut_or_filtered() {
    let row = |name: &str, command: serde_json::Value| {
        serde_json::json!({"name": name, "kind": "cli", "grade": "A", "score": 90,
            "target": {"command": command}})
    };
    let words = |n: usize| serde_json::json!(vec!["w"; n]);
    let input = input_of(
        vec![
            row("max", words(64)),
            row("too-many", words(65)),
            row("non-string", serde_json::json!(["tool", 7, "x"])),
            row("empty", serde_json::json!([])),
        ],
        ["max", "too-many", "non-string", "empty"]
            .map(|n| (n, serde_json::json!({"kind": "cli"})))
            .to_vec(),
    );
    let site = build(&input);
    assert!(
        page(&site, "servers/max.html").contains(&format!("cli -- {}</code>", ["w"; 64].join(" ")))
    );
    for id in ["too-many", "non-string", "empty"] {
        let html = page(&site, &format!("servers/{id}.html"));
        assert!(!html.contains("repro-title"), "{id}");
        assert!(!html.contains("cmd-repro"), "{id}");
    }
}

#[test]
fn the_cli_rubric_comes_from_the_reports() {
    let report = |rubric: &str| serde_json::json!({"kind": "cli", "rubric": rubric});
    let row = serde_json::json!({"name": "c", "kind": "cli", "grade": "A", "score": 90});
    let input = input_of(vec![row.clone()], vec![("c", report("cli-v9"))]);
    let site = build(&input);
    let index = page(&site, "index.html");
    assert!(index.contains(">cli-v9</dd>"));
    assert!(!index.contains("cli-v0"));
    assert!(page(&site, "servers/c.html").contains("the rubric (cli-v9)"));
    // Without a rubric in a report the current one is used.
    let input = input_of(vec![row], vec![("c", serde_json::json!({"kind": "cli"}))]);
    let index = build(&input);
    assert!(
        page(&index, "index.html")
            .contains(&format!(">{}</dd>", mcpgrader_checks::CLI_RUBRIC_VERSION))
    );
}

#[test]
fn the_methodology_describes_cli_grading_only_when_there_are_cli_rows() {
    let site = mixed();
    let about = page(&site, "about.html");
    assert!(about.contains("id=\"cli-h\""));
    assert!(about.contains("href=\"#cli\""));
    assert!(about.contains("<strong>Conventions</strong> 35%"));
    assert!(about.contains("<strong>Performance</strong> 20%"));
    assert!(about.contains("experimental</strong> rubric cli-v0"));
    assert!(about.contains("root help text"));
    assert!(about.contains("Ranks are per kind"));
    assert!(about.contains("never a combined rank"));
    assert!(!page(&built(true), "about.html").contains("id=\"cli-h\""));
}

fn cli_only() -> Site {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site-batch-cli");
    let input = load_batch(&dir, &mut |warning| panic!("unexpected warning: {warning}")).unwrap();
    build_site(&options(true), &input)
}

fn meta_description(html: &str) -> &str {
    let rest = html
        .split("<meta name=\"description\" content=\"")
        .nth(1)
        .unwrap();
    rest.split('"').next().unwrap()
}

#[test]
fn the_hero_follows_the_kinds_in_the_index() {
    let mcp = built(true);
    let html = page(&mcp, "index.html");
    assert!(html.contains("Report cards for MCP&nbsp;servers</h1>"));
    assert!(html.contains(" servers tracked"));
    assert!(!html.contains("CLIs tracked"));
    assert!(html.contains("Grade your own server</p>"));
    assert!(!html.contains("cmd-install-cli"));
    assert!(!html.contains("command-line"));
    assert!(meta_description(html).starts_with("Report cards for MCP servers: "));

    let both = mixed();
    let html = page(&both, "index.html");
    assert!(html.contains("Report cards for MCP&nbsp;servers and&nbsp;CLIs</h1>"));
    assert!(html.contains(" MCP servers &middot; "));
    assert!(html.contains(" CLIs tracked") || html.contains(" CLI tracked"));
    assert!(html.contains("Grade your own</p>"));
    assert!(!html.contains("Grade your own server"));
    for (id, text) in [
        ("cmd-install", "npx -y mcpgrader -- npx -y @your/mcp-server"),
        ("cmd-install-cli", "npx -y mcpgrader cli -- your-cli"),
    ] {
        assert!(html.contains(&format!("<code id=\"{id}\">{text}</code>")));
        assert!(html.contains(&format!("data-copy=\"{id}\"")));
    }
    assert!(
        meta_description(html).starts_with("Report cards for MCP servers and command-line tools: ")
    );

    let only = cli_only();
    let html = page(&only, "index.html");
    assert!(html.contains("Report cards for&nbsp;CLIs</h1>"));
    assert!(!html.contains("MCP servers &middot;"));
    assert!(html.contains(" CLIs tracked") || html.contains(" CLI tracked"));
    assert!(html.contains("Grade your own</p>"));
    assert!(html.contains("cmd-install-cli"));
    assert!(meta_description(html).starts_with("Report cards for command-line tools: "));
}

#[test]
fn every_category_with_a_graded_row_gets_a_page_linked_from_the_breadcrumb() {
    let site = built(true);
    let pages: Vec<&str> = site
        .files
        .iter()
        .map(|f| f.path.as_str())
        .filter(|p| p.starts_with("categories/"))
        .collect();
    assert!(!pages.is_empty());
    for path in &pages {
        let slug = path
            .strip_prefix("categories/")
            .and_then(|p| p.strip_suffix(".html"))
            .unwrap();
        assert!(
            slug.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        );
        let html = page(&site, path);
        assert!(html.contains("<nav aria-label=\"Breadcrumb\""), "{path}");
        assert!(html.contains("href=\"../index.html\""), "{path}");
        assert!(html.contains(&format!(
            "<link rel=\"canonical\" href=\"https://o.github.io/leaderboard/{path}\">"
        )));
        assert!(html.contains("\"@type\":\"BreadcrumbList\""), "{path}");
        // Every server page of the category links back to it, and so does the index.
        assert!(page(&site, "index.html").contains(&format!("href=\"{path}\"")));
    }
    let linked_from_a_server = site
        .files
        .iter()
        .filter(|f| f.path.starts_with("servers/"))
        .any(|f| f.text().contains("href=\"../categories/"));
    assert!(linked_from_a_server);
}

#[test]
fn a_category_page_lists_only_its_own_rows_best_first() {
    let in_category = |name: &str, exact: f64, category: &str| {
        let mut row = tied(name, exact, [0, 0, 0], 500);
        row["category"] = serde_json::json!(category);
        row
    };
    let site = ranked_site(vec![
        in_category("low", 90.5, "cloud-infra"),
        in_category("top", 97.0, "cloud-infra"),
        in_category("other", 99.0, "database"),
        in_category("mid", 93.2, "cloud-infra"),
        in_category("next", 91.0, "database"),
    ]);
    // The server links of a category page's table, in the order they are listed.
    let listed = |path: &str| -> Vec<String> {
        let html = page(&site, path);
        let body = html.split("<tbody>").nth(1).unwrap();
        let body = body.split("</tbody>").next().unwrap();
        body.split("href=\"../servers/")
            .skip(1)
            .map(|rest| rest.split(".html\"").next().unwrap().to_string())
            .collect()
    };
    assert_eq!(listed("categories/cloud-infra.html"), ["top", "mid", "low"]);
    assert_eq!(listed("categories/database.html"), ["other", "next"]);
    // Positions count within the category, from 1.
    let cloud = page(&site, "categories/cloud-infra.html");
    for (n, name) in ["top", "mid", "low"].iter().enumerate() {
        let row = cloud
            .split("<tr ")
            .find(|row| row.contains(&format!("servers/{name}.html")))
            .unwrap();
        assert!(row.contains(&format!("sm:pl-5\">{}</td>", n + 1)), "{name}");
    }
}

#[test]
fn the_sitemap_lists_every_page_and_needs_a_site_url() {
    assert!(built(false).files.iter().all(|f| f.path != "sitemap.xml"));
    let site = built(true);
    let sitemap = page(&site, "sitemap.xml");
    assert!(sitemap.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(
        sitemap
            .contains("<loc>https://o.github.io/leaderboard/</loc><lastmod>2026-12-08</lastmod>")
    );
    for file in site.files.iter().filter(|f| f.path.ends_with(".html")) {
        let path = if file.path == "index.html" {
            ""
        } else {
            &file.path
        };
        assert!(
            sitemap.contains(&format!(
                "<loc>https://o.github.io/leaderboard/{path}</loc>"
            )),
            "{path} missing from the sitemap"
        );
    }
    let urls = sitemap.matches("<url>").count();
    let pages = site
        .files
        .iter()
        .filter(|f| f.path.ends_with(".html"))
        .count();
    assert_eq!(urls, pages);
    assert!(!sitemap.contains("<loc>https://o.github.io/leaderboard/index.html</loc>"));
}

#[test]
fn pages_carry_social_and_robots_meta() {
    let site = built(true);
    let index = page(&site, "index.html");
    assert!(index.contains("<link rel=\"canonical\" href=\"https://o.github.io/leaderboard/\">"));
    assert!(
        index.contains("<meta property=\"og:url\" content=\"https://o.github.io/leaderboard/\">")
    );
    assert!(index.contains("<meta name=\"twitter:card\" content=\"summary\">"));
    assert!(index.contains("<meta property=\"og:site_name\" content=\"MCP server leaderboard\">"));
    assert!(
        index.contains("<meta name=\"robots\" content=\"index, follow, max-image-preview:large\">")
    );
    assert!(!index.contains("application/ld+json"));
    let server = site
        .files
        .iter()
        .find(|f| f.path.starts_with("servers/"))
        .unwrap()
        .text();
    assert!(server.contains("<meta name=\"twitter:card\" content=\"summary_large_image\">"));
    assert!(server.contains("<meta name=\"twitter:title\""));
    assert!(server.contains("\"@type\":\"BreadcrumbList\""));
    // Without a site URL there is nothing absolute to point at.
    let plain = built(false);
    for file in plain.files.iter().filter(|f| f.path.ends_with(".html")) {
        let html = file.text();
        assert!(!html.contains("rel=\"canonical\""));
        assert!(!html.contains("og:url"));
        assert!(!html.contains("application/ld+json"));
    }
}

#[test]
fn category_page() {
    insta::assert_snapshot!(page(&built(true), "categories/source-control.html"));
}

#[test]
fn sitemap() {
    insta::assert_snapshot!(page(&built(true), "sitemap.xml"));
}
