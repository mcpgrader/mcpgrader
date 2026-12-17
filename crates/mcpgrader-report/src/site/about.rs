//! `about.html`: methodology and maintainer policy.

use super::Builder;
use super::html::{CALIBRATION_DOC, Head, Nav, esc, escape, grade_badge, icon};
use super::server::CLI_CATEGORIES;

const H2: &str = "scroll-mt-20 text-2xl font-semibold tracking-tight";

/// Name, weight, rule prefixes and what it measures.
const CATEGORIES: [(&str, &str, &str, &str); 4] = [
    (
        "Security",
        "30%",
        "SEC",
        "Hidden instructions, suspicious Unicode, control characters, tool shadowing, exfiltration hints, command-like parameters, plain HTTP, rug pulls.",
    ),
    (
        "Quality",
        "30%",
        "QUAL",
        "Descriptions, parameters, naming and annotations. Share-based: a problem on every tool costs far more than one on a single tool.",
    ),
    (
        "Performance",
        "25%",
        "PERF",
        "A band on the tools/list token count, minus points for heavy tools and slow responses.",
    ),
    (
        "Spec",
        "15%",
        "SPEC, MIG",
        "Tool names and input/output schemas. MIG findings count only for servers that claim 2026-07-28.",
    ),
];

/// `tools/list` token limit, meter width and the starting Performance score.
const BANDS: [(&str, u32, &str); 6] = [
    ("up to 1,500", 100, "lean"),
    ("up to 3,000", 94, "ok"),
    ("up to 5,000", 86, "ok"),
    ("up to 10,000", 72, "heavy"),
    ("up to 20,000", 52, "heavy"),
    ("over 20,000", 30, "huge"),
];

const SECTIONS: [(&str, &str); 6] = [
    ("how", "How grading works"),
    ("letters", "Letters and caps"),
    ("tokens", "Token cost"),
    ("calibration", "Calibration"),
    ("daily", "The daily run"),
    ("policy", "Maintainer policy"),
];

impl Builder<'_> {
    pub(super) fn about_page(&self) -> String {
        // The MCP rubric of this build: every report on the site was graded or regraded with it.
        let mcp_rubric = mcpgrader_checks::rubric::RUBRIC_VERSION;
        let categories: String = CATEGORIES
            .iter()
            .map(|(name, weight, rules, text)| {
                format!(
                    "<li class=\"rounded-xl border border-line bg-surface p-4\">\n          \
                     <div class=\"flex items-baseline justify-between\"><h3 class=\"font-semibold\">{name}</h3><span class=\"text-2xl font-semibold tabular-nums tracking-tight text-accent\">{weight}</span></div>\n          \
                     <p class=\"mt-1 font-mono text-xs text-faint\">{rules} rules</p>\n          <p class=\"mt-2 text-sm text-muted\">{text}</p>\n        </li>"
                )
            })
            .collect();
        let letters: String = [
            ('A', "90 and up"),
            ('B', "80 to 89"),
            ('C', "70 to 79"),
            ('D', "60 to 69"),
            ('F', "below 60"),
        ]
        .iter()
        .map(|(g, range)| {
            format!(
                "<li class=\"flex items-center gap-2.5 rounded-lg border border-line bg-surface px-3 py-2\">{}<span class=\"text-sm text-muted\">{range}</span></li>",
                grade_badge(*g, false)
            )
        })
        .collect();
        let bands: String = BANDS
            .iter()
            .map(|(range, start, band)| {
                format!(
                    "<tr class=\"border-t border-line\">\n          <td class=\"py-2.5 pr-4 text-sm tabular-nums\">{range}</td>\n          \
                     <td class=\"py-2.5 pr-4\"><span class=\"meter w-32\" aria-hidden=\"true\"><span data-band=\"{band}\" style=\"width:{start}%\"></span></span></td>\n          \
                     <td class=\"py-2.5 text-right text-sm font-semibold tabular-nums\">{start}</td>\n        </tr>"
                )
            })
            .collect();
        let has_cli = self.kind_total[1] > 0;
        let mut sections = SECTIONS.to_vec();
        if has_cli {
            sections.insert(3, ("cli", "CLI grading"));
        }
        let toc: String = sections
            .iter()
            .map(|(id, label)| {
                format!("<li><a href=\"#{id}\" class=\"block rounded-md px-2 py-1 text-muted hover:bg-subtle hover:text-ink\">{label}</a></li>")
            })
            .collect();
        let arrow = icon("arrow-right", "mt-1.5 size-3.5 shrink-0 text-faint");
        let policy_link = match &self.options.policy_url {
            Some(url) => format!(
                "\n        <p>The full policy is at <a href=\"{0}\">{0}</a>.</p>",
                escape(url)
            ),
            None => String::new(),
        };
        let dispute = match self.options.form_link("false-positive.yml") {
            Some(link) => format!("<a href=\"{}\">dispute it</a>", escape(&link)),
            None => "dispute it".to_string(),
        };
        let cli_section = if has_cli {
            let weights: String = CLI_CATEGORIES
                .iter()
                .map(|(name, weight, what, _)| {
                    format!(
                        "<li>{arrow}<span><strong>{name}</strong> {weight}: {what}.</span></li>"
                    )
                })
                .collect();
            format!(
                "<section id=\"cli\" class=\"scroll-mt-20\" aria-labelledby=\"cli-h\">\n        <h2 id=\"cli-h\" class=\"{H2}\"><a href=\"#cli\" class=\"heading-anchor\">CLI grading</a></h2>\n        \
                 <p class=\"mt-3\">Command-line tools are graded with the <strong>experimental</strong> rubric {rubric}, which may change between releases. The score is a weighted mean of four categories.</p>\n        \
                 <ul class=\"mt-4 space-y-2 [&>li]:flex [&>li]:gap-3\">{weights}</ul>\n        \
                 <p class=\"mt-4\">Only help, version and unknown-flag invocations are run, and the help of each subcommand (<code>help &lt;name&gt;</code> or <code>&lt;name&gt; --help</code>). Real subcommands are never run, and a command with a risky-sounding name is only read through <code>help &lt;name&gt;</code>.</p>\n        \
                 <p>Token cost for a CLI is the root help text in <code>o200k_base</code> tokens, and it is the last tie-break between two CLIs of the same score.</p>\n        \
                 <p>Ranks are per kind: a CLI is ranked among CLIs and an MCP server among MCP servers. The &ldquo;All&rdquo; tab lists both by score and shows each row&rsquo;s rank within its own kind, never a combined rank.</p>\n      </section>\n\n      ",
                rubric = esc(&self.cli_rubric),
            )
        } else {
            String::new()
        };
        let main = format!(
            "<main id=\"main\" class=\"mx-auto max-w-6xl px-4 pb-20 pt-10 sm:px-6 sm:pt-14\">\n  \
             <div class=\"max-w-2xl\">\n    <p class=\"text-sm font-medium text-accent\">Methodology</p>\n    \
             <h1 class=\"mt-2 text-4xl font-semibold tracking-[-0.03em] text-balance sm:text-5xl\">How the grades work</h1>\n    \
             <p class=\"mt-4 text-lg text-muted text-pretty\">mcpgrader connects to a server, lists what it advertises, and scores that against rubric {mcp_rubric}. It never calls a tool. Every number on this site can be reproduced with one command.</p>\n  </div>\n\n  \
             <div class=\"mt-12 grid gap-12 lg:grid-cols-[12rem_minmax(0,1fr)]\">\n    \
             <nav aria-label=\"On this page\" class=\"hidden lg:block\">\n      <ul class=\"sticky top-20 space-y-0.5 text-sm\">{toc}</ul>\n    </nav>\n\n    \
             <div class=\"prose min-w-0 max-w-3xl space-y-16\">\n      \
             <section id=\"how\" class=\"scroll-mt-20\" aria-labelledby=\"how-h\">\n        <h2 id=\"how-h\" class=\"{H2}\"><a href=\"#how\" class=\"heading-anchor\">How grading works</a></h2>\n        \
             <p class=\"mt-3\">The overall score is a weighted mean of four categories, rounded. Each finding names a rule, the tools it affects, and a fix.</p>\n        \
             <ul class=\"mt-6 grid gap-3 sm:grid-cols-2\">{categories}</ul>\n        \
             <div class=\"mt-6 rounded-xl border border-line bg-subtle/60 px-4 py-3 font-mono text-[13px] text-ink\">score = 0.30&thinsp;&times;&thinsp;Security + 0.30&thinsp;&times;&thinsp;Quality + 0.25&thinsp;&times;&thinsp;Performance + 0.15&thinsp;&times;&thinsp;Spec</div>\n      </section>\n\n      \
             <section id=\"letters\" class=\"scroll-mt-20\" aria-labelledby=\"letters-h\">\n        <h2 id=\"letters-h\" class=\"{H2}\"><a href=\"#letters\" class=\"heading-anchor\">Letters and caps</a></h2>\n        \
             <ul class=\"mt-5 grid grid-cols-2 gap-2 sm:grid-cols-5\">{letters}</ul>\n        \
             <p class=\"mt-6\">Caps stop a high average from hiding a serious problem. The cap that set a grade is always listed under the score bars and in &ldquo;Why not A&rdquo;.</p>\n        \
             <ul class=\"mt-4 space-y-2 [&>li]:flex [&>li]:gap-3\">\n          \
             <li>{arrow}<span>One error caps the grade at <strong>B</strong>, two at <strong>C</strong>.</span></li>\n          \
             <li>{arrow}<span>Any security error caps it at <strong>D</strong>; an <code>SEC001</code> error (hidden instructions) at <strong>F</strong>.</span></li>\n          \
             <li>{arrow}<span>A tool list over 20,000 tokens caps it at <strong>C</strong>. A failed <code>tools/list</code> is an <strong>F</strong>.</span></li>\n          \
             <li>{arrow}<span>An F never rests on heuristic warnings alone: such a server gets a <strong>D</strong>.</span></li>\n        </ul>\n      </section>\n\n      \
             <section id=\"tokens\" class=\"scroll-mt-20\" aria-labelledby=\"tokens-h\">\n        <h2 id=\"tokens-h\" class=\"{H2}\"><a href=\"#tokens\" class=\"heading-anchor\">Token cost</a></h2>\n        \
             <p class=\"mt-3\">We serialise the <code>tools/list</code> array the way a client injects it into the model&rsquo;s context and count it with <code>o200k_base</code>. The Performance score starts from this band, then loses 16 points if the average tool costs over 600 tokens (8 over 300).</p>\n        \
             <div class=\"mt-6 overflow-hidden rounded-xl border border-line bg-surface px-4\">\n          <table class=\"w-full\">\n            \
             <caption class=\"sr-only\">Performance starting score by tools/list token count</caption>\n            \
             <thead><tr><th scope=\"col\" class=\"py-2.5 text-left text-xs font-medium uppercase tracking-wide text-faint\">tools/list tokens</th><th scope=\"col\" class=\"py-2.5 text-left text-xs font-medium uppercase tracking-wide text-faint\"><span class=\"sr-only\">Band</span></th><th scope=\"col\" class=\"py-2.5 text-right text-xs font-medium uppercase tracking-wide text-faint\">Starts at</th></tr></thead>\n            \
             <tbody>{bands}</tbody>\n          </table>\n        </div>\n      </section>\n\n      \
             {cli_section}<section id=\"calibration\" class=\"scroll-mt-20\" aria-labelledby=\"cal-h\">\n        <h2 id=\"cal-h\" class=\"{H2}\"><a href=\"#calibration\" class=\"heading-anchor\">Calibration</a></h2>\n        \
             <p class=\"mt-3\">Rubric {mcp_rubric} is calibrated against a fixed set of real servers. The grade distribution and the full table, with every server&rsquo;s caps and &ldquo;Why not A&rdquo;, are in <a href=\"{CALIBRATION_DOC}\">docs/calibration.md</a>. Rule changes are re-run against that set and the grade diff is reviewed before it reaches this site.</p>\n      </section>\n\n      \
             <section id=\"daily\" class=\"scroll-mt-20\" aria-labelledby=\"daily-h\">\n        <h2 id=\"daily-h\" class=\"{H2}\"><a href=\"#daily\" class=\"heading-anchor\">The daily run</a></h2>\n        \
             <p class=\"mt-3\">Every server that can be graded without credentials is re-checked daily, each in its own sandboxed VM, with no secrets and no network for stdio servers. A server&rsquo;s page changes only when something material changes: a new version, a new tool list, a new grade, or a new mcpgrader release.</p>\n        \
             <p>If a check fails, the last good result stays up for 7 days, marked with the date of the last successful check. Servers that need an OAuth login are listed separately, unranked, until someone submits a snapshot.</p>\n      </section>\n\n      \
             <section id=\"policy\" class=\"scroll-mt-20\" aria-labelledby=\"policy-h\">\n        <h2 id=\"policy-h\" class=\"{H2}\"><a href=\"#policy\" class=\"heading-anchor\">Maintainer policy</a></h2>\n        \
             <div class=\"mt-5 grid gap-3 sm:grid-cols-3\">\n          \
             <div class=\"rounded-xl border border-line bg-surface p-4\"><p class=\"text-ink text-3xl font-semibold tracking-tight tabular-nums\">7 days</p><p class=\"mt-1 text-sm\">to reply to every dispute, re-grade request or maintainer claim.</p></div>\n          \
             <div class=\"rounded-xl border border-line bg-surface p-4\"><p class=\"text-ink text-3xl font-semibold tracking-tight\">Opt-out</p><p class=\"mt-1 text-sm\">honoured. Ask and your server is removed at the next run.</p></div>\n          \
             <div class=\"rounded-xl border border-line bg-surface p-4\"><p class=\"text-ink text-3xl font-semibold tracking-tight\">Public</p><p class=\"mt-1 text-sm\">rules, data and history, in the leaderboard repo.</p></div>\n        </div>\n        \
             <p class=\"mt-6\">If you maintain a listed server, open an issue with the <strong>I maintain this</strong> form. We will fix the listing, link your repo, and tell you before a new rule changes your grade. Findings are heuristics and say &ldquo;suspicious&rdquo;, never &ldquo;malicious&rdquo;. If one is wrong, {dispute} and we will fix the rule or record an exception.</p>\n        \
             <p>Grades are only published after the maintainers of a server have had a chance to see their results.</p>{policy_link}\n      </section>\n    </div>\n  </div>\n</main>\n",
        );
        let head = Head {
            title: format!("Methodology \u{b7} {}", self.options.title),
            description: format!(
                "How mcpgrader grades MCP servers: rubric {} weights, caps, token bands, calibration on real servers, and the maintainer policy.",
                mcpgrader_checks::rubric::RUBRIC_VERSION
            ),
            path: "about.html".into(),
            crumbs: Vec::new(),
            og_image: None,
        };
        self.page(0, &head, Nav::About, &main)
    }
}
