//! `categories/<slug>.html`: the graded rows of one category, best first, and
//! `sitemap.xml`, which lists every page of the site for search engines.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::html::{
    Head, Nav, band, band_label, category_label, esc, escape, fmt_int, fmt_tokens, grade_badge,
    icon, kind_chip, official_tag, plural, token_width,
};
use super::{Builder, Kind};

/// The path of the page of the category `slug`, which must have passed `valid_slug`.
pub(super) fn category_path(slug: &str) -> String {
    format!("categories/{slug}.html")
}

impl<'a> Builder<'a> {
    /// Each category with a graded row, by slug: the positions in `ranked` of its rows, best first.
    pub(super) fn categories(&self) -> BTreeMap<&'a str, Vec<usize>> {
        let mut out: BTreeMap<&'a str, Vec<usize>> = BTreeMap::new();
        for (pos, &i) in self.ranked.iter().enumerate() {
            if let Some(slug) = self.rows[i].category {
                out.entry(slug).or_default().push(pos);
            }
        }
        out
    }

    /// "MCP servers", "CLIs" or "MCP servers and CLIs", for the kinds among `positions`.
    fn kinds_noun(&self, positions: &[usize]) -> &'static str {
        let has = |kind: Kind| {
            positions
                .iter()
                .any(|&p| self.rows[self.ranked[p]].kind == kind)
        };
        match (has(Kind::Mcp), has(Kind::Cli)) {
            (true, true) => "MCP servers and CLIs",
            (false, true) => "CLIs",
            _ => "MCP servers",
        }
    }

    fn category_row(&self, place: usize, pos: usize, depth: usize) -> String {
        let row = &self.rows[self.ranked[pos]];
        let name = if self.is_linked(row) {
            format!(
                "<a href=\"{}\" class=\"font-medium text-ink decoration-line-strong underline-offset-4 hover:underline\">{}</a>",
                self.href(depth, &format!("servers/{}.html", row.id)),
                esc(row.name)
            )
        } else {
            format!(
                "<span class=\"font-medium text-ink\">{}</span>",
                esc(row.name)
            )
        };
        let official = if row.official {
            official_tag()
        } else {
            String::new()
        };
        let vendor = row.vendor.map(esc).unwrap_or_default();
        let tokens = match row.tokens {
            Some(t) => {
                let b = band(t);
                format!(
                    "<div class=\"flex items-center justify-end gap-2\" title=\"{} {} (o200k_base), {}\">\n          \
                     <span class=\"text-sm tabular-nums text-muted\">{}</span>\n          \
                     <span class=\"meter w-16\" aria-hidden=\"true\"><span data-band=\"{b}\" style=\"width:{}%\"></span></span>\n        </div>",
                    fmt_int(t),
                    plural(t, "token"),
                    band_label(b),
                    fmt_tokens(t),
                    token_width(t),
                )
            }
            None => "-".to_string(),
        };
        format!(
            "    <tr class=\"group border-t border-line hover:bg-subtle/60\">\n      \
             <td class=\"py-3 pl-4 pr-1 text-right text-xs tabular-nums text-faint sm:pl-5\">{place}</td>\n      \
             <td class=\"px-2 py-3\">{}</td>\n      \
             <td class=\"min-w-0 px-2 py-3\">\n        <div class=\"flex flex-wrap items-center gap-x-2 gap-y-1\">\n          {name}\n          {}\n          {official}\n        </div>\n        \
             <div class=\"mt-0.5 text-xs text-faint\">{vendor}</div>\n      </td>\n      \
             <td class=\"px-2 py-3 text-right\"><span class=\"text-base font-semibold tabular-nums\">{}</span></td>\n      \
             <td class=\"hidden px-2 py-3 text-right text-sm tabular-nums text-muted md:table-cell\">{}</td>\n      \
             <td class=\"hidden py-3 pl-2 pr-4 text-right text-sm text-muted sm:pr-5 md:table-cell\">\n        {tokens}\n      </td>\n    </tr>",
            grade_badge(row.grade.unwrap_or('F'), false),
            kind_chip(row.kind),
            row.score.map_or("-".to_string(), |s| s.to_string()),
            row.tools.map_or("-".to_string(), |t| t.to_string()),
        )
    }

    /// The page of the category `slug`, listing the rows at `positions` of `ranked`.
    pub(super) fn category_page(
        &self,
        slug: &str,
        positions: &[usize],
        all: &BTreeMap<&str, Vec<usize>>,
    ) -> String {
        let raw_label = category_label(slug);
        let label = esc(&raw_label);
        let noun = self.kinds_noun(positions);
        let count = positions.len();
        let graded = if count == 1 {
            "1 graded entry".to_string()
        } else {
            format!("{count} graded entries")
        };
        let rows: Vec<String> = positions
            .iter()
            .enumerate()
            .map(|(n, &pos)| self.category_row(n + 1, pos, 1))
            .collect();
        let th = "px-2 py-2.5 text-xs font-medium uppercase tracking-wide text-faint";
        let others: String = all
            .iter()
            .filter(|(other, _)| **other != slug)
            .map(|(other, list)| {
                format!(
                    "\n      <a href=\"{}\" class=\"shrink-0 rounded-full border border-line bg-surface px-3 py-1 text-sm text-muted hover:border-line-strong hover:text-ink\">{} <span class=\"opacity-60 tabular-nums\">{}</span></a>",
                    self.href(1, &category_path(other)),
                    esc(&category_label(other)),
                    list.len()
                )
            })
            .collect();
        let others = if others.is_empty() {
            String::new()
        } else {
            format!(
                "\n\n  <section class=\"mt-10\" aria-labelledby=\"cat-other\">\n    \
                 <h2 id=\"cat-other\" class=\"text-lg font-semibold tracking-tight\">Other categories</h2>\n    \
                 <div class=\"mt-3 flex flex-wrap gap-2\">{others}\n    </div>\n  </section>"
            )
        };
        let what = match noun {
            "CLIs" => {
                "Each is graded A to F on help-text quality, discoverability and token cost, from its help and version output."
            }
            "MCP servers" => {
                "Each is graded A to F on spec conformance, tool-description quality, security heuristics and token cost, from what it publishes. Tools are never called."
            }
            _ => {
                "MCP servers are graded A to F on spec conformance, tool-description quality, security heuristics and token cost; CLIs on help-text quality and token cost. Tools are never called."
            }
        };
        let main = format!(
            "<main id=\"main\" class=\"mx-auto max-w-6xl px-4 pb-16 pt-6 sm:px-6\">\n  \
             <nav aria-label=\"Breadcrumb\" class=\"text-sm\">\n    <ol class=\"flex items-center gap-1.5 text-faint\">\n      \
             <li><a href=\"{home}\" class=\"inline-flex items-center gap-1 hover:text-ink\">{back} Leaderboard</a></li>\n      <li aria-hidden=\"true\">/</li>\n      \
             <li aria-current=\"page\" class=\"text-muted\">{label}</li>\n    </ol>\n  </nav>\n\n  \
             <h1 class=\"mt-4 text-3xl font-semibold tracking-tight sm:text-4xl\">{label} {noun}</h1>\n  \
             <p class=\"mt-3 max-w-xl text-muted\">{graded} in {label}, ranked by mcpgrader score. {what} Open one for its full report card.</p>\n\n  \
             <div class=\"mt-6 overflow-x-auto rounded-(--radius-card) border border-line bg-surface\">\n    <table class=\"w-full border-collapse text-left\">\n      \
             <caption class=\"sr-only\">{label} {noun} ranked by mcpgrader score</caption>\n      \
             <thead class=\"bg-subtle/50\">\n        <tr>\n          \
             <th scope=\"col\" class=\"w-10 py-2.5 pl-4 pr-1 text-right text-xs font-medium text-faint sm:pl-5\"><span class=\"sr-only\">Position</span>#</th>\n          \
             <th scope=\"col\" class=\"w-12 text-left {th}\">Grade</th>\n          \
             <th scope=\"col\" class=\"text-left {th}\">Name</th>\n          \
             <th scope=\"col\" class=\"w-16 text-right {th}\">Score</th>\n          \
             <th scope=\"col\" class=\"hidden w-16 text-right md:table-cell {th}\">Tools</th>\n          \
             <th scope=\"col\" class=\"hidden w-36 text-right md:table-cell {th}\">Token cost</th>\n        </tr>\n      </thead>\n      <tbody>\n{}\n      </tbody>\n    </table>\n  </div>\n  \
             <p class=\"mt-3 text-xs text-faint\"><a class=\"text-accent hover:underline\" href=\"{about}\">How grades are computed</a></p>{others}\n</main>\n",
            rows.join("\n"),
            home = self.href(1, "index.html"),
            back = icon("arrow-left", "size-3.5"),
            about = self.about_href(1),
        );
        let path = category_path(slug);
        let head = Head {
            title: format!("{raw_label} {noun} \u{b7} {}", self.options.title),
            description: format!(
                "{raw_label} {noun} graded A to F by mcpgrader: {count} ranked by score, with findings, fixes and token cost for each."
            ),
            path: path.clone(),
            og_image: None,
            crumbs: vec![
                ("Leaderboard".to_string(), String::new()),
                (raw_label.clone(), path),
            ],
        };
        self.page(1, &head, Nav::Category, &main)
    }

    /// `sitemap.xml` with every page below the site URL. `None` when no site URL is set:
    /// a sitemap needs absolute URLs.
    pub(super) fn sitemap(&self, categories: &BTreeMap<&str, Vec<usize>>) -> Option<String> {
        let site = self.options.site_url.as_ref()?;
        let date = &self.options.date;
        let mut urls: Vec<(String, Option<&str>)> = vec![(String::new(), Some(date.as_str()))];
        if self.methodology().is_none() {
            urls.push(("about.html".to_string(), None));
        }
        for page in &self.options.pages {
            urls.push((format!("{}.html", page.slug), None));
        }
        for slug in categories.keys() {
            urls.push((category_path(slug), Some(date.as_str())));
        }
        for (&id, &i) in &self.linked {
            let row = &self.rows[i];
            let lastmod = row.last_changed.or(row.last_checked);
            urls.push((format!("servers/{id}.html"), lastmod));
        }
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
        );
        for (path, lastmod) in urls {
            let _ = write!(
                out,
                "  <url><loc>{}</loc>",
                escape(&format!("{site}/{path}"))
            );
            if let Some(day) = lastmod {
                let _ = write!(out, "<lastmod>{day}</lastmod>");
            }
            out.push_str("</url>\n");
        }
        out.push_str("</urlset>\n");
        Some(out)
    }
}
