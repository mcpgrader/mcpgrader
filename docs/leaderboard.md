# Leaderboard

The public leaderboard is live at [mcpgrader.github.io/leaderboard](https://mcpgrader.github.io/leaderboard/), built daily from [mcpgrader/leaderboard](https://github.com/mcpgrader/leaderboard) with the `site` command below. It is currently a demo: a selection of servers that grade A.

`.github/workflows/leaderboard.yml` builds the [leaderboard site](#the-site-command) and can publish it to GitHub Pages. It only runs when started by hand (Actions, "Leaderboard", "Run workflow"). It has no push or schedule trigger.

## Inputs

| Input | Meaning |
|---|---|
| `source` | `demo` (default) or `live`, see below |
| `publish` | Default off. Only when it is on does the `deploy` job run and put the site on GitHub Pages |
| `date` | Optional `YYYY-MM-DD` passed to `mcpgrader site --date`. Default: today (UTC) |

Every run uploads the site as the `leaderboard-site` artifact (kept 7 days), so a run without `publish` can still be downloaded and inspected. The job summary lists the source, the number of servers and how many got each grade.

## Sources

**`demo`** is fully offline. `scripts/leaderboard-demo.sh` copies the hand-written snapshots from `fixtures/snapshots` (`good`, `sloppy`, `malicious`, `everything`, `memory`, `filesystem`, `modern_migration`, `qual015_positive`) into a batch directory, runs `mcpgrader batch --regrade` on it, and builds the site. Nothing is started or probed. The site title says it is demo data from test fixtures, not real servers.

**`live`** starts the real third-party servers listed in `fixtures/calibration/servers.toml` (the calibration set) with `npx` and `uvx`, grades them with `mcpgrader batch`, and builds the site. The job prepares `/tmp/example/fs` and a git repository at `/tmp/example/repo` with one commit, as the header of that file asks. A batch exit code of 2 (some probes failed) is accepted, and those servers show as failures in the table. Any other non-zero exit fails the run. The run can take a long time because servers are graded one at a time.

## Preview locally

```bash
cargo build -p mcpgrader
MCPGRADER=target/debug/mcpgrader scripts/leaderboard-demo.sh leaderboard-demo
python3 -m http.server -d leaderboard-demo/site
```

Without `MCPGRADER` the script builds and uses the debug binary itself. `BASE_URL`, `ISSUES_URL`, `SITE_URL`, `POLICY_URL` and `SITE_DATE` are passed on to `mcpgrader site` when set. The same thing by hand:

```bash
mcpgrader batch --regrade leaderboard-demo/batch
mcpgrader site leaderboard-demo/batch --out leaderboard-demo/site --title "mcpgrader leaderboard (demo)"
```

For live data, run `mcpgrader batch fixtures/calibration/servers.toml --out results` and then `mcpgrader site results --out site`.

## Publishing

1. In the repository settings, under Pages, set the source to "GitHub Actions".
2. Review the `github-pages` environment (created on the first deploy). Add required reviewers there: the workflow itself does not stop a `source=live` publish, so the environment's protection rules are the gate.
3. Run the workflow once with `source=live` and `publish=true`.

The live leaderboard names real servers and their grades. Publish it only after the maintainers of those servers have had a chance to see their results. Until then, `source=demo` with `publish=true` shows the site layout without naming anyone.

## The `site` command

`mcpgrader site` turns the output of `batch` into a static leaderboard of MCP servers and, experimentally, of command-line tools graded with `mcpgrader cli` (see [Kinds](#kinds)): a hero
with the grade distribution, a sortable and filterable table, a "Requires login"
section for unranked servers, one report card per graded server (category meters,
why not A, findings grouped by rule with tools and fix, grade history, a command
to reproduce) and a methodology page. With `--site-url`, each server also gets a social image
`og/<id>.png`. It is drawn by the same renderer as `--card`, in the dark theme, with the
`leaderboard` provenance label and the same embedded data, so `mcpgrader card verify` accepts it
(see [Report cards](report-cards.md)).

```bash
mcpgrader batch examples/servers.toml --out results
mcpgrader site results --out site
```

The site is plain files: `index.html`, `about.html`, `servers/<name>.html`,
`assets/site.css`, `assets/site.js`, `assets/fonts/geist-latin.woff2`,
`assets/favicon.svg`, a copy of the index in `data/index.json`, one `<slug>.html` for each `--page`, and `data/pages.json` (the slugs written, `about` included when `about.html` was). A rebuild into the same directory removes the `<slug>.html` files that the previous `data/pages.json` listed and that are no longer written, such as `about.html` once a `methodology` page replaces it; other files are left alone. A regular `about.html` in a directory that already has `data/index.json` is removed too when a `methodology` page replaces it, even if the old manifest did not list it (a symlink or a directory without a built site is left alone). It loads
nothing from other hosts, and every page works without JavaScript (the script adds
the theme toggle, copy buttons, sorting, search and filters). The CSS is compiled
ahead of time and embedded in the binary: `mcpgrader site` never runs Tailwind. Text
from servers is sanitized and HTML-escaped.

| Flag | Meaning |
|---|---|
| `--title <text>` | Site title |
| `--base-url <path>` | Serve from a sub-path, for example `/mcpgrader/`. Links are relative without it |
| `--issues-url <url>` | New-issue page of the repository that holds the issue forms, for example `https://github.com/<owner>/<repo>/issues/new`, with no query. Adds the issue links below. Left out without it |
| `--site-url <url>` | Absolute URL the site is served at. Adds canonical links and `og:image` (`<url>/og/<id>.png`). Left out without it |
| `--policy-url <url>` | Maintainer policy, linked from the footer and the methodology page. Without it the link goes to the `maintainers` page when there is one, else to the methodology page |
| `--page <slug>=<file>` | Add a page from a Markdown file, written to `<slug>.html` and linked from the footer of every page and from the "About this leaderboard" card of every server page. Repeatable; the order is kept. See below |
| `--notice <text>` | Plain-text banner (at most 300 characters, no control or invisible characters) shown under the header of every page, escaped |
| `--hide-distribution` | Leave the grade distribution card (servers per grade, medians) off the index page. The hero keeps one column. Off by default |
| `--date <YYYY-MM-DD>` | Date shown as generated. Defaults to today (UTC); the same inputs and date give identical files |

URLs must be `http` or `https` without credentials, quotes or whitespace; anything
else is a usage error (exit 3).

A `--page` file is trusted but still sanitized. The slug is lowercase words joined by hyphens
(at most 40 characters) and cannot be `index`, `about`, `servers`, `assets`, `og` or `data`. The
file must be UTF-8, at most 256 KiB, and start a `# ` heading, which becomes the page title. Raw
HTML is shown as text, images are dropped (the alt text stays), and a link is kept only when it
is `http(s)`, a `#anchor` or a relative path (not one starting with `/` or containing `\`): `javascript:`, `data:`, `mailto:` and other schemes
become plain text. Headings get ids for anchors, and tables and strikethrough work. A duplicate
or reserved slug, a bad slug, a missing, unreadable or oversize file, or a missing title is a
usage error (exit 3). The pages use the same layout and `.prose` column as `about.html`.

A page named `maintainers` is the target of every "Maintainer policy" link (footer and the "About this leaderboard" card) when no `--policy-url` is given, and is then not listed a second time under its own title. With a `--policy-url`, that URL wins and the `maintainers` page is listed like any other page.

A page named `methodology` replaces the built-in methodology page: `about.html` is not written, every built-in link to it (the header "Methodology" link, the footer, the server pages, the token bands link, the policy fallback) goes to `methodology.html`, with `#tokens` or `#policy` added only when the page has a heading with that id, and the footer and the "About this leaderboard" card list that page once, under its own title.

Each server page links to `<issues-url>?template=<form>&server=<id>`:
`regrade.yml` ("Request a re-grade"), `false-positive.yml` ("Dispute a finding") and
`maintainer.yml` ("I maintain this"). A requires-login card links to `snapshot.yml`
("Submit a snapshot"). The repository needs all four issue forms in
`.github/ISSUE_TEMPLATE/`.

### Data read

The input is the batch directory: the rows of `index.json`, `<id>/report.json` for
each graded row, and optionally `<id>/history.jsonl`. A plain `mcpgrader batch`
directory works; the optional fields make the site richer.

Row fields for a CLI (the same row layout, `kind` set to `cli`): `name`, `target` (`{"command": [...]}`, the `type` is ignored), `grade`, `score`, `scoreExact`, `findingCounts`, `tokens` (the root help tokens, `{o200k_base, cl100k_base, claude_est}`), the number of commands probed as `toolsCount` (`commandsCount` is read too) and `scores` (`conventions`, `quality`, `security`, `performance`). Without a row value the site falls back to the report, see [Kinds](#kinds).

Optional row fields: `displayName`, `vendor`, `category` (a slug of `a-z`, `0-9`
and `-`), `official` (bool), `lastChecked`, `lastChanged` (`YYYY-MM-DD`),
`detectedVersion`, `source` (`probe` or `anonymous`), `reproduce` (a shell command
shown on the page; without it the page shows `mcpgrader -- <target>`), `note`
(the reason for a skipped row; on a graded row it is shown as a muted line under the name in
the table and next to "Last checked" on the server page, cut at 200 characters, for example
"The latest check didn't complete. Showing the last good result from 9 Dec 2026."),
`error`, `errorKind` and `mode`. A row with `"mode": "requires-login"` and no grade
goes in the "Requires login" section. Other rows without a grade (failed or skipped)
are listed under "Not graded".

Category slugs get a fixed label (`ai-ml` is "AI & ML", `dev-tools` is "Dev tools",
`docs-knowledge` is "Docs & knowledge", `payments-commerce` is "Payments"); a slug that is not in the
map is shown with its hyphens as spaces and a capital first letter. The label is used in the chips,
the table, the breadcrumbs and the server page.

### Kinds

`kind` is `mcp` or `cli`. It is the row's `kind`, else the report's `kind`, else `mcp`, so a batch written before CLI support is all MCP. A CLI row reads, with the report as the fallback for each:

| Value | Row field | Report field |
|---|---|---|
| Name | `displayName` | `cli.name` |
| Version | `detectedVersion` | `cli.version` (null shows "no version") |
| Score, grade | `score`, `grade` | `score` |
| Unrounded score | `scoreExact` | `scoreExact` |
| Findings | `findingCounts` | `findings[].severity` (`error`, `warn`, `info`) |
| Root help tokens | `tokens.o200k_base` | `metrics.rootHelpTokens.o200k_base` (`claude_est` for the Claude estimate) |
| Commands probed | `toolsCount`, `commandsCount` | `metrics.commandsProbed` |
| Category scores | | `scores.conventions`, `quality`, `security`, `performance` |
| Help tree tokens | | `metrics.helpTreeTokens.o200k_base` |
| Commands | | `commands[]`: `path` (words, empty for the root), `tokens`, `confidence` (`high` or `low`) |
| Findings, caps, why not A | | `findings[]` (`tool` is the CLI's name for the root, else the path without it, shown as `<cli.name> <path>`), `caps`, `whyNotA` (absent for an A), `probeErrors`, `probeNotes` |
| Reproduce | `reproduce` | `target.command`, `version` (mcpgrader's own, used in `npx -y mcpgrader@<version> cli -- <command>`; left out when it is not a plain version). A command with more than 64 words or a word that is not a string gets no reproduce block |
| Rubric | | `rubric` (shown as the rubric in the stats card and the experimental tag) |
| Experimental | | `experimental` is always shown for a CLI. `source` and `snapshotVersion` in a report are ignored |

The index hero follows the kinds present: with CLI rows the heading reads "Report cards for MCP servers and CLIs" ("Report cards for CLIs" when there are only CLIs), the pill counts each kind ("7 MCP servers · 3 CLIs"), the description mentions command-line tools, and "Grade your own" shows one command for an MCP server and one for a CLI. A site with only MCP rows is unchanged. The methodology page gets a "CLI grading" section when a CLI row is present. A CLI page shows the CLI weights (Conventions 35%, Quality 30%, Security 15%, Performance 20%), a "Commands" panel (most help tokens first, 100 at most) and "Most expensive commands" from `commands[].tokens`. The page, the social card and the table mark CLI grading as experimental. The index page has a chip on every row and, only when both kinds are present, "All | MCP servers | CLIs" tabs (`?kind=cli`, script only: every row shows without JavaScript).

### Ranking

Ranks are computed within a kind: an MCP server and a CLI with the same score do not share a rank, are never explained against each other, and a server page says "3 of 12 CLIs" when both kinds are present. The "All" view lists rows by unrounded score, rows of different kinds that are level MCP first and then by name, and shows each row's rank within its kind (for example `3` over `CLI`); there is no combined rank. The stats card gives medians per kind. Rows of one kind are ranked in this order, and popularity is never used:

1. Higher unrounded score: `scoreExact`, the weighted mean of the category scores before it is rounded to `score`, to 4 decimals. For an MCP row, a missing or implausible value is computed from the report's `scores`, and then falls back to `score`. For a CLI row it falls back to `score` directly, because the MCP weights do not apply.
2. Fewer findings, compared by severity: fewer errors, then fewer warnings, then fewer info findings (`findingCounts`, taken from the report's `findings` when the row has none).
3. Lower `tools/list` token count (`tokens.o200k_base`); for a CLI, lower root help token count.

Rows that are level on all of these share a rank, shown as `=3`, and the next row skips the places
they take (standard competition ranking: 1, 2, =3, =3, 5). The name only orders the rows inside a
shared rank. A server page says which signal put it above or below a neighbour with the same score,
for example "Ranked above X on: fewer warnings (1 vs 2)", or "Shares rank 3 with X". `mcpgrader batch`
writes `scoreExact` (number) and `findingCounts` (`{"error", "warning", "info"}`) in each graded row
of `index.json`, and `report.json` has `scoreExact`; `data/index.json` adds both to rows that lack them, so
other tools can apply the same order.

`history.jsonl` has one JSON object per line:
`{"d":"2026-12-01","v":"1.0.0","g":"B","s":84,"t":"ab12cd34","m":"0.3.0","src":"probe","st":"ok"}`
(date, server version, grade, score, tool list hash, mcpgrader version, `probe` or
`regrade`, `ok` or `fail`). Every field but the date is optional. Lines that are not
valid are skipped, and only the last 365 lines are used.

A server page lists at most 100 rules; the rest are in that server's `report.json`.
When you rebuild into a directory that already holds a site, pages of servers that
are no longer in the batch are removed.

### Rebuilding the CSS

`crates/mcpgrader-report/site/input.css` is the Tailwind v4 configuration and
`site.css` is its compiled output, committed. Pages may only use the classes in
`site/classes.txt` and the component classes in `input.css` (a test checks the
generated HTML). After adding a class, run `scripts/build-site-css.sh` and commit
`site.css`; `scripts/build-site-css.sh --check` fails when it is out of date.
The script downloads the pinned Tailwind CLI (v4.3.5) into
`~/.cache/mcpgrader/` and verifies its sha256. `TAILWIND=/path/to/tailwindcss` uses
your own binary instead. The Geist font in `site/fonts/` is under the SIL OFL 1.1.

Host the `site` directory on any static host (GitHub Pages, Netlify, S3, or
`python3 -m http.server -d site`). Rebuild it after each `batch` run.
