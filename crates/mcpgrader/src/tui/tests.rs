//! Snapshot tests of what the view draws, on ratatui's `TestBackend`.

use mcpgrader_checks::{run_checks, score_quality};
use mcpgrader_core::Snapshot;
use mcpgrader_core::{Category, Confidence, Finding, Severity};
use mcpgrader_report::{
    CliCommandReport, CliInfo, CliReport, CliReportMetrics, CliReportScores, CliSkippedCommand,
    CliTarget, Report, TokenCounts,
};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{
    Event as Input, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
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

fn counts(n: usize) -> TokenCounts {
    TokenCounts {
        o200k_base: n,
        cl100k_base: n,
        claude_est: n,
        approximate: false,
    }
}

fn command(
    path: &[&str],
    tokens: usize,
    framework: Option<&str>,
    quality: u32,
) -> CliCommandReport {
    CliCommandReport {
        path: path.iter().map(ToString::to_string).collect(),
        description: String::new(),
        tokens,
        framework: framework.map(str::to_string),
        confidence: if framework.is_some() {
            Confidence::High
        } else {
            Confidence::Low
        },
        quality,
    }
}

fn skipped_reason() -> String {
    "risky name, and the parent lists no `help` command, so it is only read through `help <name>`"
        .to_string()
}

/// A report in the shape `mcpgrader cli` builds for a tool with subcommands, by hand so the
/// frames do not depend on a fixture script or on the rubric.
fn cli_report() -> CliReport {
    let at = |id: &str, severity, category, tool: &str, message: &str, fix: &str| {
        Finding::new(id, severity, category, message)
            .with_tool(tool)
            .with_fix(fix)
    };
    CliReport {
        keep_home: false,
        schema_version: "1".to_string(),
        tool: "mcpgrader".to_string(),
        kind: "cli".to_string(),
        experimental: true,
        version: "1.0.0".to_string(),
        rubric: "cli-v1".to_string(),
        target: CliTarget {
            command: vec!["gh".to_string()],
        },
        cli: CliInfo {
            name: "gh".to_string(),
            version: Some("gh version 2.4.0".to_string()),
        },
        grade: Grade::C,
        score: 74,
        score_exact: 74.2,
        caps: vec!["capped at C: 1 error (CLI004)".to_string()],
        why_not_a: vec![
            "Conventions 62: CLI004 (-20)".to_string(),
            "Quality 70: CLI103 on 2 of 3 commands (-24)".to_string(),
        ],
        scores: CliReportScores {
            conventions: 62,
            quality: 70,
            security: 100,
            performance: 91,
        },
        metrics: CliReportMetrics {
            root_help_tokens: counts(1204),
            help_tree_tokens: counts(2020),
            root_help_ms: Some(12),
            commands_probed: 3,
            commands_discovered: 9,
            commands_skipped: 6,
            truncated: true,
        },
        findings: vec![
            at(
                "CLI004",
                Severity::Error,
                Category::Spec,
                "gh",
                "An unknown flag exits 0, so a typo in a flag looks like success.",
                "Reject unknown flags with a non-zero exit code.",
            ),
            at(
                "CLI103",
                Severity::Warn,
                Category::Quality,
                "issue",
                "3 of 5 listed options have no description: --web, --jq, -L",
                "Describe every option in one line.",
            ),
            at(
                "CLI103",
                Severity::Warn,
                Category::Quality,
                "pr",
                "1 of 4 listed options have no description: --web",
                "Describe every option in one line.",
            ),
            at(
                "CLI302",
                Severity::Info,
                Category::Performance,
                "gh",
                "Root help is 1,204 tokens",
                "Move detail into subcommand help.",
            ),
            at(
                "CLI403",
                Severity::Info,
                Category::Quality,
                "issue",
                "No machine readable output option is listed",
                "Offer a `--json` flag.",
            ),
        ],
        commands: vec![
            command(&[], 1204, Some("cobra"), 88),
            command(&["issue"], 612, Some("cobra"), 64),
            command(&["pr"], 305, None, 70),
        ],
        skipped: vec![CliSkippedCommand {
            path: vec!["delete".to_string()],
            reason: skipped_reason(),
        }],
        probe_errors: Vec::new(),
        probe_notes: vec!["Stopped at 50 commands (6 not probed).".to_string()],
        source: None,
        snapshot_version: None,
        snapshot_mcpgrader_version: None,
        disabled_rules: Vec::new(),
    }
}

fn cli_frame(report: &CliReport, input: &str, width: u16, height: u16) -> String {
    let glyphs = Glyphs::UNICODE;
    let header = cli_header(report, glyphs);
    let mut tree = Tree::for_cli_report(report, glyphs);
    keys(&mut tree, input);
    let screen = Screen {
        header: &header,
        title: "Findings",
        empty: "no findings match",
        status: "",
    };
    draw_frame(&screen, &mut tree, width, height)
}

fn cli_collapsed() -> String {
    cli_frame(&cli_report(), "", 100, 26)
}

/// Quality opened, and its first command opened.
fn cli_expanded() -> String {
    cli_frame(&cli_report(), "jlj", 100, 26)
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
fn cli_collapsed_view() {
    insta::assert_snapshot!(cli_collapsed());
}

#[test]
fn cli_expanded_view() {
    insta::assert_snapshot!(cli_expanded());
}

fn row_full_text(tree: &Tree, index: usize) -> String {
    let node = tree.node(index);
    node.segs
        .iter()
        .chain(&node.body)
        .map(|seg| seg.text.as_str())
        .collect()
}

#[test]
fn the_cli_tree_has_the_categories_then_the_commands_by_tokens() {
    let mut tree = Tree::for_cli_report(&cli_report(), Glyphs::UNICODE);
    let labels: Vec<String> = tree
        .visible()
        .iter()
        .map(|&row| node_text(&tree, row))
        .collect();
    let starts = [
        "Conventions",
        "Quality",
        "Security",
        "Performance",
        "Agent hints",
        "Commands",
    ];
    assert_eq!(labels.len(), starts.len());
    for (label, start) in labels.iter().zip(starts) {
        assert!(label.starts_with(start), "{label}");
    }
    keys(&mut tree, "e");
    let commands: Vec<String> = tree
        .visible()
        .iter()
        .filter(|&&row| tree.node(row).kind == Kind::Command)
        .map(|&row| row_full_text(&tree, row))
        .collect();
    assert_eq!(commands.len(), 4);
    assert!(
        commands[0].starts_with("gh  \u{b7} 1,204 tokens"),
        "{commands:?}"
    );
    assert!(commands[2].starts_with("gh pr"), "{commands:?}");
    assert!(
        commands[3].starts_with("gh delete  \u{b7} skipped: risky name"),
        "{commands:?}"
    );
}

#[test]
fn the_cli_filter_keeps_findings_of_errors_and_warnings_only() {
    let mut tree = Tree::for_cli_report(&cli_report(), Glyphs::UNICODE);
    keys(&mut tree, "ef");
    let rows = tree.visible();
    assert!(rows.iter().all(|&row| {
        let node = tree.node(row);
        node.kind == Kind::Category
            || matches!(node.severity, Some(Severity::Error | Severity::Warn))
    }));
    assert!(rows.iter().all(|&row| tree.node(row).kind != Kind::Command));
}

#[test]
fn control_characters_from_a_cli_never_reach_a_row() {
    let mut report = cli_report();
    report.cli.name = "g\u{1b}[31mh".to_string();
    report.findings[0].message = "bad \u{1b}]0;title\u{7} \u{202e}text".to_string();
    report.findings[0].tool = Some("g\u{1b}[31mh".to_string());
    report.findings[0].fix = Some("fix \u{1b}[2J".to_string());
    report.commands[1].path = vec!["is\u{7}sue".to_string()];
    report.probe_notes = vec!["note \u{1b}[2J".to_string()];
    report.probe_errors = vec!["err \u{1b}[2J".to_string()];
    let mut text: String = cli_header(&report, Glyphs::UNICODE)
        .iter()
        .flatten()
        .map(|seg| seg.text.as_str())
        .collect();
    let mut tree = Tree::for_cli_report(&report, Glyphs::UNICODE);
    keys(&mut tree, "e");
    for row in tree.visible() {
        text.push_str(&row_full_text(&tree, row));
    }
    assert!(
        !text.chars().any(|c| c.is_control() || c == '\u{202e}'),
        "{text:?}"
    );
    assert!(text.contains("\\x1b"));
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
        ("CLI report, collapsed", cli_collapsed()),
        (
            "CLI report, Quality opened down to one command (`jlj`)",
            cli_expanded(),
        ),
        (
            "CLI report, everything expanded (`e`)",
            cli_frame(&cli_report(), "e", 100, 40),
        ),
        ("Help overlay", report_frame(&report(SLOPPY), "?", 100, 30)),
    ];
    let mut out = String::from(
        "# Interactive view\n\nText renderings of the interactive view, drawn on ratatui's `TestBackend` from the\nfixtures in `fixtures/`. `cargo test -p mcpgrader tui::tests::docs_are_current` checks that they\nare current; `UPDATE_TUI_DOCS=1` rewrites this file. The selected row starts with `>`.\n\n\
## Keys\n\n\
| Key | Action |\n|---|---|\n\
| `↑` `↓` or `k` `j` | move |\n\
| `Enter` or `Space` | expand a closed row, collapse an open one (a row without children stays as it is) |\n\
| `→` or `l` | expand, or on an open row move to its first child |\n\
| `←` or `h` | collapse, or go to the parent |\n\
| `e` / `c` | expand all / collapse all |\n\
| `f` | filter |\n\
| `s` | save a report card PNG of the report, or of the selected server in a `scan` or `batch` list |\n\
| `/` | search (`Space` types a space, `Enter` keeps it, `Esc` clears it) |\n\
| `PgUp` `PgDn` `Home` `End` | jump |\n\
| `?` | help |\n\
| `q`, `Esc` or Ctrl-C | quit |\n\n\
## Saving a report card\n\n\
`s` saves a report card (the PNG that `--card` writes, see [Report cards](report-cards.md)) of what is on \
screen: the report of a single server, the report of `mcpgrader cli`, or in a `scan --grade` or `batch` \
list the selected server (on the server row or any row under it). A server that failed or was skipped has \
no report, and the key line says `No report to save for this row`.\n\n\
- The file is `./mcpgrader-card-<name>-<YYYYMMDD-HHMMSS>.png` in the current directory. The time is UTC. \
`<name>` is the server or CLI name in lower case ASCII letters and digits, any other run of characters as one \
`-`, cut to 40 characters, or `card` when nothing is left. A name never reaches the path in any other form.\n\
- A file is never overwritten: when the name exists, `-2`, `-3` and so on go before `.png`.\n\
- The card is the same as `--card` draws, in the dark scheme or the one of `--card-theme` (given to \
`mcpgrader`, `mcpgrader cli` or `mcpgrader check`; `scan` and `batch` have no `--card-theme` and use dark). Its \
provenance is `self-graded` unless `MCPGRADER_CARD_PROVENANCE` says otherwise, and `mcpgrader card verify` accepts \
it. A card from a `scan` or `batch` row carries no snapshot hash, because those runs keep no snapshot.\n\
- The key line shows `Saved card: <path>` for 4 seconds, or `Could not save card: <reason>` (a read-only \
directory, for instance). The view stays open either way.\n\n\
## Mouse\n\n\
The view captures the mouse, in the single-server tree and in the `scan` and `batch` list.\n\n\
- A left click anywhere on a row, including its `▸` or `▾` marker, selects it and toggles it.\n\
  A click on the header, the key line, the empty space under the last row, or with the help open\n\
  (it only closes the help) changes nothing.\n\
- The wheel moves the selection by 3 rows, like pressing `↑` or `↓` three times, and the list\n\
  scrolls to follow. It does not scroll the view on its own.\n\
- With capture on, the terminal no longer selects text by dragging. Hold Shift while dragging\n\
  (Option in macOS Terminal and iTerm2) to select as usual.\n\
- `--no-mouse` turns capture off. So does `MCPGRADER_NO_MOUSE` set to anything but empty, `0`,\n\
  `false`, `no` or `off`. Either one is enough, and neither can be turned back on by the other.\n\
- Capture is switched off again however the view ends: quit, error, panic, Ctrl-C, or the end of a\n\
  `scan` or `batch`.\n\n\
## `mcpgrader cli`\n\n\
`mcpgrader cli` opens the same view, under the same rules, with the keys and mouse above. The header \
has the CLI name and version, the grade with an `(experimental)` tag, four score bars (the Performance \
line shows the root help tokens), the `Why not A` and `Caps` lines and the probe notes. The tree has the \
categories (Conventions, Quality, Security, Performance, and Agent hints for the unscored `CLI4xx` rules), \
each with its score and finding counts. Under a category are the command paths that have findings, with \
their help tokens (o200k), and under a path its findings, each with its fix. A last node, `Commands (N \
probed)`, lists every probed command with its tokens, framework or parse confidence and quality, most \
tokens first. `f` narrows the tree to errors and warnings.\n\n\
## Progress spinner\n\n\
Before the view opens, a one-line spinner on stderr names the phase of the probe. It is cleared before \
the view takes the screen, so it never shows inside the view. See [the usage guide](usage.md#progress-spinner) \
for when it shows and how to turn it off (`--no-progress`, `MCPGRADER_NO_PROGRESS`).\n",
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

const ALL_KEYS: [KeyCode; 16] = [
    KeyCode::Left,
    KeyCode::Char('h'),
    KeyCode::Right,
    KeyCode::Char('l'),
    KeyCode::Enter,
    KeyCode::Char(' '),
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

fn key(tree: &mut Tree, code: KeyCode) {
    tree.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn mouse(tree: &mut Tree, kind: MouseEventKind, column: u16, row: u16) {
    tree.handle_input(Input::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }));
}

fn click(tree: &mut Tree, column: u16, row: u16) {
    mouse(tree, MouseEventKind::Down(MouseButton::Left), column, row);
}

/// Draw a single-server tree in a 100 by `height` terminal and return the frame.
fn draw_report(report: &Report, tree: &mut Tree, height: u16) -> String {
    let header = report_header(report, Glyphs::UNICODE);
    let screen = Screen {
        header: &header,
        title: "Findings",
        empty: "no findings match",
        status: "",
    };
    draw_frame(&screen, tree, 100, height)
}

/// The terminal line a frame shows `needle` on.
fn line_of(frame: &str, needle: &str) -> u16 {
    let at = frame
        .lines()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("{needle} is not in\n{frame}"));
    u16::try_from(at).unwrap()
}

#[test]
fn enter_and_space_open_and_close_the_selected_row() {
    for toggle in [KeyCode::Enter, KeyCode::Char(' ')] {
        let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
        let closed = tree.visible().len();
        key(&mut tree, KeyCode::Down);
        let at = tree.selected();
        key(&mut tree, toggle);
        assert!(tree.visible().len() > closed, "{toggle:?} opens it");
        assert_eq!(tree.selected(), at, "the selection stays");
        key(&mut tree, toggle);
        assert_eq!(tree.visible().len(), closed, "{toggle:?} closes it");
        assert_eq!(tree.selected(), at);
    }
}

#[test]
fn enter_and_space_on_a_row_without_children_do_nothing() {
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    keys(&mut tree, "e");
    key(&mut tree, KeyCode::End);
    let (rows, at) = (tree.visible(), tree.selected());
    key(&mut tree, KeyCode::Enter);
    key(&mut tree, KeyCode::Char(' '));
    assert_eq!((tree.visible(), tree.selected()), (rows, at));
}

#[test]
fn right_still_opens_and_then_enters_the_row() {
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    key(&mut tree, KeyCode::Right);
    assert_eq!(tree.selected(), Some(0));
    key(&mut tree, KeyCode::Right);
    assert_eq!(
        tree.selected(),
        Some(1),
        "an open row moves to its first child"
    );
}

#[test]
fn space_while_typing_a_search_is_a_space() {
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    let closed = tree.visible().len();
    keys(&mut tree, "/a b");
    assert!(tree.typing);
    assert_eq!(tree.search, "a b");
    key(&mut tree, KeyCode::Enter);
    assert!(!tree.typing, "Enter keeps the search and stops typing");
    assert_eq!(tree.search, "a b");
    keys(&mut tree, "/");
    key(&mut tree, KeyCode::Char(' '));
    assert_eq!(tree.search, " ");
    assert!(tree.visible().len() >= closed, "nothing was toggled shut");
}

#[test]
fn the_key_line_names_the_toggle_and_fits_narrow_terminals() {
    let report = report(SLOPPY);
    let full = report_frame(&report, "", 100, 30);
    assert!(
        full.contains("Enter/Space toggle  ←→ collapse/expand  e/c all"),
        "{full}"
    );
    for width in [95, 80, 60, 40, 34] {
        let frame = report_frame(&report, "", width, 30);
        let last = frame.trim_end().lines().last().unwrap();
        assert!(last.contains("Enter/Space toggle"), "{width}: {last}");
        assert!(last.contains("q quit") || width < 70, "{width}: {last}");
        assert!(
            last.chars().count() <= usize::from(width),
            "{width}: {last}"
        );
    }
}

#[test]
fn a_click_selects_and_toggles_the_row_under_it() {
    let report = report(SLOPPY);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    let frame = draw_report(&report, &mut tree, 30);
    let quality = tree.rows.area.y + 1;
    assert!(
        frame
            .lines()
            .nth(quality.into())
            .unwrap()
            .contains("Quality")
    );
    let closed = tree.visible().len();
    // Anywhere on the row: the marker, the middle and the last column.
    for column in [tree.rows.area.x + 2, 30, 99] {
        click(&mut tree, column, quality);
        assert!(tree.visible().len() > closed, "column {column} opens it");
        assert_eq!(tree.selected(), Some(1));
        let frame = draw_report(&report, &mut tree, 30);
        assert!(
            frame
                .lines()
                .nth(quality.into())
                .unwrap()
                .contains("Quality")
        );
        click(&mut tree, column, quality);
        assert_eq!(tree.visible().len(), closed, "column {column} closes it");
        draw_report(&report, &mut tree, 30);
    }
}

#[test]
fn a_click_on_a_row_with_no_children_only_selects_it() {
    let report = report(SLOPPY);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    keys(&mut tree, "e");
    draw_report(&report, &mut tree, 80);
    let rows = tree.visible();
    let leaf = rows
        .iter()
        .position(|&row| !tree.has_children(row))
        .unwrap();
    let above: usize = tree.rows.heights[..leaf].iter().sum();
    let line = tree.rows.area.y + u16::try_from(above).unwrap();
    assert_eq!(tree.list_state.offset(), 0);
    click(&mut tree, 5, line);
    assert_eq!(tree.selected(), Some(leaf));
    assert_eq!(tree.visible(), rows);
}

#[test]
fn clicks_on_the_header_the_footer_and_below_the_last_row_do_nothing() {
    let report = report(SLOPPY);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    let height = 40;
    draw_report(&report, &mut tree, height);
    let area = tree.rows.area;
    let rows = tree.visible();
    assert!(rows.len() < usize::from(area.height), "the list is short");
    let below = area.y + u16::try_from(rows.len()).unwrap();
    let at = tree.selected();
    for (column, line) in [
        (5, 0),
        (5, 1),
        (5, area.y - 1),
        (5, below),
        (5, height - 2),
        (5, height - 1),
        (5, height),
        (100, area.y),
    ] {
        click(&mut tree, column, line);
        assert_eq!(tree.visible(), rows, "({column}, {line}) opened a row");
        assert_eq!(
            tree.selected(),
            at,
            "({column}, {line}) moved the selection"
        );
    }
}

#[test]
fn a_click_maps_through_the_scroll_offset() {
    let report = report(SLOPPY);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    keys(&mut tree, "e");
    let height = 14;
    draw_report(&report, &mut tree, height);
    assert_eq!(tree.list_state.offset(), 0);
    let total = tree.visible().len();
    assert!(
        total > usize::from(tree.rows.area.height) + 3,
        "the list scrolls"
    );
    key(&mut tree, KeyCode::End);
    let frame = draw_report(&report, &mut tree, height);
    let offset = tree.list_state.offset();
    assert!(offset > 0, "scrolled to the end:\n{frame}");
    // The first drawn row is the one at the offset.
    let top = tree.rows.area.y;
    click(&mut tree, 10, top);
    assert_eq!(tree.selected(), Some(offset), "{frame}");
    // The row under the cursor line is drawn on that line.
    let selected_node = tree.visible()[offset];
    let shown = draw_report(&report, &mut tree, height);
    let marked = shown
        .lines()
        .find(|line| line.starts_with("> "))
        .unwrap_or_else(|| panic!("{shown}"));
    assert!(
        marked.contains(&node_text(&tree, selected_node)),
        "{marked}"
    );
}

/// The text of the first segment after the marker of a node's row.
fn node_text(tree: &Tree, index: usize) -> String {
    tree.node(index)
        .segs
        .first()
        .map(|seg| seg.text.trim().to_string())
        .unwrap_or_default()
}

#[test]
fn a_click_on_a_row_with_a_body_uses_all_its_lines() {
    let report = report(SLOPPY);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    keys(&mut tree, "e");
    draw_report(&report, &mut tree, 60);
    let heights = tree.rows.heights.clone();
    let tall = heights.iter().position(|&height| height > 1);
    let tall = tall.expect("a finding with a fix takes several lines");
    let before: usize = heights[..tall].iter().sum();
    let top = tree.rows.area.y + u16::try_from(before).unwrap();
    let last_line = top + u16::try_from(heights[tall] - 1).unwrap();
    assert_eq!(tree.row_at(5, top), Some(tall));
    assert_eq!(tree.row_at(5, last_line), Some(tall));
    assert_eq!(tree.row_at(5, last_line + 1), Some(tall + 1));
}

#[test]
fn the_wheel_moves_the_selection_by_three_rows() {
    let report = report(SLOPPY);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    keys(&mut tree, "e");
    draw_report(&report, &mut tree, 30);
    mouse(&mut tree, MouseEventKind::ScrollDown, 10, 10);
    assert_eq!(tree.selected(), Some(3));
    mouse(&mut tree, MouseEventKind::ScrollDown, 10, 10);
    assert_eq!(tree.selected(), Some(6));
    mouse(&mut tree, MouseEventKind::ScrollUp, 10, 10);
    assert_eq!(tree.selected(), Some(3));
    mouse(&mut tree, MouseEventKind::ScrollUp, 0, 0);
    mouse(&mut tree, MouseEventKind::ScrollUp, 0, 0);
    assert_eq!(tree.selected(), Some(0), "stops at the first row");
    for _ in 0..100 {
        mouse(&mut tree, MouseEventKind::ScrollDown, 10, 10);
    }
    assert_eq!(tree.selected(), Some(tree.visible().len() - 1));
}

#[test]
fn other_mouse_events_and_a_click_with_the_help_open_do_nothing_else() {
    let report = report(SLOPPY);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    draw_report(&report, &mut tree, 30);
    let line = tree.rows.area.y + 1;
    let closed = tree.visible();
    mouse(&mut tree, MouseEventKind::Down(MouseButton::Right), 5, line);
    mouse(&mut tree, MouseEventKind::Up(MouseButton::Left), 5, line);
    mouse(&mut tree, MouseEventKind::Moved, 5, line);
    mouse(&mut tree, MouseEventKind::Drag(MouseButton::Left), 5, line);
    assert_eq!(tree.visible(), closed);
    keys(&mut tree, "?");
    mouse(&mut tree, MouseEventKind::ScrollDown, 5, line);
    click(&mut tree, 5, line);
    assert!(!tree.help, "a click closes the help");
    assert_eq!(tree.visible(), closed, "and does not toggle a row");
    assert_eq!(tree.selected(), Some(0));
}

#[test]
fn clicks_work_in_the_scan_list() {
    let mut view = scan_view_with_rows();
    let frame = scan_frame(&mut view, "", 100, 14);
    let line = line_of(&frame, "claude-code: sloppy");
    let closed = view.tree.visible().len();
    click(&mut view.tree, 3, line);
    assert!(view.tree.visible().len() > closed);
    assert_eq!(view.tree.selected(), Some(1));
    click(&mut view.tree, 3, line);
    assert_eq!(view.tree.visible().len(), closed);
}

#[test]
fn the_help_lists_the_mouse_only_while_it_is_captured() {
    let report = report(SLOPPY);
    let on = report_frame(&report, "?", 100, 40);
    assert!(on.contains("Click"), "{on}");
    assert!(on.contains("Shift-drag selects text"), "{on}");
    assert!(on.contains("--no-mouse"), "{on}");
    let header = report_header(&report, Glyphs::UNICODE);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    tree.mouse = false;
    keys(&mut tree, "?");
    let screen = Screen {
        header: &header,
        title: "Findings",
        empty: "",
        status: "",
    };
    let off = draw_frame(&screen, &mut tree, 100, 40);
    assert!(
        !off.contains("Click") && !off.contains("Shift-drag"),
        "{off}"
    );
    assert!(off.contains("Enter, Space"), "{off}");
}

#[test]
fn the_mouse_is_captured_unless_the_flag_or_the_variable_says_no() {
    assert!(mouse_enabled(false, None));
    assert!(!mouse_enabled(true, None));
    assert!(
        !mouse_enabled(true, Some("0")),
        "the flag wins over the variable"
    );
    for on in ["1", "true", "yes", "anything"] {
        assert!(!mouse_enabled(false, Some(on)), "{on}");
    }
    for off in ["", "0", "false", "No", " off "] {
        assert!(mouse_enabled(false, Some(off)), "{off:?}");
    }
}

#[test]
fn the_restore_path_turns_mouse_capture_off_before_leaving_the_screen() {
    const DISABLE: &str = "\x1b[?1006l";
    const LEAVE: &str = "\x1b[?1049l";
    let mut out = Vec::new();
    leave_sequence(&mut out, true);
    let out = String::from_utf8(out).unwrap();
    let disable = out.find(DISABLE).expect("mouse capture is switched off");
    let leave = out.find(LEAVE).expect("the alternate screen is left");
    assert!(disable < leave, "{out:?}");
    assert!(out.contains("\x1b[?25h"), "the cursor is shown");

    let mut out = Vec::new();
    leave_sequence(&mut out, false);
    assert!(!String::from_utf8(out).unwrap().contains(DISABLE));

    let mut entered = Vec::new();
    enter_sequence(&mut entered, true).unwrap();
    let entered = String::from_utf8(entered).unwrap();
    assert!(entered.contains("\x1b[?1049h") && entered.contains("\x1b[?1006h"));
    let mut entered = Vec::new();
    enter_sequence(&mut entered, false).unwrap();
    assert!(!String::from_utf8(entered).unwrap().contains("\x1b[?1006h"));
}

#[test]
fn ignored_mouse_events_report_no_change() {
    let report = report(SLOPPY);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    draw_report(&report, &mut tree, 30);
    let line = tree.rows.area.y + 1;
    let idle = |tree: &mut Tree, kind| {
        let input = Input::Mouse(MouseEvent {
            kind,
            column: 5,
            row: line,
            modifiers: KeyModifiers::NONE,
        });
        tree.handle_input(input)
    };
    for kind in [
        MouseEventKind::Moved,
        MouseEventKind::Drag(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
        MouseEventKind::Down(MouseButton::Right),
        MouseEventKind::ScrollLeft,
    ] {
        assert_eq!(idle(&mut tree, kind), Flow::Idle, "{kind:?}");
    }
    assert_eq!(
        idle(&mut tree, MouseEventKind::Down(MouseButton::Left)),
        Flow::Continue
    );
    assert_eq!(idle(&mut tree, MouseEventKind::ScrollDown), Flow::Continue);
    let outside = Input::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 5,
        row: 0,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(
        tree.handle_input(outside),
        Flow::Idle,
        "a click on the header"
    );
}

#[test]
fn the_mouse_is_ignored_while_a_search_is_typed() {
    let report = report(SLOPPY);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    draw_report(&report, &mut tree, 30);
    let line = tree.rows.area.y + 1;
    keys(&mut tree, "/ab");
    let rows = tree.visible();
    let at = tree.selected();
    click(&mut tree, 5, line);
    mouse(&mut tree, MouseEventKind::ScrollDown, 5, line);
    assert!(tree.typing);
    assert_eq!((tree.visible(), tree.selected()), (rows, at));
    assert_eq!(tree.search, "ab");
}

/// The text of every row on screen, with its body lines.
fn row_texts(tree: &Tree) -> Vec<String> {
    tree.visible()
        .into_iter()
        .map(|index| {
            let node = tree.node(index);
            node.segs
                .iter()
                .chain(&node.body)
                .map(|seg| seg.text.as_str())
                .collect::<String>()
        })
        .collect()
}

fn header_text(view: &ScanView) -> String {
    view.header(0)
        .iter()
        .flatten()
        .map(|seg| seg.text.as_str())
        .collect()
}

#[test]
fn the_failure_filter_keeps_only_failed_servers_and_their_detail() {
    let mut view = scan_view_with_rows();
    assert_eq!(row_texts(&view.tree).len(), 4, "four servers, collapsed");
    keys(&mut view.tree, "f");
    let rows = row_texts(&view.tree);
    assert_eq!(rows.len(), 1, "only the failed server is left: {rows:?}");
    assert!(rows[0].contains("remote-wiki"), "{rows:?}");
    assert!(
        !rows.iter().any(|row| row.contains("project-server")),
        "a skipped server is not a failure: {rows:?}"
    );
    keys(&mut view.tree, "e");
    let rows = row_texts(&view.tree);
    assert_eq!(rows.len(), 2, "the failed server and its detail: {rows:?}");
    assert!(
        rows[1].contains("error: The server asked for a login"),
        "{rows:?}"
    );
    assert!(rows[1].contains("detail: "), "{rows:?}");
    keys(&mut view.tree, "f");
    assert!(
        row_texts(&view.tree).len() > 2,
        "the second f turns the filter off"
    );
}

#[test]
fn the_scan_search_looks_in_names_error_text_and_ignores_case() {
    let mut view = scan_view_with_rows();
    keys(&mut view.tree, "/REMOTE\n");
    let rows = row_texts(&view.tree);
    assert_eq!(rows.len(), 1, "a name match, in any case: {rows:?}");
    assert!(rows[0].contains("remote-wiki"), "{rows:?}");

    keys(&mut view.tree, "/401\n");
    let rows = row_texts(&view.tree);
    assert_eq!(
        rows.len(),
        2,
        "a match in the detail keeps the server above it: {rows:?}"
    );
    assert!(rows[0].contains("remote-wiki"), "{rows:?}");
    assert!(rows[1].contains("401"), "{rows:?}");

    keys(&mut view.tree, "/no-such-server\n");
    assert!(row_texts(&view.tree).is_empty());
    assert_eq!(view.tree.selected(), None, "nothing to select");

    keys(&mut view.tree, "/");
    view.tree
        .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(row_texts(&view.tree).len(), 4, "Escape clears the search");
}

#[test]
fn the_search_is_capped_and_backspace_on_an_empty_search_is_harmless() {
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    keys(&mut tree, "/");
    tree.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    assert_eq!(tree.search, "");
    keys(&mut tree, &"x".repeat(200));
    assert_eq!(tree.search.chars().count(), 80, "typing stops at 80");
    assert!(tree.typing, "still typing");
}

#[test]
fn enter_on_an_error_row_shows_and_hides_its_detail() {
    let mut view = scan_view_with_rows();
    // good, sloppy, remote-wiki.
    keys(&mut view.tree, "jj");
    let closed = view.tree.visible().len();
    keys(&mut view.tree, "\n");
    assert_eq!(view.tree.visible().len(), closed + 1, "the detail opens");
    assert_eq!(
        view.tree.selected(),
        Some(2),
        "the cursor stays on the server row"
    );
    let rows = row_texts(&view.tree);
    assert!(rows[3].contains("detail: "), "{rows:?}");
    assert!(rows[3].contains("https://wiki.example/mcp"), "{rows:?}");

    // The detail has no children: Enter and Space on it change nothing.
    keys(&mut view.tree, "j");
    assert_eq!(view.tree.selected(), Some(3));
    keys(&mut view.tree, "\n ");
    assert_eq!(view.tree.visible().len(), closed + 1);
    assert_eq!(view.tree.selected(), Some(3));

    // Left goes back to the server, Enter closes it.
    keys(&mut view.tree, "h");
    assert_eq!(view.tree.selected(), Some(2));
    keys(&mut view.tree, "\n");
    assert_eq!(view.tree.visible().len(), closed, "the detail closes");
}

#[test]
fn a_skipped_servers_note_opens_with_enter_too() {
    let mut view = scan_view_with_rows();
    keys(&mut view.tree, "jjj\n");
    let rows = row_texts(&view.tree);
    assert_eq!(view.tree.selected(), Some(3));
    assert!(
        rows.last()
            .is_some_and(|row| row.contains("note: project-level server")),
        "{rows:?}"
    );
}

#[test]
fn the_wheel_stops_at_both_ends_of_the_scan_list() {
    let mut view = scan_view_with_rows();
    let last = view.tree.visible().len() - 1;
    assert_eq!(last, 3);
    for _ in 0..3 {
        mouse(&mut view.tree, MouseEventKind::ScrollUp, 5, 5);
    }
    assert_eq!(view.tree.selected(), Some(0), "up at the top stays put");
    mouse(&mut view.tree, MouseEventKind::ScrollDown, 5, 5);
    assert_eq!(view.tree.selected(), Some(3));
    mouse(&mut view.tree, MouseEventKind::ScrollDown, 5, 5);
    assert_eq!(
        view.tree.selected(),
        Some(last),
        "down at the end stays put"
    );
    mouse(&mut view.tree, MouseEventKind::ScrollUp, 5, 5);
    assert_eq!(view.tree.selected(), Some(0));
}

#[test]
fn the_wheel_and_clicks_on_a_list_with_no_rows_do_nothing() {
    let mut view = ScanView::new(2, true);
    for kind in [
        MouseEventKind::ScrollUp,
        MouseEventKind::ScrollDown,
        MouseEventKind::Down(MouseButton::Left),
    ] {
        mouse(&mut view.tree, kind, 3, 3);
    }
    assert_eq!(view.tree.selected(), None);
    // The same when a filter hides every row of a list that has some.
    let mut view = scan_view_with_rows();
    keys(&mut view.tree, "/no-such-server\n");
    mouse(&mut view.tree, MouseEventKind::ScrollDown, 3, 3);
    mouse(&mut view.tree, MouseEventKind::ScrollUp, 3, 3);
    assert_eq!(view.tree.selected(), None);
}

#[test]
fn the_wheel_stays_on_the_only_row_a_filter_leaves() {
    let mut view = scan_view_with_rows();
    keys(&mut view.tree, "f");
    assert_eq!(view.tree.visible().len(), 1);
    mouse(&mut view.tree, MouseEventKind::ScrollDown, 3, 3);
    assert_eq!(view.tree.selected(), Some(0));
    mouse(&mut view.tree, MouseEventKind::ScrollUp, 3, 3);
    assert_eq!(view.tree.selected(), Some(0));
}

#[test]
fn ctrl_c_quits_while_a_search_is_being_typed() {
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    keys(&mut tree, "/ab");
    assert!(tree.typing);
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(tree.handle_key(ctrl_c), Flow::Quit);
    // A plain q is text there, not a quit.
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    keys(&mut tree, "/");
    assert_eq!(
        tree.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)),
        Flow::Continue
    );
}

#[test]
fn key_releases_focus_and_paste_events_are_ignored_and_resize_redraws() {
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    let mut released = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
    released.kind = ratatui::crossterm::event::KeyEventKind::Release;
    assert_eq!(
        tree.handle_input(Input::Key(released)),
        Flow::Idle,
        "the release of q must not quit"
    );
    assert_eq!(tree.handle_input(Input::FocusGained), Flow::Idle);
    assert_eq!(tree.handle_input(Input::FocusLost), Flow::Idle);
    assert_eq!(tree.handle_input(Input::Paste("q".into())), Flow::Idle);
    assert_eq!(tree.handle_input(Input::Resize(80, 24)), Flow::Continue);
    let pressed = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
    assert_eq!(tree.handle_input(Input::Key(pressed)), Flow::Quit);
}

#[test]
fn the_scan_header_counts_rows_and_failures_and_says_when_it_is_done() {
    let mut view = ScanView::new(4, true);
    let header = header_text(&view);
    assert!(header.contains("0/4 graded"), "{header}");
    assert!(!header.contains("failed"), "{header}");
    assert!(header.contains("grading"), "{header}");

    let good = report(GOOD);
    view.apply(update(
        "good-server",
        graded_entry("good", &good),
        Some(good),
        None,
    ));
    view.apply(update(
        "remote-wiki",
        json!({"name": "wiki", "grade": null, "error": "HTTP 401"}),
        None,
        None,
    ));
    view.apply(update(
        "project-server",
        json!({"name": "project", "grade": null, "note": "not started"}),
        None,
        None,
    ));
    let header = header_text(&view);
    assert!(header.contains("3/4 graded"), "{header}");
    assert!(
        header.contains("(1 failed)"),
        "a skipped server is not counted as failed: {header}"
    );

    view.done = true;
    let header = header_text(&view);
    assert!(header.contains("press q to leave"), "{header}");
    assert!(!header.contains("grading"), "{header}");
}

#[test]
fn a_row_that_arrives_does_not_move_the_cursor() {
    let mut view = scan_view_with_rows();
    keys(&mut view.tree, "jj");
    let before = row_texts(&view.tree)[view.tree.selected().unwrap()].clone();
    assert!(before.contains("remote-wiki"));
    let good = report(GOOD);
    view.apply(update(
        "late-server",
        graded_entry("late", &good),
        Some(good),
        None,
    ));
    let at = view.tree.selected().expect("a row is selected");
    assert_eq!(
        row_texts(&view.tree)[at],
        before,
        "a new row must not take the selection"
    );
    assert_eq!(row_texts(&view.tree).len(), 5);
}

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("mcpgrader-tui-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn saved_cards(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    files
}

fn notice_text(tree: &Tree) -> String {
    tree.notice.as_ref().unwrap().seg.text.clone()
}

#[test]
fn s_asks_each_view_to_save_a_card() {
    let mut single = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    assert!(!single.take_save_request());
    assert_eq!(
        single.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE)),
        Flow::Continue
    );
    assert!(single.take_save_request());
    assert!(!single.take_save_request(), "one request, one save");

    let mut cli = Tree::for_cli_report(&cli_report(), Glyphs::UNICODE);
    keys(&mut cli, "s");
    assert!(cli.take_save_request());

    let mut view = scan_view_with_rows();
    keys(&mut view.tree, "s");
    assert!(view.tree.take_save_request());
}

#[test]
fn a_held_s_saves_one_card_until_the_notice_clears() {
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    keys(&mut tree, "s");
    assert!(tree.take_save_request());
    tree.notify(Seg::new("Saved card: ./x.png", Tone::Good));
    keys(&mut tree, "sss");
    assert!(
        !tree.take_save_request(),
        "repeats while the notice shows save nothing"
    );
    tree.notice = None;
    keys(&mut tree, "s");
    assert!(tree.take_save_request());
}

#[test]
fn s_typed_into_the_search_or_closing_the_help_saves_nothing() {
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    keys(&mut tree, "/s");
    assert_eq!(tree.search, "s");
    assert!(!tree.take_save_request());
    keys(&mut tree, "\n?s");
    assert!(!tree.take_save_request(), "the help swallows the key");
}

#[test]
fn a_scan_row_that_failed_or_was_skipped_has_no_card_to_save() {
    let dir = scratch("scan-error");
    let mut view = scan_view_with_rows();
    keys(&mut view.tree, "jj");
    view.save_card(&dir);
    assert_eq!(notice_text(&view.tree), "No report to save for this row");
    keys(&mut view.tree, "j");
    view.save_card(&dir);
    assert_eq!(notice_text(&view.tree), "No report to save for this row");
    assert!(saved_cards(&dir).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_scan_row_saves_a_card_that_verifies_even_from_a_row_below_it() {
    let dir = scratch("scan-ok");
    let mut view = scan_view_with_rows();
    view.save_card(&dir);
    assert!(
        notice_text(&view.tree).starts_with("Saved card: "),
        "{}",
        notice_text(&view.tree)
    );
    keys(&mut view.tree, "jlj");
    view.save_card(&dir);
    let files = saved_cards(&dir);
    assert_eq!(files.len(), 2, "{files:?}");
    let verified = mcpgrader_report::card::verify(&std::fs::read(&files[0]).unwrap()).unwrap();
    assert_eq!(verified.data.name, "good-server");
    assert_eq!(
        verified.data.provenance,
        mcpgrader_report::Provenance::SelfGraded
    );
    let verified = mcpgrader_report::card::verify(&std::fs::read(&files[1]).unwrap()).unwrap();
    assert_eq!(verified.data.name, "sloppy-server");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_report_card_from_the_single_view_verifies() {
    let dir = scratch("single");
    let snapshot: Snapshot = serde_json::from_str(GOOD).unwrap();
    let report = report(GOOD);
    let path = crate::card::save_server(&dir, Theme::Light, &report, Some(&snapshot)).unwrap();
    assert_eq!(path.parent(), Some(dir.as_path()));
    let verified = mcpgrader_report::card::verify(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(verified.data.grade.to_string(), report.grade.to_string());
    assert!(verified.data.snapshot_sha256.is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_save_that_fails_says_why_and_stays_in_the_view() {
    let dir = scratch("missing").join("not-there");
    let mut view = scan_view_with_rows();
    view.save_card(&dir);
    let text = notice_text(&view.tree);
    assert!(text.starts_with("Could not save card: "), "{text}");
    assert!(!text.chars().any(char::is_control));
    assert_eq!(view.tree.notice.as_ref().unwrap().seg.tone, Tone::Bad);
}

#[test]
fn the_notice_goes_away_when_its_time_is_up() {
    let mut tree = Tree::for_report(&report(SLOPPY), Glyphs::UNICODE);
    tree.notify(Seg::new("Saved card: ./x.png", Tone::Good));
    let now = Instant::now();
    assert!(!tree.expire_notice(now));
    assert!(tree.notice.is_some());
    assert!(tree.expire_notice(now + Duration::from_secs(5)));
    assert!(tree.notice.is_none());
    assert!(!tree.expire_notice(now + Duration::from_secs(6)));
}

fn notice_frame(seg: Seg, width: u16) -> String {
    let report = report(SLOPPY);
    let mut tree = Tree::for_report(&report, Glyphs::UNICODE);
    tree.notify(seg);
    let screen = Screen {
        header: &[],
        title: "Findings",
        empty: "no findings match",
        status: "",
    };
    draw_frame(&screen, &mut tree, width, 8)
}

#[test]
fn the_key_line_shows_a_saved_card() {
    insta::assert_snapshot!(notice_frame(
        Seg::new(
            "Saved card: ./mcpgrader-card-sloppy-server-20261210-101010.png",
            Tone::Good
        ),
        100
    ));
}

#[test]
fn the_key_line_shows_a_save_error() {
    insta::assert_snapshot!(notice_frame(
        Seg::new(
            "Could not save card: creating the card file: Permission denied (os error 13)",
            Tone::Bad
        ),
        60
    ));
}
