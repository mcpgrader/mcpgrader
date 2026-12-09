//! The interactive view on a real (pseudo) terminal: how it opens, how it gives the
//! terminal back, and what quitting a live `batch` does to the servers it started.
//!
//! The binary runs under a pty from `portable-pty`, so crossterm sees a TTY on
//! stdin and stdout. The tests send keys through the master side and look at the
//! bytes the program wrote. Every wait has a deadline, and a child that outlives
//! its test is killed, so a broken view fails the test and never hangs it.

#![cfg(unix)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, PtySize, native_pty_system};
use serde_json::Value;

/// How long any single wait may take before the test fails.
const WAIT: Duration = Duration::from_secs(20);

const ENTER_ALT: &[u8] = b"\x1b[?1049h";
const LEAVE_ALT: &[u8] = b"\x1b[?1049l";
const MOUSE_ON: &[u8] = b"\x1b[?1000h";
const MOUSE_OFF: &[u8] = b"\x1b[?1000l";
const SHOW_CURSOR: &[u8] = b"\x1b[?25h";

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

/// Path of the `fixture-server` binary, built (or refreshed) first.
fn fixture_server() -> PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            let output = Command::new(cargo)
                .args([
                    "build",
                    "-q",
                    "-p",
                    "mcpgrader-fixture-server",
                    "--message-format=json",
                ])
                .output()
                .expect("failed to run cargo build");
            assert!(output.status.success(), "building fixture-server failed");
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .find_map(|msg| {
                    let is_fixture = msg["target"]["name"] == "fixture-server";
                    let exe = msg["executable"].as_str()?;
                    is_fixture.then(|| PathBuf::from(exe))
                })
                .expect("cargo did not report the fixture-server executable")
        })
        .clone()
}

/// The program under a pty. Dropping it kills the child if it is still running.
struct Session {
    child: Box<dyn Child + Send + Sync>,
    writer: Box<dyn Write + Send>,
    output: Arc<Mutex<Vec<u8>>>,
    reader_done: Arc<AtomicBool>,
    // Keeps the master open until the session ends.
    _master: Box<dyn portable_pty::MasterPty + Send>,
}

impl Session {
    fn start(args: &[&str], extra_env: &[(&str, &str)]) -> Self {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 30,
                cols: 100,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("could not open a pty");
        let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_mcpgrader"));
        command.args(args);
        command.cwd(env!("CARGO_TARGET_TMPDIR"));
        // Do not let the machine running the tests decide how the view behaves.
        for key in [
            "CI",
            "NO_COLOR",
            "MCPGRADER_NO_MOUSE",
            "MCPGRADER_NO_PROGRESS",
        ] {
            command.env_remove(key);
        }
        command.env("TERM", "xterm-256color");
        command.env("LANG", "en_US.UTF-8");
        for (key, value) in extra_env {
            command.env(key, value);
        }
        let child = pair.slave.spawn_command(command).expect("spawn failed");
        // Only the child may hold the slave, or the reader never sees the end.
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().expect("pty reader");
        let writer = pair.master.take_writer().expect("pty writer");
        let output = Arc::new(Mutex::new(Vec::new()));
        let reader_done = Arc::new(AtomicBool::new(false));
        {
            let output = Arc::clone(&output);
            let reader_done = Arc::clone(&reader_done);
            std::thread::spawn(move || {
                let mut chunk = [0u8; 4096];
                // An error is how a pty reports that the child is gone.
                while let Ok(n) = reader.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    output.lock().unwrap().extend_from_slice(&chunk[..n]);
                }
                reader_done.store(true, Ordering::SeqCst);
            });
        }
        Self {
            child,
            writer,
            output,
            reader_done,
            _master: pair.master,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        self.output.lock().unwrap().clone()
    }

    /// Wait until the output contains `needle`; the whole output is shown when it does not.
    fn wait_for(&self, needle: &[u8]) {
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline {
            if find(&self.bytes(), needle, 0).is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!(
            "timed out waiting for {:?}; output so far: {:?}",
            String::from_utf8_lossy(needle),
            String::from_utf8_lossy(&self.bytes())
        );
    }

    fn send(&mut self, keys: &[u8]) {
        self.writer.write_all(keys).expect("write to the pty");
        self.writer.flush().expect("flush the pty");
    }

    /// Send one key at a time, so a lone Escape is not read as the start of an
    /// escape sequence.
    fn type_keys(&mut self, keys: &[&[u8]]) {
        for key in keys {
            self.send(key);
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    /// Wait for the exit code, then for the rest of the output to arrive.
    fn finish(&mut self) -> (u32, Vec<u8>) {
        let deadline = Instant::now() + WAIT;
        let code = loop {
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                break status.exit_code();
            }
            assert!(
                Instant::now() < deadline,
                "mcpgrader did not exit; output: {:?}",
                String::from_utf8_lossy(&self.bytes())
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        let drain = Instant::now() + Duration::from_secs(3);
        while !self.reader_done.load(Ordering::SeqCst) && Instant::now() < drain {
            std::thread::sleep(Duration::from_millis(20));
        }
        (code, self.bytes())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
        }
    }
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| at + from)
}

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    let mut n = 0;
    let mut from = 0;
    while let Some(at) = find(haystack, needle, from) {
        n += 1;
        from = at + needle.len();
    }
    n
}

/// Position of `needle`, with a message that shows the output when it is missing.
fn at(out: &[u8], needle: &[u8], from: usize) -> usize {
    find(out, needle, from).unwrap_or_else(|| {
        panic!(
            "{:?} missing after byte {from}; output: {:?}",
            String::from_utf8_lossy(needle),
            String::from_utf8_lossy(out)
        )
    })
}

fn check_args<'a>(snapshot: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "check",
        "--no-config",
        "--snapshot",
        snapshot,
        "--interactive",
    ];
    args.extend_from_slice(extra);
    args
}

/// Open the sloppy snapshot in the view, wait for the first frame, send `keys`,
/// and return the exit code and everything written.
fn run_check(extra: &[&str], extra_env: &[(&str, &str)], keys: &[u8]) -> (u32, Vec<u8>) {
    let snapshot = fixture("sloppy.json");
    let args = check_args(snapshot.to_str().unwrap(), extra);
    let mut session = Session::start(&args, extra_env);
    // "Findings" is the title of the table, so the first frame has been drawn.
    session.wait_for(b"Findings");
    session.send(keys);
    session.finish()
}

#[test]
fn quitting_with_q_restores_the_terminal_in_order_and_prints_the_summary() {
    let (code, out) = run_check(&[], &[], b"q");
    assert_eq!(
        code,
        0,
        "exit code; output: {:?}",
        String::from_utf8_lossy(&out)
    );

    let enter = at(&out, ENTER_ALT, 0);
    let mouse_on = at(&out, MOUSE_ON, enter);
    let mouse_off = at(&out, MOUSE_OFF, mouse_on);
    let leave = at(&out, LEAVE_ALT, mouse_off);
    assert!(
        find(&out, SHOW_CURSOR, leave).is_some(),
        "the cursor must be shown again after the alternate screen is left"
    );
    assert_eq!(count(&out, ENTER_ALT), 1, "alternate screen entered once");
    assert_eq!(count(&out, LEAVE_ALT), 1, "alternate screen left once");
    assert_eq!(count(&out, MOUSE_ON), 1, "mouse capture enabled once");
    assert_eq!(count(&out, MOUSE_OFF), 1, "mouse capture disabled once");

    // The normal report is printed on the main screen once the view is gone.
    let summary = String::from_utf8_lossy(&out[leave..]);
    assert!(
        summary.contains("Grade"),
        "the plain summary must follow the view; got {summary:?}"
    );
}

#[test]
fn quitting_the_cli_view_restores_the_terminal_and_prints_the_report() {
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/cli/good");
    let mut session = Session::start(&["cli", "--interactive", "--", tool.to_str().unwrap()], &[]);
    session.wait_for(b"Findings");
    session.send(b"q");
    let (code, out) = session.finish();
    assert_eq!(
        code,
        0,
        "exit code; output: {:?}",
        String::from_utf8_lossy(&out)
    );
    let enter = at(&out, ENTER_ALT, 0);
    let mouse_on = at(&out, MOUSE_ON, enter);
    let mouse_off = at(&out, MOUSE_OFF, mouse_on);
    let leave = at(&out, LEAVE_ALT, mouse_off);
    assert!(find(&out, SHOW_CURSOR, leave).is_some());
    assert_eq!(count(&out, ENTER_ALT), 1, "alternate screen entered once");
    assert_eq!(count(&out, LEAVE_ALT), 1, "alternate screen left once");
    let summary = String::from_utf8_lossy(&out[leave..]);
    assert!(
        summary.contains("CLI grade"),
        "the plain report must follow the view; got {summary:?}"
    );
}

#[test]
fn ctrl_c_quits_the_view_and_restores_the_terminal() {
    let (code, out) = run_check(&[], &[], b"\x03");
    assert_eq!(
        code,
        0,
        "Ctrl-C in the view is a quit; output: {:?}",
        String::from_utf8_lossy(&out)
    );
    let enter = at(&out, ENTER_ALT, 0);
    let mouse_on = at(&out, MOUSE_ON, enter);
    let mouse_off = at(&out, MOUSE_OFF, mouse_on);
    let leave = at(&out, LEAVE_ALT, mouse_off);
    assert!(
        String::from_utf8_lossy(&out[leave..]).contains("Grade"),
        "the plain summary must follow the view"
    );
}

#[test]
fn escape_also_quits() {
    let (code, out) = run_check(&[], &[], b"\x1b");
    assert_eq!(
        code,
        0,
        "exit code; output: {:?}",
        String::from_utf8_lossy(&out)
    );
    at(&out, LEAVE_ALT, 0);
}

#[test]
fn keys_before_quitting_do_not_leave_the_terminal_in_the_view() {
    // Move, expand, open the help, close it, then quit: the sequence a user types.
    let snapshot = fixture("sloppy.json");
    let args = check_args(snapshot.to_str().unwrap(), &[]);
    let mut session = Session::start(&args, &[]);
    session.wait_for(b"Findings");
    session.type_keys(&[b"j", b"j", b"\r", b"?", b"x", b"q"]);
    let (code, out) = session.finish();
    assert_eq!(
        code,
        0,
        "exit code; output: {:?}",
        String::from_utf8_lossy(&out)
    );
    assert_eq!(count(&out, ENTER_ALT), 1);
    assert_eq!(count(&out, LEAVE_ALT), 1);
}

#[test]
fn no_mouse_flag_never_writes_a_mouse_sequence() {
    let (code, out) = run_check(&["--no-mouse"], &[], b"q");
    assert_eq!(
        code,
        0,
        "exit code; output: {:?}",
        String::from_utf8_lossy(&out)
    );
    at(&out, ENTER_ALT, 0);
    at(&out, LEAVE_ALT, 0);
    for (name, sequence) in [
        ("1000", &b"\x1b[?1000"[..]),
        ("1002", b"\x1b[?1002"),
        ("1003", b"\x1b[?1003"),
        ("1006", b"\x1b[?1006"),
        ("1015", b"\x1b[?1015"),
    ] {
        assert!(
            find(&out, sequence, 0).is_none(),
            "mouse mode {name} must not be touched with --no-mouse; output: {:?}",
            String::from_utf8_lossy(&out)
        );
    }
}

#[test]
fn the_environment_variable_turns_the_mouse_off_too() {
    let (code, out) = run_check(&[], &[("MCPGRADER_NO_MOUSE", "1")], b"q");
    assert_eq!(code, 0);
    at(&out, ENTER_ALT, 0);
    assert!(
        find(&out, b"\x1b[?1000", 0).is_none(),
        "MCPGRADER_NO_MOUSE=1 must keep the mouse uncaptured; output: {:?}",
        String::from_utf8_lossy(&out)
    );
}

#[test]
fn a_false_looking_environment_value_keeps_the_mouse_on() {
    let (code, out) = run_check(&[], &[("MCPGRADER_NO_MOUSE", "0")], b"q");
    assert_eq!(code, 0);
    at(&out, MOUSE_ON, 0);
    at(&out, MOUSE_OFF, 0);
}

/// A batch of one fast server and one that sleeps in its startup, written to a
/// fresh directory. `marker` is a number that is only in the slow server's command
/// line, so `pgrep` can tell whether it is still running.
fn batch_file(dir: &Path, marker: &str) -> PathBuf {
    let server = fixture_server();
    let tools = fixture("good.json");
    let file = dir.join("servers.toml");
    std::fs::write(
        &file,
        format!(
            "[[server]]\nname = \"first\"\ncommand = [{server:?}, \"--tools\", {tools:?}]\n\
             args = {{ no_raw = true }}\n\n\
             [[server]]\nname = \"slow\"\n\
             command = [{server:?}, \"--tools\", {tools:?}, \"--startup-delay-ms\", \"{marker}\"]\n",
            server = server.to_str().unwrap(),
            tools = tools.to_str().unwrap(),
        ),
    )
    .unwrap();
    file
}

fn still_running(marker: &str) -> bool {
    Command::new("pgrep")
        .args(["-f", &format!("startup-delay-ms {marker}")])
        .stdout(std::process::Stdio::null())
        .status()
        .expect("failed to run pgrep")
        .success()
}

#[test]
fn quitting_a_running_batch_exits_130_and_leaves_no_server_behind() {
    // Unlikely to be in the command line of anything else on the machine.
    let marker = "60113";
    let dir = scratch("tui-pty-batch");
    let servers = batch_file(&dir, marker);
    let out_dir = dir.join("out");
    let mut session = Session::start(
        &[
            "batch",
            servers.to_str().unwrap(),
            "--out",
            out_dir.to_str().unwrap(),
            "--interactive",
        ],
        &[],
    );
    session.wait_for(ENTER_ALT);
    // The first server is graded, the slow one is started and is sleeping.
    let deadline = Instant::now() + WAIT;
    while !out_dir.join("first/report.json").is_file() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        out_dir.join("first/report.json").is_file(),
        "the fast server was never graded"
    );
    let deadline = Instant::now() + WAIT;
    while !still_running(marker) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(still_running(marker), "the slow server never started");

    session.send(b"q");
    let (code, out) = session.finish();
    assert_eq!(
        code,
        130,
        "quitting a running batch is an interruption; output: {:?}",
        String::from_utf8_lossy(&out)
    );
    let leave = at(&out, LEAVE_ALT, 0);
    at(&out, MOUSE_OFF, 0);
    assert!(leave > at(&out, ENTER_ALT, 0));

    let deadline = Instant::now() + Duration::from_secs(5);
    while still_running(marker) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        !still_running(marker),
        "the server started by the batch survived quitting the view"
    );

    let index: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(out_dir.join("index.json")).unwrap())
            .unwrap();
    let names: Vec<&str> = index.iter().filter_map(|e| e["name"].as_str()).collect();
    assert_eq!(
        names,
        ["first"],
        "only the finished server is in the index of an interrupted batch"
    );
}

#[test]
fn ctrl_c_in_a_running_batch_view_behaves_like_q() {
    let marker = "60114";
    let dir = scratch("tui-pty-batch-ctrl-c");
    let servers = batch_file(&dir, marker);
    let out_dir = dir.join("out");
    let mut session = Session::start(
        &[
            "batch",
            servers.to_str().unwrap(),
            "--out",
            out_dir.to_str().unwrap(),
            "--interactive",
            "--no-mouse",
        ],
        &[],
    );
    session.wait_for(ENTER_ALT);
    let deadline = Instant::now() + WAIT;
    while !still_running(marker) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(still_running(marker), "the slow server never started");

    session.send(b"\x03");
    let (code, out) = session.finish();
    assert_eq!(code, 130, "output: {:?}", String::from_utf8_lossy(&out));
    at(&out, LEAVE_ALT, 0);
    assert!(
        find(&out, b"\x1b[?1000", 0).is_none(),
        "--no-mouse also applies to the live view"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while still_running(marker) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        !still_running(marker),
        "the server survived Ctrl-C in the view"
    );
}

/// Arguments that grade the fixture server (slow to start, so the spinner draws) in the
/// plain terminal format.
fn grade_args(extra: &[&str]) -> Vec<String> {
    let server = fixture_server();
    let tools = fixture("good.json");
    let mut args: Vec<String> = ["--no-config", "--no-interactive"]
        .into_iter()
        .chain(extra.iter().copied())
        .map(String::from)
        .collect();
    args.extend(
        [
            "--",
            server.to_str().unwrap(),
            "--tools",
            tools.to_str().unwrap(),
            "--startup-delay-ms",
            "600",
        ]
        .map(String::from),
    );
    args
}

fn grade_under_a_pty(extra: &[&str], env: &[(&str, &str)]) -> (u32, Vec<u8>) {
    let args = grade_args(extra);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    Session::start(&refs, env).finish()
}

/// Whether `text` holds a braille spinner frame.
fn has_braille(text: &str) -> bool {
    text.chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c))
}

const CLEAR_LINE: &[u8] = b"\r\x1b[2K";

#[test]
fn a_terminal_report_run_draws_a_spinner_and_clears_it_before_the_report() {
    let (code, out) = grade_under_a_pty(&[], &[]);
    let text = String::from_utf8_lossy(&out);
    assert_eq!(code, 0, "exit code; output: {text:?}");
    assert!(has_braille(&text), "no spinner frame; output: {text:?}");
    assert!(text.contains("Starting server"), "{text:?}");
    let cleared = out
        .windows(CLEAR_LINE.len())
        .rposition(|window| window == CLEAR_LINE)
        .unwrap_or_else(|| panic!("the spinner line was never cleared; output: {text:?}"));
    let report = String::from_utf8_lossy(&out[cleared + CLEAR_LINE.len()..]);
    assert!(report.contains("Grade"), "{report:?}");
    assert!(
        !has_braille(&report) && !report.contains("Grading") && !report.contains("Starting"),
        "spinner text after the clear: {report:?}"
    );
    assert!(
        report.starts_with("\u{1b}[2mmcpgrader") || report.starts_with("mcpgrader"),
        "the report does not start the line: {report:?}"
    );
}

#[test]
fn no_progress_flag_and_variable_leave_the_terminal_without_a_spinner() {
    for (extra, env) in [
        (&["--no-progress"][..], &[][..]),
        (&[][..], &[("MCPGRADER_NO_PROGRESS", "1")][..]),
        (&[][..], &[("CI", "1")][..]),
        (&["--format", "json"][..], &[][..]),
    ] {
        let (code, out) = grade_under_a_pty(extra, env);
        let text = String::from_utf8_lossy(&out);
        assert_eq!(code, 0, "{extra:?} {env:?}; output: {text:?}");
        assert!(!has_braille(&text), "{extra:?} {env:?}: {text:?}");
        assert!(
            !text.contains("\u{1b}[2K") && !text.contains("Starting server"),
            "{extra:?} {env:?}: {text:?}"
        );
    }
}

#[test]
fn without_a_terminal_on_stderr_nothing_is_drawn() {
    let output = Command::new(env!("CARGO_BIN_EXE_mcpgrader"))
        .args(grade_args(&[]))
        .env_remove("CI")
        .env_remove("MCPGRADER_NO_PROGRESS")
        .env("TERM", "xterm-256color")
        .output()
        .expect("run mcpgrader");
    assert_eq!(output.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains(['\u{1b}', '\r']) && !has_braille(&stderr),
        "{stderr:?}"
    );
    assert!(!stderr.contains("Starting server"), "{stderr:?}");
}
