# Changelog

## Unreleased

## 0.4.14

### Fixed
- Report cards: the version under the name no longer repeats the tool's name. A CLI whose `--version` prints `ag 1.4.12 (abc123)` showed `vag 1.4.12 (abc123)` and now shows `v1.4.12 (abc123)`. The card drops a leading name and `version` word and adds a `v` only to a number, so `ag dev (abc123)` shows `dev (abc123)` and a server that reports `v1.0` no longer shows `vv1.0`. Reports and the card's embedded data keep the raw version.
- `mcpgrader cli`: a command run through a package manager (`npx`, `uvx`, `bunx`, `pipx run`, `pnpm dlx`, `yarn dlx`) is warmed up with one `--help` run before grading, as MCP servers already are. A first run could spend longer than the 5 s run limit downloading the tool, so `--help` timed out and the grade was capped at F. The warm-up may take up to 60 s inside the overall limit, is not graded or timed, and the report adds a probe note that says so.

## 0.4.13

### Changed
- CLI003 accepts any versioning scheme, not only dotted numbers like `1.2.3`. A version form now counts when it exits 0 and its first line is short and holds a digit, so a build number (`build 4521`), a date (`20241215`), calver or a commit hash pass. Output that looks like help (a line starting with `usage`, or more than 20 lines) still does not count. `cli.version` in reports is filled for these tools too. The CLI rubric is now `cli-v2`.

## 0.4.12

### Added
- Bitbucket Pipe: `ghcr.io/mcpgrader/mcpgrader-pipe`, a Docker image (Node.js 22, Python 3, `uv`, mcpgrader) that grades an MCP server, or with `CLI` a command-line tool, in Bitbucket Pipelines. It writes the markdown, JSON and JUnit reports (the Tests tab), sends a Code Insights report with the findings as annotations, and can post and update a pull request comment with a repository access token. It is released with each CLI version, gated by the same approval as npm and crates. See [docs/bitbucket-pipe.md](docs/bitbucket-pipe.md).

## 0.4.11

### Changed
- README, as shown on npm and crates.io: it opens with why grading an MCP server matters (what an agent sees in `tools/list`, the token cost of every tool definition, descriptions as prompt input), leads with MCP servers with CLI grading as a short experimental mention, and moves "Share your report card" below "How grading works".

## 0.4.10

### Added
- `mcpgrader cli` and `mcpgrader cli snapshot`: `--keep-home` (or `MCPGRADER_KEEP_HOME`) runs the tool with your real `HOME` and XDG directories instead of a throwaway one, for a tool that needs its own config, plugins or login. The temp directory and working directory stay throwaway. The grade is not isolated, so the snapshot records `keepHome`, a probe note says so, and the terminal report's sandbox line reads "your real HOME (--keep-home)".
- `mcpgrader cli`: when no root help form works with a throwaway HOME, a probe note quotes what the tool printed and suggests `--keep-home`. It changes no score, finding or cap.

## 0.4.9

### Changed
- `mcpgrader cli` and `mcpgrader cli snapshot`: a command that ends with `--help`, `-h` or `help` (such as `mcpgrader cli -- tool sub --help`) is graded as the command without it, with a probe note that says so. The probe adds the help forms itself, so it used to run `tool sub --help --help`, `tool sub --help -h` and `tool sub --help help`, and could grade the tool wrongly. Version, unknown-flag, no-argument and subcommand runs use the shorter command too.

## 0.4.8

### Changed
- `site`: headings on Markdown pages added with `--page` (such as a `methodology` page) link to their own section, with the same `#` on hover as the built-in methodology page. A heading that already holds a link is left as it is. Screen readers no longer read the `#`.

## 0.4.7

### Changed
- `site`: each section heading on the methodology page (`about.html`) links to its own section (a `#` shows on hover), so a section can be shared by URL. Every page scrolls smoothly to in-page links, unless the visitor prefers reduced motion.

## 0.4.6

### Added
- Interactive view: `s` saves a report card PNG of the report on screen (a single server, `mcpgrader cli`, or the selected server of a `scan --grade` list) to `./mcpgrader-card-<name>-<YYYYMMDD-HHMMSS>.png` in the current directory (UTC, never overwriting: `-2`, `-3`, ... go before `.png`). It is the same self-graded card as `--card`, so `mcpgrader card verify` accepts it. The key line shows `Saved card: <path>` for a few seconds, or why the card could not be saved. See `docs/tui.md`.

### Changed
- `--card-theme` no longer needs `--card` when the interactive view opens: it sets the scheme of the cards `s` saves. Without `--card` and without the interactive view it is still a usage error.

## 0.4.5

### Added
- Report cards: `--card <path.png>` and `--card-theme dark|light` on `mcpgrader`, `mcpgrader cli` and `mcpgrader check --snapshot` write a shareable 1200x630 PNG (name, version, grade, score, category bars, finding counts, token cost, rubric, date, an "experimental" tag on CLI cards and a provenance label). The card never shows a URL, header, path, environment value or description. It carries its data in `iTXt` chunks, and `mcpgrader card verify <card.png>` draws that data again and compares every pixel. See `docs/report-cards.md`.
- `MCPGRADER_CARD_DATE=YYYY-MM-DD` pins the date on a card, so a card can be drawn again byte for byte. The README hero image is made from it by `scripts/readme-cards.sh` and checked in CI.

### GitHub Action
- New inputs `card`, `card-theme`, `card-artifact-name` and `attest`, and a `card` output: the Action writes a report card, uploads it as an artifact and, with `attest: true` (needs `id-token: write` and `attestations: write`), attests it with `actions/attest-build-provenance` and labels it CI-attested. See `docs/github-action.md`.

### Changed
- The leaderboard's social images (`og/<id>.png`) are drawn by the same renderer as `--card`. They now show the finding counts, the rubric version and the `leaderboard` provenance label instead of the vendor, the tool count and the site address.

## 0.4.4

### Fixes
- QUAL011 (rubric v3) counts only the fields the negotiated protocol defines. On 2024-11-05 a missing `title` and `annotations` is `info` and costs no Quality points, and on 2025-03-26 a missing `title` alone is too. The fix says to negotiate 2025-06-18 or later, which defines them. From 2025-06-18 nothing changes. Real servers on older protocol versions grade higher in `docs/calibration.md`.

### Changed
- The CLI rubric is now `cli-v1`, because CLI003 and CLI401 changed (see Fixed). Reports say `rubric: "cli-v1"`.
- `mcpgrader cli` names the commands it listed but did not run (#72). The JSON report has `skipped`, a list of `{ path, reason }`, and a probe note such as "Skipped 1 listed command (run): risky name and no `help` command to read it through". The live probe records the same note in the snapshot, and a regraded report does not repeat it. The Markdown, terminal and interactive reports show each skipped command with its reason.
- Agent skill: the supported CLI range is `>=0.2.0-alpha.7 <1.0.0`, with the report `schemaVersion` as the compatibility contract, and the skill can grade a command-line tool with `mcpgrader cli`. CI now fails when the CLI version in `Cargo.toml` is outside the skill's range (`scripts/check-skill-range.js`, `semver.js satisfies`). See `docs/agent-skill.md`.

### Fixed
- CLI401 no longer fires for a tool whose usage line or help offers JSON through a format flag with a value list, such as `[--format text|json]`, `--format=json`, `--output <json|yaml>`, `-o json` or `[possible values: text, json]` (#73).
- CLI003 no longer penalises a command graded through prefix arguments (`mcpgrader cli -- tool sub`) for not answering `--version` when the prefix's own help does not offer a version flag or command. The report adds a "Version not checked" note instead. `python3 -m pip` is still checked (#75).
- `site`: the built-in methodology page no longer hard-codes "rubric v2" and the v2 calibration counts. It names the MCP rubric of the build and points to `docs/calibration.md` for the distribution.

## 0.4.3

### Changed
- `mcpgrader site`: the index hero follows the kinds present. With CLI rows it reads "Report cards for MCP servers and CLIs" (or "Report cards for CLIs" when there are only CLIs), the tracked pill counts each kind ("7 MCP servers · 3 CLIs"), the description and tagline mention command-line tools, and "Grade your own" shows a copyable command for an MCP server and one for a CLI. A site with only MCP servers is unchanged.

## 0.4.2

### Added
- A progress spinner on stderr for `mcpgrader` (a command or URL target) and `mcpgrader cli`. It names the phase (`Starting server…`, `Connecting…`, `Listing tools (N)…`, `Listing prompts and resources…`, `Running raw probes…`, `Counting tokens…`, `Grading…`, `Waiting for browser login (up to Ns)…` for an `mcp-remote` command, and `Probing <tool> help (i/N commands)…`), shows the elapsed seconds after 2 seconds, and is cleared before the report or the interactive view. It shows only when stderr is a terminal, `CI` is unset, `TERM` is not `dumb`, `-v` is not given, no call fixtures are configured and the report goes to the terminal. `--no-progress` and `MCPGRADER_NO_PROGRESS` (anything but empty, `0`, `false`, `no` or `off`) turn it off. `ProbeOptions` and `CliProbeOptions` get an optional `progress` callback (default `None`) for library users. See `docs/usage.md`.

### CI
- `tag-release.yml` also runs every 15 minutes and on `workflow_dispatch`, so a release whose required checks finished after the last workflow completion is still tagged (0.4.1 needed a manual run).

## 0.4.1

### Added
- `mcpgrader cli snapshot [--out FILE] -- <command>` (experimental) probes a command-line tool like `mcpgrader cli` and writes the raw snapshot without grading it, and `mcpgrader cli --snapshot-out FILE` saves it while grading. `mcpgrader check --snapshot FILE` and `mcpgrader batch --regrade DIR` grade a snapshot with `"kind": "cli"` again, offline, in every format; the JSON report has `source: "snapshot"` and `snapshotVersion`. Regrading treats the snapshot as hostile input: parsed help, routes, skipped commands, the version text and the discovered count are rebuilt from the recorded output, every recorded run and command must be one the probe can make, and a file over 5 MiB, more than 200 commands, more than 4 runs of a command, a stream over 256 KiB or an unknown `snapshotVersion` is refused with exit 3. `batch --regrade` writes `report.json` and `report.md` for CLI snapshots and an `index.json` row with `kind: "cli"`, `scores`, `toolsCount` (commands probed) and `tokens` (root help); MCP rows now have `kind: "mcp"`. A run marked `cutByBudget`, the root help timing, the no-arguments run and the version forms must match what the probe can record; limits are checked on the JSON before it is built; and `batch --regrade` turns any unreadable or refused snapshot (including a symlinked one) into a failed row with `errorKind` `invalid_snapshot` without following symbolic links. The report has `snapshotVersion` (the file's layout version) and `snapshotMcpgraderVersion`. See `docs/cli-grading.md`.

### Changed
- `mcpgrader cli` captures at most 256 KiB of each of stdout and stderr per run (was 1 MiB). `commandsDiscovered` now counts the distinct commands listed in the help of the probed commands, including those beyond `--max-depth`.

### Leaderboard site
- `mcpgrader site` reads CLI reports (experimental). A row is an MCP server or a CLI by `kind` in the index row, else `kind` in its `report.json`, else MCP. Ranks, shared ranks and the tie-break explanation on a server page are computed within a kind (a CLI's last tie-break is its root help tokens), and a CLI row needs a valid `scoreExact` (else its `score` is used, never the MCP weights). The index page gets an "MCP" or "CLI" chip on every row, "All | MCP servers | CLIs" tabs when both kinds are present (`?kind=cli`), per-kind stats and a per-kind rank next to the kind in the "All" view. A CLI server page has the CLI category weights, a "Commands" panel, a reproduce command (`npx -y mcpgrader@<version> cli -- <command>`) and an "experimental" tag, and its social card says "commands".
- The footer and the "About this leaderboard" card link "Maintainer policy" to a `--page maintainers` page when there is one and no `--policy-url`, instead of to the methodology page, and list that page once.

### CI
- `tag-release.yml` tags a release once the required checks (`fmt + clippy + test (ubuntu-latest)` and `test`) pass on the commit, instead of waiting for the whole CI workflow to succeed, so a macOS job that never gets a runner can no longer hold back a release tag. `scripts/required-checks.sh` reads the check runs and is tested.

## 0.4.0

### CI
- The macOS Action self-tests (command mode and one release install) run nightly, on manual dispatch and on release tags, no longer on every pull request, so a pull request never waits for a macOS runner. A failure fails the nightly run. The required macOS build and test job is unchanged.

### Leaderboard site
- `mcpgrader site` shows a graded row's `note` (for example "The latest check didn't complete. Showing the last good result") under the server name in the table and next to "Last checked" on the server page, cut at 200 characters. The server page also marks "Last checked" with the table's warning icon when it is older than `--date`.

### Docs
- The README and `llms.txt` describe mcpgrader as report cards for MCP servers and CLIs, with `mcpgrader cli` examples (an installed CLI, a JSON report, a CLI you are developing, CI with `--fail-under`), a sample report and grades of a few public CLIs. `docs/usage.md` has more `cli` examples.

### Added
- `mcpgrader cli -- <command> [args...]` (experimental) grades a command-line tool A to F from parser-level invocations only: the help forms, a version form, one unknown flag and, for a tool with subcommands, no arguments. Subcommands are read through `help <name>` or `<name> --help`, and risky-sounding names are only read through a `help` command. Every run has stdin closed, a scrubbed environment, a throwaway HOME and working directory (toolchain-manager variables such as `RUSTUP_HOME` and `CARGO_HOME` are passed on, so rustup, pyenv, asdf, mise, nvm and volta shims still work), capped output, a timeout and its own process group. Rules `CLI001` to `CLI403` cover conventions, help quality, hidden instructions and control characters in help text, help size and speed, and hints for coding agents; the rubric is `cli-v0`. Output is terminal, JSON, Markdown or SARIF, with `--fail-under`, `--disable`, `--out` and `--report`. See `docs/cli-grading.md`.
- `mcpgrader cli` opens the interactive view under the same rules as an MCP grade (terminal on stdin and stdout, `CI` unset, `TERM` not `dumb`, no `-v`, terminal format without `--out`), with `--interactive`, `--no-interactive`, `--no-mouse` and `MCPGRADER_NO_MOUSE` as for the main command. The header shows the grade, the four score bars and the root help tokens; the tree lists the categories, under them the command paths with findings and their help tokens, and a `Commands (N probed)` node with every probed command and its token cost. Exit codes, `--fail-under` and `--report` files are unchanged. See `docs/tui.md`.

### Fixes
- `install.sh` and the GitHub Action find the latest CLI release among the newest 100 releases instead of 20, so a run of skill releases can no longer hide it ("no published releases found").

### GitHub Action
- New `cli` input (experimental) grades a command-line tool with `mcpgrader cli`, for example `cli: node ./dist/cli.js`. The value is split on whitespace and never run through a shell, and a relative path with a slash is made absolute first. Set exactly one of `command`, `url`, `snapshot` and `cli`. It does not take `headers`, `locked` or `lockfile`. Reports, the pull request comment, SARIF, `fail-under` and the outputs work as for a server.
- The release download uses `curl` with a connect timeout, a 5-minute cap and retries, and the binary cache gives up on a stalled download after 2 minutes, so a stuck network connection no longer hangs the job.

### CI
- The Action self-tests run on macOS only for the stdio case and one release install (they ran seven macOS jobs per push), because macOS runners are scarce on public repositories and queued jobs were cancelled. Each job has a 30-minute limit. In `ci.yml` the Node-only jobs (`npm launcher`, `skill`) run on Linux and Windows, not macOS.

### CI
- A `coverage` job measures Rust (`cargo-llvm-cov`) and Node test coverage, writes a table to the job summary and uploads it to Codecov, which only reports (`codecov.yml`).

## 0.3.3

### Added
- `site --hide-distribution` leaves the grade distribution card off the index page.
- Leaderboard ranking: by unrounded score, then fewer errors, warnings and info findings, then lower token count; servers level on all of these share a rank (`=3`, then 5), ordered by name. Server pages say which signal decided a tie. `report.json` has a new `scoreExact` field (`schemaVersion` is unchanged), and the rows of `batch`'s `index.json` and the site's `data/index.json` have `scoreExact` and `findingCounts` (`error`, `warning`, `info`).

### Fixed
- `site` with a `--page methodology=...` links the methodology page everywhere instead of `about.html`, no longer writes `about.html`, removes one the previous build wrote, and lists the page once in the footer. `data/pages.json` now lists `about` when `about.html` was written.
- `site` category labels come from a fixed map (`ai-ml` is "AI & ML", `dev-tools` is "Dev tools", and so on) instead of the slug.
- `site` and the social cards say "1 check", "1 error", "1 server", "1 token" and "1 more rule is not shown" instead of the plural.

### Interactive view
- Enter and Space now toggle the selected row: they open a closed row and close an open one, so there is a way to collapse after Enter. On a row without children they do nothing. Right and `l` still expand, and move to the first child of an open row. While typing a search, Space is a space and Enter keeps the search. The key line and the help say so, and the key line drops its less important hints on narrow terminals instead of cutting `q quit`.
- Mouse support in the single-server tree and the `scan` and `batch` list: a left click selects a row and toggles it (anywhere on the row, including the marker), and the wheel moves the selection by 3 rows. Clicks outside the rows do nothing. Mouse capture is switched on with the alternate screen and switched off by the same restore path on every exit (quit, error, panic, Ctrl-C).
- New global flag `--no-mouse`, and the environment variable `MCPGRADER_NO_MOUSE` (anything but empty, `0`, `false`, `no` or `off`), turn mouse capture off. Either one is enough. There is no config file key. With capture on, Shift-drag (Option-drag in macOS Terminal and iTerm2) still selects text, as the help and `docs/tui.md` say.

## 0.3.2

### Added
- `site --page <slug>=<file>` (repeatable) renders a Markdown file to `<slug>.html` in the site layout, with raw HTML shown as text and only `http(s)`, relative and `#anchor` links kept, and links it from every footer and server page. `site --notice <text>` shows a plain-text banner on every page.
- `site` leaves out the requires-login and not-graded sections when they have no rows.

## 0.3.1

### Changed
- `site` has a new design: hero with grade distribution, a sortable and filterable table, a requires-login section, an `about.html` methodology page, and report cards with category meters, why not A, findings grouped by rule, grade history with a sparkline and a reproduce command. The CSS (Tailwind, compiled ahead of time), the script and the Geist font are embedded and written to `assets/`; `assets/style.css` is now `assets/site.css`. Rows are ranked by score.

### GitHub Action
- `docs/github-action.md` has copy-paste workflows (Node, Python with uv, a remote server with headers from secrets, SARIF, a lockfile check, a monorepo matrix) and sections on the `permissions:` each feature needs, fork pull requests (and why not to check out pull request code under `pull_request_target`), pinning (`@v0`, a release tag, a commit SHA) and troubleshooting. It links the [example repository](https://github.com/mcpgrader/action-example).
- New input `sarif-upload` (default `true`): `false` writes the SARIF file with `sarif: true` but does not upload it, so `security-events: write` is not needed.
- The action uses Node 24 versions of `actions/cache` (v6) and `github/codeql-action/upload-sarif` (v4), so runs of the action no longer print the "Node.js 20 is deprecated" warning. Self-hosted runners need Actions Runner 2.327.1 or later.
- The action reads `headers` in its input check, so `headers` with a `command` or `snapshot` target is now rejected as documented (the check always read an empty value before).

### CI
- Every GitHub Action in the workflows is on a major that runs on Node 24 (`actions/checkout` v7, `actions/setup-node` v7, `actions/upload-artifact` v7, `actions/upload-pages-artifact` v5, `actions/deploy-pages` v5, `astral-sh/setup-uv` v10.4.2). `setup-node` has `package-manager-cache: false` and `setup-uv` has `enable-cache: false`, so no step starts a dependency cache by itself. `scripts/check-action-runtimes.sh` runs in the Ubuntu `check` job and fails on an action below its Node 24 major or one missing from its table.
- `action-test.yml` tests the action on Linux, macOS and Windows: snapshot, `fail-under` pass and fail, `command:` against the stdio fixture server, `locked:` (SEC008 for an added tool), and installing `latest`, `v0.3.0` and `0.3.0` releases with `version:`. On Linux and macOS it also tests `url:` against the HTTP fixture server with a masked header secret that must not appear in the report files. The SARIF case writes the file with `sarif-upload: false` and never uploads it. The single updated pull request comment runs on Linux for same-repository pull requests that Dependabot did not open. The workflow has `contents: read` at the top, and only the comment job gets `pull-requests: write`.
- `fixtures/tools/good.json`, `fixtures/tools/good_plus_tool.json` and `fixtures/locks/good.lock` are the inputs of the lockfile case.

### Docs
- `llms.txt` at the repository root follows the [llms.txt](https://llmstxt.org) convention, and the README links it.

### Added
- `site --site-url` (canonical links and `og:image` URLs) and `site --policy-url`. With `--issues-url`, server pages link to the `regrade.yml`, `false-positive.yml` and `maintainer.yml` issue forms, and requires-login cards to `snapshot.yml`.
- `site` reads optional row fields (`displayName`, `vendor`, `category`, `official`, `lastChecked`, `lastChanged`, `detectedVersion`, `source`, `reproduce`, `errorKind`, `mode`) and `<id>/history.jsonl`.
- `scripts/build-site-css.sh` rebuilds `site.css` with a pinned Tailwind CLI (`--check` verifies it).
- `site` writes a 1200x630 social card per graded server to `og/<id>.png`, rendered with resvg and an embedded Geist subset, and removes cards of servers that left the batch.

### Agent skill
- `npx @mcpgrader/skill` installs the skill for every supported coding agent, not just Claude Code: it detects them, shows a plan, asks, and writes to `~/.agents/skills`, `~/.claude/skills` or `~/.cline/skills` (`--agent`, `--all`, `--project`, `--list`, `--uninstall`, `--yes`). See `docs/agent-skill.md`.

### CI
- The npm smoke tests (`scripts/skill-smoke.sh` and `scripts/npm-smoke.sh`) run on every PR as well as before publishing: the `skill` job packs and smoke tests the skill installer, and a new `npm packages` job stages, packs and smoke tests the CLI packages from a local build. The skill smoke test covers the multi-agent installer (no agent detected, `--agent`, `--all`, a re-run and `--uninstall`).
- After a stable release publishes to npm, the `npm` jobs of `release.yml` and `release-skill.yml` move the `next` dist-tag to the new version when it is missing or lower, so `next` is the newest version including pre-releases. A failure is only a warning. Each npm trusted publisher needs "Allow npm dist-tag" ticked, and the pinned npm is now 11.21.0. See `docs/releasing.md`.

## 0.3.0

### Added
- Every HTTP request (the MCP session, the raw probes and the `OPTIONS` baseline) sends `User-Agent: mcpgrader/<version> (+https://github.com/mcpgrader/mcpgrader)`. `--user-agent <TEXT>` (a global flag), `user_agent` in `[server]` and `user_agent` in a `batch` server entry replace it. A `User-Agent` set with `--header` wins over all of them. Not used for commands: `--user-agent` with a command target is a usage error. `check` and `site` reject it too.

### Logo
- The mcpgrader logo (mark and lockup in light, dark and mono, PNG exports, favicons and a social preview image) is in `assets/logo/`, and the README header uses it.
- The `site` command writes `assets/favicon.svg` and links it from every page. It is a local file, so the site still loads nothing from other hosts.

### Fixes
- A 401 says "the server rejected the credentials that were sent" only when an auth-like header was sent (`Authorization`, `Proxy-Authorization`, `Cookie`, or a name containing `token`, `key`, `auth`, `secret`, `session`, `bearer`, `credential`, `jwt`, `signature` or `password`). With only other headers, such as a `User-Agent`, it says "needs authentication".
- A snapshot file over 64 MiB is refused with a usage error (exit 3) before it is read into memory (`check --snapshot`, `lock --snapshot` and `batch --regrade`).
- A command with an `mcp-remote` argument waits for the server to start for as long as `--timeout` (default 120s) instead of 15s, so a first-time browser login can finish. Other commands keep 15s.
- A command with an `mcp-remote` argument gets no raw probe session (a probe note says so), so `scan --grade` and `batch` no longer start a second login session. `--no-raw` is not needed for it.
- A stdio command that does not answer in time now says it may be waiting for a browser login, and how to log in once with `npx -y mcp-remote <url>`.
- `install.sh` prints the "Downloading" line once and downloads quietly, with a progress bar only when stderr is a terminal.

### Docs
- New guide `docs/oauth-servers.md`: grading servers behind OAuth/SSO through `mcp-remote`.
- The README is now a short overview. The rest moved to `docs/`: installation, usage, grading, a generated list of every rule (`docs/checks.md`), the GitHub Action, the agent skill and the leaderboard `site` command. `scripts/check-links.sh` checks the links and anchors in CI.

## 0.2.0-alpha.8

### Docs
- README quick start and contents at the top, `CONTRIBUTING.md`, `SECURITY.md`, issue forms for bugs and feature requests, and a pull request template.

### Fixes
- `--out` and `--report` create missing parent directories instead of failing with "No such file or directory" (exit 4) after the probe.

### Homebrew tap
- Stable releases update `Formula/mcpgrader.rb` in `mcpgrader/homebrew-tap` (`brew install mcpgrader/tap/mcpgrader`), using a `HOMEBREW_TAP_TOKEN` secret in the `release` environment.

### Agent skill
- New `mcpgrader` agent skill (`skills/mcpgrader/SKILL.md`): an agent grades your MCP server with the CLI, fixes the findings in your source with small edits, and re-runs to your target grade. It checks the CLI version and report schema first, never calls tools, never renames tools without asking, and treats server text as untrusted data. Own release stream: tags `skill-vX.Y.Z`, version in `skills/mcpgrader/package.json`, notes in `skills/mcpgrader/CHANGELOG.md`.
- Install it as a Claude Code plugin (`/plugin marketplace add mcpgrader/mcpgrader`, `/plugin install mcpgrader@mcpgrader`, with a `/mcpgrader [grade]` command), with `npx @mcpgrader/skill`, from a zip for the Claude app, or by copying the file. README: "Fix your server with an agent".
- `scripts/sync-skill.sh` copies the skill into the plugin and stamps the plugin version. CI fails when they drift.
- `fixtures/agent-demo/`: a deliberately sloppy working MCP server (graded D) for trying the skill.
- `install.sh` and the Action's `latest` ignore `skill-v*` releases.

### Leaderboard workflow
- New manual workflow `leaderboard.yml` builds the leaderboard site from `demo` (the hand-written fixture snapshots, offline, via `scripts/leaderboard-demo.sh`) or `live` (the calibration servers) and uploads it as an artifact. With `publish` on it also deploys to GitHub Pages. See `docs/leaderboard.md`.

### Interactive view
- In a terminal, a single-server report (`mcpgrader -- cmd`, a URL, `check --snapshot`) opens as a collapsible view built with `ratatui` and `crossterm`: a header with the server, grade, score bars, caps, "Why not A" and migration readiness, and a tree of categories, rules (`id × N tools (-points)`) and findings with their fix. Everything starts collapsed. Keys: arrows or `hjkl`, Enter, `e`/`c` to expand or collapse all, `f` to filter to errors and warnings, `/` to search, `?` for help, `q` or Esc to quit.
- `scan --grade` and `batch` show a live list that fills in as servers finish, with a `3/12 graded` counter. Enter opens a graded server's tree or a failed server's error detail (cleaned, about 1,000 characters), and `f` filters to failures. `q` and Ctrl-C stop the grading like Ctrl-C does elsewhere: process groups are killed and the exit code is 130. `mcpgrader-probe` gains `request_shutdown()` for this, since raw mode turns Ctrl-C into a key press.
- It opens by itself only when stdout and stdin are terminals, `CI` is unset, `TERM` is not `dumb`, `-v` is not given, and the output is the terminal format without `--out`. New global flags `--interactive` (forces it on, exit 3 without a terminal) and `--no-interactive`. Report files, exit codes and the printed summary after the view closes are unchanged.
- The terminal is restored on quit, error, panic and Ctrl-C. Server text in the view goes through `clean` and is length-capped.
- `docs/tui.md` has text renderings of the view, kept current by a test.

### `scan` usability
- A project file that is the same file as a user-level one (running `scan` from `~`) is listed once, as the user-level entry. Paths are canonicalised first.
- Sources show as `~/...` or `<project folder>/<file>`, never the absolute home path or user name, in the table, the JSON list, progress lines, notes and `index.json`. Absolute paths in a command are shortened too. Per-project servers from `~/.claude.json` have level `local` and name `<server> (<folder>)`. Wide cells end in `…` and the table stays within about 120 columns. The JSON list has a new `scope` field.
- Entries with the same transport and target (command, args and env, or URL and headers) are graded once. The summary and `index.json` show one row per target and list every place it is configured (`medusa: claude-code (local kensingtongifts), cursor`, and `sources` in the index). A duplicate is not a second failure.
- Output directory and index names are the server name when unique, otherwise `<name>-<source>` (`memory-cursor`), never a home path segment.
- Progress lines read `grading <name>: <places> (<target>)`.
- README: new section "Servers that need a login" (bearer tokens with `${VAR}`, OAuth-only servers, `${input:...}` placeholders).

### npm distribution and automated releases
- `npx mcpgrader` and `npm i -g mcpgrader`: a small launcher plus one prebuilt binary package per platform (`@mcpgrader/darwin-arm64`, `darwin-x64`, `linux-x64`, `linux-arm64`, `win32-x64`), no install script and no download. The Linux packages are glibc only.
- Releases are automated: `scripts/bump.sh` opens the release PR, `tag-release.yml` tags the merged version once CI passes, and `release.yml` publishes the npm packages (with provenance) and the crates through trusted publishing, after one approval of the `release` environment. See `docs/releasing.md`.

### Rubric v2
- Grades spread out: the rubric is tuned against real servers (`fixtures/calibration`, `docs/calibration.md`), and `docs/rubric.md` documents every weight, band, cap and how to propose a change. A calibration test asserts the anchors (`server-everything` A or B, `mcp-atlassian` C or D, `good.json` A, `malicious.json` F) and that at most 25% grade A and at least 30% grade C, D or F.
- Quality is share-based: each rule costs `1.45 × weight × sqrt(share of tools affected)`, a finding about no tool costs half its weight, and Quality is 100 minus the sum. A finding's `deduction` is now its rule's penalty (on the first finding of the rule, 0 on the rest), so the numbers add up to `100 - Quality`.
- New rule QUAL015, thin REST-proxy tool (warn, weight 24), for tools such as `jira_get(path, queryParams)`.
- New rule SPEC006 (warn): a `resources/list`, `resources/templates/list` or `prompts/list` that failed although the capability is advertised. It no longer gives the grade an F; only a failed `tools/list` does. The planned SPEC006 to SPEC008 in the design doc are now SPEC007 to SPEC009.
- Security: error -40 (uncapped), warn -15 (at most -30 per rule), info -3 (at most -6 per rule). Spec: error -20, warn -6, info -1.
- Performance starts from a band on the `tools/list` token count, with −16 or −8 for a heavy average tool and −10 or −25 per PERF001 to PERF003 finding. The +5 small-list bonus is gone. PERF004 is now info above 1,500 tokens, warn above 5,000 and error above 20,000, and describes the band without a second deduction.
- Overall = 0.30 Security + 0.30 Quality + 0.25 Performance + 0.15 Spec.
- Caps: one error caps at B, two at C, a security error at D, SEC001 at F, a tool list over 20,000 tokens at C, a failed `tools/list` gives F. Every cap is listed as a sentence. An F that rests only on warn or info findings of heuristic rules (SEC004 to SEC007, QUAL003, QUAL007, QUAL010, QUAL012, QUAL013, QUAL015) is floored at D.
- Reports carry `whyNotA` (up to three reasons) below A, shown under the score bars, in markdown and in JSON. Terminal and markdown say that migration readiness is tracked separately and does not affect the grade.
- `scripts/calibration-table.sh` prints the before and after table for `docs/calibration.md`.
- SARIF results no longer carry `pointsLost` (the `deduction` property has the same number).
- JSON `schemaVersion` is now `"2"`. `deduction` is a rule total (the whole penalty of a rule on its first finding, 0 on the others) and `whyNotA` is new. Readers of `schemaVersion` 1 reports should not sum `deduction` per tool.
- `whyNotA` always includes the cap that set the grade, and the overall score is rounded in integers (a tie rounds up). The terminal shows "Top findings" as one line per rule with its total (`(-29 across 22 tools)`), a "Caps" label with the binding cap first and the others as "also capped at ...", and Performance findings apart from Tokens in the why lines.
- Docs: a PERF004 override or `--disable PERF004` does not change the Performance token band or the cap at C over 20,000 tokens, a QUAL rule overridden to `error` counts toward the error caps, and the floor at D is a deliberate hard cliff at 60. The README config example no longer suggests a PERF004 override.
- `RUBRIC_VERSION` is now v2 and `PERF_RULES_VERSION` v5. `SECURITY_RULES_VERSION` and `MIGRATION_RULES_VERSION` are unchanged: their patterns did not change, only what a finding costs.
- Version 0.2.0-alpha.7.

### Fewer false positives
- QUAL007 only considers string, integer and number params with no `enum`, `const`, `oneOf` or `anyOf`, and fires only when the description states a closed set ("one of: a, b", "options: x | y", "possible, allowed or valid values", "either X or Y", "must be 'X' or 'Y'", two or more quoted values joined by "or" or "|"). Descriptions that only give examples ("e.g.", "for example", "such as", "like", "example:") or a single quoted value no longer fire. It fired about 60 times on `mcp-atlassian`.
- QUAL010 no longer flags pairs that differ only in one verb from a fixed set (`jira_get` / `jira_put`) or in singular/plural (`get_issue` / `get_issues`). Real typos still fire.
- QUAL013 only checks read-style tools and gives one finding per server listing the first 10 tools. Each listed tool still costs 3 points, applied as a server-level deduction. The fix text is neutral.
- PERF001 starts package-manager commands (`npx`, `uvx`, `pipx run`, `bunx`, `pnpm dlx`, `yarn dlx`, `docker run`) once before measuring, so download time is not counted (`timings.startupWarm`). If the warm-up fails, or with the new `--no-warmup`, the message says "includes package-manager time". Other commands are never started twice for this.
- PERF002 takes the median of 5 `tools/list` runs for HTTP targets and subtracts a baseline round trip (median of 5 `OPTIONS` requests), floored at 0. The snapshot records `listMs` (median), `listBaselineMs` and `listSamples`. A constant network delay no longer changes the grade.
- `RUBRIC_VERSION` is now v1.1 and `PERF_RULES_VERSION` v4. Weights and caps are unchanged.
- The test fixture server gains `--response-delay-ms`.
- Version 0.2.0-alpha.6.

### Readable errors and compact output
- Server text is cleaned, put on one line and cut to about 200 characters (`excerpt` in `mcpgrader-core`) wherever it enters an error, note, probe error, finding message, `index.json`, `error.txt`, markdown, SARIF, JUnit or the terminal. A server that answered with a 130 KB HTML page no longer prints it.
- Probe failures are classified and described in plain English: login needed, connection refused, DNS failure, TLS failure, HTTP 404, HTTP 405, timeout, process exit (with the last stderr line) and a command that cannot start. Typed errors (reqwest, rmcp, `io::ErrorKind`) are matched first; substrings only where the type is erased. The raw cause, cleaned and cut to about 1,000 characters, shows with `-v`. `index.json` rows gain `errorKind`.
- `--out` and `--report` print one stderr line per file, such as `wrote report.md · grade A (99)`.
- `scan --grade` and `batch` print one line per server and a totals line instead of a table; error detail shows only with `-v`. The icon falls back to ASCII when the locale is not UTF-8.
- The single-server terminal report is summary first: top 5 findings, a per-rule count table and the worst 10 tools. `-v` lists every finding grouped by rule, with each fix once. Servers with 15 findings or fewer still list everything, grouped.
- Version 0.2.0-alpha.5.

### Packaging
- The binary package is now named `mcpgrader` (was `mcpgrader-cli`) and all crates carry crates.io metadata, so `cargo install mcpgrader` works once published. The directory `crates/mcpgrader-cli` is now `crates/mcpgrader`.

### Fixes
- Fix: the curl install path picked the oldest release instead of the newest.

### Header and logging rules
- MIG012 (error for a 2026-07-28 server, HTTP only): the raw probe sends a `tools/list` with an `Mcp-Method` header that names another method, and one without the header. The rule fires for each one the server accepts, since the Streamable HTTP page requires HTTP 400 with `-32020` (HeaderMismatch) for a missing or mismatched header. Skipped for stdio and for older servers.
- MIG013 (warn): `x-mcp-header` annotations that break the tools page: empty or non-token value, control characters, a name that repeats case-insensitively, a type other than integer, string or boolean, an annotation on the `inputSchema` root, a property with no `type`, or a location that is not reached through `properties` keys alone. Value, type and uniqueness (across the whole tool) are checked on every property reached through `properties` keys, at any depth. HTTP clients (rmcp) drop a tool with an invalid annotation, so it mostly fires over stdio and on saved snapshots.
- MIG014 (warn): the server sent `notifications/message` while handling raw requests that had no `io.modelcontextprotocol/logLevel` in `_meta`. On stdio, notifications that arrive before the first reply (startup logs) are ignored, and the finding names the request that was in flight. `notifications/message` inside a plain JSON array response over HTTP counts too. The snapshot gains `raw.notificationsMessage` (the in-flight method names), `raw.methodHeaderMismatch` and `raw.methodHeaderMissing`. Modern servers only.
- SEC011 (info): a parameter with `x-mcp-header` whose name or description has a strong word (password, passwd, secret, credential, bearer, apikey, or a pair such as api + key), or whose name has the whole word token or auth. A bare `key` and the word token in a description do not count.
- `MIGRATION_RULES_VERSION` is now v4 and `SECURITY_RULES_VERSION` v6.
- The test fixture server gains `--accept-mismatched-method-header`, `--emit-log-notifications`, `--startup-log` and `--startup-delay-ms`, and a modern HTTP fixture now rejects a missing or mismatched `Mcp-Method`.
- Version 0.2.0-alpha.4.

### Call fixtures
- Opt-in tool calls to measure latency and check results. Fixtures are `[[probe.fixture]]` entries (`tool`, `args`, optional `calls`, default 20, max 50) in a config file. Only an explicit `--config` may carry them, and they run only against that config's `[server]`: a target on the command line together with fixtures is a usage error, and so is an implicit `./mcpgrader.toml` whose fixtures would run. `check` ignores fixtures. No flag adds a fixture.
- A fixture is called only when the tool is listed once, has an `inputSchema` that compiles and accepts the args, and passes two gates. Destructive gate: read-only, or `destructiveHint: false`, or `--allow-destructive` (a tool annotated both read-only and destructive also needs it). Side-effect gate: read-only, or idempotent with `destructiveHint: false`, or `--allow-side-effects`. Skipped fixtures print a reason naming every missing flag. Annotations are claims by the server: they protect against honest, unannotated tools, and listing a fixture is your authorization.
- One stderr line announces each fixture without the argument values, e.g. `calling search 21 times (1 warm-up)`. The warm-up call is not measured. Args and text content are never stored; the snapshot gets `calls` with durations, the `isError` and JSON-RPC error counts and error codes. `structuredContent` is used for SPEC004 in memory only and is never serialized, so `check --snapshot` cannot re-run SPEC004.
- A call that times out is cancelled with `notifications/cancelled` and ends its fixture; reaching the overall timeout ends the phase. Calls cut short, and calls that got a JSON-RPC error, are not latency samples.
- New rules: PERF003 (warn, p95 call duration over 1000 ms, at least 10 samples), SPEC004 (error, `structuredContent` does not match `outputSchema`; the message gives the keyword and schema path, never response data) and PERF006 (info, every call failed, counts only). `PERF_RULES_VERSION` is now v3.
- The test fixture server answers `tools/call` only with `--callable` (plus `--call-delay-ms`, `--call-hang` and `--bad-output`).
- Version 0.2.0-alpha.3.

### Leaderboard site
- `mcpgrader site <batch-dir> --out <dir>` builds a static, self-contained leaderboard from the results of `mcpgrader batch`: a ranked table, a page per server with all findings and fixes, and a methodology section. Server text is sanitized and HTML-escaped, there is no external asset, and the output is deterministic for a fixed `--date`. Options: `--title`, `--base-url`, `--issues-url`, `--date`.
- Version 0.2.0-alpha.2.

### Scan
- `mcpgrader scan` lists the MCP servers installed in Claude Desktop, Claude Code, Cursor and Windsurf, plus the project files `.mcp.json`, `.cursor/mcp.json` and `.vscode/mcp.json`, as a table or `--format json`. Env and header values are never shown.
- `mcpgrader scan --grade` grades them with the batch machinery (`--jobs`, `--out`, the same summary and Ctrl-C handling). Project-level servers only start with `--project`.
- Servers with `${...}` placeholders and legacy SSE servers are skipped with a note, and do not count as failures.
- `--source <path>` scans only the given files. It is treated as your own config, so do not pass it a file from a repository you have not read.
- Command arguments that look like secrets are redacted wherever a stdio command is recorded or shown (`redact_args`): snapshots, reports, listings and announce lines, for `scan`, `batch` and plain runs.
- The user-level VS Code `mcp.json` is read. `enabled: false`, `disabledMcpServers`, `envFile` and unknown transport types are handled, and config files must be regular files of at most 16 MiB.
- Version 0.2.0-alpha.1.

## 0.1.0

First release.

### Probe
- Probes a server over stdio or Streamable HTTP and records a snapshot of what it advertises (tools, resources, prompts, capabilities). It never calls a tool.
- A short raw JSON-RPC session (`server/discover`, `tools/list`, `resources/read` of a missing URI) feeds the migration checks. `--no-raw` turns it off.
- Child servers run in their own process group, and every exit path kills the group.
- `mcpgrader snapshot` saves a snapshot, and `mcpgrader check --snapshot` grades one offline.

### Checks
- SPEC rules for tool names, input schemas and JSON Schema validity.
- QUAL rules for descriptions, parameters, naming and annotations.
- SEC rules for hidden instructions, suspicious Unicode, control characters, tool shadowing, exfiltration hints, command-like parameters, destructive tools without hints, plain HTTP, and changed tools.
- PERF rules for response time and the token cost of `tools/list`.
- MIG rules for readiness for MCP 2026-07-28.

### Grading
- Weighted score (Spec 30%, Quality 30%, Security 25%, Performance 15%) mapped to a letter grade A to F.
- Any security error caps the grade at C. A failed `tools/list` caps it at F.
- `--fail-under <A|B|C|D|F>` exits with code 1 when the grade is below the letter.

### Outputs
- Terminal report with score bars, caps, findings by severity and a per-tool table. `--color auto|always|never` controls colour.
- `json`, `markdown`, `sarif` (2.1.0) and `junit` formats, `--out`, and `--report FORMAT=PATH` for extra files from the same run.
- Token counts (`o200k_base`, `cl100k_base`) in the Performance line and the JSON report.

### Lockfile
- `mcpgrader lock` pins a hash of every tool. `--locked` reports added, removed or changed tools as SEC008 errors. SEC009 warns when `tools/list` changes between two calls in one run.

### HTTP
- Grades remote Streamable HTTP servers with `--header` (with `${VAR}` expansion). Header values and URL queries are never printed, and credentials in the URL are rejected.
- Redirects are followed only within the same origin.

### Migration
- Reports `Migration readiness for 2026-07-28: n/m`. For a server that claims 2026-07-28 the MIG findings count towards the Spec score. For an older server they are informational.

### Config
- `mcpgrader.toml` holds the server, grading options, severity overrides, lockfile and output settings. Command line flags override it. Overrides stay visible in every output format.

### Batch
- `mcpgrader batch servers.toml --out results/` grades many servers and writes a snapshot, JSON and markdown report per server plus an `index.json`. `--jobs` runs several at once and `--regrade` grades saved snapshots again offline.

### Action
- A composite GitHub Action that grades a server on pull requests, posts or updates one comment, writes the job summary and can upload SARIF to code scanning.

### Release
- Binaries for macOS (arm64, x86_64) and Linux (arm64, x86_64), an install script, and a generated Homebrew formula attached to each release.
