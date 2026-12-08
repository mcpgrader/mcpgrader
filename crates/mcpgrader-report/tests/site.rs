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
    assert_eq!(card.site_label, "o.github.io/leaderboard");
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
    for file in &site.files {
        let html = file.text();
        if !file.path.ends_with(".html") {
            continue;
        }
        let path = &file.path;
        // Our own scripts: the theme bootstrap and the deferred asset.
        let scripts = html.matches("<script").count();
        assert_eq!(scripts, 2, "{path}: unexpected script tags");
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
    assert!(card.vendor.as_ref().unwrap().chars().count() <= 200);
    assert!(card.version.as_ref().unwrap().chars().count() <= 200);
    mcpgrader_report::og::svg(card, mcpgrader_report::og::Theme::Dark).unwrap();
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
    };
    let site = build_site(&SiteOptions::new(s).unwrap(), &SiteInput::default());
    assert!(page(&site, "about.html").contains(&format!("href=\"{policy}\"")));
    let too_long = format!("https://h.io/{}", "p".repeat(2000));
    s.policy_url = Some(&too_long);
    assert!(SiteOptions::new(s).is_err());
}
