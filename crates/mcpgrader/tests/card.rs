//! End-to-end tests of `--card`, `--card-theme` and `mcpgrader card verify`.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;

use serde_json::Value;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/snapshots")
        .join(name)
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("card-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(dir: &Path, envs: &[(&str, &str)], args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mcpgrader"));
    command
        .current_dir(dir)
        .env_remove("MCPGRADER_CARD_PROVENANCE")
        .args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("failed to run mcpgrader")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().unwrap()
}

fn path(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn chunk(png: &[u8], key: &str) -> Option<String> {
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let reader = decoder.read_info().ok()?;
    reader
        .info()
        .utf8_text
        .iter()
        .find(|c| c.keyword == key)
        .map(|c| c.get_text().unwrap())
}

fn sloppy_card(dir: &Path, extra: &[&str]) -> (Output, PathBuf) {
    let card = dir.join("out").join("card.png");
    let snapshot = fixture("sloppy.json");
    let mut args = vec![
        "check",
        "--snapshot",
        path(&snapshot),
        "--card",
        path(&card),
    ];
    args.extend_from_slice(extra);
    (run(dir, &[], &args), card)
}

#[test]
fn a_card_is_written_with_any_format_and_creates_parent_directories() {
    for format in ["terminal", "json", "markdown", "sarif", "junit"] {
        let dir = scratch(&format!("format-{format}"));
        let (output, card) = sloppy_card(&dir, &["--format", format]);
        assert_eq!(code(&output), 0, "{}", text(&output.stderr));
        let png = std::fs::read(&card).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(text(&output.stderr).contains("card grade D (68)"));
        assert!(!text(&output.stdout).contains("PNG"));
    }
}

#[test]
fn the_report_output_is_the_same_with_and_without_a_card() {
    let dir = scratch("same-report");
    let snapshot = path(&fixture("sloppy.json")).to_string();
    let plain = run(
        &dir,
        &[],
        &["check", "--snapshot", &snapshot, "--format", "json"],
    );
    let (with_card, _) = sloppy_card(&dir, &["--format", "json"]);
    assert_eq!(plain.stdout, with_card.stdout);
}

#[test]
fn a_fresh_card_verifies_and_says_it_is_self_graded() {
    let dir = scratch("verify");
    let (_, card) = sloppy_card(&dir, &[]);
    let verified = run(&dir, &[], &["card", "verify", path(&card)]);
    assert_eq!(code(&verified), 0, "{}", text(&verified.stderr));
    let out = text(&verified.stdout);
    assert!(
        out.starts_with(
            "matches its embedded report (grade D, score 68, sloppy-server 0.3.1, rubric v3, graded "
        ),
        "{out}"
    );
    assert!(out.contains(
        "self-graded: anyone can make this card; it proves only that the image matches its embedded data, not that the grade is real"
    ));
    let png = std::fs::read(&card).unwrap();
    assert_eq!(
        chunk(&png, "mcpgrader:version").unwrap(),
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(chunk(&png, "mcpgrader:provenance").unwrap(), "self-graded");
    assert!(
        chunk(&png, "mcpgrader:snapshot-sha256")
            .unwrap()
            .starts_with("sha256:")
    );
}

#[test]
fn the_light_theme_is_embedded_and_verifies() {
    let dir = scratch("light");
    let (_, dark) = sloppy_card(&dir, &[]);
    let light = dir.join("light.png");
    let output = run(
        &dir,
        &[],
        &[
            "check",
            "--snapshot",
            path(&fixture("sloppy.json")),
            "--card",
            path(&light),
            "--card-theme",
            "light",
        ],
    );
    assert_eq!(code(&output), 0);
    let png = std::fs::read(&light).unwrap();
    assert!(
        chunk(&png, "mcpgrader:report")
            .unwrap()
            .contains("\"theme\":\"light\"")
    );
    assert_ne!(png, std::fs::read(&dark).unwrap());
    assert_eq!(code(&run(&dir, &[], &["card", "verify", path(&light)])), 0);
}

#[test]
fn the_card_theme_needs_a_card_and_a_known_value() {
    let dir = scratch("theme-flag");
    let snapshot = path(&fixture("sloppy.json")).to_string();
    for args in [
        vec!["check", "--snapshot", &snapshot, "--card-theme", "light"],
        vec![
            "check",
            "--snapshot",
            &snapshot,
            "--card",
            "c.png",
            "--card-theme",
            "blue",
        ],
    ] {
        assert_eq!(code(&run(&dir, &[], &args)), 3, "{args:?}");
    }
    assert!(!dir.join("c.png").exists());
}

#[test]
fn a_card_flag_before_a_subcommand_is_refused() {
    let dir = scratch("before");
    let output = run(
        &dir,
        &[],
        &[
            "--card",
            "c.png",
            "check",
            "--snapshot",
            path(&fixture("sloppy.json")),
        ],
    );
    assert_eq!(code(&output), 3);
    assert!(text(&output.stderr).contains("--card"));
}

#[test]
fn ci_attested_is_a_claim_the_verify_output_calls_a_claim() {
    let dir = scratch("ci");
    let card = dir.join("ci.png");
    let output = run(
        &dir,
        &[("MCPGRADER_CARD_PROVENANCE", "ci-attested")],
        &[
            "check",
            "--snapshot",
            path(&fixture("good.json")),
            "--card",
            path(&card),
        ],
    );
    assert_eq!(code(&output), 0);
    let verified = run(&dir, &[], &["card", "verify", path(&card)]);
    assert_eq!(code(&verified), 0);
    let out = text(&verified.stdout);
    assert!(out.contains(
        "claims CI attestation: verify with `gh attestation verify <card.png> --repo <owner/repo>`"
    ));
    assert!(!out.contains("self-graded"));
}

#[test]
fn only_known_provenance_values_are_accepted_from_the_environment() {
    let dir = scratch("env");
    let snapshot = path(&fixture("good.json")).to_string();
    for value in ["leaderboard", "ci", "true"] {
        let output = run(
            &dir,
            &[("MCPGRADER_CARD_PROVENANCE", value)],
            &["check", "--snapshot", &snapshot, "--card", "c.png"],
        );
        assert_eq!(code(&output), 3, "{value}");
        assert!(!dir.join("c.png").exists());
    }
    let ignored = run(
        &dir,
        &[("MCPGRADER_CARD_PROVENANCE", "leaderboard")],
        &["check", "--snapshot", &snapshot],
    );
    assert_eq!(code(&ignored), 0, "the variable only matters with --card");
}

#[test]
fn a_card_that_cannot_be_written_is_exit_4() {
    let dir = scratch("write-error");
    let snapshot = path(&fixture("good.json")).to_string();
    std::fs::create_dir_all(dir.join("taken")).unwrap();
    let output = run(
        &dir,
        &[],
        &[
            "check",
            "--snapshot",
            &snapshot,
            "--format",
            "json",
            "--card",
            "taken",
        ],
    );
    assert_eq!(code(&output), 4, "{}", text(&output.stderr));
    assert!(text(&output.stderr).contains("writing taken"));
    assert!(
        serde_json::from_slice::<Value>(&output.stdout).is_ok(),
        "the report was still printed"
    );
}

const KEYS: [&str; 5] = [
    "mcpgrader:report",
    "mcpgrader:version",
    "mcpgrader:rubric",
    "mcpgrader:provenance",
    "mcpgrader:snapshot-sha256",
];

/// The PNG again, with `pixels` changed and every chunk passed through `edit` (`None` drops it).
fn rewrite(
    png: &[u8],
    pixels: impl FnOnce(&mut [u8]),
    edit: impl Fn(&str, String) -> Option<String>,
) -> Vec<u8> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut data).unwrap();
    pixels(&mut data);
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 1200, 630);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    for key in KEYS {
        if let Some(value) = edit(key, chunk(png, key).unwrap()) {
            encoder.add_itxt_chunk(key.to_string(), value).unwrap();
        }
    }
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    out
}

fn verify_edited(
    name: &str,
    pixels: impl FnOnce(&mut [u8]),
    edit: impl Fn(&str, String) -> Option<String>,
) -> Output {
    let dir = scratch(name);
    let (_, card) = sloppy_card(&dir, &[]);
    let edited = dir.join("edited.png");
    std::fs::write(
        &edited,
        rewrite(&std::fs::read(&card).unwrap(), pixels, edit),
    )
    .unwrap();
    run(&dir, &[], &["card", "verify", path(&edited)])
}

#[test]
fn an_untouched_rewrite_still_verifies() {
    let verified = verify_edited("rewrite", |_| {}, |_, value| Some(value));
    assert_eq!(code(&verified), 0, "{}", text(&verified.stderr));
}

#[test]
fn a_tampered_pixel_fails_with_exit_1() {
    let verified = verify_edited(
        "tamper-pixel",
        |p| p[300_000 * 4 + 1] ^= 0x10,
        |_, v| Some(v),
    );
    assert_eq!(code(&verified), 1);
    assert!(
        text(&verified.stderr)
            .contains("does not match its embedded data (1 of 756000 pixels differ)")
    );
    assert!(verified.stdout.is_empty());
}

#[test]
fn a_changed_grade_in_the_metadata_fails_with_exit_1() {
    let verified = verify_edited(
        "tamper-meta",
        |_| {},
        |key, value| {
            Some(if key == "mcpgrader:report" {
                let edited = value.replace("\"grade\":\"D\"", "\"grade\":\"A\"");
                assert_ne!(value, edited);
                edited
            } else {
                value
            })
        },
    );
    assert_eq!(code(&verified), 1);
    assert!(text(&verified.stderr).contains("does not match its embedded data"));
}

#[test]
fn a_stripped_chunk_fails_and_names_it() {
    for key in KEYS.into_iter().take(4) {
        let verified = verify_edited("stripped", |_| {}, |k, v| (k != key).then_some(v));
        assert_eq!(code(&verified), 1, "{key}");
        assert!(
            text(&verified.stderr).contains(&format!("`{key}`")),
            "{}",
            text(&verified.stderr)
        );
    }
}

#[test]
fn a_file_that_is_not_a_png_or_is_missing_is_a_clear_error() {
    let dir = scratch("not-png");
    let other = dir.join("a.png");
    std::fs::write(&other, "hello").unwrap();
    let verified = run(&dir, &[], &["card", "verify", path(&other)]);
    assert_eq!(code(&verified), 1);
    assert!(text(&verified.stderr).contains("not a PNG image"));
    let missing = run(&dir, &[], &["card", "verify", "nope.png"]);
    assert_eq!(code(&missing), 3);
    assert!(text(&missing.stderr).contains("cannot read nope.png"));
}

#[test]
fn a_card_from_another_version_that_differs_names_that_version() {
    let verified = verify_edited(
        "version",
        |p| p[0] ^= 1,
        |key, value| {
            Some(if key == "mcpgrader:version" {
                "0.0.1".to_string()
            } else {
                value
            })
        },
    );
    assert_eq!(code(&verified), 1);
    let message = text(&verified.stderr);
    assert!(message.contains("made by mcpgrader 0.0.1"), "{message}");
    assert!(
        message.contains(&format!("this is {}", env!("CARGO_PKG_VERSION"))),
        "{message}"
    );
    assert!(
        message.contains("verify it with mcpgrader 0.0.1"),
        "{message}"
    );
}

// What stays off the card, end to end ------------------------------------------------------

const MARKERS: [&str; 5] = ["ENVMARK", "HEADERMARK", "QUERYMARK", "PATHMARK", "HELPMARK"];

fn assert_no_markers(label: &str, bytes: &[u8]) {
    let all = text(bytes);
    for marker in MARKERS {
        assert!(!all.contains(marker), "{label} contains {marker}");
    }
}

fn build_fixture_server() -> PathBuf {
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
    text(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|msg| {
            let is_fixture = msg["target"]["name"] == "fixture-server";
            let exe = msg["executable"].as_str()?;
            is_fixture.then(|| PathBuf::from(exe))
        })
        .expect("cargo did not report the fixture-server executable")
}

fn fixture_server() -> PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(build_fixture_server).clone()
}

/// The tools of `good.json`, with a marker in every description.
fn marked_tools(dir: &Path) -> PathBuf {
    let mut value: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture("good.json")).unwrap()).unwrap();
    for tool in value["tools"].as_array_mut().unwrap() {
        tool["description"] = Value::String("Does a thing. HELPMARK".into());
    }
    let file = dir.join("tools.json");
    std::fs::write(&file, serde_json::to_string(&value).unwrap()).unwrap();
    file
}

struct Http(Child);

impl Drop for Http {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_live_http_grade_keeps_the_url_query_headers_and_descriptions_off_the_card() {
    let dir = scratch("live-http");
    let mut child = Command::new(fixture_server())
        .arg("--tools")
        .arg(marked_tools(&dir))
        .args(["--http", "0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let _server = Http(child);
    let addr = line.trim().strip_prefix("listening ").unwrap().to_string();
    let url = format!("http://{addr}/mcp?token=QUERYMARK");
    let card = dir.join("card.png");
    let output = run(
        &dir,
        &[("MARK_VALUE", "HEADERMARK")],
        &[
            "--no-raw",
            "--header",
            "Authorization: Bearer ${MARK_VALUE}",
            "--card",
            path(&card),
            &url,
        ],
    );
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let png = std::fs::read(&card).unwrap();
    assert_no_markers("card", &png);
    assert!(!text(&png).contains("127.0.0.1"));
    assert_eq!(code(&run(&dir, &[], &["card", "verify", path(&card)])), 0);
    let report = chunk(&png, "mcpgrader:report").unwrap();
    assert!(!report.contains("http"), "{report}");
}

#[test]
fn a_live_stdio_grade_keeps_env_paths_and_descriptions_off_the_card() {
    let dir = scratch("live-stdio-PATHMARK");
    let card = dir.join("card.png");
    let tools = marked_tools(&dir);
    let output = run(
        &dir,
        &[],
        &[
            "--no-raw",
            "--no-warmup",
            "--env",
            "SECRET=ENVMARK",
            "--card",
            path(&card),
            "--",
            path(&fixture_server()),
            "--tools",
            path(&tools),
        ],
    );
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let png = std::fs::read(&card).unwrap();
    assert_no_markers("card", &png);
    let report = chunk(&png, "mcpgrader:report").unwrap();
    assert!(!report.contains(path(&dir)), "{report}");
    assert!(!report.contains("target/"), "{report}");
    assert_eq!(code(&run(&dir, &[], &["card", "verify", path(&card)])), 0);
}

#[test]
fn a_cli_grade_writes_an_experimental_card_without_help_text_or_paths() {
    let dir = scratch("cli-PATHMARK");
    let script = dir.join("demo-tool");
    std::fs::write(
        &script,
        "#!/bin/sh\ncase \"$1\" in\n  --version|-V) echo 'demo-tool 1.4.2';;\n  *) printf 'Usage: demo-tool [OPTIONS]\\n\\nA demo. HELPMARK\\n\\nOptions:\\n  -h, --help     Print help HELPMARK\\n  -V, --version  Print version\\n';;\nesac\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let card = dir.join("cli.png");
    let output = run(
        &dir,
        &[("SECRET_ENV", "ENVMARK")],
        &[
            "cli",
            "--card",
            path(&card),
            "--format",
            "json",
            "--",
            path(&script),
        ],
    );
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let png = std::fs::read(&card).unwrap();
    assert_no_markers("card", &png);
    let report = chunk(&png, "mcpgrader:report").unwrap();
    assert!(report.contains("\"kind\":\"cli\""), "{report}");
    assert!(report.contains("\"name\":\"demo-tool\""), "{report}");
    assert!(!report.contains(path(&dir)), "{report}");
    let verified = run(&dir, &[], &["card", "verify", path(&card)]);
    assert_eq!(code(&verified), 0, "{}", text(&verified.stderr));
    assert!(
        text(&verified.stdout).contains("CLI rubric v1"),
        "{}",
        text(&verified.stdout)
    );
}

#[test]
fn a_cli_snapshot_checks_into_a_card_too() {
    let dir = scratch("cli-check");
    let script = dir.join("t");
    std::fs::write(&script, "#!/bin/sh\necho 'Usage: t [OPTIONS]'\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let snapshot = dir.join("snap.json");
    let made = run(
        &dir,
        &[],
        &[
            "cli",
            "snapshot",
            "--out",
            path(&snapshot),
            "--",
            path(&script),
        ],
    );
    assert_eq!(code(&made), 0, "{}", text(&made.stderr));
    let card = dir.join("c.png");
    let output = run(
        &dir,
        &[],
        &[
            "check",
            "--snapshot",
            path(&snapshot),
            "--card",
            path(&card),
            "--card-theme",
            "light",
        ],
    );
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    assert_eq!(code(&run(&dir, &[], &["card", "verify", path(&card)])), 0);
}
