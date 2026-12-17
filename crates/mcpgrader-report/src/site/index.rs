//! `index.html`: hero, grade distribution, the leaderboard table, the requires-login
//! section and the rows that were not graded.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::category::category_path;
use super::html::{
    Head, Nav, band, band_label, category_label, cmd, community_tag, days_between, esc, escape,
    fmt_int, fmt_tokens, grade_badge, human_date, icon, kind_chip, note_line, official_tag, plural,
    shell_quote, stale_mark, token_width,
};
use super::{Builder, Kind, Row, valid_site_name};

const GRADE_RANGES: [(char, &str); 5] = [
    ('A', "90 and up"),
    ('B', "80 to 89"),
    ('C', "70 to 79"),
    ('D', "60 to 69"),
    ('F', "below 60"),
];

/// Which optional columns and controls the leaderboard has.
struct Columns {
    category: bool,
    official: bool,
    checked: bool,
    changed: bool,
}

fn median(mut values: Vec<u64>) -> Option<u64> {
    values.sort_unstable();
    values.get(values.len() / 2).copied()
}

/// A table header cell. `key` makes it a sort button.
fn th(label: &str, key: Option<&str>, class: &str, right: bool, sorted: Option<&str>) -> String {
    let align = if right { "text-right" } else { "text-left" };
    let sort = sorted.map_or(String::new(), |d| format!(" aria-sort=\"{d}\""));
    let inner = match key {
        Some(key) => {
            let just = if right { " justify-end w-full" } else { "" };
            format!(
                "<button type=\"button\" class=\"sort-btn{just}\" data-sort=\"{key}\">{label}{}</button>",
                icon("sort", "size-3.5")
            )
        }
        None => label.to_string(),
    };
    let class = if class.is_empty() {
        align.to_string()
    } else {
        format!("{align} {class}")
    };
    format!(
        "<th scope=\"col\" class=\"px-2 py-2.5 text-xs font-medium uppercase tracking-wide text-faint {class}\"{sort}>{inner}</th>"
    )
}

fn number_key(value: Option<u64>) -> i64 {
    value.map_or(-1, |n| i64::try_from(n).unwrap_or(-1))
}

impl Builder<'_> {
    fn category_of(&self, row: &Row) -> Option<String> {
        row.category.map(category_label)
    }

    fn columns(&self) -> Columns {
        let any = |f: &dyn Fn(&Row) -> bool| self.ranked.iter().any(|&i| f(&self.rows[i]));
        Columns {
            category: any(&|r| r.category.is_some()),
            official: any(&|r| r.official),
            checked: any(&|r| r.last_checked.is_some()),
            changed: any(&|r| r.last_changed.is_some()),
        }
    }

    fn distribution(&self) -> String {
        let total = self.ranked.len();
        let mut segments = String::new();
        let mut list = String::new();
        for (letter, range) in GRADE_RANGES {
            let count = self
                .ranked
                .iter()
                .filter(|&&i| self.rows[i].grade == Some(letter))
                .count();
            let permille = count * 10_000 / total.max(1);
            let pct = (count * 100 + total / 2) / total.max(1);
            if count > 0 {
                let _ = write!(
                    segments,
                    "<span data-grade=\"{letter}\" class=\"flex items-center justify-center bg-(--g-solid) text-[11px] font-semibold text-(--g-on)\" style=\"width:{}.{:02}%\">{letter}</span>",
                    permille / 100,
                    permille % 100
                );
            }
            let _ = write!(
                list,
                "<li class=\"flex items-center gap-3\">\n          {}\n          <span class=\"flex-1 text-sm text-muted\">{range}</span>\n          \
                 <span class=\"w-24\"><span class=\"meter\" data-grade=\"{letter}\"><span style=\"width:{}%\"></span></span></span>\n          \
                 <span class=\"w-14 text-right text-sm tabular-nums\"><strong class=\"font-semibold\">{count}</strong> <span class=\"text-faint\">{pct}%</span></span>\n        </li>",
                grade_badge(letter, false),
                pct.max(2),
            );
        }
        let median_score = median(
            self.ranked
                .iter()
                .filter_map(|&i| self.rows[i].score.map(u64::from))
                .collect(),
        );
        let median_tokens = |kind: Kind| {
            let tokens = median(
                self.ranked
                    .iter()
                    .filter(|&&i| self.rows[i].kind == kind)
                    .filter_map(|&i| self.rows[i].tokens)
                    .collect(),
            );
            tokens.map_or("-".to_string(), fmt_tokens)
        };
        let stat = |label: &str, value: &str| {
            format!(
                "<div><dt class=\"text-xs text-faint\">{label}</dt><dd class=\"mt-0.5 text-lg font-semibold tabular-nums\">{value}</dd></div>"
            )
        };
        let median_score = median_score.map_or("-".to_string(), |v| v.to_string());
        let stats = match (self.kind_total[0] > 0, self.kind_total[1] > 0) {
            (true, true) => [
                stat("Median score", &median_score),
                stat("Median tokens (MCP)", &median_tokens(Kind::Mcp)),
                stat("Median help tokens (CLI)", &median_tokens(Kind::Cli)),
            ],
            (false, true) => [
                stat("Median score", &median_score),
                stat("Median help tokens", &median_tokens(Kind::Cli)),
                stat("Rubric", &esc(&self.cli_rubric)),
            ],
            _ => [
                stat("Median score", &median_score),
                stat("Median tokens", &median_tokens(Kind::Mcp)),
                stat("Calibrated on", "47"),
            ],
        }
        .join("\n        ");
        let login = if self.login.is_empty() {
            String::new()
        } else {
            format!(
                " &middot; {} {} login",
                self.login.len(),
                if self.login.len() == 1 {
                    "needs"
                } else {
                    "need"
                }
            )
        };
        format!(
            "<div class=\"rounded-(--radius-card) border border-line bg-surface p-5 shadow-[0_1px_0_0_var(--color-line),0_12px_32px_-16px_rgb(11_18_32/0.18)] sm:p-6\">\n      \
             <div class=\"flex items-baseline justify-between gap-4\">\n        <h2 class=\"text-sm font-semibold\">Grade distribution</h2>\n        \
             <span class=\"text-xs text-faint\">{total} graded{login}</span>\n      </div>\n      \
             <div class=\"mt-4 flex h-7 overflow-hidden rounded-md\" aria-hidden=\"true\">{segments}</div>\n      \
             <ul class=\"mt-5 space-y-2.5\" aria-label=\"Servers per grade\">{list}</ul>\n      \
             <dl class=\"mt-5 grid grid-cols-3 gap-3 border-t border-line pt-4 text-center\">\n        \
             {stats}\n      </dl>\n    </div>",
        )
    }

    fn checked_cell(&self, row: &Row) -> String {
        let Some(date) = row.last_checked else {
            return "-".to_string();
        };
        let days = days_between(date, &self.options.date).unwrap_or(0).max(0);
        let human = human_date(date, &self.options.date);
        match days {
            0 => format!("<time datetime=\"{date}\" title=\"{human}\">today</time>"),
            1 => format!("<time datetime=\"{date}\" title=\"{human}\">1d ago</time>"),
            n => stale_mark(&format!("<time datetime=\"{date}\">{n}d ago</time>")),
        }
    }

    fn table_row(&self, pos: usize, row: &Row, has: &Columns) -> String {
        let rank = self.ranks[pos - 1];
        let rank_text = format!("{}{}", if rank.shared { "=" } else { "" }, rank.number);
        let rank_cell = if self.mixed() {
            format!(
                "<span title=\"Rank {rank_text} among {}\">{rank_text}</span><span class=\"block text-[11px]\">{}</span>",
                match row.kind {
                    Kind::Mcp => "MCP servers",
                    Kind::Cli => "CLIs",
                },
                row.kind.label()
            )
        } else {
            rank_text
        };
        let category = self.category_of(row);
        let name = if self.is_linked(row) {
            format!(
                "<a href=\"{}\" class=\"font-medium text-ink decoration-line-strong underline-offset-4 hover:underline\">{}</a>",
                self.href(0, &format!("servers/{}.html", row.id)),
                esc(row.name)
            )
        } else {
            format!(
                "<span class=\"font-medium text-ink\">{}</span>",
                esc(row.name)
            )
        };
        let tag = if row.official {
            official_tag()
        } else if has.official {
            community_tag().to_string()
        } else {
            String::new()
        };
        let search = format!(
            "{} {} {} {}",
            row.name,
            row.vendor.unwrap_or_default(),
            category.as_deref().unwrap_or_default(),
            row.id
        )
        .to_lowercase();
        let vendor = row.vendor.map(esc).unwrap_or_default();
        let compact_tokens = row.tokens.map_or(String::new(), |t| {
            format!(
                "<span class=\"md:hidden\"> &middot; {} tok</span>",
                fmt_tokens(t)
            )
        });
        let chip = kind_chip(row.kind);
        let note = row.note.map_or(String::new(), |n| {
            format!("\n        {}", note_line(n, "mt-0.5"))
        });
        let mut out = format!(
            "<tr class=\"group border-t border-line hover:bg-subtle/60\" data-kind=\"{}\" data-cat=\"{}\" data-official=\"{}\" data-search=\"{}\"\n        \
             data-rank=\"{}\" data-pos=\"{pos}\" data-score=\"{}\" data-name=\"{}\" data-tools=\"{}\" data-tokens=\"{}\" data-changed=\"{}\">\n      \
             <td class=\"py-3 pl-4 pr-1 text-right text-xs tabular-nums text-faint sm:pl-5\">{rank_cell}</td>\n      \
             <td class=\"px-2 py-3\">{}</td>\n      \
             <td class=\"min-w-0 px-2 py-3\">\n        <div class=\"flex flex-wrap items-center gap-x-2 gap-y-1\">\n          {name}\n          {chip}\n          {tag}\n        </div>\n        \
             <div class=\"mt-0.5 text-xs text-faint\">{vendor}{compact_tokens}</div>{note}\n      </td>\n",
            row.kind.slug(),
            row.category.unwrap_or_default(),
            row.official,
            esc(&search),
            rank.number,
            row.score.map_or(-1, i64::from),
            esc(&row.name.to_lowercase()),
            number_key(row.tools),
            number_key(row.tokens),
            row.last_changed.unwrap_or_default(),
            grade_badge(row.grade.unwrap_or('F'), false),
        );
        if has.category {
            let _ = writeln!(
                out,
                "      <td class=\"hidden px-2 py-3 text-sm text-muted lg:table-cell\">{}</td>",
                row.category.map_or("-".to_string(), |slug| format!(
                    "<a href=\"{}\" class=\"hover:text-ink hover:underline underline-offset-4\">{}</a>",
                    self.href(0, &category_path(slug)),
                    esc(&category_label(slug))
                ))
            );
        }
        let _ = writeln!(
            out,
            "      <td class=\"px-2 py-3 text-right\">\n        <span class=\"text-base font-semibold tabular-nums\">{}</span>\n      </td>\n      \
             <td class=\"hidden px-2 py-3 text-right text-sm tabular-nums text-muted md:table-cell\">{}</td>",
            row.score.map_or("-".to_string(), |s| s.to_string()),
            row.tools.map_or("-".to_string(), |t| t.to_string()),
        );
        match row.tokens {
            Some(t) => {
                let b = band(t);
                let _ = writeln!(
                    out,
                    "      <td class=\"hidden px-2 py-3 md:table-cell\">\n        <div class=\"flex items-center justify-end gap-2\" title=\"{} {} (o200k_base), {}\">\n          \
                     <span class=\"text-sm tabular-nums text-muted\">{}</span>\n          \
                     <span class=\"meter w-16\" aria-hidden=\"true\"><span data-band=\"{b}\" style=\"width:{}%\"></span></span>\n        </div>\n      </td>",
                    fmt_int(t),
                    plural(t, "token"),
                    band_label(b),
                    fmt_tokens(t),
                    token_width(t),
                );
            }
            None => out.push_str(
                "      <td class=\"hidden px-2 py-3 text-right text-sm text-muted md:table-cell\">-</td>\n",
            ),
        }
        let _ = writeln!(
            out,
            "      <td class=\"hidden px-2 py-3 font-mono text-xs text-muted lg:table-cell\">{}</td>",
            row.version.map_or("-".to_string(), esc)
        );
        if has.checked {
            let _ = writeln!(
                out,
                "      <td class=\"hidden px-2 py-3 text-sm text-muted xl:table-cell\">{}</td>",
                self.checked_cell(row)
            );
        }
        if has.changed {
            let changed = row.last_changed.map_or("-".to_string(), |d| {
                format!(
                    "<time datetime=\"{d}\">{}</time>",
                    human_date(d, &self.options.date)
                )
            });
            let _ = writeln!(
                out,
                "      <td class=\"hidden py-3 pl-2 pr-4 text-sm text-muted sm:pr-5 lg:table-cell\">{changed}</td>"
            );
        }
        out.push_str("    </tr>");
        out
    }

    /// The search box with the official toggle, and the category chips.
    fn filters(&self, has: &Columns) -> (String, String) {
        let chip = "<button type=\"button\" class=\"shrink-0 cursor-pointer rounded-full border border-line bg-surface px-3 py-1 text-sm text-muted \
                    hover:border-line-strong hover:text-ink aria-pressed:border-ink aria-pressed:bg-ink aria-pressed:text-canvas\" ";
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for &i in &self.ranked {
            if let Some(cat) = self.rows[i].category {
                *counts.entry(cat).or_default() += 1;
            }
        }
        let mut ordered: Vec<(&str, usize)> = counts.into_iter().collect();
        ordered.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| category_label(a.0).cmp(&category_label(b.0)))
        });
        let mut chips = format!(
            "{chip}data-filter-cat=\"\" aria-pressed=\"true\">All <span class=\"opacity-60 tabular-nums\">{}</span></button>",
            self.ranked.len()
        );
        for (slug, n) in ordered {
            let _ = write!(
                chips,
                "\n      {chip}data-filter-cat=\"{slug}\" aria-pressed=\"false\">{} <span class=\"opacity-60 tabular-nums\">{n}</span></button>",
                esc(&category_label(slug))
            );
        }
        let official = if has.official {
            "\n        <button type=\"button\" data-filter-official aria-pressed=\"false\" class=\"h-10 shrink-0 cursor-pointer rounded-lg border border-line-strong bg-surface px-3 text-sm text-muted hover:text-ink aria-pressed:border-accent-solid aria-pressed:bg-accent-soft aria-pressed:text-accent\">Official only</button>"
        } else {
            ""
        };
        let kinds = if self.mixed() {
            let [mcp, cli] = self.kind_total;
            let count = |n: usize| format!(" <span class=\"opacity-60 tabular-nums\">{n}</span>");
            format!(
                "\n    <div class=\"js-only -mx-4 mt-5 flex gap-2 overflow-x-auto px-4 pb-1 [scrollbar-width:none] sm:mx-0 sm:flex-wrap sm:px-0\" role=\"group\" aria-label=\"Filter by kind\">\n      \
                 {chip}data-filter-kind=\"\" aria-pressed=\"true\">All{}</button>\n      \
                 {chip}data-filter-kind=\"mcp\" aria-pressed=\"false\">MCP servers{}</button>\n      \
                 {chip}data-filter-kind=\"cli\" aria-pressed=\"false\" title=\"CLI grading is experimental\">CLIs{} <span class=\"text-[11px] opacity-60\">experimental</span></button>\n    </div>",
                count(mcp + cli),
                count(mcp),
                count(cli),
            )
        } else {
            String::new()
        };
        let chip_row = if has.category {
            format!(
                "\n    <div class=\"js-only -mx-4 mt-5 flex gap-2 overflow-x-auto px-4 pb-1 [scrollbar-width:none] sm:mx-0 sm:flex-wrap sm:px-0\" role=\"group\" aria-label=\"Filter by category\">\n      {chips}\n    </div>"
            )
        } else {
            String::new()
        };
        let chip_row = format!("{kinds}{chip_row}");
        let search = format!(
            "<div class=\"js-only flex w-full items-center gap-2 sm:w-auto\">\n        \
             <label class=\"relative flex-1 sm:w-72 sm:flex-none\">\n          <span class=\"sr-only\">Search servers</span>\n          \
             <span class=\"pointer-events-none absolute inset-y-0 left-3 flex items-center text-faint\">{}</span>\n          \
             <input id=\"lb-search\" type=\"search\" autocomplete=\"off\" spellcheck=\"false\" placeholder=\"Search servers or vendors\"\n            \
             class=\"h-10 w-full rounded-lg border border-line-strong bg-surface pl-9 pr-10 text-sm placeholder:text-faint focus:border-accent-solid focus:outline-none\">\n          \
             <kbd class=\"pointer-events-none absolute inset-y-0 right-2 my-auto hidden h-5 items-center rounded border border-line px-1.5 font-mono text-[11px] text-faint sm:flex\">/</kbd>\n        </label>{official}\n      </div>",
            icon("search", "size-4"),
        );
        (search, chip_row)
    }

    fn leaderboard(&self) -> String {
        let has = self.columns();
        let (search, chips) = self.filters(&has);
        let rows: Vec<String> = self
            .ranked
            .iter()
            .enumerate()
            .map(|(n, &i)| self.table_row(n + 1, &self.rows[i], &has))
            .collect();
        let (one, many, ranked_by) = match self.kind_total.map(|n| n > 0) {
            [true, true] => (
                "entry",
                "entries",
                "ranked by score, with ranks counted within each kind",
            ),
            [false, true] => ("CLI", "CLIs", "ranked by score"),
            _ => ("server", "servers", "ranked by score"),
        };
        let count_text = if rows.len() == 1 {
            format!("1 {one}")
        } else {
            format!("{} {many}", rows.len())
        };
        let caption = match self.kind_total.map(|n| n > 0) {
            [true, true] => "MCP servers and CLIs",
            [false, true] => "CLIs",
            _ => "MCP servers",
        };
        let token_what = match self.kind_total.map(|n| n > 0) {
            [true, true] => {
                "<code class=\"code\">tools/list</code> array (for a CLI, the root help text)"
            }
            [false, true] => "root help text",
            _ => "<code class=\"code\">tools/list</code> array",
        };
        let mut head = String::from(
            "<th scope=\"col\" class=\"w-10 py-2.5 pl-4 pr-1 text-right text-xs font-medium text-faint sm:pl-5\"><span class=\"sr-only\">Rank</span>#</th>\n            \
             <th scope=\"col\" class=\"w-12 px-2 py-2.5 text-left text-xs font-medium uppercase tracking-wide text-faint\">Grade</th>\n            ",
        );
        head.push_str(&th("Server", Some("name"), "", false, None));
        let mut columns = Vec::new();
        if has.category {
            columns.push(th("Category", None, "hidden lg:table-cell", false, None));
        }
        columns.push(th("Score", Some("score"), "w-16", true, Some("descending")));
        let tools_label = match self.kind_total.map(|n| n > 0) {
            [true, true] => "Tools / cmds",
            [false, true] => "Commands",
            _ => "Tools",
        };
        columns.push(th(
            tools_label,
            Some("tools"),
            "hidden md:table-cell w-16",
            true,
            None,
        ));
        columns.push(th(
            "Token cost",
            Some("tokens"),
            "hidden md:table-cell w-36",
            true,
            None,
        ));
        columns.push(th("Version", None, "hidden lg:table-cell", false, None));
        if has.checked {
            columns.push(th("Checked", None, "hidden xl:table-cell", false, None));
        }
        if has.changed {
            columns.push(th(
                "Changed",
                Some("changed"),
                "hidden lg:table-cell pr-4 sm:pr-5",
                false,
                None,
            ));
        }
        for column in columns {
            head.push_str("\n            ");
            head.push_str(&column);
        }
        format!(
            "<section id=\"leaderboard\" class=\"mx-auto max-w-6xl px-4 py-10 sm:px-6 sm:py-14\" aria-labelledby=\"lb-title\">\n    \
             <div class=\"flex flex-wrap items-end justify-between gap-4\">\n      <div>\n        <h2 id=\"lb-title\" class=\"text-2xl font-semibold tracking-tight\">Leaderboard</h2>\n        \
             <p class=\"mt-1 text-sm text-muted\"><span id=\"lb-count\" data-one=\"{one}\" data-many=\"{many}\">{count_text}</span>, {ranked_by}. Open a server for its full report card.</p>\n      </div>\n      {search}\n    </div>{chips}\n\n    \
             <div class=\"mt-5 overflow-x-auto rounded-(--radius-card) border border-line bg-surface\">\n      <table id=\"lb-table\" class=\"w-full border-collapse text-left\">\n        \
             <caption class=\"sr-only\">{caption} ranked by mcpgrader score. Column headers sort the table.</caption>\n        \
             <thead class=\"bg-subtle/50\">\n          <tr>\n            {head}\n          </tr>\n        </thead>\n        <tbody>\n{}\n        </tbody>\n      </table>\n      \
             <p id=\"lb-empty\" class=\"hidden border-t border-line px-5 py-10 text-center text-sm text-muted\">No servers match. <button type=\"button\" data-reset class=\"cursor-pointer font-medium text-accent underline underline-offset-4\">Clear filters</button></p>\n    </div>\n    \
             <p class=\"mt-3 text-xs text-faint\">Token cost is the {token_what} in o200k_base tokens: what a client puts in the model&rsquo;s context before any work. Bar scale is square-root. <a class=\"text-accent hover:underline\" href=\"{}\">Token bands</a></p>{}\n  </section>",
            rows.join("\n"),
            self.about_anchor(0, "tokens"),
            self.not_graded(),
        )
    }

    /// Failed, skipped and ungraded rows, below the table.
    fn not_graded(&self) -> String {
        if self.other.is_empty() {
            return String::new();
        }
        let mut body = String::new();
        for &i in &self.other {
            let row = &self.rows[i];
            let (status, why) = match (row.error, row.note) {
                (Some(error), _) => ("Failed", error),
                (None, Some(note)) => ("Skipped", note),
                (None, None) => ("Not graded", ""),
            };
            let kind = row.error_kind.map_or(String::new(), |k| {
                format!(" <span class=\"code\">{}</span>", esc(k))
            });
            let _ = write!(
                body,
                "\n          <tr class=\"border-t border-line first:border-t-0\"><th scope=\"row\" class=\"px-4 py-3 text-left text-sm font-medium\">{}</th><td class=\"px-2 py-3 text-sm text-muted\">{status}{kind}</td><td class=\"px-2 py-3 text-sm text-muted [overflow-wrap:anywhere]\">{}</td></tr>",
                esc(row.name),
                esc(why)
            );
        }
        let th = "px-2 py-2.5 text-left text-xs font-medium uppercase tracking-wide text-faint";
        format!(
            "\n    <h2 class=\"mt-10 text-lg font-semibold tracking-tight\">Not graded</h2>\n    \
             <div class=\"mt-3 overflow-x-auto rounded-(--radius-card) border border-line bg-surface\">\n      <table class=\"w-full border-collapse text-left\">\n        \
             <caption class=\"sr-only\">Servers that were not graded</caption>\n        \
             <thead class=\"bg-subtle/50\"><tr><th scope=\"col\" class=\"{th}\">Server</th><th scope=\"col\" class=\"{th}\">Status</th><th scope=\"col\" class=\"{th}\">Why</th></tr></thead>\n        \
             <tbody>{body}\n        </tbody>\n      </table>\n    </div>"
        )
    }

    fn requires_login(&self) -> String {
        if self.login.is_empty() {
            return String::new();
        }
        let mut cards = String::new();
        let mut example = None;
        for &i in &self.login {
            let row = &self.rows[i];
            let remote = row.target["type"].as_str() == Some("http");
            if example.is_none()
                && remote
                && let Some(url) = row.target["url"].as_str()
            {
                let file = if valid_site_name(row.id) {
                    row.id
                } else {
                    "server"
                };
                example = Some(format!(
                    "mcpgrader snapshot --out {file}.json -- npx -y mcp-remote {}",
                    shell_quote(url)
                ));
            }
            let mut meta: Vec<String> = Vec::new();
            if let Some(cat) = self.category_of(row) {
                meta.push(esc(&cat));
            }
            if remote {
                meta.push("remote".to_string());
            }
            meta.push("<span class=\"font-medium\">unranked</span>".to_string());
            let vendor = row.vendor.map_or(String::new(), |v| {
                format!("<span class=\"text-xs text-faint\">{}</span>", esc(v))
            });
            let note = row.note.map_or(String::new(), |n| {
                format!(
                    "\n            <p class=\"mt-1 text-xs text-muted\">{}</p>",
                    esc(n)
                )
            });
            let link = if valid_site_name(row.id) {
                self.options.issue_link("snapshot.yml", row.id)
            } else {
                None
            }
            .map_or(String::new(), |href| {
                format!(
                    "\n            <a class=\"mt-2 inline-flex items-center gap-1 text-sm font-medium text-accent hover:underline underline-offset-4\" href=\"{}\">Submit a snapshot {}</a>",
                    escape(&href),
                    icon("arrow-right", "size-3.5")
                )
            });
            let _ = write!(
                cards,
                "<li class=\"flex items-start gap-3 rounded-xl border border-dashed border-line-strong bg-surface p-4\">\n          \
                 <span class=\"grid size-8 shrink-0 place-items-center rounded-lg bg-subtle text-faint\">{}</span>\n          \
                 <div class=\"min-w-0 flex-1\">\n            \
                 <div class=\"flex flex-wrap items-baseline gap-x-2\"><span class=\"font-medium\">{}</span>{vendor}</div>\n            \
                 <div class=\"mt-0.5 text-xs text-faint\">{}</div>{note}{link}\n          </div>\n        </li>",
                icon("lock", "size-4"),
                esc(row.name),
                meta.join(" &middot; "),
            );
        }
        let command = example.map_or(String::new(), |command| {
            format!(
                "\n          <div class=\"mt-5\">\n            <p class=\"mb-2 text-xs font-medium text-faint\">Log in once with mcp-remote, then:</p>\n            {}\n          </div>",
                cmd("cmd-snapshot", &command, true)
            )
        });
        format!(
            "\n  <section id=\"requires-login\" class=\"border-t border-line bg-subtle/40\" aria-labelledby=\"login-title\">\n    \
             <div class=\"mx-auto max-w-6xl px-4 py-12 sm:px-6 sm:py-14\">\n      <div class=\"grid gap-8 lg:grid-cols-[1fr_1.6fr]\">\n        <div>\n          \
             <p class=\"inline-flex items-center gap-1.5 text-xs font-medium uppercase tracking-wide text-faint\">{} Unranked</p>\n          \
             <h2 id=\"login-title\" class=\"mt-2 text-2xl font-semibold tracking-tight\">Requires login: submit a snapshot</h2>\n          \
             <p class=\"mt-3 text-sm text-muted\">These servers only accept a sign-in, so a run without credentials cannot grade them. They stay here, unranked, until someone with access submits a snapshot. A snapshot holds the tool definitions only: no tokens, no data.</p>{command}\n        </div>\n        \
             <ul class=\"grid content-start gap-3 sm:grid-cols-2\">\n          {cards}\n        </ul>\n      </div>\n    </div>\n  </section>",
            icon("lock", "size-3.5"),
        )
    }

    pub(super) fn index_page(&self) -> String {
        let tracked = self.ranked.len() + self.login.len() + self.other.len();
        let date = esc(&self.options.date);
        let mut counts = [0u64; 2];
        for &i in self.ranked.iter().chain(&self.login).chain(&self.other) {
            counts[self.rows[i].kind as usize] += 1;
        }
        let [mcp, cli] = counts;
        let pill = match (mcp > 0, cli > 0) {
            (true, true) => format!(
                "{mcp} MCP {} &middot; {cli} {}",
                plural(mcp, "server"),
                plural(cli, "CLI")
            ),
            (false, true) => format!("{cli} {}", plural(cli, "CLI")),
            _ => format!("{tracked} {}", plural(tracked as u64, "server")),
        };
        let (heading, tagline, description) = match (mcp > 0, cli > 0) {
            (true, true) => (
                "Report cards for MCP&nbsp;servers and&nbsp;CLIs",
                "Spec conformance, tool-description quality, security heuristics and token cost for MCP servers, and help-text quality for command-line tools. Graded A to F, every finding with a fix.",
                "Report cards for MCP servers and command-line tools: spec conformance, tool-description quality, security heuristics and token cost, graded A to F.",
            ),
            (false, true) => (
                "Report cards for&nbsp;CLIs",
                "Help-text quality, discoverability and token cost for command-line tools. Graded A to F, every finding with a fix.",
                "Report cards for command-line tools: help-text quality, discoverability and token cost, graded A to F.",
            ),
            _ => (
                "Report cards for MCP&nbsp;servers",
                "Spec conformance, tool-description quality, security heuristics and token cost. Graded A to F, every finding with a fix.",
                "Report cards for MCP servers: spec conformance, tool-description quality, security heuristics and token cost, graded A to F.",
            ),
        };
        let grade_own = if cli > 0 {
            format!(
                "<p class=\"mb-2 text-xs font-medium text-faint\">Grade your own</p>\n          \
                 <p class=\"mb-2 text-xs text-faint\">MCP server</p>\n          {}\n          \
                 <p class=\"mb-2 mt-3 text-xs text-faint\">CLI</p>\n          {}",
                cmd(
                    "cmd-install",
                    "npx -y mcpgrader -- npx -y @your/mcp-server",
                    false
                ),
                cmd("cmd-install-cli", "npx -y mcpgrader cli -- your-cli", false),
            )
        } else {
            format!(
                "<p class=\"mb-2 text-xs font-medium text-faint\">Grade your own server</p>\n          {}",
                cmd(
                    "cmd-install",
                    "npx -y mcpgrader -- npx -y @your/mcp-server",
                    false
                ),
            )
        };
        let distribution = if self.ranked.is_empty() || self.options.hide_distribution {
            String::new()
        } else {
            format!("\n      {}", self.distribution())
        };
        let columns = if distribution.is_empty() {
            ""
        } else {
            "lg:grid-cols-[1.1fr_1fr]"
        };
        let leaderboard = if self.ranked.is_empty() {
            String::new()
        } else {
            self.leaderboard()
        };
        let main = format!(
            "<main id=\"main\">\n  <section class=\"relative overflow-hidden border-b border-line\">\n    \
             <div class=\"glow pointer-events-none absolute inset-0\" aria-hidden=\"true\"></div>\n    \
             <div class=\"hero-grid pointer-events-none absolute inset-0\" aria-hidden=\"true\"></div>\n    \
             <div class=\"relative mx-auto grid max-w-6xl grid-cols-[minmax(0,1fr)] items-center gap-10 px-4 py-12 sm:px-6 sm:py-16 {columns} lg:gap-14 lg:py-20\">\n      <div class=\"min-w-0\">\n        \
             <p class=\"inline-flex items-center gap-2 rounded-full border border-line bg-surface px-3 py-1 text-xs text-muted\">\n          \
             <span class=\"live-dot size-1.5 rounded-full bg-accent-solid\"></span>{} &middot; {pill} tracked\n        </p>\n        \
             <h1 class=\"mt-5 text-4xl font-semibold tracking-[-0.035em] text-balance sm:text-5xl lg:text-[3.5rem] lg:leading-[1.05]\">{heading}</h1>\n        \
             <p class=\"mt-4 max-w-xl text-lg text-pretty text-muted\">{tagline}</p>\n        \
             <div class=\"mt-7 max-w-xl\">\n          {grade_own}\n          \
             <p class=\"mt-2 text-xs text-faint\">or <code class=\"code\">cargo install mcpgrader</code> &middot; works on stdio and HTTP servers</p>\n        </div>\n        \
             <p class=\"mt-7 flex items-center gap-2 text-sm text-faint\">{}Last updated <time datetime=\"{date}\" class=\"font-medium text-muted\">{}</time></p>\n      </div>{distribution}\n    </div>\n  </section>\n\n  {leaderboard}\n{}\n</main>\n",
            esc(&self.options.title),
            icon("clock", "size-4"),
            human_date(&self.options.date, ""),
            self.requires_login(),
        );
        let head = Head {
            title: self.options.title.clone(),
            description: description.into(),
            path: String::new(),
            og_image: None,
            crumbs: Vec::new(),
        };
        self.page(0, &head, Nav::Index, &main)
    }
}
