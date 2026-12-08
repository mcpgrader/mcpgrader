//! Static leaderboard site: `index.html`, one page per server and a stylesheet,
//! built from the rows of a batch `index.json` and each server's `report.json`.
//!
//! Everything from a server goes through [`esc`] (the terminal sanitizer, then
//! HTML escaping) and is only ever placed in element text. Attribute values,
//! `href`s and class names come from this file, from numbers, from allow-listed
//! words, or from a server name that passed [`valid_site_name`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use mcpgrader_core::clean;
use serde_json::Value;
use url::Url;

const STYLE: &str = include_str!("site.css");
/// A copy of `assets/logo/mark-light.svg` (the crate must be self-contained for `cargo publish`).
/// The `favicon_matches_the_logo_mark` test keeps the two in sync.
const FAVICON: &str = include_str!("../assets/favicon.svg");

/// Our one script: it only sorts the leaderboard when a header is clicked.
const SORT_SCRIPT: &str = include_str!("site.js");

/// Findings listed per severity on a server page.
const MAX_FINDINGS_PER_SEVERITY: usize = 200;

/// How the site is built.
#[derive(Debug, Clone)]
pub struct SiteOptions {
    title: String,
    /// Prefix for links, ending in `/`. `None` makes every link relative.
    base_url: Option<String>,
    /// The new-issue page, with the issue form already chosen.
    issues_link: Option<String>,
    /// `YYYY-MM-DD`.
    date: String,
}

impl SiteOptions {
    /// Validate and normalize the options.
    ///
    /// `base_url` must be a path such as `/mcpgrader/`. `issues_url` must be an
    /// `http` or `https` URL without credentials, a query or a fragment.
    pub fn new(
        title: &str,
        base_url: Option<&str>,
        issues_url: Option<&str>,
        date: &str,
    ) -> Result<Self, String> {
        let valid_date = date.len() == 10
            && date.char_indices().all(|(i, c)| match i {
                4 | 7 => c == '-',
                _ => c.is_ascii_digit(),
            });
        if !valid_date {
            return Err(format!("date `{}` must look like 2026-12-31", clean(date)));
        }
        let base_url = base_url
            .map(|base| {
                let ok = base.starts_with('/')
                    && !base.starts_with("//")
                    && base
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "/._~-".contains(c));
                if !ok {
                    return Err(format!(
                        "base URL `{}` must be a path such as /mcpgrader/",
                        clean(base)
                    ));
                }
                Ok(if base.ends_with('/') {
                    base.to_string()
                } else {
                    format!("{base}/")
                })
            })
            .transpose()?;
        let issues_link = issues_url
            .map(|raw| {
                let url = Url::parse(raw)
                    .map_err(|_| format!("issues URL `{}` is not a valid URL", clean(raw)))?;
                let ok = matches!(url.scheme(), "http" | "https")
                    && url.host_str().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.fragment().is_none();
                if !ok {
                    return Err(format!(
                        "issues URL `{}` must be http or https, with no credentials, query or fragment",
                        clean(raw)
                    ));
                }
                let mut url = url;
                url.query_pairs_mut()
                    .append_pair("template", "false-positive.yml");
                Ok(url.to_string())
            })
            .transpose()?;
        Ok(Self {
            title: title.to_string(),
            base_url,
            issues_link,
            date: date.to_string(),
        })
    }
}

/// One file of the site, at a path relative to the site directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteFile {
    pub path: String,
    pub content: String,
}

/// Whether `name` is safe to use as a file name and in a link: the same rule
/// `mcpgrader batch` applies to server names.
pub fn valid_site_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `text` from a server, made safe for HTML element text.
fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in clean(text).chars() {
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

fn text(value: &Value) -> String {
    value.as_str().map(esc).unwrap_or_default()
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64()
}

fn num_or_dash(value: &Value) -> String {
    number(value).map_or_else(|| "-".to_string(), |n| n.to_string())
}

/// A table cell with a numeric sort key.
fn num_cell(value: &Value) -> String {
    match number(value) {
        Some(n) => format!("<td class=\"num\" data-v=\"{n}\">{n}</td>"),
        None => "<td class=\"num\" data-v=\"-1\">-</td>".to_string(),
    }
}

fn grade_letter(value: &Value) -> Option<&'static str> {
    match value.as_str()? {
        "A" => Some("A"),
        "B" => Some("B"),
        "C" => Some("C"),
        "D" => Some("D"),
        "F" => Some("F"),
        _ => None,
    }
}

fn badge(value: &Value) -> String {
    match grade_letter(value) {
        Some(letter) => format!(
            "<span class=\"grade g-{}\"><span class=\"sr\">Grade </span>{letter}</span>",
            letter.to_ascii_lowercase()
        ),
        None => "<span class=\"grade g-none\">-</span>".to_string(),
    }
}

fn target_text(target: &Value) -> String {
    match target["type"].as_str() {
        Some("stdio") => {
            let parts: Vec<&str> = target["command"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            esc(&parts.join(" "))
        }
        Some("http") => text(&target["url"]),
        _ => String::new(),
    }
}

/// The distinct values of a string field across reports, sorted, joined with `, `.
fn distinct(reports: &BTreeMap<String, Value>, key: &str) -> Option<String> {
    let set: BTreeSet<String> = reports
        .values()
        .filter_map(|r| r[key].as_str().map(esc))
        .collect();
    (!set.is_empty()).then(|| set.into_iter().collect::<Vec<_>>().join(", "))
}

struct Builder<'a> {
    options: &'a SiteOptions,
    /// Names that get a server page.
    linked: BTreeSet<&'a str>,
}

impl Builder<'_> {
    /// A link to `path` (relative to the site root) from a page `depth` folders deep.
    fn href(&self, depth: usize, path: &str) -> String {
        match &self.options.base_url {
            Some(base) => format!("{base}{path}"),
            None => format!("{}{path}", "../".repeat(depth)),
        }
    }

    fn page(&self, depth: usize, title: &str, body: &str, script: bool) -> String {
        let mut out = String::new();
        let _ = write!(
            out,
            "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <meta name=\"color-scheme\" content=\"light dark\">\n\
             <title>{title}</title>\n<link rel=\"icon\" href=\"{icon}\" type=\"image/svg+xml\">\n\
             <link rel=\"stylesheet\" href=\"{css}\">\n</head>\n<body>\n\
             <header class=\"top\"><a href=\"{home}\">{site}</a></header>\n<main>\n{body}</main>\n\
             <footer>Generated by mcpgrader on {date}.</footer>\n",
            icon = self.href(depth, "assets/favicon.svg"),
            css = self.href(depth, "assets/style.css"),
            home = self.href(depth, "index.html"),
            site = esc(&self.options.title),
            date = esc(&self.options.date),
        );
        if script {
            let _ = writeln!(out, "<script id=\"sort-script\">{SORT_SCRIPT}</script>");
        }
        out.push_str("</body>\n</html>\n");
        out
    }

    fn issues_paragraph(&self) -> String {
        match &self.options.issues_link {
            Some(link) => format!(
                "<p><a href=\"{}\">Disagree with a finding?</a> Open an issue and say which rule and which server.</p>\n",
                esc(link)
            ),
            None => String::new(),
        }
    }

    fn server_link(&self, name: &str) -> String {
        if self.linked.contains(name) {
            format!(
                "<a href=\"{}\">{}</a>",
                self.href(0, &format!("servers/{name}.html")),
                esc(name)
            )
        } else {
            esc(name)
        }
    }

    fn index_page(&self, index: &[Value], reports: &BTreeMap<String, Value>) -> String {
        let graded: Vec<&Value> = index
            .iter()
            .filter(|e| grade_letter(&e["grade"]).is_some())
            .collect();
        let ungraded: Vec<&Value> = index
            .iter()
            .filter(|e| grade_letter(&e["grade"]).is_none())
            .collect();

        let mut body = format!("<h1>{}</h1>\n", esc(&self.options.title));
        let mut counts = String::new();
        for letter in ["A", "B", "C", "D", "F"] {
            let n = graded
                .iter()
                .filter(|e| grade_letter(&e["grade"]) == Some(letter))
                .count();
            let _ = write!(counts, " {letter}: {n},");
        }
        let counts = counts.trim_end_matches(',');
        let _ = write!(
            body,
            "<p class=\"summary\">{} servers. Grades:{counts}.",
            index.len()
        );
        if !ungraded.is_empty() {
            let _ = write!(body, " Not graded: {}.", ungraded.len());
        }
        body.push_str("</p>\n");

        if !graded.is_empty() {
            body.push_str(
                "<div class=\"scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Leaderboard\">\n\
                 <table id=\"board\">\n<caption>Graded servers, best first</caption>\n<thead><tr>\n\
                 <th scope=\"col\" data-sort=\"num\"><button type=\"button\">Rank</button></th>\n\
                 <th scope=\"col\" data-sort=\"text\"><button type=\"button\">Server</button></th>\n\
                 <th scope=\"col\" data-sort=\"text\"><button type=\"button\">Grade</button></th>\n\
                 <th scope=\"col\" data-sort=\"num\"><button type=\"button\">Score</button></th>\n\
                 <th scope=\"col\" data-sort=\"num\"><button type=\"button\">Spec</button></th>\n\
                 <th scope=\"col\" data-sort=\"num\"><button type=\"button\">Quality</button></th>\n\
                 <th scope=\"col\" data-sort=\"num\"><button type=\"button\">Security</button></th>\n\
                 <th scope=\"col\" data-sort=\"num\"><button type=\"button\">Perf</button></th>\n\
                 <th scope=\"col\" data-sort=\"num\"><button type=\"button\">Tools</button></th>\n\
                 <th scope=\"col\" data-sort=\"num\"><button type=\"button\">Tokens (o200k)</button></th>\n\
                 <th scope=\"col\" data-sort=\"text\"><button type=\"button\">Era</button></th>\n\
                 <th scope=\"col\" data-sort=\"num\"><button type=\"button\">Migration ready</button></th>\n\
                 </tr></thead>\n<tbody>\n",
            );
            for (i, entry) in graded.iter().enumerate() {
                let name = entry["name"].as_str().unwrap_or_default();
                let rank = i + 1;
                let letter = grade_letter(&entry["grade"]).unwrap_or("-");
                let scores = &entry["scores"];
                let migration = &entry["migration"];
                let ready = match (number(&migration["passed"]), number(&migration["total"])) {
                    (Some(p), Some(t)) if p <= t => {
                        let ratio = if t == 0 {
                            0
                        } else {
                            u128::from(p) * 1000 / u128::from(t)
                        };
                        format!("<td class=\"num\" data-v=\"{ratio}\">{p}/{t}</td>")
                    }
                    _ => "<td class=\"num\" data-v=\"-1\">-</td>".to_string(),
                };
                let _ = writeln!(
                    body,
                    "<tr>\n<td class=\"num\" data-v=\"{rank}\">{rank}</td>\n\
                     <th scope=\"row\" data-v=\"{key}\">{link}</th>\n\
                     <td data-v=\"{letter}\">{badge}</td>\n{score}\n{spec}\n{quality}\n{security}\n{perf}\n{tools}\n{tokens}\n\
                     <td>{era}</td>\n{ready}\n</tr>",
                    key = if self.linked.contains(name) { name } else { "" },
                    link = self.server_link(name),
                    badge = badge(&entry["grade"]),
                    score = num_cell(&entry["score"]),
                    spec = num_cell(&scores["spec"]),
                    quality = num_cell(&scores["quality"]),
                    security = num_cell(&scores["security"]),
                    perf = num_cell(&scores["performance"]),
                    tools = num_cell(&entry["toolsCount"]),
                    tokens = num_cell(&entry["tokens"]["o200k_base"]),
                    era = text(&entry["era"]),
                );
            }
            body.push_str("</tbody>\n</table>\n</div>\n");
        }

        if !ungraded.is_empty() {
            body.push_str(
                "<h2>Not graded</h2>\n<div class=\"scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Servers that were not graded\">\n\
                 <table>\n<thead><tr><th scope=\"col\">Server</th><th scope=\"col\">Status</th><th scope=\"col\">Why</th></tr></thead>\n<tbody>\n",
            );
            for entry in ungraded {
                let name = entry["name"].as_str().unwrap_or_default();
                let (status, why) = if let Some(error) = entry["error"].as_str() {
                    ("Failed", error)
                } else if let Some(note) = entry["note"].as_str() {
                    ("Skipped", note)
                } else {
                    ("Not graded", "")
                };
                let _ = writeln!(
                    body,
                    "<tr><th scope=\"row\">{}</th><td>{status}</td><td>{}</td></tr>",
                    esc(name),
                    esc(why)
                );
            }
            body.push_str("</tbody>\n</table>\n</div>\n");
        }

        body.push_str(&self.issues_paragraph());
        body.push_str(&methodology(reports));
        self.page(0, &esc(&self.options.title), &body, !graded.is_empty())
    }

    fn server_page(&self, name: &str, report: &Value) -> String {
        let server = &report["server"];
        let scores = &report["scores"];
        let metrics = &report["metrics"];
        let tokens = &metrics["toolsListTokens"];
        let migration = &report["migration"];
        let heading = format!("{} {}", text(&server["name"]), text(&server["version"]));
        let mut body = format!(
            "<p><a href=\"{}\">Back to the leaderboard</a></p>\n<h1>{}</h1>\n\
             <p>{} <span class=\"score\">Score {}/100</span></p>\n",
            self.href(1, "index.html"),
            heading.trim(),
            badge(&report["grade"]),
            num_or_dash(&report["score"]),
        );
        if let Some(caps) = report["caps"].as_array().filter(|c| !c.is_empty()) {
            body.push_str("<h2>Caps</h2>\n<ul>\n");
            for cap in caps {
                let _ = writeln!(body, "<li>{}</li>", text(cap));
            }
            body.push_str("</ul>\n");
        }

        body.push_str("<h2>Scores</h2>\n<dl>\n");
        for (label, key) in [
            ("Spec", "spec"),
            ("Quality", "quality"),
            ("Security", "security"),
            ("Performance", "performance"),
        ] {
            let _ = writeln!(
                body,
                "<dt>{label}</dt><dd>{}</dd>",
                num_or_dash(&scores[key])
            );
        }
        body.push_str("</dl>\n");

        let _ = write!(
            body,
            "<h2>Migration readiness</h2>\n<p>{}/{} rules passed for {} (era: {}).</p>\n",
            num_or_dash(&migration["passed"]),
            num_or_dash(&migration["total"]),
            text(&migration["target"]),
            text(&report["era"]),
        );

        let _ = write!(
            body,
            "<h2>Token cost of <code>tools/list</code></h2>\n<dl>\n\
             <dt>o200k_base</dt><dd>{}</dd>\n<dt>cl100k_base</dt><dd>{}</dd>\n\
             <dt>Claude (estimate)</dt><dd>{}</dd>\n<dt>Size</dt><dd>{} bytes</dd>\n</dl>\n",
            num_or_dash(&tokens["o200k_base"]),
            num_or_dash(&tokens["cl100k_base"]),
            num_or_dash(&tokens["claude_est"]),
            num_or_dash(&metrics["toolsListBytes"]),
        );
        if tokens["approximate"].as_bool() == Some(true) {
            body.push_str("<p>Some of the text could not be tokenized, so these counts are partly estimated.</p>\n");
        }

        let findings: Vec<&Value> = report["findings"]
            .as_array()
            .map(|a| a.iter().collect())
            .unwrap_or_default();
        let _ = writeln!(body, "<h2>Findings ({})</h2>", findings.len());
        if findings.is_empty() {
            body.push_str("<p>No findings.</p>\n");
        }
        for (severity, label) in [("error", "Errors"), ("warn", "Warnings"), ("info", "Notes")] {
            let group: Vec<&&Value> = findings
                .iter()
                .filter(|f| f["severity"].as_str() == Some(severity))
                .collect();
            if group.is_empty() {
                continue;
            }
            let _ = writeln!(
                body,
                "<h3>{label} ({})</h3>\n<ul class=\"findings\">",
                group.len()
            );
            for finding in group.iter().take(MAX_FINDINGS_PER_SEVERITY) {
                let _ = write!(
                    body,
                    "<li class=\"sev-{severity}\"><span class=\"rule\">{}</span>",
                    text(&finding["id"])
                );
                if let Some(tool) = finding["tool"].as_str() {
                    let _ = write!(
                        body,
                        " <span class=\"tool\">tool <code>{}</code></span>",
                        esc(tool)
                    );
                }
                let _ = write!(body, "<br>{}", text(&finding["message"]));
                if let Some(fix) = finding["fix"].as_str() {
                    let _ = write!(body, "<br><span class=\"fix\">Fix: {}</span>", esc(fix));
                }
                body.push_str("</li>\n");
            }
            if group.len() > MAX_FINDINGS_PER_SEVERITY {
                let _ = writeln!(
                    body,
                    "<li class=\"more\">\u{2026} {} more {severity} findings; see report.json</li>",
                    group.len() - MAX_FINDINGS_PER_SEVERITY
                );
            }
            body.push_str("</ul>\n");
        }

        body.push_str("<h2>Tools</h2>\n");
        match report["tools"].as_array().filter(|t| !t.is_empty()) {
            None => body.push_str("<p>No tools.</p>\n"),
            Some(tools) => {
                body.push_str(
                    "<div class=\"scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Tools\">\n<table>\n\
                     <thead><tr><th scope=\"col\">Tool</th><th scope=\"col\">Quality</th><th scope=\"col\">Tokens (o200k)</th><th scope=\"col\">Hash</th></tr></thead>\n<tbody>\n",
                );
                for tool in tools {
                    let _ = writeln!(
                        body,
                        "<tr><th scope=\"row\"><code>{}</code></th><td class=\"num\">{}</td><td class=\"num\">{}</td><td><code>{}</code></td></tr>",
                        text(&tool["name"]),
                        num_or_dash(&tool["quality"]),
                        num_or_dash(&tool["tokens"]),
                        text(&tool["hash"]),
                    );
                }
                body.push_str("</tbody>\n</table>\n</div>\n");
            }
        }

        for (key, label) in [
            ("probeErrors", "Probe errors"),
            ("probeNotes", "Probe notes"),
        ] {
            if let Some(items) = report[key].as_array().filter(|i| !i.is_empty()) {
                let _ = writeln!(body, "<h2>{label}</h2>\n<ul>");
                for item in items {
                    let _ = writeln!(body, "<li>{}</li>", text(item));
                }
                body.push_str("</ul>\n");
            }
        }

        let _ = write!(
            body,
            "<h2>Target</h2>\n<p><code>{}</code></p>\n\
             <h2>Versions</h2>\n<dl>\n<dt>mcpgrader</dt><dd>{}</dd>\n<dt>Quality rubric</dt><dd>{}</dd>\n\
             <dt>Security rules</dt><dd>{}</dd>\n<dt>Performance rules</dt><dd>{}</dd>\n\
             <dt>Migration rules</dt><dd>{}</dd>\n<dt>Protocol</dt><dd>{}</dd>\n<dt>Graded</dt><dd>{}</dd>\n</dl>\n",
            target_text(&report["target"]),
            text(&report["version"]),
            text(&report["rubric"]),
            text(&report["securityRules"]),
            text(&report["performanceRules"]),
            text(&report["migrationRules"]),
            text(&report["protocolVersion"]),
            esc(&self.options.date),
        );
        body.push_str(&self.issues_paragraph());
        self.page(
            1,
            &format!("{} - {}", esc(name), esc(&self.options.title)),
            &body,
            false,
        )
    }
}

fn methodology(reports: &BTreeMap<String, Value>) -> String {
    let versions = |key: &str| distinct(reports, key).unwrap_or_else(|| "unknown".to_string());
    let mut out = String::from("<h2>Methodology</h2>\n");
    out.push_str(
        "<p>Each server gets a score from 0 to 100: 30% Spec, 30% Quality, 25% Security and 15% Performance. \
         A category starts at 100 and loses points for each finding. Quality is scored per tool with a rubric. \
         A server with no tools is scored without Quality. Letters: A from 90, B from 80, C from 70, D from 60, otherwise F.</p>\n\
         <p>Caps: any security error caps the grade at C, and a failed <code>tools/list</code> caps it at F. \
         Migration readiness counts the rules passed for MCP 2026-07-28. It is informational for a server that does not claim that version yet.</p>\n\
         <p>All checks are offline and read-only. mcpgrader reads what a server advertises and never calls its tools.</p>\n",
    );
    let _ = write!(
        out,
        "<dl>\n<dt>mcpgrader</dt><dd>{}</dd>\n<dt>Quality rubric</dt><dd>{}</dd>\n\
         <dt>Security rules</dt><dd>{}</dd>\n<dt>Performance rules</dt><dd>{}</dd>\n\
         <dt>Migration rules</dt><dd>{}</dd>\n</dl>\n",
        versions("version"),
        versions("rubric"),
        versions("securityRules"),
        versions("performanceRules"),
        versions("migrationRules"),
    );
    out
}

/// Build every file of the site except `data/index.json`, which the caller copies.
///
/// `index` is the batch `index.json` array and `reports` maps a server name to
/// its `report.json`. Rows keep the order of `index`. A server page is written
/// only for a graded row whose name passes [`valid_site_name`] and that has a report.
pub fn build_site(
    options: &SiteOptions,
    index: &[Value],
    reports: &BTreeMap<String, Value>,
) -> Vec<SiteFile> {
    let linked: BTreeSet<&str> = index
        .iter()
        .filter(|e| grade_letter(&e["grade"]).is_some())
        .filter_map(|e| e["name"].as_str())
        .filter(|name| valid_site_name(name) && reports.contains_key(*name))
        .collect();
    let builder = Builder { options, linked };
    let mut files = vec![
        SiteFile {
            path: "index.html".into(),
            content: builder.index_page(index, reports),
        },
        SiteFile {
            path: "assets/style.css".into(),
            content: STYLE.to_string(),
        },
        SiteFile {
            path: "assets/favicon.svg".into(),
            content: FAVICON.to_string(),
        },
    ];
    for name in &builder.linked {
        files.push(SiteFile {
            path: format!("servers/{name}.html"),
            content: builder.server_page(name, &reports[*name]),
        });
    }
    files
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn options(issues: Option<&str>) -> SiteOptions {
        SiteOptions::new("Board", None, issues, "2026-12-07").unwrap()
    }

    #[test]
    fn favicon_matches_the_logo_mark() {
        let mark = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/logo/mark-light.svg"
        );
        if let Ok(mark) = std::fs::read_to_string(mark) {
            assert_eq!(FAVICON, mark);
        }
    }

    #[test]
    fn esc_escapes_html_and_control_characters() {
        assert_eq!(
            esc("<a href=\"x\">'&'\u{1b}</a>"),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;\\x1b&lt;/a&gt;"
        );
    }

    #[test]
    fn options_are_validated() {
        assert!(SiteOptions::new("t", None, None, "2026-1-07").is_err());
        assert!(SiteOptions::new("t", Some("//evil.com/"), None, "2026-12-07").is_err());
        assert!(SiteOptions::new("t", Some("javascript:x"), None, "2026-12-07").is_err());
        assert!(SiteOptions::new("t", Some("/a\"b/"), None, "2026-12-07").is_err());
        assert!(SiteOptions::new("t", None, Some("javascript:alert(1)"), "2026-12-07").is_err());
        assert!(SiteOptions::new("t", None, Some("https://u:p@h.io/x"), "2026-12-07").is_err());
        let opts = SiteOptions::new(
            "t",
            Some("/m"),
            Some("https://h.io/o/r/issues/new"),
            "2026-12-07",
        )
        .unwrap();
        assert_eq!(opts.base_url.as_deref(), Some("/m/"));
        assert_eq!(
            opts.issues_link.as_deref(),
            Some("https://h.io/o/r/issues/new?template=false-positive.yml")
        );
    }

    #[test]
    fn issues_link_is_left_out_when_not_configured() {
        let files = build_site(&options(None), &[], &BTreeMap::new());
        assert!(!files[0].content.contains("Disagree"));
    }

    #[test]
    fn an_invalid_name_gets_no_page_and_no_link() {
        let index = vec![json!({"name": "<b>x</b>", "grade": "A", "score": 95})];
        let reports = BTreeMap::from([("<b>x</b>".to_string(), json!({}))]);
        let files = build_site(&options(None), &index, &reports);
        assert_eq!(files.len(), 3);
        assert!(!files[0].content.contains("<b>"));
        assert!(!files[0].content.contains("servers/"));
    }

    fn index_html(index: &[Value], reports: &BTreeMap<String, Value>) -> String {
        build_site(&options(None), index, reports)[0]
            .content
            .clone()
    }

    #[test]
    fn a_hostile_migration_count_does_not_overflow() {
        let index = vec![
            json!({"name": "big", "grade": "A", "score": 95,
                   "migration": {"passed": u64::MAX, "total": u64::MAX}}),
            json!({"name": "over", "grade": "B", "score": 85,
                   "migration": {"passed": u64::MAX, "total": 3}}),
        ];
        let html = index_html(&index, &BTreeMap::new());
        assert!(html.contains(&format!("data-v=\"1000\">{m}/{m}", m = u64::MAX)));
        assert!(html.contains("<td class=\"num\" data-v=\"-1\">-</td>"));
        assert!(!html.contains(&format!("{}/3", u64::MAX)));
    }

    #[test]
    fn a_row_with_an_unknown_grade_gets_no_page() {
        let index = vec![json!({"name": "odd", "grade": "Z", "score": 50})];
        let reports = BTreeMap::from([("odd".to_string(), json!({}))]);
        let files = build_site(&options(None), &index, &reports);
        assert!(files.iter().all(|f| !f.path.starts_with("servers/")));
        assert!(!files[0].content.contains("servers/"));
    }

    #[test]
    fn findings_are_capped_per_severity() {
        let findings: Vec<Value> = (0..250)
            .map(|i| json!({"id": format!("R{i}"), "severity": "warn", "message": "m"}))
            .chain(
                (0..3).map(|i| json!({"id": format!("E{i}"), "severity": "error", "message": "m"})),
            )
            .collect();
        let index = vec![json!({"name": "many", "grade": "C", "score": 70})];
        let reports = BTreeMap::from([("many".to_string(), json!({"findings": findings}))]);
        let files = build_site(&options(None), &index, &reports);
        let page = &files
            .iter()
            .find(|f| f.path == "servers/many.html")
            .unwrap()
            .content;
        assert_eq!(page.matches("class=\"sev-warn\"").count(), 200);
        assert_eq!(page.matches("class=\"sev-error\"").count(), 3);
        assert!(page.contains("\u{2026} 50 more warn findings; see report.json"));
        assert!(!page.contains("more error findings"));
    }
}
