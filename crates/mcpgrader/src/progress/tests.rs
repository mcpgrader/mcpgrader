use super::*;

const TTY: Env = Env {
    stderr_tty: true,
    ci: false,
    term_dumb: false,
};

const UTF8: Look = Look {
    utf8: true,
    color: false,
};
const ASCII_LOOK: Look = Look {
    utf8: false,
    color: false,
};

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn line(status: Status, frame: usize, elapsed: Duration, look: Look) -> String {
    frame_line(status, "gh", frame, elapsed, look, 80)
}

#[test]
fn a_spinner_shows_for_an_interactive_run() {
    assert!(decide(true, &TTY, true, false, false));
}

#[test]
fn a_spinner_never_shows_when_something_else_owns_stderr_or_stdout() {
    let off = |allowed, env: Env, report, verbose, fixtures| {
        assert!(!decide(allowed, &env, report, verbose, fixtures));
    };
    off(false, TTY, true, false, false);
    off(
        true,
        Env {
            stderr_tty: false,
            ..TTY
        },
        true,
        false,
        false,
    );
    off(true, Env { ci: true, ..TTY }, true, false, false);
    off(
        true,
        Env {
            term_dumb: true,
            ..TTY
        },
        true,
        false,
        false,
    );
    off(true, TTY, false, false, false);
    off(true, TTY, true, true, false);
    off(true, TTY, true, false, true);
}

#[test]
fn the_flag_and_the_variable_each_turn_the_spinner_off() {
    assert!(allowed(false, None));
    assert!(!allowed(true, None));
    for off in ["1", "true", "yes", "on", "anything"] {
        assert!(!allowed(false, Some(off)), "{off}");
    }
    for on in ["", "0", "false", "no", "off", " OFF ", "False"] {
        assert!(allowed(false, Some(on)), "{on:?}");
    }
    assert!(!allowed(true, Some("0")));
}

#[test]
fn only_a_terminal_format_without_out_is_a_terminal_report() {
    use crate::Cli;
    use clap::Parser;
    let parse = |args: &[&str]| {
        let mut argv = vec!["mcpgrader"];
        argv.extend_from_slice(args);
        Cli::parse_from(argv)
    };
    assert!(terminal_report(&parse(&["--", "x"]).output));
    assert!(!terminal_report(
        &parse(&["--format", "json", "--", "x"]).output
    ));
    assert!(!terminal_report(
        &parse(&["--out", "r.txt", "--", "x"]).output
    ));
}

#[test]
fn the_mcp_phases_read_as_asked() {
    let text = |phase| describe(Status::Probe(phase), "gh", true);
    assert_eq!(text(Phase::Starting), "Starting server…");
    assert_eq!(text(Phase::Connecting), "Connecting…");
    assert_eq!(text(Phase::ListingTools { count: 0 }), "Listing tools…");
    assert_eq!(
        text(Phase::ListingTools { count: 42 }),
        "Listing tools (42)…"
    );
    assert_eq!(
        text(Phase::ListingPromptsAndResources),
        "Listing prompts and resources…"
    );
    assert_eq!(text(Phase::RawProbes), "Running raw probes…");
    assert_eq!(
        describe(Status::CountingTokens, "", true),
        "Counting tokens…"
    );
    assert_eq!(describe(Status::Grading, "", true), "Grading…");
}

#[test]
fn an_mcp_remote_wait_names_the_limit() {
    assert_eq!(
        describe(
            Status::Probe(Phase::WaitingForLogin { secs: 120 }),
            "",
            true
        ),
        "Waiting for browser login (up to 120s)…"
    );
}

#[test]
fn the_cli_phase_names_the_tool_and_the_count() {
    let status = Status::Probe(Phase::CliCommand {
        index: 3,
        total: 12,
    });
    assert_eq!(
        describe(status, "gh", true),
        "Probing gh help (3/12 commands)…"
    );
}

#[test]
fn elapsed_seconds_appear_after_two_seconds() {
    let status = Status::Grading;
    assert_eq!(
        line(status, 0, Duration::from_millis(1999), UTF8),
        "⠋ Grading…"
    );
    assert_eq!(line(status, 0, secs(2), UTF8), "⠋ Grading… 2s");
    assert_eq!(line(status, 0, secs(75), UTF8), "⠋ Grading… 75s");
}

#[test]
fn the_glyph_cycles_and_a_non_utf8_terminal_gets_ascii() {
    let status = Status::Grading;
    assert_eq!(line(status, 1, secs(0), UTF8), "⠙ Grading…");
    assert_eq!(line(status, 10, secs(0), UTF8), "⠋ Grading…");
    let ascii: Vec<String> = (0..5)
        .map(|frame| line(status, frame, secs(0), ASCII_LOOK))
        .collect();
    assert_eq!(
        ascii,
        [
            "| Grading...",
            "/ Grading...",
            "- Grading...",
            "\\ Grading...",
            "| Grading..."
        ]
    );
    assert!(ascii.iter().all(|line| line.is_ascii()));
}

#[test]
fn colour_is_only_on_the_glyph_and_no_color_still_animates() {
    let coloured = Look {
        utf8: true,
        color: true,
    };
    let on = line(Status::Grading, 0, secs(0), coloured);
    assert!(on.contains('\u{1b}'), "{on:?}");
    assert!(on.ends_with(" Grading…"), "{on:?}");
    let off = line(Status::Grading, 0, secs(0), UTF8);
    assert!(!off.contains('\u{1b}'), "{off:?}");
    assert_ne!(
        line(Status::Grading, 0, secs(0), UTF8),
        line(Status::Grading, 1, secs(0), UTF8)
    );
}

#[test]
fn a_line_never_reaches_the_last_column() {
    let status = Status::Probe(Phase::CliCommand { index: 1, total: 1 });
    let long = "x".repeat(40);
    let text = frame_line(status, &long, 0, secs(30), UTF8, 30);
    assert!(text.chars().count() <= 29, "{text:?}");
    assert!(text.starts_with("⠋ Probing xxx"), "{text:?}");
}
