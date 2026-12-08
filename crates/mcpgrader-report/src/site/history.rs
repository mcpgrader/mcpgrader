//! A server's `history.jsonl`: one JSON object per line, written by the leaderboard run.
//!
//! Every field is optional and untrusted. A line that is not an object, or has no valid
//! date, is skipped, and only the last [`MAX_LINES`] lines are read.

use mcpgrader_core::excerpt;
use serde_json::Value;

use super::html::{grade_of, valid_date};

/// Lines of `history.jsonl` that are used, counted from the end.
pub const MAX_LINES: usize = 365;

/// One line of `history.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryPoint {
    /// `YYYY-MM-DD`.
    pub date: String,
    /// The server version that was seen, cleaned and shortened.
    pub version: Option<String>,
    pub grade: Option<char>,
    pub score: Option<u32>,
    /// First characters of the tool list hash, lowercase hex.
    pub tools_hash: Option<String>,
    /// The mcpgrader version that graded it, cleaned and shortened.
    pub mcpgrader: Option<String>,
    /// The entry came from grading the stored snapshot again, not from a new probe.
    pub regrade: bool,
    /// `false` when the check failed.
    pub ok: bool,
}

fn short(value: &Value) -> Option<String> {
    let text = excerpt(value.as_str()?, 40);
    (!text.is_empty()).then_some(text)
}

fn point(line: &str) -> Option<HistoryPoint> {
    let value: Value = serde_json::from_str(line).ok()?;
    let object = value.as_object()?;
    let date = object.get("d")?.as_str().filter(|d| valid_date(d))?;
    let score = object
        .get("s")
        .and_then(Value::as_u64)
        .filter(|s| *s <= 100)
        .map(|s| s as u32);
    let grade = match object.get("g").and_then(Value::as_str) {
        Some(g) => ["A", "B", "C", "D", "F"]
            .iter()
            .find(|l| **l == g)
            .and_then(|l| l.chars().next()),
        None => None,
    }
    .or_else(|| score.map(grade_of));
    let tools_hash = object
        .get("t")
        .and_then(Value::as_str)
        .filter(|t| (4..=64).contains(&t.len()) && t.chars().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    Some(HistoryPoint {
        date: date.to_string(),
        version: object.get("v").and_then(short),
        grade,
        score,
        tools_hash,
        mcpgrader: object.get("m").and_then(short),
        regrade: object.get("src").and_then(Value::as_str) == Some("regrade"),
        ok: object.get("st").and_then(Value::as_str) != Some("fail"),
    })
}

/// Parse the text of a `history.jsonl`, oldest first. Never fails.
pub fn parse_history(text: &str) -> Vec<HistoryPoint> {
    let mut points: Vec<HistoryPoint> = text
        .lines()
        .rev()
        .filter(|line| !line.trim().is_empty())
        .take(MAX_LINES)
        .filter_map(point)
        .collect();
    points.reverse();
    points.sort_by(|a, b| a.date.cmp(&b.date));
    points
}

/// A row of the grade history table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    pub date: String,
    pub from: Option<(char, u32)>,
    pub to: Option<(char, u32)>,
    /// What changed, as plain text (not yet escaped).
    pub note: String,
}

fn letter_score(point: &HistoryPoint) -> Option<(char, u32)> {
    Some((point.grade?, point.score?))
}

/// The points where the grade, score, version or tool list changed, oldest first.
pub(super) fn changes(points: &[HistoryPoint]) -> Vec<Change> {
    let mut out = Vec::new();
    let mut last: Option<&HistoryPoint> = None;
    let mut last_failed = false;
    for point in points {
        if !point.ok {
            if !last_failed {
                out.push(Change {
                    date: point.date.clone(),
                    from: last.and_then(letter_score),
                    to: None,
                    note: "Check failed".into(),
                });
            }
            last_failed = true;
            continue;
        }
        last_failed = false;
        let Some(prev) = last else {
            out.push(Change {
                date: point.date.clone(),
                from: None,
                to: letter_score(point),
                note: "First check".into(),
            });
            last = Some(point);
            continue;
        };
        let mut notes = Vec::new();
        if let (Some(a), Some(b)) = (&prev.version, &point.version)
            && a != b
        {
            notes.push(format!("{a} \u{2192} {b}"));
        }
        if let (Some(a), Some(b)) = (&prev.tools_hash, &point.tools_hash)
            && a != b
        {
            notes.push("tools changed".to_string());
        }
        if point.regrade {
            notes.push(match &point.mcpgrader {
                Some(m) => format!("mcpgrader {m} regrade"),
                None => "regrade".to_string(),
            });
        }
        let moved = letter_score(prev) != letter_score(point);
        if moved || !notes.is_empty() {
            let mut note = notes.join(", ");
            if let Some(first) = note.get(..1) {
                note = first.to_uppercase() + &note[1..];
            }
            out.push(Change {
                date: point.date.clone(),
                from: letter_score(prev),
                to: letter_score(point),
                note,
            });
        }
        last = Some(point);
    }
    out
}

/// The date of the latest change, when the row did not carry `lastChanged`.
pub(super) fn last_changed(points: &[HistoryPoint]) -> Option<String> {
    changes(points)
        .into_iter()
        .rev()
        .find(|c| c.note != "Check failed")
        .map(|c| c.date)
}

/// The date of the latest successful check.
pub(super) fn last_checked(points: &[HistoryPoint]) -> Option<String> {
    points.iter().rev().find(|p| p.ok).map(|p| p.date.clone())
}
