//! The progress spinner: one line on stderr that names the phase of a probe while
//! the terminal report or the interactive view has nothing to show yet.
//!
//! It draws only for an interactive run (see [`decide`]). The line is cleared when
//! the [`Spinner`] is dropped, however the run ends, so nothing is left in front of
//! the report or the view.

use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anstyle::{AnsiColor, Style};
use mcpgrader_core::excerpt;
use mcpgrader_probe::{Phase, Progress};
use unicode_width::UnicodeWidthChar;

use crate::{ColorMode, Format, OutputArgs, batch, tui};

/// How often the line is redrawn.
const TICK: Duration = Duration::from_millis(100);
/// The elapsed time is shown once a run has taken this long.
const SHOW_ELAPSED_AFTER: Duration = Duration::from_secs(2);
/// The width assumed for a terminal that reports no size.
const DEFAULT_WIDTH: usize = 80;
/// Characters of the tool name in the CLI phase.
const TOOL_CHARS: usize = 40;
const BRAILLE: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const ASCII: [&str; 4] = ["|", "/", "-", "\\"];
/// Back to the start of the line, then clear the whole line.
const CLEAR: &str = "\r\x1b[2K";

/// `--no-progress` or `MCPGRADER_NO_PROGRESS` asked for no spinner.
static OFF: AtomicBool = AtomicBool::new(false);
/// A line is on the screen, so a panic message has to clear it first.
static DRAWN: AtomicBool = AtomicBool::new(false);
static HOOK: Once = Once::new();

/// Whether the user allows a spinner: not with `--no-progress`, and not with
/// `MCPGRADER_NO_PROGRESS` set to anything but empty, `0`, `false`, `no` or `off`.
pub fn allowed(no_progress_flag: bool, env: Option<&str>) -> bool {
    !(no_progress_flag || tui::env_flag_set(env))
}

/// Set once at startup, before any spinner starts.
pub fn set_allowed(allowed: bool) {
    OFF.store(!allowed, Ordering::SeqCst);
}

/// What the environment says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Env {
    pub stderr_tty: bool,
    /// `CI` is set, to anything.
    pub ci: bool,
    /// `TERM` is `dumb`.
    pub term_dumb: bool,
}

impl Env {
    pub fn current() -> Self {
        Self {
            stderr_tty: io::stderr().is_terminal(),
            ci: std::env::var_os("CI").is_some(),
            term_dumb: std::env::var("TERM").is_ok_and(|term| term == "dumb"),
        }
    }
}

/// Whether to draw a spinner. `terminal_report` says the report goes to the terminal
/// (the terminal format, no `--out`), which includes the interactive view. `-v` turns
/// it off because the debug log would interleave, and so do call fixtures, which
/// print a line to stderr before each call.
pub fn decide(
    allowed: bool,
    env: &Env,
    terminal_report: bool,
    verbose: bool,
    fixtures: bool,
) -> bool {
    allowed
        && env.stderr_tty
        && !env.ci
        && !env.term_dumb
        && terminal_report
        && !verbose
        && !fixtures
}

/// Whether the report goes to the terminal in the terminal format.
pub fn terminal_report(output: &OutputArgs) -> bool {
    output.format == Format::Terminal && output.out.is_none()
}

/// What a run is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Probe(Phase),
    CountingTokens,
    Grading,
}

/// The text of a status, without the glyph. `tool` names the command in the CLI phase.
fn describe(status: Status, tool: &str, utf8: bool) -> String {
    let dots = if utf8 { "…" } else { "..." };
    let text = match status {
        Status::Probe(Phase::Starting) => "Starting server".to_string(),
        Status::Probe(Phase::Connecting) => "Connecting".to_string(),
        Status::Probe(Phase::WaitingForLogin { secs }) => {
            format!("Waiting for browser login (up to {secs}s)")
        }
        Status::Probe(Phase::ListingTools { count: 0 }) => "Listing tools".to_string(),
        Status::Probe(Phase::ListingTools { count }) => format!("Listing tools ({count})"),
        Status::Probe(Phase::ListingPromptsAndResources) => {
            "Listing prompts and resources".to_string()
        }
        Status::Probe(Phase::RawProbes) => "Running raw probes".to_string(),
        Status::Probe(Phase::CliCommand { index, total }) => {
            format!("Probing {tool} help ({index}/{total} commands)")
        }
        Status::CountingTokens => "Counting tokens".to_string(),
        Status::Grading => "Grading".to_string(),
    };
    format!("{text}{dots}")
}

/// How the line looks.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// Braille frames and `…`, or ASCII.
    pub utf8: bool,
    /// Colour the glyph. `NO_COLOR` turns it off; the glyph still animates.
    pub color: bool,
}

/// One frame of the line: the glyph, the status, and the elapsed seconds once the run is
/// old enough, cut to `width - 1` columns so it never wraps (a wrapped line cannot be
/// overwritten with `\r`).
fn frame_line(
    status: Status,
    tool: &str,
    frame: usize,
    elapsed: Duration,
    look: Look,
    width: usize,
) -> String {
    let glyph = if look.utf8 {
        BRAILLE[frame % BRAILLE.len()]
    } else {
        ASCII[frame % ASCII.len()]
    };
    let mut text = describe(status, tool, look.utf8);
    if elapsed >= SHOW_ELAPSED_AFTER {
        text.push_str(&format!(" {}s", elapsed.as_secs()));
    }
    let room = width.saturating_sub(3);
    let mut used = 0;
    let body: String = text
        .chars()
        .take_while(|c| {
            used += c.width().unwrap_or(0);
            used <= room
        })
        .collect();
    if look.color {
        let style = Style::new().fg_color(Some(AnsiColor::Cyan.into()));
        format!("{style}{glyph}{style:#} {body}")
    } else {
        format!("{glyph} {body}")
    }
}

struct Shared {
    status: Mutex<Status>,
    stop: AtomicBool,
}

impl Shared {
    fn set(&self, status: Status) {
        if let Ok(mut current) = self.status.lock() {
            *current = status;
        }
    }
}

/// A spinner on stderr. Dropping it stops the ticker and clears the line.
pub struct Spinner {
    shared: Arc<Shared>,
    ticker: Option<JoinHandle<()>>,
    interrupt: Option<tokio::task::JoinHandle<()>>,
}

/// Start a spinner for a run with `tool` as its command, if [`decide`] says so. It says
/// `first` until the probe reports a phase.
pub fn start(
    terminal_report: bool,
    verbose: bool,
    fixtures: bool,
    color: ColorMode,
    tool: &str,
    first: Phase,
) -> Option<Spinner> {
    let wanted = decide(
        !OFF.load(Ordering::SeqCst),
        &Env::current(),
        terminal_report,
        verbose,
        fixtures,
    );
    wanted.then(|| {
        let look = Look {
            utf8: batch::utf8_locale(|key| std::env::var(key).ok()),
            color: match color {
                ColorMode::Always => true,
                ColorMode::Never => false,
                ColorMode::Auto => {
                    anstream::AutoStream::choice(&io::stderr()) != anstream::ColorChoice::Never
                }
            },
        };
        Spinner::start(excerpt(tool, TOOL_CHARS), first, look)
    })
}

impl Spinner {
    fn start(tool: String, first: Phase, look: Look) -> Self {
        HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                if DRAWN.swap(false, Ordering::SeqCst) {
                    let _ = write_stderr(CLEAR);
                }
                previous(info);
            }));
        });
        let shared = Arc::new(Shared {
            status: Mutex::new(Status::Probe(first)),
            stop: AtomicBool::new(false),
        });
        let ticker = {
            let shared = Arc::clone(&shared);
            thread::spawn(move || tick(&shared, &tool, look))
        };
        Self {
            shared,
            ticker: Some(ticker),
            interrupt: None,
        }
    }

    /// Change what the line says.
    pub fn set(&self, status: Status) {
        self.shared.set(status);
    }

    /// From here on, Ctrl-C clears the line and exits with 130, as an interrupt during the
    /// probe does. Call it once the probe is over: while it runs, the probe handles the signal
    /// itself and has a server to stop. Needs a tokio runtime; it is dropped with the spinner.
    pub fn exit_on_ctrl_c(&mut self) {
        if self.interrupt.is_some() || tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.interrupt = Some(tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                shared.stop.store(true, Ordering::SeqCst);
                DRAWN.store(false, Ordering::SeqCst);
                let _ = write_stderr(&format!("{CLEAR}interrupted\n"));
                std::process::exit(i32::from(crate::EXIT_INTERRUPTED));
            }
        }));
    }

    /// A callback for the probe, which reports its phases through it.
    pub fn progress(&self) -> Progress {
        let shared = Arc::clone(&self.shared);
        Progress::new(move |phase| shared.set(Status::Probe(phase)))
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        if let Some(interrupt) = self.interrupt.take() {
            interrupt.abort();
        }
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(ticker) = self.ticker.take() {
            ticker.thread().unpark();
            let _ = ticker.join();
        }
        DRAWN.store(false, Ordering::SeqCst);
        let _ = write_stderr(CLEAR);
    }
}

fn write_stderr(text: &str) -> io::Result<()> {
    let mut err = io::stderr().lock();
    err.write_all(text.as_bytes())?;
    err.flush()
}

fn tick(shared: &Shared, tool: &str, look: Look) {
    let started = Instant::now();
    let mut frame = 0;
    while !shared.stop.load(Ordering::SeqCst) {
        let status = shared
            .status
            .lock()
            .map_or(Status::Grading, |status| *status);
        let width = ratatui::crossterm::terminal::size()
            .map_or(DEFAULT_WIDTH, |(columns, _)| usize::from(columns));
        let width = if width == 0 { DEFAULT_WIDTH } else { width };
        let line = frame_line(status, tool, frame, started.elapsed(), look, width);
        DRAWN.store(true, Ordering::SeqCst);
        if write_stderr(&format!("\r{line}\x1b[K")).is_err() {
            return;
        }
        frame += 1;
        thread::park_timeout(TICK);
    }
}

#[cfg(test)]
mod tests;
