//! The interactive terminal view: a collapsible tree of a report, or a live list of
//! the servers of `scan --grade` and `batch`.
//!
//! It runs only on a terminal (see [`decide`]), takes over the alternate screen,
//! and gives the terminal back through [`TerminalGuard`] however it ends. The
//! caller prints the normal summary afterwards, so nothing is lost.

mod cli;
mod draw;
mod model;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::io::{self, IsTerminal, Stdout, Write};
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;
use mcpgrader_checks::Grade;
use mcpgrader_core::{CliSnapshot, Snapshot, clean, excerpt};
use mcpgrader_report::{Bucket, CliReport, Report, Theme};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{self, DisableMouseCapture, EnableMouseCapture};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::batch::{self, Finished, Job, Status};
use crate::card;
use crate::render::{Glyphs, bar, cap_lines, performance_detail};
pub use cli::cli_header;
use draw::Screen;
use model::{FilterKind, Flow, Seg, Tone, Tree, server_nodes};

/// How often the view looks for a key or new rows.
const POLL: Duration = Duration::from_millis(100);
/// Characters of the server name and version in the header.
const SERVER_CHARS: usize = 60;
const VERSION_CHARS: usize = 30;
const BAR_WIDTH: usize = 20;
/// Characters of an error shown after "Could not save card".
const SAVE_ERROR_CHARS: usize = 120;
/// Cards are saved in the current directory.
const CARD_DIR: &str = ".";

/// What the flags ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto,
    On,
    Off,
}

impl Mode {
    pub fn from_flags(interactive: bool, no_interactive: bool) -> Self {
        match (interactive, no_interactive) {
            (true, _) => Self::On,
            (_, true) => Self::Off,
            _ => Self::Auto,
        }
    }
}

/// What the environment says about the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Env {
    pub stdout_tty: bool,
    pub stdin_tty: bool,
    /// `CI` is set, to anything.
    pub ci: bool,
    /// `TERM` is `dumb`.
    pub term_dumb: bool,
}

impl Env {
    pub fn current() -> Self {
        Self {
            stdout_tty: io::stdout().is_terminal(),
            stdin_tty: io::stdin().is_terminal(),
            ci: std::env::var_os("CI").is_some(),
            term_dumb: std::env::var("TERM").is_ok_and(|term| term == "dumb"),
        }
    }
}

/// Whether to open the interactive view. `plain_output` says the report goes to
/// the terminal, in the terminal format, and not to a file. `-v` turns automatic
/// mode off and is a usage error with `--interactive`: its debug log would be
/// drawn over the screen.
pub fn decide(mode: Mode, env: &Env, plain_output: bool, verbose: bool) -> Result<bool, String> {
    match mode {
        Mode::Off => Ok(false),
        Mode::On if verbose => Err(
            "--interactive cannot be combined with -v: the debug log would draw over the screen"
                .to_string(),
        ),
        Mode::On if !plain_output => {
            Err("--interactive needs the terminal report format and no --out".to_string())
        }
        Mode::On if !(env.stdout_tty && env.stdin_tty) => {
            Err("--interactive needs a terminal: stdin and stdout must both be TTYs".to_string())
        }
        Mode::On => Ok(true),
        Mode::Auto => Ok(env.stdout_tty
            && env.stdin_tty
            && !env.ci
            && !env.term_dumb
            && plain_output
            && !verbose),
    }
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static HOOK: Once = Once::new();
/// `--no-mouse` or `MCPGRADER_NO_MOUSE` asked for no mouse capture.
static MOUSE_OFF: AtomicBool = AtomicBool::new(false);
/// Mouse capture was switched on, and [`restore`] has to switch it off.
static MOUSE_ON: AtomicBool = AtomicBool::new(false);

/// Whether the mouse is captured: not when `--no-mouse` is given, and not when
/// `MCPGRADER_NO_MOUSE` is set to anything but empty, `0`, `false`, `no` or `off`.
/// Either one turns it off; there is no way to turn it back on over the other.
pub fn mouse_enabled(no_mouse_flag: bool, env: Option<&str>) -> bool {
    !(no_mouse_flag || env_flag_set(env))
}

/// Whether an `MCPGRADER_NO_*` variable asks for the feature to be off: it is set to
/// anything but empty, `0`, `false`, `no` or `off`.
pub fn env_flag_set(env: Option<&str>) -> bool {
    env.is_some_and(|value| {
        !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "" | "0" | "false" | "no" | "off"
        )
    })
}

/// Set once at startup, before any view opens.
pub fn set_mouse(enabled: bool) {
    MOUSE_OFF.store(!enabled, Ordering::SeqCst);
}

/// What opening the view writes: the alternate screen, then mouse capture.
fn enter_sequence(out: &mut impl Write, mouse: bool) -> io::Result<()> {
    execute!(out, EnterAlternateScreen)?;
    if mouse {
        execute!(out, EnableMouseCapture)?;
    }
    Ok(())
}

/// What closing the view writes: mouse capture off first, then the main screen
/// and the cursor. Every step is tried even when one fails.
fn leave_sequence(out: &mut impl Write, mouse: bool) {
    if mouse {
        let _ = execute!(out, DisableMouseCapture);
    }
    let _ = execute!(out, LeaveAlternateScreen, ratatui::crossterm::cursor::Show);
}

/// Leave raw mode, mouse capture and the alternate screen, if they are on.
fn restore() {
    if ACTIVE.swap(false, Ordering::SeqCst) {
        let _ = disable_raw_mode();
        leave_sequence(&mut io::stdout(), MOUSE_ON.swap(false, Ordering::SeqCst));
    }
}

/// Owns the terminal while the view is open. Dropping it, on any exit including
/// an error or a panic, gives the terminal back.
struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> io::Result<(Self, Terminal<CrosstermBackend<Stdout>>)> {
        HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                restore();
                previous(info);
            }));
        });
        enable_raw_mode()?;
        ACTIVE.store(true, Ordering::SeqCst);
        let guard = Self;
        let mouse = !MOUSE_OFF.load(Ordering::SeqCst);
        MOUSE_ON.store(mouse, Ordering::SeqCst);
        enter_sequence(&mut io::stdout(), mouse)?;
        let terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
        Ok((guard, terminal))
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore();
    }
}

/// Green for A and B, yellow for C and D, red for F.
fn grade_tone(grade: Grade) -> Tone {
    match grade {
        Grade::A | Grade::B => Tone::Good,
        Grade::C | Grade::D => Tone::Warn,
        Grade::F => Tone::BadBold,
    }
}

fn plain(text: impl Into<String>) -> Seg {
    Seg::new(text, Tone::Plain)
}

/// The lines above the tree of a single server: name and grade, the score bars,
/// caps, why not A, and the migration readiness.
pub fn report_header(report: &Report, glyphs: Glyphs) -> Vec<Vec<Seg>> {
    let mut lines: Vec<Vec<Seg>> = Vec::new();
    let server = if report.server.name.is_empty() {
        "(unnamed server)".to_string()
    } else {
        format!(
            "{} {}",
            excerpt(&report.server.name, SERVER_CHARS),
            excerpt(&report.server.version, VERSION_CHARS)
        )
    };
    lines.push(vec![
        plain("  "),
        Seg::new(server, Tone::Bold),
        plain("   Grade  "),
        Seg::new(report.grade.to_string(), grade_tone(report.grade)),
        plain(format!("  ({})", report.score)),
    ]);
    lines.push(Vec::new());
    for error in &report.probe_errors {
        lines.push(vec![
            Seg::new("  ! ", Tone::Bad),
            Seg::new(clean(error), Tone::Bad),
        ]);
    }
    let bars = [
        (
            "Spec",
            Some(report.scores.spec),
            report.bucket_summary(Bucket::Spec),
        ),
        (
            "Quality",
            report.scores.quality,
            if report.scores.quality.is_some() {
                report.bucket_summary(Bucket::Quality)
            } else {
                "no tools to grade".to_string()
            },
        ),
        (
            "Security",
            Some(report.scores.security),
            report.bucket_summary(Bucket::Security),
        ),
        (
            "Performance",
            Some(report.scores.performance),
            performance_detail(report),
        ),
    ];
    for (label, score, detail) in bars {
        let mut line = vec![Seg::new(format!("  {label:<12}  "), Tone::Plain)];
        match score {
            Some(score) => {
                let tone = Tone::of_score(score);
                line.push(Seg::new(format!("{score:>3}"), tone));
                line.push(plain("  "));
                line.push(Seg::new(bar(score, BAR_WIDTH, glyphs), tone));
            }
            None => line.push(Seg::new("n/a", Tone::Dim)),
        }
        line.push(plain(format!("  {detail}")));
        lines.push(line);
    }
    lines.push(Vec::new());
    if !report.why_not_a.is_empty() {
        lines.push(vec![Seg::new("  Why not A", Tone::Bold)]);
        for reason in &report.why_not_a {
            lines.push(vec![plain(format!("  - {}", clean(reason)))]);
        }
    }
    if !report.caps.is_empty() {
        lines.push(vec![Seg::new("  Caps", Tone::Bold)]);
        for cap in cap_lines(&report.caps, report.grade) {
            lines.push(vec![Seg::new(format!("  {}", clean(&cap)), Tone::Bad)]);
        }
    }
    if let Some(summary) = report.override_summary() {
        let file = report.config_file.as_deref().unwrap_or("the config");
        lines.push(vec![Seg::new(
            format!(
                "  Severity overrides from {}: {}",
                clean(file),
                clean(&summary)
            ),
            Tone::Warn,
        )]);
    }
    if let Some(summary) = report.fail_under_summary() {
        lines.push(vec![Seg::new(format!("  {}", clean(&summary)), Tone::Warn)]);
    }
    lines.push(vec![Seg::new(
        format!(
            "  Migration readiness for {}: {}/{}",
            clean(&report.migration.target),
            report.migration.passed,
            report.migration.total
        ),
        Tone::Dim,
    )]);
    lines.push(vec![Seg::new(
        format!("  {}", report.migration_note()),
        Tone::Dim,
    )]);
    lines
}

/// Show one server's report until the user quits. `s` saves its card.
pub fn view_report(
    report: &Report,
    snapshot: &Snapshot,
    theme: Theme,
    utf8: bool,
) -> io::Result<()> {
    let glyphs = Glyphs::new(utf8);
    show(
        &report_header(report, glyphs),
        Tree::for_report(report, glyphs),
        |dir| card::save_server(dir, theme, report, Some(snapshot)),
    )
}

/// Show the report of a `cli` run until the user quits. `s` saves its card.
pub fn view_cli_report(
    report: &CliReport,
    snapshot: &CliSnapshot,
    theme: Theme,
    utf8: bool,
) -> io::Result<()> {
    let glyphs = Glyphs::new(utf8);
    show(
        &cli_header(report, glyphs),
        Tree::for_cli_report(report, glyphs),
        |dir| card::save_cli(dir, theme, report, snapshot),
    )
}

/// What the key line says about a card that was, or was not, saved. The text is cleaned and cut:
/// an error can quote a path.
fn card_notice(saved: anyhow::Result<PathBuf>) -> Seg {
    match saved {
        Ok(path) => Seg::new(
            format!(
                "Saved card: {}",
                clean(&excerpt(&path.display().to_string(), SAVE_ERROR_CHARS))
            ),
            Tone::Good,
        ),
        Err(error) => Seg::new(
            format!(
                "Could not save card: {}",
                clean(&excerpt(&format!("{error:#}"), SAVE_ERROR_CHARS))
            ),
            Tone::Bad,
        ),
    }
}

fn show(
    header: &[Vec<Seg>],
    mut tree: Tree,
    save: impl Fn(&Path) -> anyhow::Result<PathBuf>,
) -> io::Result<()> {
    let screen = Screen {
        header,
        title: "Findings",
        empty: "no findings match",
        status: "",
    };
    let (_guard, mut terminal) = TerminalGuard::enter()?;
    tree.mouse = MOUSE_ON.load(Ordering::SeqCst);
    let mut dirty = true;
    loop {
        if dirty {
            terminal.draw(|frame| draw::render(frame, &screen, &mut tree))?;
            dirty = false;
        }
        if event::poll(POLL)? {
            match drain_input(&mut tree)? {
                Flow::Quit => return Ok(()),
                Flow::Continue => dirty = true,
                Flow::Idle => {}
            }
        }
        if tree.take_save_request() {
            tree.notify(card_notice(save(Path::new(CARD_DIR))));
            dirty = true;
        }
        dirty |= tree.expire_notice(Instant::now());
    }
}

/// Handle every queued event, so a burst of mouse moves is one wake-up. Stops
/// at a quit; `Continue` means something may have changed.
fn drain_input(tree: &mut Tree) -> io::Result<Flow> {
    let mut flow = Flow::Idle;
    loop {
        match tree.handle_input(event::read()?) {
            Flow::Quit => return Ok(Flow::Quit),
            Flow::Continue => flow = Flow::Continue,
            Flow::Idle => {}
        }
        if !event::poll(Duration::ZERO)? {
            return Ok(flow);
        }
    }
}

/// A server that finished, sent from a grading task to the view.
pub struct RowUpdate {
    pub label: String,
    pub entry: Value,
    pub report: Option<Box<Report>>,
    pub detail: Option<String>,
}

pub enum Event {
    Row(Box<RowUpdate>),
    /// Every job ended. `stopped` is true when the run was cut short.
    Done {
        stopped: bool,
    },
}

/// The live list of a scan or batch.
struct ScanView {
    tree: Tree,
    total: usize,
    finished: usize,
    failed: usize,
    done: bool,
    utf8: bool,
    /// The card data of each graded server (a few hundred bytes, not the whole report), by the
    /// index of its row in the tree. An error is kept as its message and shown on `s`.
    cards: HashMap<usize, Result<mcpgrader_report::CardData, String>>,
}

impl ScanView {
    fn new(total: usize, utf8: bool) -> Self {
        Self {
            tree: Tree::new(FilterKind::Failures, Glyphs::new(utf8)),
            total,
            finished: 0,
            failed: 0,
            done: false,
            utf8,
            cards: HashMap::new(),
        }
    }

    fn apply(&mut self, update: RowUpdate) {
        let status = Status::of(&update.entry);
        self.finished += 1;
        self.failed += usize::from(status == Status::Failed);
        let row = self.tree.push_server(server_nodes(
            &update.label,
            &update.entry,
            update.report.as_deref(),
            update.detail.as_deref(),
            self.utf8,
        ));
        if let Some(report) = update.report {
            let data = card::server_data(&report, None).map_err(|e| format!("{e:#}"));
            self.cards.insert(row, data);
        }
    }

    /// Save the card of the selected server in `dir`, and say how it went. A row that failed or
    /// was skipped has no report.
    fn save_card(&mut self, dir: &Path) {
        let data = self
            .tree
            .selected_root()
            .and_then(|row| self.cards.get(&row));
        let notice = match data {
            Some(Ok(data)) => card_notice(card::save(dir, data, Theme::Dark)),
            Some(Err(error)) => card_notice(Err(anyhow::anyhow!("{error}"))),
            None => Seg::new("No report to save for this row", Tone::Warn),
        };
        self.tree.notify(notice);
    }

    fn header(&self, tick: usize) -> Vec<Vec<Seg>> {
        let spinner = if self.utf8 {
            ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
        } else {
            ["-", "\\", "|", "/", "-", "\\", "|", "/", "-", "\\"]
        }[tick % 10];
        let mut line = vec![
            plain("  "),
            Seg::new("mcpgrader", Tone::Bold),
            plain(format!("   {}/{} graded", self.finished, self.total)),
        ];
        if self.failed > 0 {
            line.push(Seg::new(format!("  ({} failed)", self.failed), Tone::Bad));
        }
        line.push(if self.done {
            Seg::new("   done, press q to leave", Tone::Dim)
        } else {
            Seg::new(format!("   {spinner} grading"), Tone::Dim)
        });
        vec![line]
    }
}

/// Run the scan view until the user quits, or the run is cut short.
fn scan_view(
    mut terminal: Terminal<CrosstermBackend<Stdout>>,
    mut events: UnboundedReceiver<Event>,
    total: usize,
    utf8: bool,
) -> io::Result<()> {
    let mut view = ScanView::new(total, utf8);
    view.tree.mouse = MOUSE_ON.load(Ordering::SeqCst);
    let started = Instant::now();
    let mut last_tick = usize::MAX;
    let mut dirty = true;
    loop {
        let mut stopped = false;
        while let Ok(event) = events.try_recv() {
            match event {
                Event::Row(update) => {
                    view.apply(*update);
                    dirty = true;
                }
                Event::Done { stopped: cut } => {
                    dirty = true;
                    view.done = true;
                    stopped = cut;
                }
            }
        }
        if stopped {
            return Ok(());
        }
        // The spinner follows the clock, so input never speeds it up.
        let tick = usize::try_from(started.elapsed().as_millis() / POLL.as_millis()).unwrap_or(0);
        if dirty || tick != last_tick {
            let header = view.header(tick);
            let screen = Screen {
                header: &header,
                title: "Servers",
                empty: if view.done {
                    "no servers match"
                } else {
                    "waiting for the first server to finish"
                },
                status: "",
            };
            terminal.draw(|frame| draw::render(frame, &screen, &mut view.tree))?;
            dirty = false;
            last_tick = tick;
        }
        if event::poll(POLL)? {
            match drain_input(&mut view.tree)? {
                Flow::Quit => return Ok(()),
                Flow::Continue => dirty = true,
                Flow::Idle => {}
            }
        }
        if view.tree.take_save_request() {
            view.save_card(Path::new(CARD_DIR));
            dirty = true;
        }
        dirty |= view.tree.expire_notice(Instant::now());
    }
}

/// [`batch::run_jobs`] with the live list on screen. `known` are rows that are
/// already settled, such as servers that are skipped. Quitting the view stops
/// the grading the way Ctrl-C does: each probe ends and its process group is
/// killed.
pub(crate) async fn run_jobs(
    jobs: Vec<Job>,
    out: Option<PathBuf>,
    parallel: u64,
    verbose: bool,
    known: Vec<RowUpdate>,
) -> anyhow::Result<Finished> {
    let utf8 = batch::utf8_locale(|key| std::env::var(key).ok());
    let total = jobs.len() + known.len();
    let (guard, terminal) = match TerminalGuard::enter() {
        Ok(entered) => entered,
        Err(error) => {
            eprintln!("warning: interactive view unavailable: {error}");
            return batch::run_jobs(jobs, out, parallel, verbose, None).await;
        }
    };
    let (sender, receiver) = unbounded_channel();
    for row in known {
        let _ = sender.send(Event::Row(Box::new(row)));
    }
    let mut view = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        scan_view(terminal, receiver, total, utf8)
    });
    let grading = batch::run_jobs(jobs, out, parallel, verbose, Some(sender.clone()));
    tokio::pin!(grading);
    let (finished, shown) = tokio::select! {
        finished = &mut grading => {
            let stopped = finished.as_ref().map_or(true, |finished| finished.stopped);
            let _ = sender.send(Event::Done { stopped });
            (finished, (&mut view).await)
        }
        shown = &mut view => {
            mcpgrader_probe::request_shutdown();
            (grading.await, shown)
        }
    };
    shown
        .context("the interactive view panicked")?
        .context("the interactive view failed")?;
    finished
}
