# Leaderboard workflow

`.github/workflows/leaderboard.yml` builds the [leaderboard site](../README.md#leaderboard-site) and can publish it to GitHub Pages. It only runs when started by hand (Actions, "Leaderboard", "Run workflow"). It has no push or schedule trigger.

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
