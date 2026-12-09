//! Shareable report cards: one 1200x630 PNG for a graded MCP server or CLI.
//!
//! The leaderboard social cards and `--card` share this renderer. A card is drawn from a
//! [`CardData`] and a [`Theme`] only, with the embedded Geist subsets (no system fonts, no
//! network). The PNG carries the data it was drawn from in `iTXt` chunks, so
//! `mcpgrader card verify` can draw it again and compare pixels. See `docs/report-cards.md`.

use anyhow::Result;
use mcpgrader_core::{Severity, clean, excerpt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{CliReport, FindingCounts, Report};

mod embed;
mod svg;

pub use embed::{FILE_MAX_BYTES, Verified, VerifyError, verify};
pub use svg::svg;

pub const WIDTH: u32 = 1200;
pub const HEIGHT: u32 = 630;

/// Longest server-provided text kept in a [`CardData`], in characters.
const TEXT_MAX: usize = 200;

/// Colour scheme of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
}

/// What a card claims about where its grade comes from. It is a label, not proof: only an
/// attestation (CI) or the leaderboard itself can back it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provenance {
    #[serde(rename = "self-graded")]
    SelfGraded,
    #[serde(rename = "ci-attested")]
    CiAttested,
    #[serde(rename = "leaderboard")]
    Leaderboard,
}

impl Provenance {
    /// The label drawn on the card and written in the `mcpgrader:provenance` chunk.
    pub fn label(self) -> &'static str {
        match self {
            Self::SelfGraded => "self-graded",
            Self::CiAttested => "CI-attested",
            Self::Leaderboard => "leaderboard",
        }
    }

    /// The label as written in the data (`ci-attested`, lower case).
    pub fn key(self) -> &'static str {
        match self {
            Self::SelfGraded => "self-graded",
            Self::CiAttested => "ci-attested",
            Self::Leaderboard => "leaderboard",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "self-graded" => Some(Self::SelfGraded),
            "ci-attested" => Some(Self::CiAttested),
            "leaderboard" => Some(Self::Leaderboard),
            _ => None,
        }
    }
}

/// An MCP server card or a (experimental) CLI card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardKind {
    Server,
    Cli,
}

/// Where and when a card was graded, which a report does not say.
#[derive(Debug, Clone)]
pub struct CardOrigin {
    /// `YYYY-MM-DD` in UTC, passed in so a render is deterministic.
    pub date: String,
    pub provenance: Provenance,
    /// `sha256:<hex>` of the canonical JSON of the snapshot the grade came from, when known.
    pub snapshot_sha256: Option<String>,
}

/// Everything a card shows, and nothing else: no target, no header, no path, no environment, no
/// tool or command description. It is also what the PNG embeds, so it holds only what the card
/// draws (plus the snapshot hash).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardData {
    pub kind: CardKind,
    /// Server or CLI name, as the target reports it, cleaned and cut short.
    pub name: String,
    pub version: Option<String>,
    /// `A`, `B`, `C`, `D` or `F`.
    pub grade: char,
    pub score: u32,
    /// Category name and score, in display order.
    pub categories: Vec<(String, u32)>,
    pub errors: u64,
    pub warnings: u64,
    pub infos: u64,
    /// `tools/list` tokens, or root help tokens for a CLI (`o200k_base`).
    pub tokens: Option<u64>,
    /// Quality rubric version of an MCP server (`v3`), or the CLI rubric version of a CLI.
    pub rubric: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    pub provenance: Provenance,
    pub snapshot_sha256: Option<String>,
}

fn cap(text: &str) -> String {
    excerpt(text, TEXT_MAX)
}

impl CardData {
    /// The card of a graded MCP server.
    pub fn from_report(report: &Report, origin: CardOrigin) -> Self {
        let counts = FindingCounts::of(&report.findings);
        let mut categories = vec![("Spec".to_string(), report.scores.spec)];
        if let Some(quality) = report.scores.quality {
            categories.push(("Quality".to_string(), quality));
        }
        categories.push(("Security".to_string(), report.scores.security));
        categories.push(("Performance".to_string(), report.scores.performance));
        Self {
            kind: CardKind::Server,
            name: cap(&report.server.name),
            version: Some(cap(&report.server.version)).filter(|v| !v.is_empty()),
            grade: grade_char(report.grade.as_str()),
            score: report.score,
            categories,
            errors: counts.error as u64,
            warnings: counts.warning as u64,
            infos: counts.info as u64,
            tokens: Some(report.metrics.tools_list_tokens.o200k_base as u64),
            rubric: cap(&report.rubric),
            date: cap(&origin.date),
            provenance: origin.provenance,
            snapshot_sha256: origin.snapshot_sha256,
        }
    }

    /// The card of a graded command-line tool.
    pub fn from_cli_report(report: &CliReport, origin: CardOrigin) -> Self {
        let count = |severity| {
            report
                .findings
                .iter()
                .filter(|f| f.severity == severity)
                .count() as u64
        };
        let scores = &report.scores;
        Self {
            kind: CardKind::Cli,
            name: cap(&report.cli.name),
            version: report
                .cli
                .version
                .as_deref()
                .map(cap)
                .filter(|v| !v.is_empty()),
            grade: grade_char(report.grade.as_str()),
            score: report.score,
            categories: vec![
                ("Conventions".to_string(), scores.conventions),
                ("Quality".to_string(), scores.quality),
                ("Security".to_string(), scores.security),
                ("Performance".to_string(), scores.performance),
            ],
            errors: count(Severity::Error),
            warnings: count(Severity::Warn),
            infos: count(Severity::Info),
            tokens: Some(report.metrics.root_help_tokens.o200k_base as u64),
            rubric: cap(&report.rubric),
            date: cap(&origin.date),
            provenance: origin.provenance,
            snapshot_sha256: origin.snapshot_sha256,
        }
    }
}

impl CardData {
    /// `rubric v3` for a server, `CLI rubric v1` for a CLI.
    pub fn rubric_label(&self) -> String {
        match self.kind {
            CardKind::Server => format!("rubric {}", self.rubric),
            CardKind::Cli => format!("CLI rubric {}", self.rubric.trim_start_matches("cli-")),
        }
    }
}

fn grade_char(grade: &str) -> char {
    grade.chars().next().unwrap_or('F')
}

/// `sha256:<hex>` of the canonical JSON (RFC 8785) of `value`, for the snapshot a card came from.
pub fn snapshot_sha256<T: Serialize>(value: &T) -> Result<String> {
    let value: Value = serde_json::to_value(value)?;
    let canonical = serde_json_canonicalizer::to_string(&value)?;
    Ok(format!(
        "sha256:{}",
        hex(&Sha256::digest(canonical.as_bytes()))
    ))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// The card as a PNG with its data embedded, drawn with only the embedded font.
pub fn render_png(data: &CardData, theme: Theme) -> Result<Vec<u8>> {
    let pixels = svg::rasterize(data, theme)?;
    embed::encode(data, theme, &pixels)
}

/// Server text for one line of an error message.
pub(crate) fn shown(text: &str) -> String {
    clean(text)
}
