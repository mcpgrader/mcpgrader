//! Escaping, icons, number and date formatting, and the page frame shared by every page.

use std::fmt::Write as _;

use mcpgrader_core::excerpt;

use super::{Builder, Kind};

/// Longest text from a server that is placed in a page, in characters.
const TEXT_MAX: usize = 600;

/// Longest note shown under a graded server, in characters.
const NOTE_MAX: usize = 200;

pub(super) const REPO: &str = "https://github.com/mcpgrader/mcpgrader";
pub(super) const CHECKS_DOC: &str =
    "https://github.com/mcpgrader/mcpgrader/blob/main/docs/checks.md";
pub(super) const CALIBRATION_DOC: &str =
    "https://github.com/mcpgrader/mcpgrader/blob/main/docs/calibration.md";

/// `text` from a server or a file: made one line, bounded, cleaned of control
/// and invisible characters, and escaped for element text and quoted attributes.
pub(super) fn esc(text: &str) -> String {
    esc_max(text, TEXT_MAX)
}

fn esc_max(text: &str, max: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max));
    for c in excerpt(text, max).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// `text` escaped for element text and quoted attributes, and nothing else: no
/// collapsing, cutting or cleaning. For values that must stay exact (commands, URLs).
pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

pub(super) fn fmt_int(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(super) fn fmt_tokens(n: u64) -> String {
    if n < 1000 {
        return n.to_string();
    }
    let tenths = n.saturating_add(50) / 100;
    if tenths.is_multiple_of(10) {
        format!("{}k", tenths / 10)
    } else {
        format!("{}.{}k", tenths / 10, tenths % 10)
    }
}

pub(super) fn band(tokens: u64) -> &'static str {
    match tokens {
        0..=1500 => "lean",
        1501..=5000 => "ok",
        5001..=20000 => "heavy",
        _ => "huge",
    }
}

pub(super) fn band_label(band: &str) -> &'static str {
    match band {
        "lean" => "lean",
        "ok" => "moderate",
        "heavy" => "heavy",
        _ => "very heavy",
    }
}

/// Square-root scale against 80k tokens, at least 4%.
pub(super) fn token_width(tokens: u64) -> u32 {
    let share = (tokens as f64 / 80_000.0).sqrt() * 100.0;
    if share.is_nan() {
        return 4;
    }
    share.round().clamp(4.0, 100.0) as u32
}

pub(super) fn grade_of(score: u32) -> char {
    match score {
        90.. => 'A',
        80..=89 => 'B',
        70..=79 => 'C',
        60..=69 => 'D',
        _ => 'F',
    }
}

/// Whether `date` is a real calendar date written `YYYY-MM-DD`.
pub(super) fn valid_date(date: &str) -> bool {
    parse_date(date).is_some()
}

fn parse_date(date: &str) -> Option<(i64, i64, i64)> {
    let bytes = date.as_bytes();
    if bytes.len() != 10 {
        return None;
    }
    let ok = bytes.iter().enumerate().all(|(i, b)| match i {
        4 | 7 => *b == b'-',
        _ => b.is_ascii_digit(),
    });
    if !ok {
        return None;
    }
    let year: i64 = date[0..4].parse().ok()?;
    let month: i64 = date[5..7].parse().ok()?;
    let day: i64 = date[8..10].parse().ok()?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (year >= 1970 && (1..=last).contains(&day)).then_some((year, month, day))
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn day_number((year, month, day): (i64, i64, i64)) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// A graded row's `note` (the last good result is shown): a muted line with the stale-check icon.
pub(super) fn note_line(note: &str, class: &str) -> String {
    format!(
        "<p class=\"{class} flex items-start gap-1 text-xs text-muted\"><span class=\"mt-px shrink-0\">{}</span><span class=\"min-w-0 [overflow-wrap:anywhere]\">{}</span></p>",
        icon("alert", "size-3.5"),
        esc_max(note, NOTE_MAX)
    )
}

/// The warning icon and sr-only text that mark a last check older than the run date.
pub(super) fn stale_mark(inner: &str) -> String {
    format!(
        "<span class=\"inline-flex items-center gap-1 text-warn\" title=\"The latest check didn't complete or is late. Showing the last good result.\">{}{inner}<span class=\"sr-only\">, last successful check</span></span>",
        icon("alert", "size-3.5")
    )
}

/// Whole days from `from` to `to`, when both are valid dates.
pub(super) fn days_between(from: &str, to: &str) -> Option<i64> {
    Some(day_number(parse_date(to)?) - day_number(parse_date(from)?))
}

/// `2 Dec`, or `2 Dec 2025` when the year differs from `today`'s.
pub(super) fn human_date(date: &str, today: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let Some((year, month, day)) = parse_date(date) else {
        return String::new();
    };
    let name = MONTHS[(month - 1) as usize];
    match parse_date(today) {
        Some((current, _, _)) if current == year => format!("{day} {name}"),
        _ => format!("{day} {name} {year}"),
    }
}

/// `noun` for a count: `server` for 1, `servers` otherwise.
pub(crate) fn plural(n: u64, noun: &str) -> String {
    if n == 1 {
        noun.to_string()
    } else {
        format!("{noun}s")
    }
}

/// Words for a category slug (`source-control` is `Source control`). A slug that is not
/// in the map gets its words joined by spaces and the first letter in capitals.
pub(super) fn category_label(slug: &str) -> String {
    let known = match slug {
        "ai-ml" => "AI & ML",
        "browser-automation" => "Browser automation",
        "cloud-infra" => "Cloud & infra",
        "communication" => "Communication",
        "crm-sales" => "CRM & sales",
        "database" => "Database",
        "dev-tools" => "Dev tools",
        "docs-knowledge" => "Docs & knowledge",
        "files-storage" => "Files & storage",
        "observability" => "Observability",
        "other" => "Other",
        "payments-commerce" => "Payments",
        "productivity" => "Productivity",
        "project-management" => "Project management",
        "search-web" => "Search & web",
        "security" => "Security",
        "source-control" => "Source control",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    let mut out = slug.replace('-', " ");
    if let Some(first) = out.get(..1) {
        out = first.to_uppercase() + &out[1..];
    }
    out
}

/// A category slug as stored in a row: only `a-z`, `0-9` and `-`.
pub(super) fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 48
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `value` as one shell word: left alone when it is plain, otherwise in single quotes.
pub(super) fn shell_quote(value: &str) -> String {
    let plain = !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c));
    if plain {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

pub(super) fn icon(name: &str, class: &str) -> String {
    let paths = match name {
        "copy" => {
            "<rect x=\"9\" y=\"9\" width=\"12\" height=\"12\" rx=\"2\"/><path d=\"M5 15V5a2 2 0 0 1 2-2h10\"/>"
        }
        "check" => "<path d=\"M20 6 9 17l-5-5\"/>",
        "search" => "<circle cx=\"11\" cy=\"11\" r=\"7\"/><path d=\"m20 20-3.5-3.5\"/>",
        "sun" => {
            "<circle cx=\"12\" cy=\"12\" r=\"4\"/><path d=\"M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4\"/>"
        }
        "moon" => "<path d=\"M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z\"/>",
        "lock" => {
            "<rect x=\"4\" y=\"11\" width=\"16\" height=\"10\" rx=\"2\"/><path d=\"M8 11V7a4 4 0 0 1 8 0v4\"/>"
        }
        "arrow-right" => "<path d=\"M5 12h14M13 6l6 6-6 6\"/>",
        "arrow-left" => "<path d=\"M19 12H5M11 18l-6-6 6-6\"/>",
        "sort" => "<path d=\"m7 10 5 5 5-5\"/>",
        "github" => {
            "<path d=\"M9 19c-4.3 1.4-4.3-2.5-6-3m12 5v-3.5c0-1 .1-1.4-.5-2 2.8-.3 5.5-1.4 5.5-6a4.6 4.6 0 0 0-1.3-3.2 4.2 4.2 0 0 0-.1-3.2s-1.1-.3-3.5 1.3a12.3 12.3 0 0 0-6.2 0C6.5 2.8 5.4 3.1 5.4 3.1a4.2 4.2 0 0 0-.1 3.2A4.6 4.6 0 0 0 4 9.5c0 4.6 2.7 5.7 5.5 6-.6.6-.6 1.2-.5 2V21\"/>"
        }
        "refresh" => "<path d=\"M21 12a9 9 0 1 1-2.6-6.4L21 8\"/><path d=\"M21 3v5h-5\"/>",
        "flag" => "<path d=\"M4 22V4M4 4h13l-2 4 2 4H4\"/>",
        "user" => "<circle cx=\"12\" cy=\"8\" r=\"4\"/><path d=\"M4 21a8 8 0 0 1 16 0\"/>",
        "alert" => {
            "<path d=\"M12 9v4M12 17h.01\"/><path d=\"M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z\"/>"
        }
        "info" => "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 16v-4M12 8h.01\"/>",
        "x" => "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"m15 9-6 6M9 9l6 6\"/>",
        "terminal" => "<path d=\"m4 17 6-5-6-5M12 19h8\"/>",
        "clock" => "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 7v5l3 2\"/>",
        _ => "",
    };
    format!(
        "<svg class=\"{class}\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" \
         stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\">{paths}</svg>"
    )
}

pub(super) fn mark(class: &str) -> String {
    format!(
        "<svg class=\"{class}\" viewBox=\"6 6 52 52\" aria-hidden=\"true\">\
         <path fill=\"#059669\" d=\"M16 6H44L58 20V48A10 10 0 0 1 48 58H16A10 10 0 0 1 6 48V16A10 10 0 0 1 16 6Z\"/>\
         <path fill=\"#fff\" fill-opacity=\".45\" d=\"M44 6V16A4 4 0 0 0 48 20H58Z\"/>\
         <path fill=\"#fff\" fill-rule=\"evenodd\" d=\"M27.5 15H36.5L48 50H39.5L37.2 42H26.8L24.5 50H16ZM28.8 35H35.2L32 24.1Z\"/></svg>"
    )
}

/// A grade badge; `letter` is one of `A` to `F`.
pub(super) fn grade_badge(letter: char, large: bool) -> String {
    let class = if large { "grade grade-lg" } else { "grade" };
    format!(
        "<span class=\"{class}\" data-grade=\"{letter}\" aria-label=\"Grade {letter}\"><span aria-hidden=\"true\">{letter}</span></span>"
    )
}

pub(super) fn official_tag() -> String {
    format!(
        "<span class=\"inline-flex items-center gap-1 rounded-full bg-accent-soft px-1.5 py-px text-[11px] font-medium text-accent\">{}official</span>",
        icon("check", "size-3")
    )
}

pub(super) fn community_tag() -> &'static str {
    "<span class=\"rounded-full border border-line px-1.5 py-px text-[11px] text-faint\">community</span>"
}

/// The "MCP" or "CLI" chip of a row.
pub(super) fn kind_chip(kind: Kind) -> String {
    let title = match kind {
        Kind::Mcp => "MCP server",
        Kind::Cli => "Command-line tool. CLI grading is experimental.",
    };
    format!(
        "<span class=\"rounded-full border border-line px-1.5 py-px text-[11px] font-medium text-faint\" title=\"{title}\">{}</span>",
        kind.label()
    )
}

/// Marks CLI grading as experimental.
pub(super) fn experimental_tag(rubric: &str) -> String {
    format!(
        "<span class=\"rounded-full border border-line px-1.5 py-px text-[11px] text-faint\" title=\"CLI grading is experimental: the rubric ({}) and the report layout may change.\">experimental</span>",
        esc(rubric)
    )
}

fn copy_button(target_id: &str) -> String {
    format!(
        "<button type=\"button\" class=\"js-only inline-flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-md text-faint \
         hover:bg-subtle hover:text-ink\" data-copy=\"{target_id}\" aria-label=\"Copy command\">{}{}</button>",
        icon("copy", "size-4 copy-icon"),
        icon("check", "size-4 hidden text-accent done-icon"),
    )
}

/// Longest command that is shown with a copy button, in characters.
const CMD_MAX: usize = 2000;

/// A character that must not be in a command the copy button copies: a control,
/// bidi or invisible character, or a space that is not a plain one.
fn unsafe_in_command(c: char) -> bool {
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(c,
            '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}')
}

/// A command line with a copy button. `id` is ours; `text` is escaped here, never
/// altered. A command that is long or holds characters that cannot be copied
/// safely is replaced by a note.
pub(super) fn cmd(id: &str, text: &str, wrap: bool) -> String {
    let extra = if wrap { " cmd-wrap" } else { "" };
    if text.chars().count() > CMD_MAX || text.chars().any(unsafe_in_command) {
        return "<p class=\"text-sm text-muted\">Command not shown: it contains characters that cannot be copied safely.</p>".to_string();
    }
    format!(
        "<div class=\"cmd{extra}\"><code id=\"{id}\">{}</code>{}</div>",
        escape(text),
        copy_button(id)
    )
}

/// Which header link is the current page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Nav {
    Index,
    About,
    Server,
    Category,
    Page,
}

/// What goes in the `<head>` of one page.
pub(super) struct Head {
    pub title: String,
    pub description: String,
    /// Path of the page below the site URL, for the canonical link. Empty for the home page.
    pub path: String,
    pub og_image: Option<String>,
    /// The trail from the home page to this page, as raw label and path. With two or more
    /// steps and a site URL, it is given to search engines as a `BreadcrumbList`.
    pub crumbs: Vec<(String, String)>,
}

/// `value` as JSON that is safe inside a `<script>` element: `<`, `>` and `&` are escaped,
/// so no server text can close the element.
fn script_json(value: &serde_json::Value) -> String {
    serde_json::to_string(value)
        .unwrap_or_default()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

/// A `BreadcrumbList` for `crumbs` below `site`, as JSON-LD. Labels are bounded and cleaned.
pub(super) fn breadcrumb_ld(site: &str, crumbs: &[(String, String)]) -> String {
    let items: Vec<serde_json::Value> = crumbs
        .iter()
        .enumerate()
        .map(|(i, (label, path))| {
            serde_json::json!({
                "@type": "ListItem",
                "position": i + 1,
                "name": excerpt(label, TEXT_MAX),
                "item": format!("{site}/{path}"),
            })
        })
        .collect();
    script_json(&serde_json::json!({
        "@context": "https://schema.org",
        "@type": "BreadcrumbList",
        "itemListElement": items,
    }))
}

impl Builder<'_> {
    fn header(&self, depth: usize, active: Nav) -> String {
        let link = |href: String, label: &str, key: Nav| {
            let current = if key == active {
                " aria-current=\"page\""
            } else {
                ""
            };
            format!(
                "<a href=\"{href}\"{current} class=\"rounded-md px-2.5 py-1.5 text-muted hover:bg-subtle hover:text-ink \
                 aria-[current=page]:text-ink aria-[current=page]:font-medium\">{label}</a>"
            )
        };
        let home = self.href(depth, "index.html");
        format!(
            "<header class=\"sticky top-0 z-30 border-b border-line bg-canvas/80 backdrop-blur-md\">\n  \
             <div class=\"mx-auto flex h-14 max-w-6xl items-center gap-3 px-4 sm:px-6\">\n    \
             <a href=\"{home}\" class=\"flex items-center gap-2 text-[17px] font-semibold tracking-tight\" aria-label=\"mcpgrader leaderboard, home\">{}<span>mcpgrader</span></a>\n    \
             <span class=\"hidden rounded-full border border-line px-2 py-0.5 text-xs text-faint sm:inline\">leaderboard</span>\n    \
             <nav class=\"ml-auto flex items-center gap-0.5 text-sm\" aria-label=\"Main\">\n      \
             <span class=\"hidden sm:contents\">{}</span>\n      {}\n      \
             <a href=\"{REPO}\" class=\"hidden items-center gap-1.5 rounded-md px-2.5 py-1.5 text-muted hover:bg-subtle hover:text-ink sm:inline-flex\">{}<span>GitHub</span></a>\n      \
             <button type=\"button\" id=\"theme-toggle\" class=\"js-only ml-1 inline-flex size-8 cursor-pointer items-center justify-center rounded-md border border-line text-muted hover:bg-subtle hover:text-ink\" aria-label=\"Switch colour theme\">\n        {}{}\n      </button>\n    \
             </nav>\n  </div>\n</header>\n",
            mark("size-7"),
            link(home.clone(), "Leaderboard", Nav::Index),
            link(self.about_href(depth), "Methodology", Nav::About),
            icon("github", "size-4"),
            icon("moon", "size-4 theme-dark-icon"),
            icon("sun", "size-4 theme-light-icon hidden"),
        )
    }

    fn footer(&self, depth: usize) -> String {
        let about = self.about_href(depth);
        let methodology = self
            .methodology()
            .map_or("Methodology".to_string(), |page| esc(&page.title));
        let policy = self.policy_href(depth);
        let rubric = if self.rubric.is_empty() {
            String::new()
        } else {
            format!(" &middot; rubric {}", esc(&self.rubric))
        };
        let pages: String = self
            .listed_pages()
            .map(|page| {
                format!(
                    "\n      <a class=\"hover:text-ink\" href=\"{}\">{}</a>",
                    self.href(depth, &format!("{}.html", page.slug)),
                    esc(&page.title)
                )
            })
            .collect();
        format!(
            "<footer class=\"border-t border-line\">\n  \
             <div class=\"mx-auto flex max-w-6xl flex-col gap-6 px-4 py-10 text-sm text-muted sm:px-6 md:flex-row md:items-start md:justify-between\">\n    \
             <div class=\"max-w-sm\">\n      \
             <div class=\"flex items-center gap-2 font-semibold text-ink\">{} mcpgrader</div>\n      \
             <p class=\"mt-2 text-faint\">Grades are heuristics from what a server advertises. They are not a security audit, and a finding says &ldquo;suspicious&rdquo;, never &ldquo;malicious&rdquo;.</p>\n    </div>\n    \
             <nav aria-label=\"Footer\" class=\"grid grid-cols-2 gap-x-10 gap-y-2 sm:grid-cols-3\">\n      \
             <a class=\"hover:text-ink\" href=\"{about}\">{methodology}</a>\n      \
             <a class=\"hover:text-ink\" href=\"{policy}\">Maintainer policy</a>\n      \
             <a class=\"hover:text-ink\" href=\"{CALIBRATION_DOC}\">Calibration</a>\n      \
             <a class=\"hover:text-ink\" href=\"{}\">index.json</a>\n      \
             <a class=\"hover:text-ink\" href=\"{REPO}\">mcpgrader on GitHub</a>{pages}\n    </nav>\n  </div>\n  \
             <div class=\"mx-auto max-w-6xl px-4 pb-8 text-xs text-faint sm:px-6\">Generated {} by mcpgrader{rubric}</div>\n</footer>\n",
            mark("size-5"),
            self.href(depth, "data/index.json"),
            esc(&self.options.date),
        )
    }

    /// A whole page: `<head>`, header, `main` (already built) and footer.
    pub(super) fn page(&self, depth: usize, head: &Head, active: Nav, main: &str) -> String {
        let title = esc(&head.title);
        let description = esc(&head.description);
        let mut out = String::new();
        let _ = write!(
            out,
            "<!doctype html>\n<html lang=\"en\" class=\"no-js\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <title>{title}</title>\n<meta name=\"description\" content=\"{description}\">\n"
        );
        let site_name = esc(&self.options.title);
        if let Some(site) = &self.options.site_url {
            let url = escape(&format!("{site}/{}", head.path));
            let _ = write!(
                out,
                "<link rel=\"canonical\" href=\"{url}\">\n<meta property=\"og:url\" content=\"{url}\">\n"
            );
        }
        let card = if head.og_image.is_some() {
            "summary_large_image"
        } else {
            "summary"
        };
        let _ = write!(
            out,
            "<meta name=\"robots\" content=\"index, follow, max-image-preview:large\">\n\
             <meta property=\"og:type\" content=\"website\">\n<meta property=\"og:site_name\" content=\"{site_name}\">\n\
             <meta property=\"og:title\" content=\"{title}\">\n<meta property=\"og:description\" content=\"{description}\">\n"
        );
        if let Some(image) = &head.og_image {
            let _ = writeln!(
                out,
                "<meta property=\"og:image\" content=\"{}\">",
                escape(image)
            );
        }
        let _ = write!(
            out,
            "<meta name=\"twitter:card\" content=\"{card}\">\n<meta name=\"twitter:title\" content=\"{title}\">\n\
             <meta name=\"twitter:description\" content=\"{description}\">\n"
        );
        if let Some(site) = &self.options.site_url
            && head.crumbs.len() >= 2
        {
            let _ = writeln!(
                out,
                "<script type=\"application/ld+json\">{}</script>",
                breadcrumb_ld(site, &head.crumbs)
            );
        }
        let _ = write!(
            out,
            "<meta name=\"theme-color\" content=\"#f7f8fa\" media=\"(prefers-color-scheme: light)\">\n\
             <meta name=\"theme-color\" content=\"#0a0f1a\" media=\"(prefers-color-scheme: dark)\">\n\
             <link rel=\"icon\" href=\"{}\" type=\"image/svg+xml\">\n\
             <link rel=\"preload\" href=\"{}\" as=\"font\" type=\"font/woff2\" crossorigin>\n\
             <link rel=\"stylesheet\" href=\"{}\">\n\
             <script>document.documentElement.classList.remove(\"no-js\");try{{var t=localStorage.getItem(\"theme\");if(t)document.documentElement.dataset.theme=t}}catch(_){{}}</script>\n\
             <script src=\"{}\" defer></script>\n</head>\n\
             <body class=\"min-h-dvh font-sans text-[15px] antialiased\">\n\
             <a href=\"#main\" class=\"sr-only focus:not-sr-only focus:fixed focus:left-3 focus:top-3 focus:z-50 focus:rounded-md focus:bg-surface focus:px-3 focus:py-2 focus:text-sm focus:shadow\">Skip to content</a>\n",
            self.href(depth, "assets/favicon.svg"),
            self.href(depth, "assets/fonts/geist-latin.woff2"),
            self.href(depth, "assets/site.css"),
            self.href(depth, "assets/site.js"),
        );
        out.push_str(&self.header(depth, active));
        if let Some(notice) = &self.options.notice {
            let _ = writeln!(
                out,
                "<div role=\"status\" class=\"border-b border-line bg-subtle\">\n  <p class=\"mx-auto max-w-6xl px-4 py-2.5 text-sm font-medium text-ink sm:px-6\">{}</p>\n</div>",
                esc(notice)
            );
        }
        out.push_str(main);
        out.push_str(&self.footer(depth));
        out.push_str("</body>\n</html>\n");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_labels_come_from_a_fixed_map() {
        for (slug, label) in [
            ("ai-ml", "AI & ML"),
            ("browser-automation", "Browser automation"),
            ("cloud-infra", "Cloud & infra"),
            ("communication", "Communication"),
            ("crm-sales", "CRM & sales"),
            ("database", "Database"),
            ("dev-tools", "Dev tools"),
            ("docs-knowledge", "Docs & knowledge"),
            ("files-storage", "Files & storage"),
            ("observability", "Observability"),
            ("other", "Other"),
            ("payments-commerce", "Payments"),
            ("productivity", "Productivity"),
            ("project-management", "Project management"),
            ("search-web", "Search & web"),
            ("security", "Security"),
            ("source-control", "Source control"),
        ] {
            assert_eq!(category_label(slug), label, "{slug}");
        }
    }

    #[test]
    fn an_unknown_category_slug_is_title_cased() {
        assert_eq!(category_label("data-pipelines"), "Data pipelines");
        assert_eq!(category_label("x"), "X");
    }

    #[test]
    fn plural_is_singular_only_for_one() {
        assert_eq!(plural(0, "tool"), "tools");
        assert_eq!(plural(1, "tool"), "tool");
        assert_eq!(plural(2, "finding"), "findings");
        assert_eq!(plural(u64::MAX, "check"), "checks");
    }
}
