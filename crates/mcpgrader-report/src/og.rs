//! The social card (OG image) for one server: a 1200x630 SVG, and its PNG.
//!
//! The SVG is plain shapes and text with attributes only, no CSS, so `resvg`
//! can rasterise it with just the embedded Geist subsets and no browser.

use std::fmt::Write as _;

use anyhow::{Context, Result, bail};
use mcpgrader_core::clean;
use resvg::{tiny_skia, usvg};
use ttf_parser::Face;

use crate::og_card::OgCard;

const WIDTH: u32 = 1200;
const HEIGHT: u32 = 630;

const GEIST_400: &[u8] = include_bytes!("../site/fonts/geist-400.ttf");
const GEIST_600: &[u8] = include_bytes!("../site/fonts/geist-600.ttf");
const GEIST_700: &[u8] = include_bytes!("../site/fonts/geist-700.ttf");

/// Width of the text column, from x = 560 to x = 1100.
const COLUMN: f32 = 540.0;
const TITLE_MAX: f32 = 560.0;
const TITLE_SIZE: u32 = 60;
const TITLE_MIN_SIZE: u32 = 36;
/// Most characters of any text that is measured and drawn.
const PREPARE_MAX: usize = 400;
const MAX_CATEGORIES: usize = 5;
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Colour scheme of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
}

struct Palette {
    name: &'static str,
    bg: &'static str,
    ink: &'static str,
    muted: &'static str,
    line: &'static str,
    track: &'static str,
    /// A to F.
    solid: [&'static str; 5],
    on: [&'static str; 5],
}

impl Theme {
    fn palette(self) -> Palette {
        match self {
            Self::Dark => Palette {
                name: "dark",
                bg: "#0A0F1A",
                ink: "#E6EDF3",
                muted: "#8A98AB",
                line: "#1E293B",
                track: "#162033",
                solid: ["#34D399", "#A3E635", "#FACC15", "#FB923C", "#F87171"],
                on: ["#04130D", "#111A04", "#1C1500", "#1F0D02", "#200505"],
            },
            Self::Light => Palette {
                name: "light",
                bg: "#FFFFFF",
                ink: "#0B1220",
                muted: "#5D6B7E",
                line: "#E3E7EC",
                track: "#F1F3F6",
                solid: ["#047857", "#4D7C0F", "#A16207", "#C2410C", "#B91C1C"],
                on: ["#FFFFFF"; 5],
            },
        }
    }
}

/// The three embedded weights, for measuring text before it is drawn.
struct Metrics {
    regular: Face<'static>,
    semibold: Face<'static>,
}

impl Metrics {
    fn new() -> Result<Self> {
        Ok(Self {
            regular: Face::parse(GEIST_400, 0).context("parsing embedded font")?,
            semibold: Face::parse(GEIST_600, 0).context("parsing embedded font")?,
        })
    }

    /// Width in px of `text` at `size`, with `spacing` px added after every character.
    fn width(&self, face: &Face<'_>, text: &str, size: f32, spacing: f32) -> f32 {
        let upm = f32::from(face.units_per_em());
        text.chars()
            .map(|c| {
                let advance = face
                    .glyph_index(c)
                    .and_then(|g| face.glyph_hor_advance(g))
                    .map_or(upm * 0.6, f32::from);
                advance / upm * size + spacing
            })
            .sum()
    }

    /// `text` cut with a trailing `…` until it is at most `max` px wide.
    fn fit(&self, face: &Face<'_>, text: &str, size: f32, spacing: f32, max: f32) -> String {
        if self.width(face, text, size, spacing) <= max {
            return text.to_string();
        }
        let mut chars: Vec<char> = text.chars().collect();
        while chars.pop().is_some() {
            let candidate: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
            if self.width(face, &candidate, size, spacing) <= max {
                return candidate;
            }
        }
        "…".to_string()
    }

    /// Text that is safe to draw: server text cleaned, invisible and control
    /// characters dropped, whitespace collapsed, and characters the font lacks
    /// shown as `?`.
    fn prepare(&self, text: &str) -> String {
        let visible: String = text
            .chars()
            .take(PREPARE_MAX)
            .map(|c| if c.is_whitespace() { ' ' } else { c })
            .filter(|c| !c.is_control() && !is_invisible(*c))
            .collect();
        clean(&visible)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .map(|c| {
                if self.regular.glyph_index(c).is_some() {
                    c
                } else {
                    '?'
                }
            })
            .collect()
    }
}

fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}'
        | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}')
}

fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Grade letter for a score, by the thresholds in `docs/grading.md`.
fn grade_index(score: u32) -> usize {
    match score {
        90.. => 0,
        80.. => 1,
        70.. => 2,
        60.. => 3,
        _ => 4,
    }
}

fn thousands(n: u64) -> String {
    let digits = n.to_string().into_bytes();
    let groups: Vec<&str> = digits
        .rchunks(3)
        .rev()
        .map(|g| std::str::from_utf8(g).unwrap_or_default())
        .collect();
    groups.join(",")
}

/// `2026-12-08` as `8 Dec 2026`; anything else as it came.
fn long_date(date: &str) -> String {
    let mut parts = date.split('-');
    let parsed = (|| {
        let year: u32 = parts.next()?.parse().ok()?;
        let month: usize = parts.next()?.parse().ok()?;
        let day: u32 = parts.next()?.parse().ok()?;
        let name = MONTHS.get(month.checked_sub(1)?)?;
        parts
            .next()
            .is_none()
            .then(|| format!("{day} {name} {year}"))
    })();
    parsed.unwrap_or_else(|| date.to_string())
}

/// The card as a 1200x630 SVG document.
///
/// Fails when `card.grade` is not a letter from A to F.
pub fn svg(card: &OgCard, theme: Theme) -> Result<String> {
    let grade = match card.grade {
        'A'..='F' if card.grade != 'E' => card.grade,
        other => bail!("grade {other:?} is not one of A, B, C, D, F"),
    };
    let metrics = Metrics::new()?;
    let p = theme.palette();
    let t = p.name;
    let (bg, ink, muted, line, track) = (p.bg, p.ink, p.muted, p.line, p.track);
    let gi = match grade {
        'A' => 0,
        'B' => 1,
        'C' => 2,
        'D' => 3,
        _ => 4,
    };
    let (gsolid, gon) = (p.solid[gi], p.on[gi]);

    let name = metrics.prepare(&card.name);
    let mut size = TITLE_SIZE;
    while size > TITLE_MIN_SIZE
        && metrics.width(&metrics.semibold, &name, size as f32, -0.03 * size as f32) > TITLE_MAX
    {
        size -= 1;
    }
    let title = metrics.fit(
        &metrics.semibold,
        &name,
        size as f32,
        -0.03 * size as f32,
        TITLE_MAX,
    );
    let spacing = -0.03 * size as f32;

    let score = card.score.min(100);
    let (noun, heading) = if card.cli {
        ("command", "CLI report card (experimental)")
    } else {
        ("tool", "MCP server report card")
    };
    let tools = format!(
        "{} {}",
        card.tools,
        crate::site::plural(card.tools as u64, noun)
    );
    let mut rest = format!(" · {score}/100 · {tools}");
    if let Some(tokens) = card.tokens {
        let _ = write!(
            rest,
            " · {} {}",
            thousands(tokens),
            crate::site::plural(tokens, "token")
        );
    }
    let vendor_room = COLUMN - metrics.width(&metrics.regular, &rest, 26.0, 0.0) - 6.0;
    let vendor = card
        .vendor
        .as_deref()
        .map(|v| metrics.prepare(v))
        .filter(|v| !v.is_empty())
        .map(|v| xml(&metrics.fit(&metrics.regular, &v, 26.0, 0.0, vendor_room)));
    let mut meta = String::new();
    if let Some(vendor) = &vendor {
        let _ = write!(meta, "{vendor} · ");
    }
    let _ = write!(
        meta,
        "<tspan fill=\"{ink}\" font-weight=\"600\">{score}</tspan>/100 · {}",
        xml(&tools)
    );
    if let Some(tokens) = card.tokens {
        let _ = write!(
            meta,
            " · {} {}",
            thousands(tokens),
            crate::site::plural(tokens, "token")
        );
    }

    let mut bars = String::new();
    for (i, (label, value)) in card.categories.iter().take(MAX_CATEGORIES).enumerate() {
        let y = 300 + i * 52;
        let value = (*value).min(100);
        let label = metrics.prepare(label);
        let label = xml(&metrics.fit(&metrics.regular, &label, 22.0, 0.0, 400.0));
        let fill = p.solid[grade_index(value)];
        let bar = (540 * value + 50) / 100;
        let _ = write!(
            bars,
            "  <text x=\"560\" y=\"{y}\" font-size=\"22\" fill=\"{muted}\">{label}</text>\n  \
             <text x=\"1100\" y=\"{y}\" font-size=\"22\" font-weight=\"600\" fill=\"{ink}\" text-anchor=\"end\">{value}</text>\n  \
             <rect x=\"560\" y=\"{by}\" width=\"540\" height=\"10\" rx=\"5\" fill=\"{track}\"/>\n",
            by = y + 12,
        );
        // A zero-width rect is invalid SVG (usvg warns and skips it), so a score of 0 draws no bar.
        if bar > 0 {
            let _ = writeln!(
                bars,
                "  <rect x=\"560\" y=\"{by}\" width=\"{bar}\" height=\"10\" rx=\"5\" fill=\"{fill}\"/>",
                by = y + 12,
            );
        }
    }

    let site = metrics.prepare(&card.site_label);
    let site = xml(&metrics.fit(&metrics.semibold, &site, 22.0, 0.0, 520.0));
    let date = xml(&long_date(&metrics.prepare(&card.date)));
    let (prefix, suffix) = ("Re-checked daily".to_string(), format!(" · {date}"));
    let footer = match card.version.as_deref().map(|v| metrics.prepare(v)) {
        Some(version) if !version.is_empty() => {
            let fixed = format!("{prefix} · v{suffix}");
            let room = 470.0 - metrics.width(&metrics.regular, &fixed, 22.0, 0.0);
            let version = xml(&metrics.fit(&metrics.regular, &version, 22.0, 0.0, room));
            format!("{prefix} · v{version}{suffix}")
        }
        _ => format!("{prefix}{suffix}"),
    };

    let title = xml(&title);
    Ok(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}" font-family="Geist">
  <defs>
    <radialGradient id="og-glow-{t}" cx="0.15" cy="0" r="0.8"><stop offset="0" stop-color="#10B981" stop-opacity="0.22"/><stop offset="1" stop-color="#10B981" stop-opacity="0"/></radialGradient>
    <pattern id="og-grid-{t}" width="40" height="40" patternUnits="userSpaceOnUse"><path d="M40 0H0V40" fill="none" stroke="{line}" stroke-width="1"/></pattern>
    <linearGradient id="og-fade-{t}" x1="0" x2="0" y1="0" y2="1"><stop offset="0" stop-color="{bg}" stop-opacity="0"/><stop offset="0.7" stop-color="{bg}" stop-opacity="1"/></linearGradient>
  </defs>
  <rect width="1200" height="630" fill="{bg}"/>
  <rect width="1200" height="630" fill="url(#og-grid-{t})" opacity="0.6"/>
  <rect width="1200" height="630" fill="url(#og-fade-{t})"/>
  <rect width="1200" height="630" fill="url(#og-glow-{t})"/>
  <g transform="translate(80 64) scale(0.75)">
    <path fill="#059669" d="M16 6H44L58 20V48A10 10 0 0 1 48 58H16A10 10 0 0 1 6 48V16A10 10 0 0 1 16 6Z"/>
    <path fill="#fff" fill-opacity=".45" d="M44 6V16A4 4 0 0 0 48 20H58Z"/>
    <path fill="#fff" fill-rule="evenodd" d="M27.5 15H36.5L48 50H39.5L37.2 42H26.8L24.5 50H16ZM28.8 35H35.2L32 24.1Z"/>
  </g>
  <text x="136" y="104" font-size="30" font-weight="600" fill="{ink}" letter-spacing="-0.5">mcpgrader</text>
  <text x="1120" y="104" font-size="22" fill="{muted}" text-anchor="end">{heading}</text>

  <g transform="translate(80 196)">
    <path d="M0 24A24 24 0 0 1 24 0H222L300 78V276A24 24 0 0 1 276 300H24A24 24 0 0 1 0 276Z" fill="{gsolid}"/>
    <path d="M222 0V54A24 24 0 0 0 246 78H300Z" fill="#fff" fill-opacity="0.42"/>
    <text x="150" y="232" font-size="230" font-weight="700" fill="{gon}" text-anchor="middle" letter-spacing="-8">{grade}</text>
  </g>

  <text x="560" y="214" font-size="{size}" font-weight="600" fill="{ink}" letter-spacing="{spacing:.2}">{title}</text>
  <text x="560" y="254" font-size="26" fill="{muted}">{meta}</text>
{bars}
  <line x1="80" y1="548" x2="1120" y2="548" stroke="{line}"/>
  <text x="80" y="586" font-size="22" fill="{muted}">{footer}</text>
  <text x="1120" y="586" font-size="22" font-weight="600" fill="{ink}" text-anchor="end">{site}</text>
</svg>
"##
    ))
}

/// The card as a 1200x630 PNG, drawn with only the embedded font.
pub fn render_png(card: &OgCard, theme: Theme) -> Result<Vec<u8>> {
    let svg = svg(card, theme)?;
    let mut db = usvg::fontdb::Database::new();
    for data in [GEIST_400, GEIST_600, GEIST_700] {
        db.load_font_data(data.to_vec());
    }
    db.set_sans_serif_family("Geist");
    db.set_serif_family("Geist");
    let options = usvg::Options {
        font_family: "Geist".to_string(),
        ..usvg::Options::default()
    };
    let fonts = usvg::FontdbResolver::new(move || db);
    let resolvers = usvg::Resolvers {
        font: &fonts,
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_str(&svg, &options, &resolvers).context("parsing the card SVG")?;
    let mut pixmap = tiny_skia::Pixmap::new(WIDTH, HEIGHT).context("allocating the card pixmap")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().context("encoding the card PNG")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> OgCard {
        OgCard {
            name: "github-mcp-server".into(),
            vendor: Some("GitHub".into()),
            grade: 'B',
            score: 80,
            cli: false,
            tools: 41,
            tokens: Some(8940),
            version: Some("1.0.0".into()),
            date: "2026-12-08".into(),
            site_label: "mcpgrader.github.io/leaderboard".into(),
            categories: vec![
                ("Spec".into(), 100),
                ("Quality".into(), 71),
                ("Security".into(), 85),
                ("Performance".into(), 72),
            ],
        }
    }

    #[test]
    fn svg_snapshot() {
        insta::assert_snapshot!(svg(&sample(), Theme::Dark).unwrap());
    }

    #[test]
    fn a_cli_card_says_commands() {
        let mut card = sample();
        card.cli = true;
        card.tools = 1;
        card.categories = vec![("Conventions".into(), 100), ("Quality".into(), 90)];
        let out = svg(&card, Theme::Dark).unwrap();
        assert!(out.contains("CLI report card (experimental)"));
        assert!(!out.contains("MCP server report card"));
        assert!(out.contains("1 command"));
        assert!(!out.contains("1 commands") && !out.contains("tool"));
        assert!(out.contains(">Conventions</text>"));
        card.tools = 12;
        assert!(svg(&card, Theme::Dark).unwrap().contains("12 commands"));
        assert!(svg(&sample(), Theme::Dark).unwrap().contains("41 tools"));
    }

    #[test]
    fn hostile_text_is_escaped() {
        let mut card = sample();
        let hostile = "<script>&\"'\u{202e}x\u{0}y";
        card.name = hostile.into();
        card.vendor = Some(hostile.into());
        card.version = Some(hostile.into());
        card.site_label = hostile.into();
        card.categories = vec![(hostile.into(), 50)];
        let out = svg(&card, Theme::Light).unwrap();
        assert!(!out.contains("<script"));
        assert!(!out.contains('\u{202e}'));
        assert!(!out.contains('\0'));
        assert!(out.contains("&lt;script&gt;&amp;&quot;&apos;"));
        assert_only_known_tags(&out);
    }

    /// Every `<` in the document opens a tag we wrote.
    fn assert_only_known_tags(svg: &str) {
        for part in svg.split('<').skip(1) {
            let tag = part
                .trim_start_matches('/')
                .split(['>', ' ', '/'])
                .next()
                .unwrap();
            assert!(
                [
                    "text",
                    "tspan",
                    "rect",
                    "path",
                    "g",
                    "defs",
                    "radialGradient",
                    "stop",
                    "pattern",
                    "linearGradient",
                    "line",
                    "svg",
                ]
                .contains(&tag),
                "unexpected tag {tag}"
            );
        }
    }

    #[test]
    fn long_names_shrink_then_truncate() {
        let metrics = Metrics::new().unwrap();
        let mut card = sample();
        card.name = "a-rather-long-server-name".into();
        let out = svg(&card, Theme::Dark).unwrap();
        let size: u32 = out
            .split("y=\"214\" font-size=\"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .and_then(|s| s.parse().ok())
            .unwrap();
        assert!((TITLE_MIN_SIZE..TITLE_SIZE).contains(&size), "{size}");

        card.name = "x".repeat(200);
        let out = svg(&card, Theme::Dark).unwrap();
        assert!(out.contains("y=\"214\" font-size=\"36\""));
        let title = out
            .split("letter-spacing=\"-1.08\">")
            .nth(1)
            .and_then(|s| s.split('<').next())
            .unwrap();
        assert!(title.ends_with('…'));
        assert!(metrics.width(&metrics.semibold, title, 36.0, -1.08) <= TITLE_MAX);
    }

    #[test]
    fn a_huge_name_is_cut_before_it_is_measured() {
        let mut card = sample();
        card.name = "n".repeat(1 << 20);
        card.vendor = Some(card.name.clone());
        card.categories = vec![(card.name.clone(), u32::MAX)];
        card.tokens = Some(u64::MAX);
        card.tools = usize::MAX;
        let start = std::time::Instant::now();
        let out = svg(&card, Theme::Dark).unwrap();
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        assert!(out.len() < 20_000);
    }

    #[test]
    fn png_is_deterministic_and_sized() {
        let a = render_png(&sample(), Theme::Dark).unwrap();
        let b = render_png(&sample(), Theme::Dark).unwrap();
        assert_eq!(a, b);
        assert_eq!(&a[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(u32::from_be_bytes(a[16..20].try_into().unwrap()), 1200);
        assert_eq!(u32::from_be_bytes(a[20..24].try_into().unwrap()), 630);
    }

    #[test]
    fn invalid_grade_is_an_error() {
        for grade in ['E', 'a', 'Z', '<', '\0'] {
            let mut card = sample();
            card.grade = grade;
            assert!(svg(&card, Theme::Dark).is_err());
            assert!(render_png(&card, Theme::Dark).is_err());
        }
    }

    #[test]
    fn optional_parts_and_clamps() {
        let mut card = sample();
        card.vendor = None;
        card.tokens = None;
        card.version = None;
        card.score = 250;
        card.categories = vec![("Spec".into(), 900)];
        let out = svg(&card, Theme::Dark).unwrap();
        assert!(out.contains("Re-checked daily · 8 Dec 2026"));
        assert!(!out.contains("tokens"));
        assert!(out.contains("width=\"540\" height=\"10\" rx=\"5\" fill=\"#34D399\""));
        assert!(out.contains(">100</tspan>/100"));
    }

    #[test]
    fn thousands_separators() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(8940), "8,940");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    #[ignore = "writes sample PNGs for a visual check"]
    fn write_samples() {
        let dir = std::env::var("OG_SAMPLE_DIR").unwrap();
        for (theme, name) in [(Theme::Dark, "dark"), (Theme::Light, "light")] {
            let png = render_png(&sample(), theme).unwrap();
            std::fs::write(format!("{dir}/og-sample-{name}.png"), png).unwrap();
        }
    }
}
