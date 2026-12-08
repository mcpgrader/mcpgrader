//! Snapshot tests of what the view draws, on ratatui's `TestBackend`.

use mcpgrader_checks::{run_checks, score_quality};
use mcpgrader_core::Snapshot;
use mcpgrader_report::Report;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::json;

use super::draw::{self, Screen};
use super::model::{FilterKind, Kind, Tree, server_nodes};
use super::*;

const ATLASSIAN: &str =
    include_str!("../../../../fixtures/calibration/snapshots/mcp-atlassian.json");
const SLOPPY: &str = include_str!("../../../../fixtures/snapshots/sloppy.json");
const GOOD: &str = include_str!("../../../../fixtures/snapshots/good.json");

fn report(text: &str) -> Report {
    let snapshot: Snapshot = serde_json::from_str(text).unwrap();
    let findings = run_checks(&snapshot, &[]);
    let quality = score_quality(&snapshot, &findings);
    Report::new(&snapshot, findings, quality, &[])
}

/// The buffer as plain text, one line per row, without trailing spaces.
fn text(buffer: &Buffer) -> String {
    let area = buffer.area;
    let mut out = String::new();
    for y in 0..area.height {
        let line: String = (0..area.width)
            .map(|x| buffer[(x, y)].symbol().to_string())
            .collect();
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

fn draw_frame(screen: &Screen, tree: &mut Tree, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| draw::render(frame, screen, tree))
        .unwrap();
    text(terminal.backend().buffer())
}

fn keys(tree: &mut Tree, input: &str) {
    for c in input.chars() {
        let code = match c {
            '\n' => KeyCode::Enter,
            c => KeyCode::Char(c),
        };
        tree.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }
}

/// A single-server frame after the keys in `input`.
fn report_frame(report: &Report, input: &str, width: u16, height: u16) -> String {
    let glyphs = Glyphs::UNICODE;
    let header = report_header(report, glyphs);
    let mut tree = Tree::for_report(report, glyphs);
    keys(&mut tree, input);
    let screen = Screen {
        header: &header,
        title: "Findings",
        empty: "no findings match",
        status: "",
    };
    // Only the mcpgrader version is replaced: a fixture server may carry the same version number.
    draw_frame(&screen, &mut tree, width, height).replace(
        &format!("mcpgrader {}", env!("CARGO_PKG_VERSION")),
        "mcpgrader <version>",
    )
}

fn atlassian_collapsed() -> String {
    report_frame(&report(ATLASSIAN), "", 100, 28)
}

/// Quality opened, and its first rule opened.
fn atlassian_expanded() -> String {
    report_frame(&report(ATLASSIAN), "jlj", 100, 28)
}

fn update(
    label: &str,
    entry: serde_json::Value,
    report: Option<Report>,
    detail: Option<&str>,
) -> RowUpdate {
    RowUpdate {
        label: label.to_string(),
        entry,
        report: report.map(Box::new),
        detail: detail.map(str::to_string),
    }
}

fn graded_entry(name: &str, report: &Report) -> serde_json::Value {
    json!({
        "name": name,
        "grade": report.grade.to_string(),
        "score": report.score,
        "toolsCount": report.tools.len(),
        "tokens": {"o200k_base": report.metrics.tools_list_tokens.o200k_base},
    })
}

fn scan_view_with_rows() -> ScanView {
    let sloppy = report(SLOPPY);
    let good = report(GOOD);
    let mut view = ScanView::new(6, true);
    view.apply(update(
        "good-server",
        graded_entry("good", &good),
        Some(good.clone()),
        None,
    ));
    view.apply(update(
        "claude-code: sloppy",
        graded_entry("sloppy", &sloppy),
        Some(sloppy),
        None,
    ));
    view.apply(update(
        "remote-wiki",
        json!({"name": "wiki", "grade": null, "error": "The server asked for a login (HTTP 401). Pass a token with --header."}),
        None,
        Some("HTTP status client error (401 Unauthorized) for url (https://wiki.example/mcp)"),
    ));
    view.apply(update(
        "project-server",
        json!({"name": "project", "grade": null, "note": "project-level server from the current directory, not started; add --project to grade it"}),
        None,
        None,
    ));
    view
}

fn scan_frame(view: &mut ScanView, input: &str, width: u16, height: u16) -> String {
    keys(&mut view.tree, input);
    let header = view.header(0);
    let screen = Screen {
        header: &header,
        title: "Servers",
        empty: "waiting for the first server to finish",
        status: "",
    };
    draw_frame(&screen, &mut view.tree, width, height)
}

#[test]
fn single_server_collapsed() {
    insta::assert_snapshot!(atlassian_collapsed());
}

#[test]
fn single_server_expanded() {
    insta::assert_snapshot!(atlassian_expanded());
}

#[test]
fn single_server_filtered_to_errors_and_warnings() {
    insta::assert_snapshot!(report_frame(&report(SLOPPY), "ef", 100, 30));
}

#[test]
fn single_server_help_overlay() {
    insta::assert_snapshot!(report_frame(&report(SLOPPY), "?", 100, 30));
}

#[test]
fn single_server_search() {
    let frame = report_frame(&report(SLOPPY), "e/qual00\n", 100, 30);
    insta::assert_snapshot!(frame);
}

#[test]
fn scan_list_with_mixed_statuses() {
    let mut view = scan_view_with_rows();
    insta::assert_snapshot!(scan_frame(&mut view, "", 100, 14));
}

#[test]
fn scan_list_expanded_error_detail_and_failure_filter() {
    let mut view = scan_view_with_rows();
    insta::assert_snapshot!("scan_error_detail", scan_frame(&mut view, "jjl", 100, 14));
    insta::assert_snapshot!("scan_failures_only", scan_frame(&mut view, "cf", 100, 14));
}

#[test]
fn scan_list_before_anything_finished() {
    let mut view = ScanView::new(3, true);
    insta::assert_snapshot!(scan_frame(&mut view, "", 80, 8));
}

#[test]
fn ascii_terminals_get_ascii_markers() {
    let report = report(SLOPPY);
    let glyphs = Glyphs::ASCII;
    let header = report_header(&report, glyphs);
    let mut tree = Tree::for_report(&report, glyphs);
    let screen = Screen {
        header: &header,
        title: "Findings",
        empty: "",
        status: "",
    };
    let frame = draw_frame(&screen, &mut tree, 100, 24);
    assert!(frame.is_ascii() || frame.contains('↑'), "{frame}");
    assert!(frame.contains("+ Quality"), "{frame}");
}

#[test]
fn a_tiny_terminal_does_not_panic() {
    let report = report(SLOPPY);
    for (width, height) in [(1, 1), (10, 3), (20, 5), (40, 8)] {
        let glyphs = Glyphs::UNICODE;
        let header = report_header(&report, glyphs);
        let mut tree = Tree::for_report(&report, glyphs);
        keys(&mut tree, "e?");
        let screen = Screen {
            header: &header,
            title: "Findings",
            empty: "",
            status: "",
        };
        draw_frame(&screen, &mut tree, width, height);
    }
}

fn env(stdout_tty: bool, stdin_tty: bool, ci: bool, term_dumb: bool) -> Env {
    Env {
        stdout_tty,
        stdin_tty,
        ci,
        term_dumb,
    }
}

#[test]
fn auto_mode_needs_a_terminal_and_a_plain_environment() {
    let tty = env(true, true, false, false);
    assert_eq!(decide(Mode::Auto, &tty, true, false), Ok(true));
    assert_eq!(
        decide(Mode::Auto, &env(true, true, true, false), true, false),
        Ok(false),
        "CI is set"
    );
    assert_eq!(
        decide(Mode::Auto, &env(true, true, false, true), true, false),
        Ok(false),
        "TERM=dumb"
    );
    assert_eq!(
        decide(Mode::Auto, &env(false, true, false, false), true, false),
        Ok(false),
        "stdout is piped"
    );
    assert_eq!(
        decide(Mode::Auto, &env(true, false, false, false), true, false),
        Ok(false),
        "stdin is not a TTY"
    );
    assert_eq!(
        decide(Mode::Auto, &tty, false, false),
        Ok(false),
        "json, markdown or --out"
    );
    assert_eq!(
        decide(Mode::Auto, &tty, true, true),
        Ok(false),
        "-v logs to the screen"
    );
}

#[test]
fn the_flags_force_it_on_or_off() {
    let tty = env(true, true, false, false);
    let ci = env(true, true, true, true);
    let none = env(false, false, false, false);
    assert_eq!(decide(Mode::Off, &tty, true, false), Ok(false));
    assert_eq!(
        decide(Mode::On, &ci, true, false),
        Ok(true),
        "forced on ignores CI and TERM"
    );
    assert!(
        decide(Mode::On, &tty, true, true)
            .unwrap_err()
            .contains("-v"),
        "-v would draw over the screen"
    );
    assert!(
        decide(Mode::On, &none, true, false)
            .unwrap_err()
            .contains("terminal")
    );
    assert!(decide(Mode::On, &env(true, false, false, false), true, false).is_err());
    assert!(
        decide(Mode::On, &tty, false, false)
            .unwrap_err()
            .contains("--out")
    );
    assert_eq!(Mode::from_flags(true, false), Mode::On);
    assert_eq!(Mode::from_flags(false, true), Mode::Off);
    assert_eq!(Mode::from_flags(false, false), Mode::Auto);
}

/// The frames of `docs/tui.md`. Run with `UPDATE_TUI_DOCS=1` to rewrite the file.
fn docs() -> String {
    let mut view = scan_view_with_rows();
    let frames = [
        (
            "Single server, collapsed (`mcp-atlassian`)",
            atlassian_collapsed(),
        ),
        (
            "Single server, Quality opened down to one rule (`jlj`)",
            atlassian_expanded(),
        ),
        (
            "`scan --grade`, mixed results, with the error row opened",
            scan_frame(&mut view, "jjl", 100, 14),
        ),
        ("Help overlay", report_frame(&report(SLOPPY), "?", 100, 30)),
    ];
    let mut out = String::from(
        "# Interactive view\n\nText renderings of the interactive view, drawn on ratatui's `TestBackend` from the\nfixtures in `fixtures/`. `cargo test -p mcpgrader tui::tests::docs_are_current` checks that they\nare current; `UPDATE_TUI_DOCS=1` rewrites this file. The selected row starts with `>`.\n",
    );
    for (title, frame) in frames {
        out.push_str(&format!("\n## {title}\n\n```text\n{frame}```\n"));
    }
    out
}

#[test]
fn docs_are_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/tui.md");
    if std::env::var_os("UPDATE_TUI_DOCS").is_some() {
        std::fs::write(&path, docs()).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(&path).unwrap_or_default(),
        docs(),
        "docs/tui.md is out of date; run with UPDATE_TUI_DOCS=1"
    );
}

const ALL_KEYS: [KeyCode; 15] = [
    KeyCode::Left,
    KeyCode::Char('h'),
    KeyCode::Right,
    KeyCode::Char('l'),
    KeyCode::Enter,
    KeyCode::Char('c'),
    KeyCode::Char('e'),
    KeyCode::Char('f'),
    KeyCode::Char('/'),
    KeyCode::Up,
    KeyCode::Down,
    KeyCode::PageUp,
    KeyCode::PageDown,
    KeyCode::Home,
    KeyCode::End,
];

fn send_every_key(tree: &mut Tree) {
    for code in ALL_KEYS {
        tree.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
        // `/` starts a search: leave it so the next keys are commands again.
        tree.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        tree.selected();
        tree.visible();
    }
}

#[test]
fn no_key_panics_on_an_empty_tree() {
    for kind in [FilterKind::ErrorsAndWarnings, FilterKind::Failures] {
        let mut tree = Tree::new(kind, Glyphs::UNICODE);
        send_every_key(&mut tree);
        assert_eq!(tree.selected(), None);
    }
}

#[test]
fn no_key_panics_when_the_filter_hides_every_row() {
    let mut tree = Tree::for_report(&report(GOOD), Glyphs::UNICODE);
    keys(&mut tree, "jjj");
    keys(&mut tree, "f");
    assert!(tree.visible().is_empty(), "the filter hides every row");
    send_every_key(&mut tree);
    keys(&mut tree, "/zzzzzz\n");
    send_every_key(&mut tree);
}

#[test]
fn end_from_a_middle_row_lands_on_the_last_row() {
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    keys(&mut tree, "ejj");
    let rows = tree.visible();
    assert!(rows.len() > 4);
    tree.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
    assert_eq!(tree.selected(), Some(rows.len() - 1));
    tree.handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
    assert_eq!(tree.selected(), Some(0));
}

#[test]
fn a_failure_detail_never_shows_a_url_query_or_a_header_value() {
    let entry = json!({"name": "x", "error": "boom", "grade": null});
    let detail = "GET https://h.test/mcp?token=secret failed. Authorization: Bearer hunter2 \
                  api_key=sk-secret";
    let nodes = server_nodes("x", &entry, None, Some(detail), true);
    let text: String = nodes
        .iter()
        .flat_map(|node| node.segs.iter().chain(&node.body))
        .map(|seg| seg.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("detail: "), "{text}");
    assert!(text.contains("https://h.test/mcp?<redacted>"), "{text}");
    for secret in ["secret", "hunter2", "sk-secret"] {
        assert!(!text.contains(secret), "{secret} leaked: {text}");
    }
    assert_eq!(nodes[1].kind, Kind::Detail);
}
