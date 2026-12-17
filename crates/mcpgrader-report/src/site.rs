//! Static leaderboard site: `index.html`, `about.html`, one page per graded server and
//! per category, `sitemap.xml` (with a site URL), their assets and `data/index.json`, built from the rows of a batch `index.json`,
//! each server's `report.json` and optional `history.jsonl`.
//!
//! Every string from a server or from a data file goes through [`html::esc`] (the
//! terminal sanitizer, then HTML escaping), which is safe in element text and in quoted
//! attributes. Links, class names and ids come from this file, from numbers, from
//! allow-listed words (grade letters, category slugs) or from a name that passed
//! [`valid_site_name`]. The only inline style is a meter width computed from a number.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use mcpgrader_core::{clean, excerpt};
use serde_json::Value;
use url::Url;

use crate::card::CardData;

mod about;
mod category;
mod history;
mod html;
mod index;
mod page;
mod server;

pub use history::{HistoryPoint, parse_history};
pub use page::{PAGE_MAX_BYTES, PageSource, valid_page_slug};

use html::{valid_date, valid_slug};
use page::{ExtraPage, render_pages};

const STYLE: &str = include_str!("../site/site.css");
const SCRIPT: &str = include_str!("../site/site.js");
const FONT: &[u8] = include_bytes!("../site/fonts/geist-latin.woff2");
/// A copy of `assets/logo/mark-light.svg` (the crate must be self-contained for `cargo publish`).
/// The `favicon_matches_the_logo_mark` test keeps the two in sync.
const FAVICON: &str = include_str!("../assets/favicon.svg");

/// Findings groups (one per rule) listed on a server page.
const MAX_FINDING_GROUPS: usize = 100;
/// `history.jsonl` is read from its last bytes only.
const MAX_HISTORY_BYTES: u64 = 4 << 20;

/// The values [`SiteOptions::new`] checks.
#[derive(Debug, Clone, Copy)]
pub struct SiteSettings<'a> {
    pub title: &'a str,
    /// A path such as `/mcpgrader/`.
    pub base_url: Option<&'a str>,
    /// The new-issue page of the repository that holds the issue forms.
    pub issues_url: Option<&'a str>,
    /// Where the site is served, for canonical links and absolute `og:image` URLs.
    pub site_url: Option<&'a str>,
    /// The maintainer policy.
    pub policy_url: Option<&'a str>,
    /// `YYYY-MM-DD`.
    pub date: &'a str,
    /// A short plain-text banner shown at the top of every page.
    pub notice: Option<&'a str>,
    /// Extra Markdown pages, written to `<slug>.html` in this order.
    pub pages: &'a [PageSource<'a>],
    /// Leave the grade distribution (servers per grade) off the index page.
    pub hide_distribution: bool,
}

/// How the site is built.
#[derive(Debug, Clone)]
pub struct SiteOptions {
    title: String,
    /// Prefix for links, ending in `/`. `None` makes every link relative.
    base_url: Option<String>,
    issues_url: Option<Url>,
    /// Absolute URL without a trailing `/`.
    site_url: Option<String>,
    policy_url: Option<String>,
    /// `YYYY-MM-DD`.
    date: String,
    notice: Option<String>,
    pages: Vec<ExtraPage>,
    hide_distribution: bool,
}

/// Slug of the extra page that replaces the built-in methodology page.
const METHODOLOGY: &str = "methodology";

/// Slug of the extra page that the maintainer policy links point to when no policy URL is set.
const MAINTAINERS: &str = "maintainers";

/// Longest notice, in characters.
const NOTICE_MAX: usize = 300;

/// Unicode format characters (category Cf): bidi controls, zero-width and tag characters.
fn is_format_char(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}')
}

/// Longest URL option, in bytes.
const URL_MAX: usize = 2000;

/// An `http` or `https` URL that is safe to put in a quoted attribute.
fn parse_url(what: &str, raw: &str, plain: bool) -> Result<Url, String> {
    let bad_char = |c: char| c.is_whitespace() || c.is_control() || "\"'<>`\\".contains(c);
    let invalid = || format!("{what} `{}` is not a valid URL", excerpt(raw, 80));
    if raw.len() > URL_MAX {
        return Err(format!("{what} is longer than {URL_MAX} characters"));
    }
    if raw.chars().any(bad_char) {
        return Err(invalid());
    }
    let url = Url::parse(raw).map_err(|_| invalid())?;
    let ok = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && (!plain || (url.query().is_none() && url.fragment().is_none()));
    if !ok {
        let extra = if plain { ", a query or a fragment" } else { "" };
        return Err(format!(
            "{what} `{}` must be http or https, with no credentials{extra}",
            clean(raw)
        ));
    }
    Ok(url)
}

impl SiteOptions {
    /// Validate and normalize the settings. The error is a usage message.
    pub fn new(settings: SiteSettings<'_>) -> Result<Self, String> {
        let date = settings.date;
        if !valid_date(date) {
            return Err(format!("date `{}` must look like 2026-12-31", clean(date)));
        }
        let base_url = settings
            .base_url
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
        let issues_url = settings
            .issues_url
            .map(|raw| parse_url("issues URL", raw, true))
            .transpose()?;
        let site_url = settings
            .site_url
            .map(|raw| parse_url("site URL", raw, true))
            .transpose()?
            .map(|url| url.as_str().trim_end_matches('/').to_string());
        let policy_url = settings
            .policy_url
            .map(|raw| parse_url("policy URL", raw, false))
            .transpose()?
            .map(String::from);
        let notice = settings
            .notice
            .map(|raw| {
                let text = raw.trim();
                if text.is_empty() {
                    return Err("notice must not be empty".to_string());
                }
                if text.chars().count() > NOTICE_MAX {
                    return Err(format!("notice is longer than {NOTICE_MAX} characters"));
                }
                if text.chars().any(|c| c.is_control() || is_format_char(c)) {
                    return Err(
                        "notice must not contain control or invisible characters".to_string()
                    );
                }
                Ok(text.to_string())
            })
            .transpose()?;
        let pages = render_pages(settings.pages)?;
        Ok(Self {
            title: settings.title.to_string(),
            base_url,
            issues_url,
            site_url,
            policy_url,
            date: date.to_string(),
            notice,
            pages,
            hide_distribution: settings.hide_distribution,
        })
    }

    /// A new-issue link that opens `form` with the server filled in.
    fn issue_link(&self, form: &str, id: &str) -> Option<String> {
        let mut url = self.issues_url.clone()?;
        url.query_pairs_mut()
            .append_pair("template", form)
            .append_pair("server", id);
        Some(url.into())
    }

    /// A new-issue link that opens `form`.
    fn form_link(&self, form: &str) -> Option<String> {
        let mut url = self.issues_url.clone()?;
        url.query_pairs_mut().append_pair("template", form);
        Some(url.into())
    }
}

/// One file of the site, at a path relative to the site directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteFile {
    pub path: String,
    pub content: Vec<u8>,
}

impl SiteFile {
    /// The content as text. Empty when the file is not UTF-8 (the font).
    pub fn text(&self) -> &str {
        std::str::from_utf8(&self.content).unwrap_or_default()
    }
}

/// What [`build_site`] makes: the files, and a social card to render for each graded server.
#[derive(Debug, Clone)]
pub struct Site {
    pub files: Vec<SiteFile>,
    /// Server id and card, in page order.
    pub og_cards: Vec<(String, CardData)>,
}

/// The results of a batch, read from disk by [`load_batch`].
#[derive(Debug, Clone, Default)]
pub struct SiteInput {
    /// The rows of `index.json`.
    pub index: Vec<Value>,
    /// `index.json` as it was read, copied to `data/index.json`.
    pub index_bytes: Vec<u8>,
    /// `report.json` by server name, for graded rows with a valid name.
    pub reports: BTreeMap<String, Value>,
    /// `history.jsonl` by server name, oldest line first.
    pub histories: BTreeMap<String, Vec<HistoryPoint>>,
}

/// Whether `name` is safe to use as a file name and in a link: the same rule
/// `mcpgrader batch` applies to server names.
pub fn valid_site_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn read_tail(path: &Path, max: u64) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len > max {
        file.seek(SeekFrom::Start(len - max))?;
    }
    let mut bytes = Vec::new();
    file.take(max).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Read a batch directory: `index.json`, and for each graded row with a valid name its
/// `report.json` and `history.jsonl`. `warn` gets a message for each server that is skipped.
/// The error is a usage message.
pub fn load_batch(dir: &Path, warn: &mut dyn FnMut(String)) -> Result<SiteInput, String> {
    let index_path = dir.join("index.json");
    let index_bytes = std::fs::read(&index_path)
        .map_err(|e| format!("cannot read {}: {e}", index_path.display()))?;
    let index: Vec<Value> = serde_json::from_slice(&index_bytes)
        .map_err(|e| format!("{} is not a batch index: {e}", index_path.display()))?;

    let mut reports = BTreeMap::new();
    let mut histories = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for entry in &index {
        let Some(name) = entry["name"].as_str() else {
            continue;
        };
        if valid_site_name(name) && !seen.insert(name) {
            warn(format!(
                "duplicate server name {name}: only the first row gets a page"
            ));
            continue;
        }
        if !valid_site_name(name) || entry["grade"].is_null() {
            continue;
        }
        let path = dir.join(name).join("report.json");
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|e| e.to_string()))
        {
            Ok(report) => {
                reports.insert(name.to_string(), report);
            }
            Err(error) => warn(format!("no page for {name}: {}", clean(&error))),
        }
        if let Ok(text) = read_tail(&dir.join(name).join("history.jsonl"), MAX_HISTORY_BYTES) {
            histories.insert(name.to_string(), parse_history(&text));
        }
    }
    Ok(SiteInput {
        index,
        index_bytes,
        reports,
        histories,
    })
}

/// What a row grades: an MCP server or a command-line tool. Rank, ties and the tie-break
/// explanation are only ever computed between rows of the same kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Mcp,
    Cli,
}

impl Kind {
    fn slug(self) -> &'static str {
        match self {
            Kind::Mcp => "mcp",
            Kind::Cli => "cli",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Kind::Mcp => "MCP",
            Kind::Cli => "CLI",
        }
    }

    fn from_slug(slug: &Value) -> Option<Self> {
        match slug.as_str()? {
            "mcp" => Some(Kind::Mcp),
            "cli" => Some(Kind::Cli),
            _ => None,
        }
    }
}

/// The `kind` of the index row, else the one of the report, else MCP.
fn kind_of(entry: &Value, report: &Value) -> Kind {
    Kind::from_slug(&entry["kind"])
        .or_else(|| Kind::from_slug(&report["kind"]))
        .unwrap_or(Kind::Mcp)
}

/// One row of the batch index, with the fields the site reads. Text fields are still
/// raw server text: they are escaped where they are placed in a page.
struct Row<'a> {
    kind: Kind,
    /// The `name` of the row. A page and a link exist only when it passes [`valid_site_name`].
    id: &'a str,
    /// `displayName`, else the server's own name from its report, else the id.
    name: &'a str,
    vendor: Option<&'a str>,
    grade: Option<char>,
    score: Option<u32>,
    category: Option<&'a str>,
    official: bool,
    last_checked: Option<&'a str>,
    last_changed: Option<&'a str>,
    version: Option<&'a str>,
    source: Option<&'a str>,
    reproduce: Option<&'a str>,
    note: Option<&'a str>,
    error: Option<&'a str>,
    error_kind: Option<&'a str>,
    requires_login: bool,
    /// Tools listed, or commands probed for a CLI.
    tools: Option<u64>,
    /// `tools/list` tokens, or root help tokens for a CLI (o200k_base).
    tokens: Option<u64>,
    target: &'a Value,
    /// The score before rounding, to 4 decimals. The integer score when nothing better is known.
    exact: f64,
    /// Findings by severity: errors, warnings, info. `None` when neither the row nor a report has them.
    counts: Option<(u64, u64, u64)>,
}

/// What separated two rows of the same integer score, in the order the ranking applies them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signal {
    Score,
    Errors,
    Warnings,
    Info,
    Tokens,
}

/// `exact` as whole ten-thousandths, so equal scores compare equal.
fn milli(exact: f64) -> i64 {
    (exact * 10_000.0).round() as i64
}

/// Which signal puts the row `a` ahead of or behind `b`, and whether `a` is ahead. `None` when
/// they are level on every signal: unrounded score (higher), errors, warnings, info (fewer),
/// then tools/list tokens, or root help tokens for a CLI (fewer). Both rows must be of the same kind. A value that is not known counts as the worst.
fn decide(a: &Row, b: &Row) -> Option<(Signal, bool)> {
    let unknown = (u64::MAX, u64::MAX, u64::MAX);
    let (ca, cb) = (a.counts.unwrap_or(unknown), b.counts.unwrap_or(unknown));
    let (ta, tb) = (a.tokens.unwrap_or(u64::MAX), b.tokens.unwrap_or(u64::MAX));
    let steps = [
        (Signal::Score, milli(b.exact).cmp(&milli(a.exact))),
        (Signal::Errors, ca.0.cmp(&cb.0)),
        (Signal::Warnings, ca.1.cmp(&cb.1)),
        (Signal::Info, ca.2.cmp(&cb.2)),
        (Signal::Tokens, ta.cmp(&tb)),
    ];
    steps
        .into_iter()
        .find(|(_, order)| order.is_ne())
        .map(|(signal, order)| (signal, order.is_lt()))
}

fn exact_of(entry: &Value, report: &Value, kind: Kind) -> f64 {
    let scores = &report["scores"];
    let part = |key: &str| scores[key].as_u64().and_then(|v| u32::try_from(v).ok());
    // The MCP weights say nothing about a CLI: its score is the stored `scoreExact`, or `score`.
    let computed = || {
        if kind == Kind::Cli {
            return None;
        }
        Some(mcpgrader_checks::exact_score(
            &mcpgrader_checks::CategoryScores {
                spec: part("spec")?,
                quality: part("quality"),
                security: part("security")?,
                performance: part("performance")?,
            },
        ))
    };
    let score = score_of(&entry["score"]).or_else(|| score_of(&report["score"]));
    // A stored value is used only when it is a plausible unrounded `score`: it rounds to it
    // (the 4 decimals allow a hair over a half).
    let stored = |value: &Value| {
        value.as_f64().filter(|x| {
            x.is_finite()
                && (0.0..=100.0).contains(x)
                && score.is_none_or(|s| (x - f64::from(s)).abs() <= 0.5001)
        })
    };
    stored(&entry["scoreExact"])
        .or_else(|| stored(&report["scoreExact"]))
        .or_else(computed)
        .or_else(|| score.map(f64::from))
        .unwrap_or(0.0)
}

fn counts_of(entry: &Value, report: &Value) -> Option<(u64, u64, u64)> {
    let counts = &entry["findingCounts"];
    if let (Some(e), Some(w), Some(i)) = (
        counts["error"].as_u64(),
        counts["warning"].as_u64(),
        counts["info"].as_u64(),
    ) {
        return Some((e, w, i));
    }
    let findings = report["findings"].as_array()?;
    let count = |rank: u8| {
        findings
            .iter()
            .filter(|f| match f["severity"].as_str() {
                Some("error") => rank == 0,
                Some("warn") => rank == 1,
                _ => rank == 2,
            })
            .count() as u64
    };
    Some((count(0), count(1), count(2)))
}

fn grade_letter(value: &Value) -> Option<char> {
    match value.as_str()? {
        "A" => Some('A'),
        "B" => Some('B'),
        "C" => Some('C'),
        "D" => Some('D'),
        "F" => Some('F'),
        _ => None,
    }
}

fn non_empty(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

fn score_of(value: &Value) -> Option<u32> {
    value.as_u64().filter(|s| *s <= 100).map(|s| s as u32)
}

fn date_of(value: &Value) -> Option<&str> {
    value.as_str().filter(|d| valid_date(d))
}

impl<'a> Row<'a> {
    fn parse(entry: &'a Value, report: Option<&'a Value>) -> Option<Self> {
        let id = entry["name"].as_str()?;
        let report = report.unwrap_or(&Value::Null);
        let tokens = &entry["tokens"];
        let kind = kind_of(entry, report);
        let cli = kind == Kind::Cli;
        Some(Self {
            kind,
            id,
            name: non_empty(&entry["displayName"])
                .or_else(|| {
                    non_empty(if cli {
                        &report["cli"]["name"]
                    } else {
                        &report["server"]["name"]
                    })
                })
                .unwrap_or(id),
            vendor: non_empty(&entry["vendor"]),
            grade: grade_letter(&entry["grade"]),
            score: score_of(&entry["score"]).or_else(|| score_of(&report["score"])),
            category: entry["category"].as_str().filter(|c| valid_slug(c)),
            official: entry["official"].as_bool() == Some(true),
            last_checked: date_of(&entry["lastChecked"]),
            last_changed: date_of(&entry["lastChanged"]),
            version: non_empty(&entry["detectedVersion"]).or_else(|| {
                non_empty(if cli {
                    &report["cli"]["version"]
                } else {
                    &report["server"]["version"]
                })
            }),
            source: entry["source"]
                .as_str()
                .filter(|s| matches!(*s, "probe" | "anonymous")),
            reproduce: non_empty(&entry["reproduce"]),
            note: non_empty(&entry["note"]),
            error: non_empty(&entry["error"]),
            error_kind: entry["errorKind"].as_str().filter(|k| valid_slug(k)),
            requires_login: entry["mode"].as_str() == Some("requires-login")
                && grade_letter(&entry["grade"]).is_none(),
            tools: entry["toolsCount"]
                .as_u64()
                .or_else(|| entry["commandsCount"].as_u64())
                .or_else(|| {
                    if cli {
                        report["metrics"]["commandsProbed"].as_u64()
                    } else {
                        report["tools"].as_array().map(|t| t.len() as u64)
                    }
                }),
            tokens: tokens["o200k_base"]
                .as_u64()
                .or_else(|| tokens.as_u64())
                .or_else(|| {
                    let key = if cli {
                        "rootHelpTokens"
                    } else {
                        "toolsListTokens"
                    };
                    report["metrics"][key]["o200k_base"].as_u64()
                }),
            target: if entry["target"].is_null() {
                &report["target"]
            } else {
                &entry["target"]
            },
            exact: exact_of(entry, report, kind),
            counts: counts_of(entry, report),
        })
    }
}

/// A place among the rows of one kind: rows level on every signal share one number, and the
/// next row's number skips the places they take (1, =2, =2, 4).
#[derive(Debug, Clone, Copy)]
struct Rank {
    number: usize,
    shared: bool,
}

struct Builder<'a> {
    options: &'a SiteOptions,
    input: &'a SiteInput,
    rows: Vec<Row<'a>>,
    /// Graded rows, best first by unrounded score. Rows of one kind are in rank order
    /// (then name); rows of different kinds at the same score are listed MCP first.
    ranked: Vec<usize>,
    /// The rank of each entry of `ranked`, among the rows of its own kind.
    ranks: Vec<Rank>,
    /// For each entry of `ranked`, the position of the next better and next worse row of
    /// the same kind.
    prev_same: Vec<Option<usize>>,
    next_same: Vec<Option<usize>>,
    /// Graded rows of each kind, indexed by [`Kind`] as `usize`.
    kind_total: [usize; 2],
    /// Rows that need a login, in index order.
    login: Vec<usize>,
    /// Failed, skipped and otherwise ungraded rows, in index order.
    other: Vec<usize>,
    /// Ids that get a server page, mapped to their row.
    linked: BTreeMap<&'a str, usize>,
    /// The distinct rubric versions of the reports, for the footer.
    rubric: String,
    /// The distinct rubric versions of the CLI reports, else the current one.
    cli_rubric: String,
}

impl<'a> Builder<'a> {
    fn new(options: &'a SiteOptions, input: &'a SiteInput) -> Self {
        let rows: Vec<Row> = input
            .index
            .iter()
            .filter_map(|e| Row::parse(e, e["name"].as_str().and_then(|n| input.reports.get(n))))
            .collect();
        let mut ranked: Vec<usize> = (0..rows.len())
            .filter(|&i| rows[i].grade.is_some())
            .collect();
        ranked.sort_by(|&a, &b| {
            let (ra, rb) = (&rows[a], &rows[b]);
            milli(rb.exact)
                .cmp(&milli(ra.exact))
                .then_with(|| ra.kind.cmp(&rb.kind))
                .then_with(|| match decide(ra, rb) {
                    Some((_, true)) => Ordering::Less,
                    Some((_, false)) => Ordering::Greater,
                    None => Ordering::Equal,
                })
                .then_with(|| ra.name.to_lowercase().cmp(&rb.name.to_lowercase()))
                .then_with(|| a.cmp(&b))
        });
        let mut ranks: Vec<Rank> = Vec::with_capacity(ranked.len());
        let mut prev_same: Vec<Option<usize>> = vec![None; ranked.len()];
        let mut next_same: Vec<Option<usize>> = vec![None; ranked.len()];
        let mut last: [Option<usize>; 2] = [None; 2];
        let mut kind_total = [0usize; 2];
        for (pos, &i) in ranked.iter().enumerate() {
            let k = rows[i].kind as usize;
            kind_total[k] += 1;
            let prev = last[k];
            let tied = prev.filter(|&p| decide(&rows[ranked[p]], &rows[i]).is_none());
            let number = match tied {
                Some(p) => {
                    ranks[p].shared = true;
                    ranks[p].number
                }
                None => kind_total[k],
            };
            ranks.push(Rank {
                number,
                shared: tied.is_some(),
            });
            prev_same[pos] = prev;
            if let Some(p) = prev {
                next_same[p] = Some(pos);
            }
            last[k] = Some(pos);
        }
        let login = (0..rows.len())
            .filter(|&i| rows[i].grade.is_none() && rows[i].requires_login)
            .collect();
        let other = (0..rows.len())
            .filter(|&i| rows[i].grade.is_none() && !rows[i].requires_login)
            .collect();
        let mut linked = BTreeMap::new();
        for (i, row) in rows.iter().enumerate() {
            linked.entry(row.id).or_insert(i);
        }
        linked.retain(|&id, &mut i| {
            rows[i].grade.is_some() && valid_site_name(id) && input.reports.contains_key(id)
        });
        let rubric: BTreeSet<String> = input
            .reports
            .values()
            .filter_map(|r| r["rubric"].as_str())
            .map(clean)
            .collect();
        let cli_rubrics: BTreeSet<String> = rows
            .iter()
            .filter(|row| row.kind == Kind::Cli)
            .filter_map(|row| input.reports.get(row.id)?["rubric"].as_str())
            .map(clean)
            .collect();
        let cli_rubric = if cli_rubrics.is_empty() {
            mcpgrader_checks::CLI_RUBRIC_VERSION.to_string()
        } else {
            cli_rubrics.into_iter().collect::<Vec<_>>().join(", ")
        };
        Self {
            options,
            input,
            rows,
            ranked,
            ranks,
            prev_same,
            next_same,
            kind_total,
            login,
            other,
            linked,
            rubric: rubric.into_iter().collect::<Vec<_>>().join(", "),
            cli_rubric,
        }
    }

    /// The extra page that replaces `about.html`, when one is named `methodology`.
    fn methodology(&self) -> Option<&ExtraPage> {
        self.options.pages.iter().find(|p| p.slug == METHODOLOGY)
    }

    fn is_methodology(&self, page: &ExtraPage) -> bool {
        page.slug == METHODOLOGY
    }

    /// A link into the methodology with `#anchor`. A `methodology` page gets the anchor only
    /// when it has a heading with that id.
    fn about_anchor(&self, depth: usize, anchor: &str) -> String {
        let href = self.about_href(depth);
        match self.methodology() {
            Some(page) if !page.body.contains(&format!("id=\"{anchor}\"")) => href,
            _ => format!("{href}#{anchor}"),
        }
    }

    /// A link to the methodology: `about.html`, or the `methodology` page that replaces it.
    fn about_href(&self, depth: usize) -> String {
        let file = if self.methodology().is_some() {
            format!("{METHODOLOGY}.html")
        } else {
            "about.html".to_string()
        };
        self.href(depth, &file)
    }

    /// The extra page named `maintainers`, when it stands in for the maintainer policy: no
    /// `--policy-url` is set, so the policy links would otherwise lead to the methodology.
    fn maintainers_policy(&self) -> Option<&ExtraPage> {
        if self.options.policy_url.is_some() {
            return None;
        }
        self.options.pages.iter().find(|p| p.slug == MAINTAINERS)
    }

    /// Where the "Maintainer policy" links go, from a page `depth` folders deep: the policy
    /// URL, else the `maintainers` page, else the methodology's policy section.
    fn policy_href(&self, depth: usize) -> String {
        if let Some(url) = &self.options.policy_url {
            return html::escape(url);
        }
        match self.maintainers_policy() {
            Some(page) => self.href(depth, &format!("{}.html", page.slug)),
            None => self.about_anchor(depth, "policy"),
        }
    }

    /// The extra pages a footer or the "About this leaderboard" card lists under their own
    /// titles: all but the methodology page and a `maintainers` page that is the policy link.
    fn listed_pages(&self) -> impl Iterator<Item = &ExtraPage> {
        let policy = self.maintainers_policy().map(|page| page.slug.clone());
        self.options
            .pages
            .iter()
            .filter(move |page| page.slug != METHODOLOGY && policy.as_deref() != Some(&page.slug))
    }

    /// Whether the leaderboard has graded rows of both kinds.
    fn mixed(&self) -> bool {
        self.kind_total.iter().all(|&n| n > 0)
    }

    /// Whether `row` is the one that owns the server page of its id.
    fn is_linked(&self, row: &Row) -> bool {
        self.linked
            .get(row.id)
            .is_some_and(|&i| std::ptr::eq(&self.rows[i], row))
    }

    /// A link to `path` (relative to the site root) from a page `depth` folders deep.
    fn href(&self, depth: usize, path: &str) -> String {
        match &self.options.base_url {
            Some(base) => format!("{base}{path}"),
            None => format!("{}{path}", "../".repeat(depth)),
        }
    }
}

/// Build every file of the site except `data/index.json`, which the caller copies from
/// [`SiteInput::index_bytes`].
///
/// Rows are ranked by unrounded score, then fewer errors, warnings and info findings, then fewer
/// `tools/list` tokens (root help tokens for a CLI), among the rows of the same kind (MCP server
/// or CLI). Rows level on all of them share a rank and are listed by name. A server page is written only for a graded row
/// whose name passes [`valid_site_name`] and that has a report.
pub fn build_site(options: &SiteOptions, input: &SiteInput) -> Site {
    let builder = Builder::new(options, input);
    let mut files = vec![
        SiteFile {
            path: "index.html".into(),
            content: builder.index_page().into_bytes(),
        },
        SiteFile {
            path: "assets/site.css".into(),
            content: STYLE.as_bytes().to_vec(),
        },
        SiteFile {
            path: "assets/site.js".into(),
            content: SCRIPT.as_bytes().to_vec(),
        },
        SiteFile {
            path: "assets/fonts/geist-latin.woff2".into(),
            content: FONT.to_vec(),
        },
        SiteFile {
            path: "assets/favicon.svg".into(),
            content: FAVICON.as_bytes().to_vec(),
        },
    ];
    if builder.methodology().is_none() {
        files.insert(
            1,
            SiteFile {
                path: "about.html".into(),
                content: builder.about_page().into_bytes(),
            },
        );
    }
    for page in &options.pages {
        files.push(SiteFile {
            path: format!("{}.html", page.slug),
            content: builder.extra_page(page).into_bytes(),
        });
    }
    let categories = builder.categories();
    for (slug, positions) in &categories {
        files.push(SiteFile {
            path: category::category_path(slug),
            content: builder
                .category_page(slug, positions, &categories)
                .into_bytes(),
        });
    }
    if let Some(sitemap) = builder.sitemap(&categories) {
        files.push(SiteFile {
            path: "sitemap.xml".into(),
            content: sitemap.into_bytes(),
        });
    }
    let mut og_cards = Vec::new();
    for (&id, &row) in &builder.linked {
        files.push(SiteFile {
            path: format!("servers/{id}.html"),
            content: builder.server_page(row).into_bytes(),
        });
        if let Some(card) = builder.og_card(row) {
            og_cards.push((id.to_string(), card));
        }
    }
    Site { files, og_cards }
}

/// The bytes of `data/index.json`: [`SiteInput::index_bytes`], with `scoreExact` and
/// `findingCounts` added to each graded row that has a report and lacks them, so every row
/// carries the keys the ranking uses. The bytes are returned as read when no row needs them.
pub fn data_index(input: &SiteInput) -> Vec<u8> {
    let mut rows = input.index.clone();
    let mut changed = false;
    for entry in &mut rows {
        let Some(report) = entry["name"].as_str().and_then(|n| input.reports.get(n)) else {
            continue;
        };
        if entry["grade"].is_null() || !entry.is_object() {
            continue;
        }
        if entry["scoreExact"].is_null() {
            entry["scoreExact"] =
                serde_json::json!(exact_of(entry, report, kind_of(entry, report)));
            changed = true;
        }
        if entry["findingCounts"].is_null()
            && let Some((error, warning, info)) = counts_of(entry, report)
        {
            entry["findingCounts"] =
                serde_json::json!({"error": error, "warning": warning, "info": info});
            changed = true;
        }
    }
    if !changed {
        return input.index_bytes.clone();
    }
    let mut bytes = serde_json::to_vec_pretty(&rows).unwrap_or_else(|_| input.index_bytes.clone());
    bytes.push(b'\n');
    bytes
}

/// Write the social card `og/<id>.png` of a server below `out`. Dark is the card X shows.
/// `id` must already have passed [`valid_site_name`].
pub fn write_og(out: &Path, id: &str, card: &CardData) -> anyhow::Result<()> {
    anyhow::ensure!(valid_site_name(id), "invalid server id for a social card");
    let png = crate::card::render_png(card, crate::card::Theme::Dark)?;
    let dir = out.join("og");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(format!("{id}.png")), png)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn settings<'a>() -> SiteSettings<'a> {
        SiteSettings {
            title: "Board",
            base_url: None,
            issues_url: None,
            site_url: None,
            policy_url: None,
            date: "2026-12-07",
            notice: None,
            pages: &[],
            hide_distribution: false,
        }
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
    fn options_are_validated() {
        let bad = |f: &dyn Fn(&mut SiteSettings)| {
            let mut s = settings();
            f(&mut s);
            assert!(SiteOptions::new(s).is_err());
        };
        bad(&|s| s.date = "2026-1-07");
        bad(&|s| s.date = "2026-02-30");
        bad(&|s| s.base_url = Some("//evil.com/"));
        bad(&|s| s.issues_url = Some("javascript:alert(1)"));
        bad(&|s| s.issues_url = Some("https://u:p@h.io/x"));
        bad(&|s| s.site_url = Some("https://h.io/\"x"));
        bad(&|s| s.policy_url = Some("ftp://h.io/p"));
        let mut s = settings();
        s.base_url = Some("/m");
        s.issues_url = Some("https://h.io/o/r/issues/new");
        s.site_url = Some("https://h.io/m/");
        let opts = SiteOptions::new(s).unwrap();
        assert_eq!(opts.base_url.as_deref(), Some("/m/"));
        assert_eq!(opts.site_url.as_deref(), Some("https://h.io/m"));
        assert_eq!(
            opts.issue_link("regrade.yml", "a-b").as_deref(),
            Some("https://h.io/o/r/issues/new?template=regrade.yml&server=a-b")
        );
    }

    #[test]
    fn an_invalid_name_or_grade_gets_no_page() {
        let input = SiteInput {
            index: vec![
                json!({"name": "<b>x</b>", "grade": "A", "score": 95}),
                json!({"name": "odd", "grade": "Z", "score": 50}),
            ],
            reports: BTreeMap::from([
                ("<b>x</b>".to_string(), json!({})),
                ("odd".to_string(), json!({})),
            ]),
            ..SiteInput::default()
        };
        let options = SiteOptions::new(settings()).unwrap();
        let site = build_site(&options, &input);
        assert!(site.files.iter().all(|f| !f.path.starts_with("servers/")));
        assert!(site.og_cards.is_empty());
        assert!(!site.files[0].text().contains("<b>"));
    }

    #[test]
    fn history_lines_are_validated() {
        let text = "garbage\n{\"d\":\"2026-02-30\"}\n[1]\n{\"d\":\"2026-12-01\",\"s\":150,\"g\":\"Z\"}\n{\"d\":\"2026-12-02\",\"s\":85,\"t\":\"AB12CD34\"}\n";
        let points = parse_history(text);
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].score, None);
        assert_eq!(points[1].grade, Some('B'));
        assert_eq!(points[1].tools_hash.as_deref(), Some("ab12cd34"));
        let many = "{\"d\":\"2026-12-01\"}\n".repeat(1000);
        assert_eq!(parse_history(&many).len(), history::MAX_LINES);
    }
}
