# Usage

Quick reference for the command line, with every command and option in one place. [Installation](installation.md) covers getting the binary, [Grading](grading.md) the score and caps, and [Checks](checks.md) every rule.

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
`--header` and `--user-agent` to URLs only.

Every HTTP request mcpgrader sends (the MCP session, the raw probes and the
`OPTIONS` timing baseline) carries `User-Agent: mcpgrader/<version> (+https://github.com/mcpgrader/mcpgrader)`,
so a server operator can tell where the traffic comes from. `--user-agent <TEXT>`
replaces it, for a server or proxy that filters on it. A `User-Agent` set with
`--header` wins over both. The order is: `--header 'User-Agent: ...'`, then
`--user-agent` (also over a `batch` entry's own `user_agent`), then `user_agent` in
`mcpgrader.toml` or a `batch` server entry, then the default. An empty value or one
with control characters is a usage error, and `check` and `site` reject the flag. A command (stdio) target sends no HTTP request, so
`--user-agent` with one is a usage error. The User-Agent is not a secret, but it is
not written to reports or snapshots.

`--fail-under <A|B|C|D|F>` makes mcpgrader exit with code 1 when the grade is
below the given letter (the letter comes from the rounded overall score). It
also works with `mcpgrader check --snapshot`.

`--color auto|always|never` (global, default `auto`) controls colour in the
terminal report. `auto` colours only when stdout is a TTY and `NO_COLOR` is
unset. `always` forces colour even when piped, and wins over `NO_COLOR`. Files
written with `--out` or `--report` never contain colour codes.

## Terminal report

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

## When the server cannot be reached

A failed probe says what to do about it in one line:

| Situation | Message |
|---|---|
| HTTP 401 with no auth-like `--header` | `needs authentication: the server refused the request without credentials. Pass them with --header "Authorization: Bearer <token>" (or the header the server expects)` |
| HTTP 401 with an auth-like `--header` | `the server rejected the credentials that were sent (HTTP 401)` |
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

A header counts as auth-like when it is `Authorization`, `Proxy-Authorization` or
`Cookie`, or its name contains `token`, `key`, `auth`, `secret`, `session`, `bearer`, `credential`, `jwt`, `signature` or `password` (any
case). `User-Agent`, `Accept-Language` and other headers do not, so a 401 after
only those still says "needs authentication".

URL queries are never shown. `-v` adds a `detail:` line with the raw cause, cleaned
and cut to about 1,000 characters. For a command that exits it includes the last
stderr line, with secret-looking values redacted. In `batch` and `scan --out`, `index.json` rows
keep the message in `error` and add `errorKind` (`auth_required`,
`connection_refused`, `dns_failure`, `tls_failure`, `not_found`,
`method_not_allowed`, `timeout`, `process_exited`, `spawn_failed` or `other`).

## Interactive view

In a terminal, the report opens as a collapsible view instead of a long printout. The header shows the server, grade, score bars, caps, "Why not A" and migration readiness. Below it is a tree you open as you need it: categories (Spec, Quality, Security, Performance, Migration), then rules (`QUAL003 × 5 tools (-12)`, coloured by severity), then findings with their fix. Everything starts collapsed. When you quit, the normal summary is printed to your scrollback, so nothing is lost. Report files (`--report`) are still written and exit codes do not change.

`mcpgrader scan --grade` and `mcpgrader batch` show a live list that fills in as servers finish, with a counter such as `3/12 graded`. Enter or Space opens a row (and closes it again): a graded server shows its category tree, a failed one shows the error and its detail (cleaned, at most about 1,000 characters). `f` narrows the list to failures. Quitting with `q` or Ctrl-C stops the grading the way Ctrl-C does without it: every server's process group is killed and the exit code is 130.

| Key | Action |
|---|---|
| `↑` `↓` or `k` `j` | move |
| `Enter` or `Space` | expand a closed row, collapse an open one |
| `→` or `l` | expand (on an open row, move to its first child) |
| `←` or `h` | collapse, or go to the parent |
| `e` / `c` | expand all / collapse all |
| `f` | filter: errors and warnings only (single server), failures only (`scan`, `batch`) |
| `/` | search (`Space` types a space, Enter keeps it, Esc clears it) |
| `PgUp` `PgDn` `Home` `End` | jump |
| `?` | help |
| `q`, `Esc` or Ctrl-C | quit |
| left click | select the row under the pointer and expand or collapse it |
| mouse wheel | move the selection by 3 rows |

The view captures the mouse. A click on the header, the key line or the empty space under the last row does nothing. While capture is on, the terminal does not select text by dragging: hold Shift (Option in macOS Terminal and iTerm2) while dragging to select as usual. `--no-mouse` turns capture off, and so does `MCPGRADER_NO_MOUSE` set to anything but empty, `0`, `false`, `no` or `off`. Either one is enough, and there is no flag to turn capture back on over the variable. There is no config file key for it. Capture is switched off again however the view ends (quit, error, panic, Ctrl-C, or the end of a `scan` or `batch`).

It opens by itself only when all of these hold: stdout and stdin are terminals, `CI` is not set, `TERM` is not `dumb`, `-v` is not given, and for a single server the format is `terminal` with no `--out`. `--interactive` forces it on (and exits with 3 if there is no terminal, the output goes to a file or another format, or `-v` is given, because the debug log would draw over the screen). `--no-interactive` turns it off. Server text in the view is cleaned and cut the same way as in the printed report. Text renderings are in [docs/tui.md](tui.md).

## Progress spinner

While `mcpgrader` probes a server (a command or a URL) or `mcpgrader cli` probes a tool, a one-line spinner on stderr names the phase, such as `⠋ Starting server…`, `⠙ Listing tools (42)…`, `⠹ Running raw probes…`, `⠸ Counting tokens…` or `⠼ Grading…`. A command with an `mcp-remote` argument reads `Waiting for browser login (up to 120s)…`, and `cli` reads `Probing <tool> help (3/12 commands)…`. After 2 seconds the elapsed seconds are appended (`Grading… 5s`). The line is cleared before the report or the interactive view appears, however the run ends (success, error, Ctrl-C or panic), so nothing is left in your scrollback. With a terminal that is not UTF-8 it draws `|/-\` and `...`. `NO_COLOR` and `--color never` remove the colour of the glyph, and it still animates.

It shows only when stderr is a terminal, `CI` is not set, `TERM` is not `dumb`, `-v` is not given, no call fixtures are configured (their announce lines go to stderr), and the report goes to the terminal (the `terminal` format, no `--out`). It never shows for `--format json|sarif|markdown|junit` on stdout, with `--out`, or when stderr is redirected. `--no-progress` turns it off, and so does `MCPGRADER_NO_PROGRESS` set to anything but empty, `0`, `false`, `no` or `off`. There is no config file key for it. `scan`, `batch`, `lock` and the `snapshot` commands have no spinner: `scan --grade` and `batch` show the live list or print a line per server.

## Output formats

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

`--card <path.png>` also writes a shareable report card (1200x630 PNG) next to any format, with `--card-theme dark|light`. See [Report cards](report-cards.md).

## Lockfile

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

## Config file

`mcpgrader.toml` in the current directory (or `--config <file>`) holds the
settings of a project, so CI needs no long command line. `--no-config` skips it.
See [`examples/mcpgrader.toml`](https://github.com/mcpgrader/mcpgrader/blob/main/examples/mcpgrader.toml).

```toml
[server]
command = ["node", "build/index.js"]   # or: url = "https://host/mcp" (not both)
env = { API_BASE = "http://localhost:9999" }
headers = { Authorization = "Bearer ${MCP_TOKEN}" }   # url servers only; ${VAR} as in --header
user_agent = "my-ci/1.0"                # url servers only; --user-agent overrides it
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

## Measuring call latency (opt-in)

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

## Batch grading

Grade many servers in one run and write the results to a directory, for example
to feed a leaderboard. See [`examples/servers.toml`](https://github.com/mcpgrader/mcpgrader/blob/main/examples/servers.toml).

```toml
[[server]]
name = "everything"        # unique id for the file names: a-z, 0-9 and -
command = ["npx", "-y", "@modelcontextprotocol/server-everything"]
# or url = "https://host/mcp"; optional: env, headers, user_agent, timeout, args = { no_raw = true, no_warmup = true }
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

## Grade the servers you have installed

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

## Servers that need a login

To grade an OAuth/SSO server through `mcp-remote` as a local stdio bridge, see
[Grading servers behind OAuth/SSO](oauth-servers.md).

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

**`scan --grade` and `${input:...}`.** A config entry with `${input:token}`,
`${env:NAME}` or any other `${...}` placeholder depends on something the client fills
in, such as a prompt. `scan --grade` never fills placeholders in and does not read
your environment for them: it skips the server with the note "needs input the client
provides interactively". To grade it, run `mcpgrader` on that server yourself, with
the token in `--header` or `--env`.

## Grade a CLI (experimental)

`mcpgrader cli [OPTIONS] -- <COMMAND> [ARGS...]` grades a command-line tool instead of an MCP server, for example `mcpgrader cli -- gh` or `mcpgrader cli -- python3 -m pip`. It takes `--format` (terminal, json, markdown, sarif), `--out`, `--report`, `--disable`, `--fail-under` and `--sarif-file` like the other commands, plus `--max-depth`, `--max-commands`, `--invocation-timeout`, `--timeout` and `--env`. `--card` writes a [report card](report-cards.md). It opens the interactive view under the same rules as an MCP grade (see [CLI grading](cli-grading.md#interactive-view)) and has no junit format. See [CLI grading](cli-grading.md).

```bash
mcpgrader cli -- gh                                          # grade an installed CLI
mcpgrader cli -- python3 -m pip                              # a command with a fixed prefix
mcpgrader cli --format json --out cli-report.json -- uv      # save a JSON report
mcpgrader cli --format markdown --out cli-report.md -- jq    # a Markdown report
mcpgrader cli --fail-under B -- ./target/release/mytool      # CI: exit 1 when below B
mcpgrader cli --max-commands 200 --max-depth 3 -- kubectl    # crawl more of a large tree
mcpgrader cli snapshot --out snap.json -- gh                 # save the raw probe, ungraded
mcpgrader check --snapshot snap.json                         # grade it again offline
```

`mcpgrader cli snapshot` and `mcpgrader cli --snapshot-out FILE` save the raw snapshot, and `mcpgrader check --snapshot FILE` and `mcpgrader batch --regrade DIR` grade a snapshot with `"kind": "cli"` again with the CLI rules. The snapshot is treated as untrusted input; see [Snapshots and offline regrade](cli-grading.md#snapshots-and-offline-regrade).

## Report cards

`--card <path.png>` and `--card-theme dark|light` work with `mcpgrader`, `mcpgrader cli` and `mcpgrader check --snapshot`, and `mcpgrader card verify <card.png>` checks a card against the data embedded in it. See [Report cards](report-cards.md).

## Exit codes

| Code | Meaning |
|---|---|
| 0 | OK |
| 1 | Grade is below `--fail-under` (live runs exit 2 instead if the probe also failed) |
| 2 | Probe failed (could not start or connect, or a list call failed). For `cli`: the command could not be started at all |
| 3 | Usage error |
| 4 | Internal error |
| 130 | Interrupted (Ctrl-C) |

When both apply, a failed probe wins: if a live run hits a probe error and the
grade is also below `--fail-under`, the exit code is 2, not 1. The report is
still printed first.

