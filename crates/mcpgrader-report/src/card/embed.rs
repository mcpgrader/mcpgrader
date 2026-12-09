//! The data inside a card PNG, and checking a card against it.
//!
//! The PNG holds `iTXt` chunks written before the image data:
//!
//! | Keyword | Value |
//! |---|---|
//! | `mcpgrader:report` | canonical JSON (RFC 8785) of the theme and the [`CardData`] the card was drawn from |
//! | `mcpgrader:version` | the mcpgrader version that drew the card |
//! | `mcpgrader:rubric` | the rubric version on the card (also in the report) |
//! | `mcpgrader:provenance` | `self-graded`, `ci-attested` or `leaderboard` (also in the report) |
//! | `mcpgrader:snapshot-sha256` | hash of the snapshot that was graded, when known (also in the report) |
//!
//! Verifying draws the embedded data again and compares every pixel. A match shows that the image
//! is what the embedded data draws. It does not show that the data is a real grade.

use std::collections::BTreeMap;
use std::fmt;
use std::io::Cursor;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::{CardData, HEIGHT, Provenance, Theme, WIDTH, svg};

pub const KEY_REPORT: &str = "mcpgrader:report";
pub const KEY_VERSION: &str = "mcpgrader:version";
pub const KEY_RUBRIC: &str = "mcpgrader:rubric";
pub const KEY_PROVENANCE: &str = "mcpgrader:provenance";
pub const KEY_SNAPSHOT: &str = "mcpgrader:snapshot-sha256";

/// Layout version of the `mcpgrader:report` JSON.
const SCHEMA: u32 = 1;
/// Largest `mcpgrader:report` a card may carry, in bytes.
const REPORT_MAX_BYTES: usize = 64 * 1024;
/// Most memory the PNG decoder may use.
const DECODE_LIMIT_BYTES: usize = 32 * 1024 * 1024;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Embedded {
    schema: u32,
    theme: Theme,
    card: CardData,
}

/// The PNG of a card: the pixels with the chunks above.
pub(super) fn encode(data: &CardData, theme: Theme, pixels: &[u8]) -> Result<Vec<u8>> {
    let report = serde_json_canonicalizer::to_string(&Embedded {
        schema: SCHEMA,
        theme,
        card: data.clone(),
    })
    .context("serializing the card data")?;
    let mut chunks = vec![
        (KEY_REPORT, report),
        (KEY_VERSION, env!("CARGO_PKG_VERSION").to_string()),
        (KEY_RUBRIC, data.rubric.clone()),
        (KEY_PROVENANCE, data.provenance.key().to_string()),
    ];
    if let Some(hash) = &data.snapshot_sha256 {
        chunks.push((KEY_SNAPSHOT, hash.clone()));
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    for (key, value) in chunks {
        encoder
            .add_itxt_chunk(key.to_string(), value)
            .context("adding a card chunk")?;
    }
    let mut writer = encoder.write_header().context("writing the card PNG")?;
    writer
        .write_image_data(pixels)
        .context("writing the card PNG")?;
    writer.finish().context("writing the card PNG")?;
    Ok(out)
}

/// What a card that passed [`verify`] says about itself.
#[derive(Debug, Clone)]
pub struct Verified {
    pub data: CardData,
    pub theme: Theme,
    /// The mcpgrader version that drew the card.
    pub version: String,
}

/// Why a card did not verify.
#[derive(Debug)]
pub enum VerifyError {
    /// Not a PNG, or not a card-sized RGBA PNG.
    NotACard(String),
    /// A chunk the card must carry is not there.
    Missing(&'static str),
    /// A chunk is there but cannot be read, or the chunks disagree.
    Invalid(String),
    /// Drawing the embedded data gives other pixels.
    Mismatch {
        differing: usize,
        embedded_version: String,
    },
    /// Drawing failed for a reason that is not the card's fault.
    Internal(anyhow::Error),
}

impl VerifyError {
    pub fn is_internal(&self) -> bool {
        matches!(self, Self::Internal(_))
    }
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotACard(why) => write!(f, "not a mcpgrader report card: {why}"),
            Self::Missing(key) => write!(
                f,
                "the card has no `{key}` chunk, so it cannot be checked (it was not made by `--card`, or the metadata was stripped)"
            ),
            Self::Invalid(why) => write!(f, "the card's embedded data is invalid: {why}"),
            Self::Mismatch {
                differing,
                embedded_version,
            } => {
                write!(
                    f,
                    "the image does not match its embedded data ({differing} of {} pixels differ)",
                    WIDTH * HEIGHT
                )?;
                let current = env!("CARGO_PKG_VERSION");
                if embedded_version != current {
                    write!(
                        f,
                        ". It was made by mcpgrader {}, this is {current}, and the renderer may differ: verify it with mcpgrader {}",
                        super::shown(embedded_version),
                        super::shown(embedded_version)
                    )?;
                }
                Ok(())
            }
            Self::Internal(error) => write!(f, "could not draw the card again: {error:#}"),
        }
    }
}

struct Decoded {
    rgba: Vec<u8>,
    text: BTreeMap<String, String>,
}

fn decode(bytes: &[u8]) -> Result<Decoded, VerifyError> {
    let not_a_card = |why: String| VerifyError::NotACard(why);
    if !bytes.starts_with(PNG_SIGNATURE) {
        return Err(not_a_card("the file is not a PNG image".into()));
    }
    let decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: DECODE_LIMIT_BYTES,
        },
    );
    let mut reader = decoder
        .read_info()
        .map_err(|e| not_a_card(format!("the PNG cannot be read ({e})")))?;
    let info = reader.info();
    if (info.width, info.height) != (WIDTH, HEIGHT)
        || info.color_type != png::ColorType::Rgba
        || info.bit_depth != png::BitDepth::Eight
        || info.interlaced
    {
        return Err(not_a_card(format!(
            "expected a {WIDTH}x{HEIGHT} 8-bit RGBA PNG, got {}x{}",
            info.width, info.height
        )));
    }
    let mut text = BTreeMap::new();
    for chunk in &info.utf8_text {
        let value = chunk.get_text().map_err(|_| {
            VerifyError::Invalid(format!("`{}` is not readable text", chunk.keyword))
        })?;
        if text.insert(chunk.keyword.clone(), value).is_some() {
            return Err(VerifyError::Invalid(format!(
                "`{}` appears more than once",
                chunk.keyword
            )));
        }
    }
    let mut rgba = vec![0; reader.output_buffer_size().unwrap_or(0)];
    reader
        .next_frame(&mut rgba)
        .map_err(|e| not_a_card(format!("the PNG image data cannot be read ({e})")))?;
    Ok(Decoded { rgba, text })
}

/// Check a card against the data it carries: read the chunks, draw the data again with the same
/// renderer and compare every pixel.
pub fn verify(bytes: &[u8]) -> Result<Verified, VerifyError> {
    let Decoded { rgba, text } = decode(bytes)?;
    let get = |key: &'static str| text.get(key).ok_or(VerifyError::Missing(key));
    let report = get(KEY_REPORT)?;
    let version = get(KEY_VERSION)?;
    let rubric = get(KEY_RUBRIC)?;
    let provenance = get(KEY_PROVENANCE)?;
    if report.len() > REPORT_MAX_BYTES {
        return Err(VerifyError::Invalid(format!(
            "`{KEY_REPORT}` is larger than {} KiB",
            REPORT_MAX_BYTES / 1024
        )));
    }
    let embedded: Embedded = serde_json::from_str(report)
        .map_err(|e| VerifyError::Invalid(format!("`{KEY_REPORT}` is not card data ({e})")))?;
    if embedded.schema != SCHEMA {
        return Err(VerifyError::Invalid(format!(
            "`{KEY_REPORT}` has schema {}, expected {SCHEMA}",
            embedded.schema
        )));
    }
    let Embedded { theme, card, .. } = embedded;
    let disagree =
        |key: &str| VerifyError::Invalid(format!("`{key}` does not match `{KEY_REPORT}`"));
    if *rubric != card.rubric {
        return Err(disagree(KEY_RUBRIC));
    }
    if Provenance::parse(provenance) != Some(card.provenance) {
        return Err(disagree(KEY_PROVENANCE));
    }
    if text.get(KEY_SNAPSHOT) != card.snapshot_sha256.as_ref() {
        return Err(disagree(KEY_SNAPSHOT));
    }
    if !matches!(card.grade, 'A'..='D' | 'F') {
        return Err(VerifyError::Invalid(format!(
            "grade {:?} is not one of A, B, C, D, F",
            card.grade
        )));
    }
    let drawn = svg::rasterize(&card, theme).map_err(VerifyError::Internal)?;
    let differing = drawn
        .chunks_exact(4)
        .zip(rgba.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    if differing > 0 {
        return Err(VerifyError::Mismatch {
            differing,
            embedded_version: version.clone(),
        });
    }
    Ok(Verified {
        data: card,
        theme,
        version: version.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardKind, render_png};

    fn card() -> CardData {
        CardData {
            kind: CardKind::Server,
            name: "demo".into(),
            version: Some("1.2.3".into()),
            grade: 'C',
            score: 74,
            categories: vec![
                ("Spec".into(), 90),
                ("Quality".into(), 60),
                ("Security".into(), 80),
                ("Performance".into(), 70),
            ],
            errors: 1,
            warnings: 2,
            infos: 3,
            tokens: Some(1234),
            rubric: "v3".into(),
            date: "2026-12-09".into(),
            provenance: Provenance::SelfGraded,
            snapshot_sha256: Some("sha256:abc".into()),
        }
    }

    /// The same PNG with the pixels of `rgba` and the chunks of `text`.
    fn rebuild(rgba: &[u8], text: &[(String, String)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, WIDTH, HEIGHT);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        for (key, value) in text {
            encoder.add_itxt_chunk(key.clone(), value.clone()).unwrap();
        }
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(rgba).unwrap();
        writer.finish().unwrap();
        out
    }

    fn parts(png: &[u8]) -> (Vec<u8>, Vec<(String, String)>) {
        let d = decode(png).unwrap();
        (d.rgba, d.text.into_iter().collect())
    }

    #[test]
    fn a_fresh_card_verifies() {
        for theme in [Theme::Dark, Theme::Light] {
            let png = render_png(&card(), theme).unwrap();
            let verified = verify(&png).unwrap();
            assert_eq!(verified.data, card());
            assert_eq!(verified.theme, theme);
            assert_eq!(verified.version, env!("CARGO_PKG_VERSION"));
        }
    }

    #[test]
    fn the_chunks_are_written_and_the_report_is_canonical() {
        let png = render_png(&card(), Theme::Dark).unwrap();
        let (_, text) = parts(&png);
        let keys: Vec<&str> = text.iter().map(|(k, _)| k.as_str()).collect();
        for key in [
            KEY_REPORT,
            KEY_VERSION,
            KEY_RUBRIC,
            KEY_PROVENANCE,
            KEY_SNAPSHOT,
        ] {
            assert!(keys.contains(&key), "{key}");
        }
        let report = &text.iter().find(|(k, _)| k == KEY_REPORT).unwrap().1;
        assert!(report.starts_with("{\"card\":{\"categories\":"), "{report}");
        let value: serde_json::Value = serde_json::from_str(report).unwrap();
        assert_eq!(
            serde_json_canonicalizer::to_string(&value).unwrap(),
            *report
        );
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["card"]["provenance"], "self-graded");
    }

    #[test]
    fn a_card_without_a_snapshot_hash_has_no_such_chunk() {
        let mut data = card();
        data.snapshot_sha256 = None;
        let png = render_png(&data, Theme::Dark).unwrap();
        assert!(!parts(&png).1.iter().any(|(k, _)| k == KEY_SNAPSHOT));
        verify(&png).unwrap();
    }

    #[test]
    fn one_changed_pixel_fails() {
        let png = render_png(&card(), Theme::Dark).unwrap();
        let (mut rgba, text) = parts(&png);
        rgba[100_000 * 4] ^= 1;
        let tampered = rebuild(&rgba, &text);
        match verify(&tampered) {
            Err(VerifyError::Mismatch { differing: 1, .. }) => {}
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_changed_grade_in_the_metadata_fails() {
        let png = render_png(&card(), Theme::Dark).unwrap();
        let (rgba, mut text) = parts(&png);
        for (key, value) in &mut text {
            if key == KEY_REPORT {
                *value = value.replace("\"grade\":\"C\"", "\"grade\":\"A\"");
            }
        }
        match verify(&rebuild(&rgba, &text)) {
            Err(VerifyError::Mismatch { differing, .. }) => assert!(differing > 0),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_changed_theme_or_provenance_fails() {
        let png = render_png(&card(), Theme::Dark).unwrap();
        let (rgba, text) = parts(&png);
        let edit = |key: &str, from: &str, to: &str| {
            let text: Vec<(String, String)> = text
                .iter()
                .map(|(k, v)| {
                    let v = if k == key {
                        v.replace(from, to)
                    } else {
                        v.clone()
                    };
                    (k.clone(), v)
                })
                .collect();
            rebuild(&rgba, &text)
        };
        assert!(matches!(
            verify(&edit(
                KEY_REPORT,
                "\"theme\":\"dark\"",
                "\"theme\":\"light\""
            )),
            Err(VerifyError::Mismatch { .. })
        ));
        assert!(matches!(
            verify(&edit(KEY_PROVENANCE, "self-graded", "ci-attested")),
            Err(VerifyError::Invalid(_))
        ));
        assert!(matches!(
            verify(&edit(KEY_REPORT, "self-graded", "ci-attested")),
            Err(VerifyError::Invalid(_))
        ));
    }

    #[test]
    fn a_stripped_chunk_fails_and_names_it() {
        let png = render_png(&card(), Theme::Dark).unwrap();
        let (rgba, text) = parts(&png);
        for key in [KEY_REPORT, KEY_VERSION, KEY_RUBRIC, KEY_PROVENANCE] {
            let kept: Vec<_> = text.iter().filter(|(k, _)| k != key).cloned().collect();
            let error = verify(&rebuild(&rgba, &kept)).unwrap_err();
            assert!(
                matches!(error, VerifyError::Missing(k) if k == key),
                "{key}"
            );
            assert!(error.to_string().contains(key));
        }
        let kept: Vec<_> = text
            .iter()
            .filter(|(k, _)| k != KEY_SNAPSHOT)
            .cloned()
            .collect();
        assert!(matches!(
            verify(&rebuild(&rgba, &kept)),
            Err(VerifyError::Invalid(_))
        ));
        assert!(matches!(
            verify(&rebuild(&rgba, &[])),
            Err(VerifyError::Missing(KEY_REPORT))
        ));
    }

    #[test]
    fn garbage_in_the_report_chunk_fails() {
        let png = render_png(&card(), Theme::Dark).unwrap();
        let (rgba, mut text) = parts(&png);
        for (key, value) in &mut text {
            if key == KEY_REPORT {
                *value = "not json".into();
            }
        }
        assert!(matches!(
            verify(&rebuild(&rgba, &text)),
            Err(VerifyError::Invalid(_))
        ));
    }

    #[test]
    fn an_invalid_grade_in_the_report_fails_without_drawing() {
        let png = render_png(&card(), Theme::Dark).unwrap();
        let (rgba, mut text) = parts(&png);
        for (key, value) in &mut text {
            if key == KEY_REPORT {
                *value = value.replace("\"grade\":\"C\"", "\"grade\":\"Z\"");
            }
        }
        let error = verify(&rebuild(&rgba, &text)).unwrap_err();
        assert!(matches!(error, VerifyError::Invalid(_)));
        assert!(!error.is_internal());
    }

    #[test]
    fn a_card_from_another_version_that_differs_says_so() {
        let png = render_png(&card(), Theme::Dark).unwrap();
        let (mut rgba, mut text) = parts(&png);
        rgba[4] ^= 1;
        for (key, value) in &mut text {
            if key == KEY_VERSION {
                *value = "0.0.1".into();
            }
        }
        let error = verify(&rebuild(&rgba, &text)).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("made by mcpgrader 0.0.1"), "{message}");
        assert!(
            message.contains("verify it with mcpgrader 0.0.1"),
            "{message}"
        );
        let same = verify(&{
            let (_, text) = parts(&png);
            rebuild(&rgba, &text)
        })
        .unwrap_err()
        .to_string();
        assert!(!same.contains("verify it with"), "{same}");
    }

    #[test]
    fn files_that_are_not_cards_are_clear_errors() {
        for bytes in [&b""[..], b"hello", b"{\"grade\":\"A\"}", PNG_SIGNATURE] {
            let error = verify(bytes).unwrap_err();
            assert!(matches!(error, VerifyError::NotACard(_)), "{error}");
        }
        assert!(
            verify(b"hello")
                .unwrap_err()
                .to_string()
                .contains("not a PNG image")
        );
        let mut other = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut other, 2, 2);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[0; 12]).unwrap();
        }
        assert!(matches!(verify(&other), Err(VerifyError::NotACard(_))));
    }
}
