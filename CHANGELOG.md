# Changelog

## Unreleased

### Call fixtures
- Opt-in tool calls to measure latency and check results. Fixtures are `[[probe.fixture]]` entries (`tool`, `args`, optional `calls`, default 10, max 50) in a config file, and only an explicit `--config` may carry them: an implicit `./mcpgrader.toml` with fixtures is a usage error. No flag adds a fixture.
- A fixture is called only when the tool is listed, its args validate against `inputSchema`, it is not annotated `destructiveHint: true` (unless `--allow-destructive`), and it is annotated `readOnlyHint: true` or `idempotentHint: true` (unless `--allow-unannotated`). Skipped fixtures print a reason.
- One stderr line announces each fixture without the argument values. Args and text content are never stored; the snapshot gets `calls` with durations, the `isError` count, error codes and the first `structuredContent` (at most 64 KiB).
- New rules: PERF003 (warn, p95 call duration over 1000 ms), SPEC004 (error, `structuredContent` does not match `outputSchema`) and PERF006 (info, every call returned `isError`). `PERF_RULES_VERSION` is now v3.
- The test fixture server answers `tools/call` only with `--callable` (plus `--call-delay-ms` and `--bad-output`).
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
