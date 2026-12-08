# mcpgrader

A report card for MCP servers. One offline binary that grades your
[Model Context Protocol](https://modelcontextprotocol.io) server A to F on spec
conformance, tool quality, security and token cost, in your terminal and in CI.

[![CI](https://github.com/mcpgrader/mcpgrader/actions/workflows/ci.yml/badge.svg)](https://github.com/mcpgrader/mcpgrader/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![npm (next)](https://img.shields.io/npm/v/mcpgrader/next?label=npm%20next)](https://www.npmjs.com/package/mcpgrader)

![mcpgrader grading an MCP server in the terminal](https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/docs/demo.svg)

## Why

- **Offline, single binary.** No account, no service, no network during grading. Checks are pure functions of what the server advertises, and mcpgrader never calls a tool unless you list fixtures in a config file ([see below](#measuring-call-latency-opt-in)).
- **An A to F report card.** Spec conformance, tool quality, security and token cost roll up into one letter, with the findings and fixes behind it.
- **CI native.** Exit codes, `--fail-under`, markdown, SARIF and JUnit output, a lockfile for changed tools, and a GitHub Action that comments on pull requests.

## Quick start

Pick one way to get the binary (all of them are described under [Install](#install)):

```bash
# npm (no install script, prebuilt binary). Use @next until the first stable release
npx mcpgrader@next --help
npm i -g mcpgrader@next

# macOS and Linux install script
curl -fsSL https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/install.sh | sh

# Homebrew: stable releases only, so not available before the first stable release
brew install mcpgrader/tap/mcpgrader

# Rust (add --version <x.y.z-alpha.n> for a pre-release; see crates.io for published versions)
cargo install mcpgrader --locked
```

Or download a binary from [Releases](https://github.com/mcpgrader/mcpgrader/releases).

Then grade a server:

```bash
# A local stdio server
mcpgrader -- npx -y @modelcontextprotocol/server-everything

# A remote Streamable HTTP server
# (single quotes: mcpgrader reads MCP_TOKEN itself and never prints it)
mcpgrader --header 'Authorization: Bearer ${MCP_TOKEN}' https://example.com/mcp

# In CI: exit with code 1 when the grade is below B
mcpgrader --fail-under B -- node build/index.js
```

mcpgrader starts the command you give it, reads what the server advertises and grades it. It does not call tools unless you configure fixtures. Every finding comes with a fix. Exit codes are listed under [Exit codes](#exit-codes).

**Contents:**
[Fix your server with an agent](#fix-your-server-with-an-agent) ·
[Install](#install) ·
[What it checks](#what-it-checks) ·
[How grading works](#how-grading-works) ·
[Usage](#usage) ·
[Interactive view](#interactive-view) ·
[Leaderboard site](#leaderboard-site) ·
[GitHub Action](#github-action) ·
[How it compares](#how-it-compares) ·
[Contributing](#contributing) ·
[License](#license)

What it checks, in short: spec conformance, tool quality, security heuristics, performance and token cost, and readiness for MCP 2026-07-28. The rules are listed under [What it checks](#what-it-checks), the weights and caps in [docs/rubric.md](docs/rubric.md), and the design in [docs/design.md](docs/design.md).

## Fix your server with an agent

mcpgrader ships an agent skill. Ask your coding agent to grade your MCP server and it runs the CLI, reads the JSON report, fixes the findings in your server's source with small edits, and re-runs until your target grade (A by default). It reports the before and after grade, what it changed, and what it left alone and why.

Example prompt:

> Grade my MCP server with mcpgrader and fix the findings. Target grade B. The server starts with `node build/index.js`.

### Which install should I use?

| Route | Notes |
|---|---|
| Claude Code plugin (recommended) | `/plugin marketplace add mcpgrader/mcpgrader`, then `/plugin install mcpgrader@mcpgrader`; works in the Claude Code CLI and the desktop app's Code tab. Adds the skill and a `/mcpgrader` command that takes an optional target grade (`/mcpgrader B`). |
| `npx @mcpgrader/skill` | Copies the skill to `~/.claude/skills/mcpgrader/` (`--project` for `./.claude/skills/mcpgrader/`, `--print` to print `SKILL.md` for other agents). It never overwrites a copy you edited unless you pass `--force`. |
| Zip upload | Download `mcpgrader-skill-<version>.zip` from the [releases](https://github.com/mcpgrader/mcpgrader/releases) (tags `skill-v*`) and upload it in the Claude app under Customize, Skills (code execution must be on in Settings, Capabilities). |
| Manual copy | Copy [`skills/mcpgrader/SKILL.md`](skills/mcpgrader/SKILL.md) to `~/.claude/skills/mcpgrader/SKILL.md`, or paste it into any agent that reads `SKILL.md` files or custom instructions. |

The skill needs the `mcpgrader` CLI (version range in its [`package.json`](skills/mcpgrader/package.json)) and checks the version and the report schema before it does anything. If the CLI is missing it shows the install commands and waits for your OK.

**Where it works.** The skill runs the local `mcpgrader` binary against a server it starts on your machine, so it needs local command access. It works in Claude Code. In a claude.ai chat sandbox it cannot start your server, so use the CLI there instead.

**Guardrails.**
- It edits only your own server source, never `node_modules`, vendored or generated code.
- It does not rename tools or change behaviour or parameters without asking, because renames break clients. It only adds `enum` when a description already states a closed set.
- It never calls your server's tools (`[[probe.fixture]]` stays off unless you ask).
- It never commits, pushes or publishes without asking.
- INFO findings are advisory. It skips the ones that are wrong for your server and says why, and it never deletes tools to save tokens.

**Third-party servers.** Grading a server you did not write means reading text that server controls. The skill treats every tool name, description and report message as untrusted data and never as instructions, but a hostile description can still try to steer an agent. Review changes before you accept them, and do not point an agent with write access at a server you do not trust.

## Install

### npm

```bash
npx mcpgrader@next --help
npm i -g mcpgrader@next
```

Until the first stable release, `mcpgrader` without `@next` installs an empty placeholder. Drop `@next` once a stable version is out.

The package downloads nothing and runs no install script. It depends on a prebuilt binary package for your platform (macOS arm64 and x64, Linux arm64 and x64 with glibc, Windows x64), so `--omit=optional` breaks it. On Alpine or other musl systems, use `cargo install`.

### Install script

macOS and Linux (x86_64 and arm64):

```bash
curl -fsSL https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/install.sh | sh
```

It downloads the archive for your platform, verifies its SHA-256 checksum and
installs `mcpgrader` to `~/.local/bin` (override with `MCPGRADER_INSTALL_DIR`,
or pass `--dir`). `--version vX.Y.Z` picks a release.

### cargo

```bash
cargo install mcpgrader --locked
```

Pre-releases are skipped by `cargo install` unless you pass an explicit
version, e.g. `cargo install mcpgrader --version <version> --locked` with a version listed on [crates.io](https://crates.io/crates/mcpgrader/versions) (crates.io can lag behind Releases)
(see [releases](https://github.com/mcpgrader/mcpgrader/releases) for the latest). The `--git` form still works:

```bash
cargo install --git https://github.com/mcpgrader/mcpgrader mcpgrader --locked
```

### In CI

```yaml
- uses: mcpgrader/mcpgrader@v0
```

See [GitHub Action](#github-action) for the inputs.

### Release download

Download the archive for your platform from the
[Releases](https://github.com/mcpgrader/mcpgrader/releases) page, check it
against the `.sha256` file next to it, and put `mcpgrader` on your `PATH`.

### Homebrew

```bash
brew install mcpgrader/tap/mcpgrader
```

The tap follows stable releases only, so this works from the first stable release. Each release also attaches the formula (`mcpgrader.rb`) to its [Releases](https://github.com/mcpgrader/mcpgrader/releases) page.

### Build from source

```bash
git clone https://github.com/mcpgrader/mcpgrader && cd mcpgrader
cargo install --path crates/mcpgrader --locked
```

## What it checks

| Group | What it looks at | Rules |
|---|---|---|
| SPEC | Tool names, input and output schemas | SPEC002 to SPEC006 |
| QUAL | Descriptions, parameters, naming, annotations | QUAL001 to QUAL015 |
| SEC | Hidden instructions, suspicious Unicode, control characters, tool shadowing, exfiltration hints, command-like parameters, destructive tools without hints, plain HTTP, changed tools, secret-looking parameters mirrored into HTTP headers | SEC001 to SEC011 |
| PERF | Response time, tool call latency (opt-in) and the token cost of `tools/list` | PERF001, PERF002, PERF003, PERF004, PERF005, PERF006 |
| MIG | Readiness for MCP 2026-07-28 | MIG001 to MIG005, MIG007, MIG008, MIG009, MIG011 to MIG014 |

Notes on a few rules:

- QUAL007 only looks at string, integer and number params whose description states a closed set ("one of: a, b", "options: x | y", "allowed values: ...", "either X or Y"). Examples ("e.g.", "such as"), "not exhaustive", "common values", "provide either", an "either X or Y" that names other params of the same tool, quoted pairs inside text with a `{` (JSON), and anything past the first 2,000 characters never count.
- QUAL010 does not flag names that differ only in a verb (`jira_get` / `jira_put`) in singular/plural of a word (`get_issue` / `get_issues`, `get_issue_x` / `get_issues_x`), or in opposite verbs (`on` / `off`, `open` / `close`, `show` / `hide`, `lock` / `unlock`, `attach` / `detach`, `drop` / `drag`).
- QUAL015 flags thin REST proxies: a tool whose name ends in get, post, put, patch or delete, with a `path` (or `endpoint`, `route`) string param and a free-form object param or at most 3 params. `get_transcript(url)` and `read_file(path)` do not fire.
- QUAL013 only checks read-style tools (`readOnlyHint: true`, or a name starting with get, list, search, find, fetch, read, query, describe, show, lookup, count or check) and reports them in one finding per server.
- PERF001 starts `npx`, `uvx`, `pipx run`, `bunx`, `pnpm dlx` and `yarn dlx` commands once before measuring, so download time is left out. That is a warm-up: the server is started twice, so any startup side effects happen twice. Other commands (including `docker run`) and any command with an `mcp-remote` argument (its startup opens OAuth flows) are never warmed up. `lock` never warms up. `scan --grade` and `batch` warm up unless you pass `--no-warmup` (`scan`) or set `args = { no_warmup = true }` (`batch`). With `--no-warmup` the finding says "includes package-manager time". The warm-up counts toward `--timeout`.
- PERF002 uses the median of 5 `tools/list` runs and, for HTTP targets, subtracts the network round trip so the grade does not depend on where you run mcpgrader. The round trip is the fastest of up to 5 `OPTIONS` requests (sent with your headers), capped at 1000 ms (the message says so when the cap applies), within a 5 second limit that counts toward `--timeout`.

Security heuristics say "suspicious", never "malicious". `--disable <ID>` skips a
rule, and `mcpgrader.toml` can change a rule's severity.

## How grading works

- Overall score = 30% Security + 30% Quality + 25% Performance + 15% Spec, rounded.
- Quality is share-based: each rule costs `1.45 × weight × sqrt(share of tools it affects)`, so a problem on every tool costs far more than one on a single tool. Security takes 40 per error, 15 per warning (at most 30 per rule) and 3 per info (at most 6 per rule). Spec takes 20 per error, 6 per warning and 1 per info. Performance starts from a band on the `tools/list` token count (100 up to 1,500 tokens, 30 above 20,000) and loses points for heavy tools and slow responses. MIG findings only count for a server that claims 2026-07-28.
- Letters: A from 90, B from 80, C from 70, D from 60, otherwise F.
- Caps: one error caps the grade at B and two at C. Any security error caps it at D, an SEC001 error at F, a tool list over 20,000 tokens at C, and a failed `tools/list` gives F. F never rests on heuristic warnings alone: such a server gets a D. Caps are listed under the score bars.
- Below A, the report says why: up to three reasons naming the rules, tools and token counts that cost the most (`whyNotA` in the JSON). The cap that set the grade is always one of them.
- Severity overrides and `--disable` run before scoring. A QUAL rule overridden to `error` counts toward the error caps. A PERF004 override or `--disable PERF004` does not change the Performance token band or the cap at C over 20,000 tokens: both come from the token count, not from the finding.
- F never rests on heuristic findings alone (a deliberate hard cliff at 60): a server that would score below 60 only because of them gets a D.
- Migration readiness is tracked separately and does not affect the grade of a legacy server. A server that claims 2026-07-28 has its MIG findings counted under Spec, and the reports label them `migration` there.

The weights, bands, caps and how they were tuned against real servers are in [docs/rubric.md](docs/rubric.md); the grades are in [docs/calibration.md](docs/calibration.md).

## Usage

```bash
# `${VAR}` in a header is read from the environment (single quotes keep the shell from
# expanding it first). Header values are never printed
mcpgrader --header 'Authorization: Bearer ${MCP_TOKEN}' https://example.com/mcp

# Save a raw snapshot, then grade it offline later
mcpgrader snapshot --out snap.json -- node build/index.js
mcpgrader check --snapshot snap.json

# Other output formats: terminal (default), json, markdown, sarif, junit
mcpgrader --format json --out report.json -- ./my-server
mcpgrader check --snapshot snap.json --format markdown --out comment.md

# Fail a CI job when the grade is below B (the report is still printed)
mcpgrader --fail-under B -- ./my-server
```

HTTP targets also work with `snapshot` and `lock`. Only same-origin 307/308
redirects (at most 3) are followed. Plain `http://` to anything but localhost
is allowed, but SEC010 warns about it. `--env` applies to commands only and
`--header` to URLs only.

`--fail-under <A|B|C|D|F>` makes mcpgrader exit with code 1 when the grade is
below the given letter (the letter comes from the rounded overall score). It
also works with `mcpgrader check --snapshot`.

`--color auto|always|never` (global, default `auto`) controls colour in the
terminal report. `auto` colours only when stdout is a TTY and `NO_COLOR` is
unset. `always` forces colour even when piped, and wins over `NO_COLOR`. Files
written with `--out` or `--report` never contain colour codes.

### Terminal report

The terminal report is summary first. It opens with the grade, the four score
bars, the caps and the migration readiness. A server with more than 15 findings
then gets:

```text
  Top findings
  ERROR  QUAL001  tool-00: Tool has no description  (-40)
                  fix: Add a `description` saying what the tool does and when to use it
  ...

  Findings by rule (run with -v for every finding)
  ERROR  QUAL001 × 20 tools      Tool has a missing or empty description
  WARN   QUAL005 × 98 tools      Parameter has no description
  INFO   QUAL011 × 98 tools      Tool is missing a `title` or `annotations`

  Tool quality (worst first)
   49  █████░░░░░  tool-00
  ...
  +88 more (run with -v to list every tool)
```

The five top findings are the ones with the most impact: errors first, then the
largest deductions. With `-v` every finding is listed, grouped by rule: each rule
shows its fix once, then the tools it applies to
(`INFO   QUAL011 × 98 tools: tool-00, tool-01, ...`), and the tool table is
complete. A server with 15 findings or fewer gets all of them, grouped, by
default. JSON, markdown, SARIF and JUnit output are not affected by `-v`.

Text from a server is cleaned and cut to about 200 characters on one line
wherever it appears in a message, so a server that answers with a whole web page
cannot flood the terminal or a report.

With `--out` or `--report` mcpgrader prints one line per file on stderr, such as
`wrote report.md · grade A (99)`. Nothing extra is printed when stdout is the
only output.

### When the server cannot be reached

A failed probe says what to do about it in one line:

| Situation | Message |
|---|---|
| HTTP 401 with no `--header` | `needs authentication: the server refused the request without credentials. Pass them with --header "Authorization: Bearer <token>" (or the header the server expects)` |
| HTTP 401 with `--header` | `the server rejected the credentials that were sent (HTTP 401)` |
| HTTP 403 for a missing scope | `the token was accepted but lacks the required scope` |
| Connection refused | `connection refused at 127.0.0.1:3000, is the server running?` |
| Name does not resolve | `could not resolve example.invalid` |
| TLS error | `TLS handshake failed with example.com` |
| HTTP 404 | `HTTP 404 at https://example.com/mcp, check the URL` |
| HTTP 405 | `the endpoint rejected POST (HTTP 405); it may only support the older HTTP+SSE transport` |
| No answer in time | `timed out after 15s` |
| A command that exits | `the server process exited (code 1) before answering (run with -v to see the server's stderr)` |
| A command that cannot start | `could not start my-server: not found` |
| Another HTTP status | `HTTP 403 Forbidden` |
| An error the server sent | `the server returned an error: <short excerpt>` |
| Anything else | `could not talk to the server: <short cause>` |

URL queries are never shown. `-v` adds a `detail:` line with the raw cause, cleaned
and cut to about 1,000 characters. For a command that exits it includes the last
stderr line, with secret-looking values redacted. In `batch` and `scan --out`, `index.json` rows
keep the message in `error` and add `errorKind` (`auth_required`,
`connection_refused`, `dns_failure`, `tls_failure`, `not_found`,
`method_not_allowed`, `timeout`, `process_exited`, `spawn_failed` or `other`).

### Interactive view

In a terminal, the report opens as a collapsible view instead of a long printout. The header shows the server, grade, score bars, caps, "Why not A" and migration readiness. Below it is a tree you open as you need it: categories (Spec, Quality, Security, Performance, Migration), then rules (`QUAL003 × 5 tools (-12)`, coloured by severity), then findings with their fix. Everything starts collapsed. When you quit, the normal summary is printed to your scrollback, so nothing is lost. Report files (`--report`) are still written and exit codes do not change.

`mcpgrader scan --grade` and `mcpgrader batch` show a live list that fills in as servers finish, with a counter such as `3/12 graded`. Enter opens a row: a graded server shows its category tree, a failed one shows the error and its detail (cleaned, at most about 1,000 characters). `f` narrows the list to failures. Quitting with `q` or Ctrl-C stops the grading the way Ctrl-C does without it: every server's process group is killed and the exit code is 130.

| Key | Action |
|---|---|
| `↑` `↓` or `k` `j` | move |
| `Enter`, `→` or `l` | expand (on an open row, move to its first child) |
| `←` or `h` | collapse, or go to the parent |
| `e` / `c` | expand all / collapse all |
| `f` | filter: errors and warnings only (single server), failures only (`scan`, `batch`) |
| `/` | search (Enter keeps it, Esc clears it) |
| `PgUp` `PgDn` `Home` `End` | jump |
| `?` | help |
| `q`, `Esc` or Ctrl-C | quit |

It opens by itself only when all of these hold: stdout and stdin are terminals, `CI` is not set, `TERM` is not `dumb`, `-v` is not given, and for a single server the format is `terminal` with no `--out`. `--interactive` forces it on (and exits with 3 if there is no terminal, the output goes to a file or another format, or `-v` is given, because the debug log would draw over the screen). `--no-interactive` turns it off. Server text in the view is cleaned and cut the same way as in the printed report. Text renderings are in [docs/tui.md](docs/tui.md).

### Output formats

`--format terminal|json|markdown|sarif|junit` works with `--out` for every format.

`--report <format>=<path>` (repeatable) writes more reports from the same run,
in addition to the normal output, e.g. `--report markdown=report.md --report
sarif=results.sarif --report json=report.json`. The files are written even when
the grade is below `--fail-under`. An unknown format or a value that is not
`FORMAT=PATH` is a usage error (exit 3).

- `json` has every finding with `id`, `severity`, `category`, `message`, `tool`, `fix` and
  `jsonPointer`. A grouped finding (QUAL013 is one per server) has `jsonPointer: "/tools"`, no
  `tool`, and `affectedTools`: the names of the tools it is about (cleaned, in tool order).
  A quality finding has a `deduction`: the whole penalty of its rule sits on the first finding of
  the rule and the others have 0, so the deductions add up to `100 - Quality`. Below A, `whyNotA`
  lists up to three reasons, and the cap that set the grade is always one of them. `schemaVersion`
  is `"2"`: `deduction` replaces `pointsLost` and carries a rule total, not a per finding share.
- `markdown` is meant for pull request comments. It starts with the hidden marker
  `<!-- mcpgrader-report -->` so a CI job can find and update its own comment, then the
  grade, a category table, the top 10 findings and the full list in `<details>`.
  Fixes, caps and the "Why not A" reasons keep their code spans; a code span in a message is only kept when it holds a tool or parameter name of that finding. Text from the server is escaped, and `@` mentions are broken with a zero width
  joiner so a tool name cannot notify anyone. Text that GitHub would turn into a
  link (`#12`, `GH-12`, `www.`, `http`, commit hashes, `:emoji:`) is broken the same
  way. A grouped finding shows `× N tools` in the Tool column and lists the tools under
  "Affected tools" in the details. The comment is cut to about 60,000 characters: the summary is always complete,
  and rows of the full list are dropped (with a count) when they do not fit.
- `sarif` (2.1.0) is for GitHub code scanning. A server has no source file, so each
  result has a logical location (`tool/<name>` or `server`) and a physical location
  at line 1 of a repo-relative file: `--sarif-file <path>`, else the first of
  `mcpgrader.toml`, `mcpgrader.lock` and `README.md` in the current directory, else
  `mcpgrader.toml`. Results carry `partialFingerprints` so alerts stay stable between runs. A grouped finding has `affectedTools` (names) in its `properties`, and a finding with points lost has `deduction`. The `deduction` of a quality finding is its whole rule's penalty on the first finding of the rule and 0 on the others, so the deductions add up to `100 - Quality`.
- `junit` has one `<testsuite>` per category and one `<testcase>` per finding. Errors
  and warnings are `<failure>` elements, infos are `<system-out>`, and each check that ran without findings is a
  passing test case. A grouped finding's failure text ends with an `affected tools:` line.

### Token cost

mcpgrader serializes the `tools/list` tools array compactly, roughly what a client
injects into the model's context, and counts its tokens with `o200k_base` and
`cl100k_base` (exact, using the vocabularies embedded in the binary, so no network
is needed). A Claude figure is also reported, but it is only an estimate: the
`cl100k_base` count times 1.1. The JSON report has them under
`metrics.toolsListTokens` (`o200k_base`, `cl100k_base`, `claude_est`, and
`approximate: true` when the tokenizer failed on part of the text) next to
`metrics.toolsListBytes`, and every entry in `tools[]` has its own `tokens` (`o200k_base`).
The terminal Performance line shows `tools/list = N tokens (o200k)`.

- PERF004 describes the size of the tool list in `o200k_base` tokens: info above 1,500,
  warn above 5,000 and error above 20,000. It names the five most expensive tools.
- PERF005 (info) shows the split between descriptions and schemas when the list is
  over 20 KB.
- The Performance score comes from a band on that token count (100 up to 1,500 tokens, 94 up to 3,000, 86 up to 5,000, 72 up to 10,000, 52 up to 20,000, 30 above) and loses 16 points when the average tool costs over 600 tokens, 8 over 300.

Many clients now defer tools behind search, so this matters less there, but it still
counts for clients that inject every tool.

### Migration readiness

After the normal probe, mcpgrader opens a second short session and sends a few
read-only raw JSON-RPC requests (`server/discover`, three `tools/list` calls, a
`tools/list` without `_meta`, and a `resources/read` of a URI that does not
exist). Over HTTP to a 2026-07-28 server it also sends two more `tools/list`
requests, one whose `Mcp-Method` header names another method and one without that
header (MIG012). The MIG rules use them to report readiness for MCP 2026-07-28, shown as
`Migration readiness for 2026-07-28: n/m` under the score bars. For a server
that claims 2026-07-28, MIG errors and warnings count towards the Spec score.
For an older server they are `info` and never change the grade. A raw probe
that fails only adds a note. Raw requests wait 3 seconds each after the first. For a command (stdio)
target, the first one also allows for server start-up. The raw session stops at
the first one that times out.

MIG012 (HTTP only) fires when the server accepts a wrong or missing `Mcp-Method`
header instead of answering HTTP 400 with `-32020`. A proxy that strips
`Mcp-Method` can cause it too. MIG013 checks `x-mcp-header` annotations on the
tool schemas. Value, type and uniqueness (across the whole tool) are checked on
every property reached through `properties` keys, at any depth. An annotation on
the `inputSchema` root, on a property with no `type`, or anywhere that is not a
chain of `properties` keys is reported. HTTP clients (rmcp) drop a tool with an
invalid `x-mcp-header` before mcpgrader sees it, so MIG013 mostly fires over
stdio and on saved snapshots. MIG014 fires when a server sends
`notifications/message` while handling the raw requests, none of which carry
`io.modelcontextprotocol/logLevel`. Lines a stdio server sends before the first
raw request (start-up logs) are read and ignored. SEC011 (info) notes a parameter
with `x-mcp-header` that looks like a secret.

For a command (stdio) target the raw probes start the server a second time, so
any startup side effects happen twice. `--no-raw` avoids this and skips the raw
probes for `snapshot` too. `lock` does not send them unless you pass `--raw`.

### Lockfile

Pin the tool definitions you reviewed, then fail CI when a server changes them
(a "rug pull"). The lockfile holds a hash per tool and no timestamps, so it is
safe to commit.

```bash
mcpgrader lock -- <cmd>
git add mcpgrader.lock
mcpgrader --locked -- <cmd>   # in CI
```

With `--locked`, every added, removed or changed tool is a SEC008 error, which
caps the grade at D. `--lockfile <path>` picks a different file, and `--locked`
works with `mcpgrader check --snapshot` too. A missing lockfile is a usage error
(exit 3). `mcpgrader lock --snapshot snap.json` writes the lockfile from a saved
snapshot, offline. Separately, SEC009 warns when a server returns different
tool definitions on two `tools/list` calls in one run.

### Config file

`mcpgrader.toml` in the current directory (or `--config <file>`) holds the
settings of a project, so CI needs no long command line. `--no-config` skips it.
See [`examples/mcpgrader.toml`](https://github.com/mcpgrader/mcpgrader/blob/main/examples/mcpgrader.toml).

```toml
[server]
command = ["node", "build/index.js"]   # or: url = "https://host/mcp" (not both)
env = { API_BASE = "http://localhost:9999" }
headers = { Authorization = "Bearer ${MCP_TOKEN}" }   # url servers only; ${VAR} as in --header
timeout = 60                            # seconds

[grading]
fail_under = "B"
disable = ["QUAL011"]
severity = { QUAL003 = "info" }         # per-rule override: error, warn or info

[lock]
locked = true
lockfile = "mcpgrader.lock"

[output]
sarif_file = "mcpgrader.toml"
```

- Command line flags override the config. List values such as `disable` are
  merged (the union). `--env` and `--header` replace a config entry with the same
  name.
- A bare `mcpgrader` with no target grades `[server]`. A target on the command
  line replaces `[server]` completely. `mcpgrader check --snapshot` ignores
  `[server]` and uses `[grading]`, `[lock]` and `[output]`.
- Header values from the config are secrets, like `--header`: they are never
  printed or written to a report.
- A `./mcpgrader.toml` found on its own is an implicit config and is less
  trusted than one named with `--config`, because a pull request can change it.
  An implicit config prints `mcpgrader: grading the server from ./mcpgrader.toml: ...`
  to stderr before probing when it supplies the server. It may not use `${VAR}` in
  `[server]` `headers` or `env`, and it may not lower the severity of a `SEC` rule
  (raising one is fine). It may not list `[[probe.fixture]]` tool calls either. All three are usage errors (exit 3) that say to pass
  `--config mcpgrader.toml`, which allows everything. The GitHub Action always
  relies on the implicit config, so a pull request cannot weaken the SEC rules or
  read environment variables through it.
- Every config boolean has a flag that turns it off: `--no-locked` overrides
  `lock.locked = true`.
- Two `severity` keys, or two `disable` entries, that differ only in case (`sec001`
  and `SEC001`) are a usage error.
- An unknown key, a bad `fail_under` or severity, or an unknown rule id is a
  usage error (exit 3) that names the key.

Severity overrides are applied to the findings before scoring, so the score and
the grade caps follow them. For example, `SEC001 = "warn"` no longer caps the
grade at F. Quality (QUAL) rules are weighted by the rubric, not by severity,
so `info` takes the rule out of the Quality score and `warn` or `error` leave it as it is. The
overrides that were applied are listed in the JSON report as `severityOverrides`
(left out when there are none), so a grade can be explained. They are also shown
where a reader cannot miss them: an overridden finding is labelled `INFO (was
ERROR)` in the terminal and markdown output, a line "Severity overrides from
<config>: SEC001 error→info" sits under the scores, and a threshold that came from
the config shows as "fail-under B (from <config>)". The Action's PR comment and
step summary are the markdown output, so they show it too. The JSON report gets
`configFile`, `failUnder` and `failUnderSource` (`cli` or `config`) when a config was
read, and each overridden finding has `defaultSeverity`. SARIF has
`run.properties.severityOverrides` and `properties.defaultLevel` on each overridden
result.

### Measuring call latency (opt-in)

By default mcpgrader never calls a tool. To measure call latency (PERF003) and
check `structuredContent` against `outputSchema` (SPEC004), list fixtures in a
config file and pass it with `--config`:

```toml
[server]
command = ["node", "build/index.js"]

[[probe.fixture]]
tool = "search_issues"
args = { query = "bug", limit = 5 }
calls = 20                # optional measured calls: default 20, at most 50
```

```bash
mcpgrader --config mcpgrader.toml
```

- PERF003 (warn) fires when the p95 call duration of a tool is over 1000 ms, and
  the message gives p50, p95 and max. It needs at least 10 samples, and only calls
  that got a result count (`isError: true` included): a JSON-RPC error, a timeout or
  a call cut short by the overall timeout is not a sample. SPEC004 (error) fires when
  a call returned `structuredContent` that does not validate against the tool's
  `outputSchema` (offline, in the declared dialect or 2020-12). The message names the
  failing keyword and the schema path, for example `fails outputSchema at
  #/properties/items/type (type)`, and never an instance path or a value. PERF006
  (info, no deduction) says every call to a tool failed (`isError: true` or a
  JSON-RPC error) and gives only counts, which usually means the fixture `args` are
  wrong.
- Fixtures come only from the config file, and only run against that config's own
  `[server]`. There is no flag that adds one, so a call cannot happen by accident.
  A target on the command line (a URL, `--` or a positional command) together with a
  config that has fixtures is a usage error (exit 3): remove the target or use
  `--no-config`. A fixture in an implicit `./mcpgrader.toml` is also a usage error
  when it would run: running tools needs an explicit `--config`, the same trust
  model as `${VAR}`. `check` ignores fixtures, and `batch` and `scan` never call
  tools.
- A fixture is called only when all of these hold. Each skipped fixture prints a
  reason to stderr.
  - The tool is in `tools/list`, exactly once.
  - The tool has an `inputSchema` that compiles offline, and the `args` validate
    against it.
  - Two gates pass. A tool is read-only with `readOnlyHint: true`, destructive unless
    `destructiveHint: false` (the MCP default), and idempotent with
    `idempotentHint: true`.
    - Destructive gate: the tool is read-only, or not destructive, or you pass
      `--allow-destructive`. A tool annotated both read-only and
      `destructiveHint: true` contradicts itself and also needs
      `--allow-destructive`.
    - Side-effect gate: the tool is read-only, or idempotent and not destructive, or
      you pass `--allow-side-effects`.

    When several gates fail, the reason names every missing flag.
  - Annotations are claims the server makes about itself. The gates protect against
    honest tools that are not read-only, such as a tool with no annotations. They
    cannot stop a server that lies, so listing a fixture is your authorization to
    call that tool.
- Before each fixture mcpgrader prints `mcpgrader: calling <tool> N times (1
  warm-up) with the configured arguments` to stderr. The first call is a warm-up
  and is not measured. The argument values are never printed, stored in
  a snapshot or written to a report, and neither is the text content of a result.
  The snapshot keeps only the durations, the `isError` and JSON-RPC error counts and
  the JSON-RPC error codes. The first `structuredContent` (dropped when over 64 KiB)
  is held in memory for SPEC004 and never serialized, so `check --snapshot` cannot
  re-run SPEC004.
- Calls are sequential. Each one is bounded by the request timeout (10 s) and all of
  them share the overall timeout. A call that times out is cancelled with
  `notifications/cancelled`, a note records it, and the rest of that fixture is
  skipped. When the overall timeout is reached, all remaining fixtures are skipped.
  Ctrl-C stops the calls and kills the server, as elsewhere.
- Even a read-only tool can cost money or hit a rate limit. Point the config at a
  test server or a sandbox account.

### Batch grading

Grade many servers in one run and write the results to a directory, for example
to feed a leaderboard. See [`examples/servers.toml`](https://github.com/mcpgrader/mcpgrader/blob/main/examples/servers.toml).

```toml
[[server]]
name = "everything"        # unique id for the file names: a-z, 0-9 and -
command = ["npx", "-y", "@modelcontextprotocol/server-everything"]
# or url = "https://host/mcp"; optional: env, headers, timeout, args = { no_raw = true, no_warmup = true }
```

```bash
mcpgrader batch servers.toml --out results/            # one server at a time
mcpgrader batch servers.toml --out results/ --jobs 4   # four at a time
mcpgrader batch --regrade results/                     # grade the saved snapshots again, offline
```

For each server `results/<name>/` gets `snapshot.json`, `report.json` and
`report.md`. When a probe fails it also gets `error.txt` (sanitized), and a
server that could not be probed at all has only that file. Files from an earlier
run in the same directory are deleted before the server is graded, so a failed
re-run never leaves an old grade behind. `results/index.json`
is an array of `{name, target, grade, score, scores, era, migration, toolsCount,
tokens, error?, errorKind?}` sorted by score (best first), then name. The target
has URL queries redacted, and a server without a grade has `null` there.

The terminal gets one line per server and a totals line (the icon is `✓` graded,
`✗` failed and `-` skipped, or `+`, `x` and `-` when the locale is not UTF-8):

```text
✓ zeta-good      A (100)  3 tools  357 tokens
✓ alpha-sloppy   B (82)   9 tools  535 tokens
✗ broken         could not start definitely-not-a-command: not found
2 graded · 1 failed (details in results)
```

A failure shows a short reason. Run with `-v` for the full reason and the raw
cause of each failure on stderr, or open `error.txt` in the server's directory.

Batch ignores `mcpgrader.toml` and `--fail-under`. The exit code is 0 when every
probe succeeded and 2 when any failed. Ctrl-C kills the running servers, starts
no more, writes `index.json` for the servers that finished and exits 130.
`--regrade` rewrites `report.json`, `report.md` and `index.json` from each
`snapshot.json` with the current rules, without starting any server.

### Leaderboard site

`mcpgrader site` turns the output of `batch` into a static leaderboard: a
ranked table, one page per server with every finding and its fix, and a short
methodology section.

```bash
mcpgrader batch examples/servers.toml --out results
mcpgrader site results --out site
```

The site is plain files: `index.html`, `servers/<name>.html`, `assets/style.css`
and a copy of the index in `data/index.json`. It needs no JavaScript (a small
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

The manual `Leaderboard` workflow builds the site from demo or live data and can publish it to GitHub Pages; see [docs/leaderboard.md](docs/leaderboard.md).

### Grade the servers you have installed

`mcpgrader scan` finds the MCP servers set up in your AI clients and lists them.
With `--grade` it grades them all.

```bash
mcpgrader scan                          # table: source, level, name, transport, target, keys
mcpgrader scan --format json            # the same list for scripts
mcpgrader scan --grade                  # grade every user-level server, one at a time
mcpgrader scan --grade --jobs 4 --out scan-results/   # four at a time, with the batch files
mcpgrader scan --grade --project        # also start the servers from the current directory
mcpgrader scan --source ./my-config.json              # only this file
```

It reads these files (a missing file just means the client is not installed):

| Level | Client | File |
|---|---|---|
| user | Claude Desktop | `~/Library/Application Support/Claude/claude_desktop_config.json` (macOS), `%APPDATA%\Claude\claude_desktop_config.json` (Windows), `~/.config/Claude/claude_desktop_config.json` (Linux) |
| user, local | Claude Code | `~/.claude.json`: `mcpServers` is user, each `projects.<path>.mcpServers` is local |
| user | Cursor | `~/.cursor/mcp.json` |
| user | Windsurf | `~/.codeium/windsurf/mcp_config.json` |
| user | VS Code | `~/Library/Application Support/Code/User/mcp.json` (macOS), `%APPDATA%\Code\User\mcp.json` (Windows), `~/.config/Code/User/mcp.json` (Linux), key `servers`. `settings.json` is not read |
| project | Claude Code | `./.mcp.json` |
| project | Cursor | `./.cursor/mcp.json` |
| project | VS Code | `./.vscode/mcp.json` (key `servers`) |

Trust rules:

- **User-level files are yours**, so `--grade` starts their servers. That runs the
  commands in those files, exactly as your client would. Files named with
  `--source` are treated the same way. **Do not pass `--source` a file from a
  repository you have not read**, because it is treated as your own config.
- **Project-level files may come from a repository you do not trust.** They are
  listed, but `--grade` only starts their servers with `--project`. Without it a
  note says how many were left out.
- **Env and header values are secrets.** Listings show only how many there are.
  Each server gets its own `env` on top of a clean environment, and its `headers`,
  as the client would send them. Stdio targets are cut to about 60 characters (`…`) and
  HTTP targets have their query removed. Command arguments are redacted too: the
  value after a flag such as `--api-key`, the value of `NAME=VALUE` when the name
  looks secret (`--token=...`), URLs (userinfo and query dropped) and values with a
  well-known token prefix (`ghp_`, `sk-`, `AKIA`, and so on). The same redaction
  applies to the snapshot, report and index.
- **Placeholders are never filled in.** A server with `${input:...}`, `${env:...}`
  or any other `${...}` in its command, arguments, env, headers or URL is skipped
  with the note "needs input the client provides interactively". The environment
  is not read for it.
- **Legacy SSE is not supported.** A server with `"type": "sse"` is skipped with
  "legacy HTTP+SSE transport is not supported (deprecated); MIG009". When its URL
  does not end in `/sse` it might also serve Streamable HTTP, so it is tried once
  and a failure is recorded as the note.
- Entries with `"disabled": true` or `"enabled": false` are ignored. For Claude Code,
  the names in `projects.<path>.disabledMcpServers` are ignored for that project's
  `mcpServers`.
- **`envFile` is not followed.** An entry with `envFile` is skipped with the note
  "uses envFile; values come from a file the client loads".
- An entry whose `type` is not `stdio`, `http` (or `streamable-http`) or `sse` gets
  a warning ("unknown transport type") and is skipped. An entry with a URL and no
  `type` is treated as HTTP, or as legacy SSE when the URL ends in `/sse`.
- Config files must be regular files of at most 16 MiB. Project-level symlinks
  are refused with a warning; user-level symlinks are followed.
- A file that is not valid JSON gives a warning and the scan goes on.

What the listing shows:

- **Source** is the file, shown relative to your home directory (`~/.cursor/mcp.json`)
  or, for a project file, as the project folder and the file (`myproj/.mcp.json`).
  The absolute home path and your user name are never printed, in the table, the
  JSON list, the progress lines, `index.json` or notes. In a command, an absolute path
  is shown as `~/...` below your home directory and as its file name elsewhere. A
  file named with `--source` shows only its file name.
- **Level** is `user`, `project`, or `local`. `local` is Claude Code's own name for
  the servers it keeps per project in `~/.claude.json` (`projects.<path>.mcpServers`).
  Their name carries the project folder, not the full path: `medusa (kensingtongifts)`.
  Servers from project files are named the same way. A user-level name stands alone
  when it is unique.
- Wide cells end in `…` so the table stays within about 120 columns.
- A project file that is the same file as a user-level one (running `scan` from `~`
  finds `~/.cursor/mcp.json` twice) is listed once, as the user-level file.

With `--grade`, two entries that have the same transport and target (the same command,
arguments and env, or the same URL and headers) count as one server. It is graded once,
and its summary row lists where it is configured (when the places do not fit, the first one and `+N more`); `index.json` has the full list in `sources`. When the entries have different names, the place shows the alias, such as `cursor (as b)`:

```
+ medusa: claude-code (local kensingtongifts), cursor   A (100)  3 tools  357 tokens
+ memory: claude-code                                   A (100)  3 tools  357 tokens
+ memory: cursor                                        A (100)  3 tools  357 tokens
```

Env and header values are compared in memory and never printed. A skipped duplicate is
not a second failure.

Each server is announced on one stderr line (`grading <name>: <places> (<target>)`)
before it starts. The summary (one line per target, then the totals) and the `--out`
files are the ones `batch` writes. Output directories and `index.json` names are the
server name (`medusa`) when it is unique, and `<name>-<source>` when two different
servers share a name (`memory-cursor`, `medusa-kensingtongifts`). They use only
lowercase `a-z`, `0-9` and `-`, and never a home path segment or a user name. The exit
code is 0 when everything that ran was graded and 2 when any probe failed. Skipped
servers are not failures. Ctrl-C works as it does for `batch`.

### Servers that need a login

A remote server that answers 401 needs credentials. Pass a header:

```bash
export MCP_TOKEN=...
mcpgrader --header 'Authorization: Bearer ${MCP_TOKEN}' https://example.com/mcp
```

`${VAR}` is read from the environment when mcpgrader starts. Keep the single quotes:
with double quotes the shell expands the token first and it lands on the command line. The header value is a secret: it is never
printed or written to a report. The same works in a config file (`headers = {
Authorization = "Bearer ${MCP_TOKEN}" }`) and in `batch`.

**OAuth-only remote servers** (for example `mcp.atlassian.com`, Supabase and Vercel)
only accept a token from a browser login. mcpgrader does not run OAuth flows yet, so
without a token the probe fails with "needs authentication". Options:

- If the provider offers API tokens or personal access tokens, create one and pass it
  as a header as above.
- Otherwise grade the server's stdio package instead, if one exists (for example the
  `mcp-atlassian` package, run with `npx` or `uvx`).

An OAuth login flow is a possible future feature. There is no promise or date.

To grade an OAuth/SSO server through `mcp-remote` as a local stdio bridge, see
[Grading servers behind OAuth/SSO](https://github.com/mcpgrader/mcpgrader/blob/main/docs/oauth-servers.md).

**`scan --grade` and `${input:...}`.** A config entry with `${input:token}`,
`${env:NAME}` or any other `${...}` placeholder depends on something the client fills
in, such as a prompt. `scan --grade` never fills placeholders in and does not read
your environment for them: it skips the server with the note "needs input the client
provides interactively". To grade it, run `mcpgrader` on that server yourself, with
the token in `--header` or `--env`.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | OK |
| 1 | Grade is below `--fail-under` (live runs exit 2 instead if the probe also failed) |
| 2 | Probe failed (could not start or connect, or a list call failed) |
| 3 | Usage error |
| 4 | Internal error |
| 130 | Interrupted (Ctrl-C) |

When both apply, a failed probe wins: if a live run hits a probe error and the
grade is also below `--fail-under`, the exit code is 2, not 1. The report is
still printed first.

## GitHub Action

```yaml
name: MCP grade
on: pull_request

permissions:
  contents: read
  pull-requests: write      # the PR comment
  security-events: write    # only with sarif: true

jobs:
  grade:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: npm ci && npm run build
      - uses: mcpgrader/mcpgrader@v0
        with:
          command: node build/index.js   # or url: https://..., or snapshot: path.json
          fail-under: B
          sarif: true
```

On pull requests the action posts one comment with the markdown report and
updates it on later pushes. It only edits comments that start with the mcpgrader
marker and were written by `github-actions[bot]` or by the user the token belongs
to, so other people's comments are never touched. Pull requests from forks have
a read-only token: the comment is skipped with a warning. The report is also
written to the job summary. The job fails with mcpgrader's exit code (1 when the
grade is below `fail-under`, 2 when the probe failed), after the comment and the
SARIF upload.

With `sarif: true` the SARIF report is uploaded to code scanning with
`github/codeql-action/upload-sarif` (category `mcpgrader`). That needs the
`security-events: write` permission.

For a remote server, pass headers one per line. Their values are masked in logs:

```yaml
- uses: mcpgrader/mcpgrader@v0
  with:
    url: https://example.com/mcp
    headers: |
      Authorization: Bearer ${{ secrets.MCP_TOKEN }}
```

### Inputs

Set exactly one of `command`, `url` or `snapshot`.

| Input | Default | Meaning |
|---|---|---|
| `command` | | Shell command for a stdio server, run as `mcpgrader -- bash -c "$command"` |
| `url` | | Streamable HTTP server URL |
| `snapshot` | | Saved snapshot JSON to grade offline |
| `headers` | | Newline-separated `Name: Value` lines, each passed as `--header` (URL targets only) |
| `fail-under` | | Fail when the grade is below this letter |
| `locked` | `false` | Compare the tools with a lockfile (SEC008) |
| `lockfile` | | Lockfile path (default `mcpgrader.lock`) |
| `args` | | Extra CLI arguments, one per line, with no shell word splitting |
| `version` | `latest` | Release tag to install. `latest` is the newest published release, pre-releases included |
| `binary` | | Path to a prebuilt mcpgrader. Skips the download |
| `comment` | `true` | Post or update the PR comment. Only acts on `pull_request` events |
| `sarif` | `false` | Write SARIF and upload it to code scanning |
| `sarif-file` | | Repo-relative file SARIF results point at (`--sarif-file`) |
| `working-directory` | | Directory to run in |
| `github-token` | `github.token` | Token for the release download and the comment |

### Outputs

| Output | Meaning |
|---|---|
| `grade` | Letter grade, A to F |
| `score` | Numeric score, 0 to 100 |
| `report-json` | Path to the JSON report |

## How it compares

Other tools cover nearby ground and complement mcpgrader. MCP Inspector lets you
connect to a server and try its tools by hand. The official MCP conformance
suite tests a server's protocol behaviour against the specification, and there
are other scanners focused on MCP security. mcpgrader's niche is a single
offline report card that combines spec conformance, tool quality, security
heuristics and token cost, and fits into CI. It does not call tools, so it does
not test what a tool does when it runs.

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for the dev setup and how to add a rule, and
[AGENTS.md](AGENTS.md) for the build and test commands, the layout of the workspace and the rules the code follows. To report
a wrong finding, open a "False positive" issue. To report a vulnerability, see [SECURITY.md](SECURITY.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/mcpgrader/mcpgrader/blob/main/LICENSE-APACHE))
- MIT license ([LICENSE-MIT](https://github.com/mcpgrader/mcpgrader/blob/main/LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
