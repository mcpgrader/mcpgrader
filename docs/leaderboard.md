# Leaderboard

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

Without `MCPGRADER` the script builds and uses the debug binary itself. `BASE_URL`, `ISSUES_URL` and `SITE_DATE` are passed on to `mcpgrader site` when set. The same thing by hand:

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

`mcpgrader site` turns the output of `batch` into a static leaderboard: a
ranked table, one page per server with every finding and its fix, and a short
methodology section.

```bash
mcpgrader batch examples/servers.toml --out results
mcpgrader site results --out site
```

The site is plain files: `index.html`, `servers/<name>.html`, `assets/style.css`,
`assets/favicon.svg` and a copy of the index in `data/index.json`. It needs no JavaScript (a small
inline script only sorts the table when you click a header), and it loads
nothing from other hosts. Text from servers is sanitized and HTML-escaped.

| Flag | Meaning |
|---|---|
| `--title <text>` | Site title |
| `--base-url <path>` | Serve from a sub-path, for example `/mcpgrader/`. Links are relative without it |
| `--issues-url <url>` | Adds a "Disagree with a finding?" link. Point it at `https://github.com/<owner>/<repo>/issues/new`, with no query. Left out without it |
| `--date <YYYY-MM-DD>` | Date shown as generated. Defaults to today (UTC); the same inputs and date give identical files |

The issues link opens the `false-positive.yml` issue form, so the repository
needs `.github/ISSUE_TEMPLATE/false-positive.yml`. The form applies the
`false-positive` label itself.

A server page lists at most 200 findings per severity; the rest are in that
server's `report.json`. When you rebuild into a directory that already holds a
site, pages of servers that are no longer in the batch are removed.

Host the `site` directory on any static host (GitHub Pages, Netlify, S3, or
`python3 -m http.server -d site`). Rebuild it after each `batch` run.
