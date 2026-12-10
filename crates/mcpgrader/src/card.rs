//! `--card`: write a shareable report card (PNG) next to the normal report, and
//! `mcpgrader card verify`: check a card against the data it carries.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::Context;
use clap::ValueEnum;
use mcpgrader_core::{CliSnapshot, Snapshot, clean, excerpt};
use mcpgrader_report::card;
use mcpgrader_report::{CardData, CardOrigin, CliReport, Provenance, Report, Theme};

use crate::{EXIT_INTERNAL, EXIT_OK, EXIT_USAGE, create_parent_dirs, separator, site};

/// Environment variable the GitHub Action sets to `ci-attested`. Anyone can set it: the card only
/// claims the label, and `mcpgrader card verify` says so.
pub const PROVENANCE_ENV: &str = "MCPGRADER_CARD_PROVENANCE";
/// Environment variable that pins the date on a card (`YYYY-MM-DD`), so a card can be drawn again
/// byte for byte. It is read only for cards.
pub const DATE_ENV: &str = "MCPGRADER_CARD_DATE";
/// Largest card file `card verify` reads.
const MAX_CARD_BYTES: u64 = card::FILE_MAX_BYTES as u64;
/// Characters of one embedded text shown by `card verify`.
const SHOWN_CHARS: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CardTheme {
    Dark,
    Light,
}

impl From<CardTheme> for Theme {
    fn from(theme: CardTheme) -> Self {
        match theme {
            CardTheme::Dark => Self::Dark,
            CardTheme::Light => Self::Light,
        }
    }
}

/// The card flags, shared by grading, `check` and `cli`.
#[derive(Debug, Default, clap::Args)]
pub struct CardFlags {
    /// Also write a shareable report card (1200x630 PNG) to this file. Works with any
    /// `--format`. The card shows the name, grade, scores and finding counts, never a URL,
    /// header, path or description, and carries the data it was drawn from, which
    /// `mcpgrader card verify` checks.
    #[arg(long, value_name = "FILE")]
    pub card: Option<PathBuf>,

    /// Colour scheme of the card (default: dark).
    #[arg(long, value_enum, value_name = "THEME", requires = "card")]
    pub card_theme: Option<CardTheme>,
}

/// `self-graded` unless `MCPGRADER_CARD_PROVENANCE` says `ci-attested`. `leaderboard` is only for
/// the leaderboard site.
pub fn provenance_from(value: Option<&str>) -> Result<Provenance, String> {
    match value.map(str::trim) {
        None | Some("" | "self-graded") => Ok(Provenance::SelfGraded),
        Some("ci-attested") => Ok(Provenance::CiAttested),
        Some(other) => Err(format!(
            "{PROVENANCE_ENV} must be `self-graded` or `ci-attested`, not `{}`",
            excerpt(other, 40)
        )),
    }
}

/// The card date: `MCPGRADER_CARD_DATE` when set, else today in UTC.
pub fn date_from(value: Option<&str>) -> Result<String, String> {
    match value.map(str::trim) {
        None | Some("") => Ok(site::today_utc()),
        Some(date) => {
            let shaped = date.len() == 10
                && date.bytes().enumerate().all(|(i, b)| match i {
                    4 | 7 => b == b'-',
                    _ => b.is_ascii_digit(),
                });
            let valid = shaped && {
                let year: u32 = date[0..4].parse().unwrap_or(0);
                let month: u32 = date[5..7].parse().unwrap_or(0);
                let day: u32 = date[8..10].parse().unwrap_or(0);
                let leap = year.is_multiple_of(4)
                    && (!year.is_multiple_of(100) || year.is_multiple_of(400));
                let days = match month {
                    1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                    4 | 6 | 9 | 11 => 30,
                    2 if leap => 29,
                    2 => 28,
                    _ => 0,
                };
                year >= 1970 && (1..=days).contains(&day)
            };
            if valid {
                Ok(date.to_string())
            } else {
                Err(format!(
                    "{DATE_ENV} must be a date like YYYY-MM-DD, not `{}`",
                    excerpt(date, 40)
                ))
            }
        }
    }
}

/// Check the card flags before anything is probed. The error is a usage message.
pub fn prepare(flags: &CardFlags) -> Result<(), String> {
    if flags.card.is_some() {
        provenance_from(std::env::var(PROVENANCE_ENV).ok().as_deref())?;
        date_from(std::env::var(DATE_ENV).ok().as_deref())?;
    }
    Ok(())
}

fn origin(snapshot_sha256: String) -> anyhow::Result<CardOrigin> {
    let provenance = provenance_from(std::env::var(PROVENANCE_ENV).ok().as_deref())
        .map_err(anyhow::Error::msg)?;
    let date = date_from(std::env::var(DATE_ENV).ok().as_deref()).map_err(anyhow::Error::msg)?;
    Ok(CardOrigin {
        date,
        provenance,
        snapshot_sha256: Some(snapshot_sha256),
    })
}

fn write(flags: &CardFlags, data: &CardData) -> anyhow::Result<()> {
    let Some(path) = &flags.card else {
        return Ok(());
    };
    let theme = flags.card_theme.map_or(Theme::Dark, Theme::from);
    let png = card::render_png(data, theme).context("drawing the report card")?;
    create_parent_dirs(path)?;
    std::fs::write(path, png).with_context(|| format!("writing {}", path.display()))?;
    eprintln!(
        "wrote {} {} card grade {} ({})",
        clean(&path.display().to_string()),
        separator(),
        data.grade,
        data.score
    );
    Ok(())
}

/// Write the card of an MCP server grade, when `--card` is given.
pub fn write_server(flags: &CardFlags, report: &Report, snapshot: &Snapshot) -> anyhow::Result<()> {
    if flags.card.is_none() {
        return Ok(());
    }
    let hash = card::snapshot_sha256(snapshot)?;
    write(flags, &CardData::from_report(report, origin(hash)?))
}

/// Write the card of a CLI grade, when `--card` is given.
pub fn write_cli(
    flags: &CardFlags,
    report: &CliReport,
    snapshot: &CliSnapshot,
) -> anyhow::Result<()> {
    if flags.card.is_none() {
        return Ok(());
    }
    let hash = card::snapshot_sha256(snapshot)?;
    write(flags, &CardData::from_cli_report(report, origin(hash)?))
}

/// Work with report cards.
#[derive(Debug, clap::Args)]
pub struct CardArgs {
    #[command(subcommand)]
    command: CardCommand,
}

#[derive(Debug, clap::Subcommand)]
enum CardCommand {
    /// Check that a report card PNG matches the data embedded in it. This shows the image was
    /// not edited after it was made; it does not show the grade is real.
    Verify(VerifyArgs),
}

#[derive(Debug, clap::Args)]
struct VerifyArgs {
    /// The card PNG written by `--card`.
    #[arg(value_name = "CARD.PNG")]
    file: PathBuf,
}

pub fn run(args: CardArgs) -> anyhow::Result<u8> {
    match args.command {
        CardCommand::Verify(args) => verify(&args.file),
    }
}

fn read_card(path: &Path) -> Result<Vec<u8>, String> {
    let shown = clean(&path.display().to_string());
    let file = std::fs::File::open(path).map_err(|e| format!("cannot read {shown}: {e}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_CARD_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read {shown}: {e}"))?;
    if bytes.len() as u64 > MAX_CARD_BYTES {
        return Err(format!(
            "{shown} is larger than 2 MiB, too big to be a report card"
        ));
    }
    Ok(bytes)
}

fn verify(path: &Path) -> anyhow::Result<u8> {
    let bytes = match read_card(path) {
        Ok(bytes) => bytes,
        Err(message) => {
            eprintln!("error: {message}");
            return Ok(EXIT_USAGE);
        }
    };
    match card::verify(&bytes) {
        Ok(verified) => {
            print!("{}", success_text(&verified));
            Ok(EXIT_OK)
        }
        Err(error) => {
            // Messages can quote text from the file: never let control characters reach the terminal.
            eprintln!("error: {}", clean(&excerpt(&error.to_string(), 600)));
            Ok(if error.is_internal() {
                EXIT_INTERNAL
            } else {
                1
            })
        }
    }
}

fn shown(text: &str) -> String {
    excerpt(text, SHOWN_CHARS)
}

/// What a card that verified says: the data, then what its provenance label does and does not prove.
fn success_text(verified: &card::Verified) -> String {
    let data = &verified.data;
    let subject = match &data.version {
        Some(version) => format!("{} {}", shown(&data.name), shown(version)),
        None => shown(&data.name),
    };
    let mut out = format!(
        "matches its embedded report (grade {}, score {}, {subject}, {}, graded {})\n",
        data.grade,
        data.score,
        shown(&data.rubric_label()),
        shown(&data.date),
    );
    out.push_str(match data.provenance {
        Provenance::SelfGraded => {
            "self-graded: anyone can make this card; it proves only that the image matches its embedded data, not that the grade is real\n"
        }
        Provenance::CiAttested => {
            "claims CI attestation: verify with `gh attestation verify <card.png> --repo <owner/repo>`. The label alone proves nothing: anyone can set it\n"
        }
        Provenance::Leaderboard => {
            "claims leaderboard provenance: compare with https://mcpgrader.github.io/leaderboard/. The label alone proves nothing: anyone can set it\n"
        }
    });
    if verified.version != env!("CARGO_PKG_VERSION") {
        out.push_str(&format!(
            "drawn by mcpgrader {} (this is {})\n",
            clean(&excerpt(&verified.version, 40)),
            env!("CARGO_PKG_VERSION")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provenance_comes_from_the_environment_value() {
        assert_eq!(provenance_from(None), Ok(Provenance::SelfGraded));
        assert_eq!(provenance_from(Some("")), Ok(Provenance::SelfGraded));
        assert_eq!(
            provenance_from(Some("self-graded")),
            Ok(Provenance::SelfGraded)
        );
        assert_eq!(
            provenance_from(Some("ci-attested")),
            Ok(Provenance::CiAttested)
        );
        assert!(provenance_from(Some("leaderboard")).is_err());
        assert!(provenance_from(Some("CI")).is_err());
    }

    #[test]
    fn date_comes_from_the_environment_value() {
        assert_eq!(
            date_from(Some(" 2026-12-10 ")),
            Ok("2026-12-10".to_string())
        );
        assert_eq!(date_from(None), Ok(site::today_utc()));
        assert_eq!(date_from(Some("")), Ok(site::today_utc()));
        assert!(date_from(Some("10/12/2026")).is_err());
        assert!(date_from(Some("2026-12-1x")).is_err());
        for bad in [
            "2026-13-45",
            "2026-02-30",
            "2026-00-10",
            "2026-04-31",
            "0000-00-00",
            "2025-02-29",
        ] {
            assert!(date_from(Some(bad)).is_err(), "{bad}");
        }
        assert_eq!(date_from(Some("2028-02-29")), Ok("2028-02-29".to_string()));
    }
}
