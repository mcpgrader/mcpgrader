# AGENTS.md

Guidance for AI coding agents and human contributors working on **mcpgrader**. It is an open-source Rust CLI that tests, lints and grades MCP (Model Context Protocol) servers A–F, offline.

## Build and test

```bash
cargo build                                            # debug build
cargo fmt --all --check                                # formatting (CI enforces)
cargo clippy --workspace --all-targets -- -D warnings  # lints (CI enforces)
cargo test --workspace                                 # all tests (CI runs on Ubuntu and macOS)
cargo test --workspace -- --ignored                    # extra tests that need npx + network
```

Try the CLI:

```bash
cargo run -q -p mcpgrader -- check --snapshot fixtures/snapshots/sloppy.json
cargo run -q -p mcpgrader -- -- npx -y @modelcontextprotocol/server-everything
cargo run -q -p mcpgrader -- batch examples/servers.toml --out /tmp/mcpgrader-batch
cargo run -q -p mcpgrader -- lock --lockfile /tmp/mcpgrader.lock -- npx -y @modelcontextprotocol/server-memory
cargo run -q -p mcpgrader -- --locked --lockfile /tmp/mcpgrader.lock -- npx -y @modelcontextprotocol/server-memory
```

[docs/testing.md](docs/testing.md) lists every suite and how to run it, the coverage numbers, which tests cover which feature, and the open gaps.

Snapshot tests use `insta`. Review the diff of every changed `.snap` file before accepting it, with `cargo insta review` or `INSTA_UPDATE=always`.

## Layout

| Crate | Role |
|---|---|
| `mcpgrader` | The `mcpgrader` binary: argument parsing, terminal rendering, exit codes |
| `mcpgrader-core` | Shared types: `Snapshot`, `Finding`, `Severity`, `Category`, and the `clean` sanitizer |
| `mcpgrader-probe` | Probes a server over stdio or Streamable HTTP (via `rmcp`) and records a `Snapshot` |
| `mcpgrader-checks` | All checks (SPEC, QUAL, SEC, PERF), the quality rubric, scoring and grading |
| `mcpgrader-report` | `Report` struct and JSON output |
| `mcpgrader-tokens` | Token counting (tiktoken, in chunks, with a byte-based fallback) |
| `mcpgrader-fixture-server` | Test-only MCP server (stdio, or Streamable HTTP with `--http <port>`) that serves tools from a JSON file |

Other places:
- `npm/` holds the npm packages: the `mcpgrader` launcher (`npm/mcpgrader`, tested with `node --test` in that directory) and the five `@mcpgrader/<platform>` binary packages. Release scripts are in `scripts/` (`bump.sh`, `npm-stage.sh`, `first-publish-npm.sh`, `semver.js`, `sync-skill.sh`).
- `skills/mcpgrader/` is the agent skill and its own release stream (`SKILL.md`, `package.json` with the version and the supported CLI range, `CHANGELOG.md`). Edit `SKILL.md` only there. `plugins/mcpgrader/` (the Claude Code plugin, listed by `.claude-plugin/marketplace.json`) holds a generated copy: run `scripts/sync-skill.sh` after changing the skill, CI runs it with `--check`. `npm/skill/` is the `@mcpgrader/skill` installer (`node --test` in that directory), staged at release time by `npm/skill/scripts/stage.js` and published by `release-skill.yml`. `fixtures/agent-demo/` is a sloppy demo server for the skill. Never put a real version in `npm/skill/package.json` (it is `0.0.0-dev` and private).
- `fixtures/snapshots/` holds hand-written and real-server snapshots used as regression tests.
- `action.yml` is the composite GitHub Action. Every input goes through `env:` and is used as `"$VAR"`, never interpolated into a `run:` script (script injection). It is tested by `.github/workflows/action-test.yml`.
- `bitbucket-pipe/` is the Bitbucket Pipe: a Docker image (`Dockerfile`, `pipe.yml`, the entry script `pipe.sh`, the pipe's own `README.md`) that wraps a released `mcpgrader`, published to `ghcr.io/mcpgrader/mcpgrader-pipe` by the `bitbucket-pipe` job of `release.yml`. `pipe.sh` follows the same input safety rules as `action.yml`: inputs arrive as environment variables, are always quoted, and are never interpolated into code (no `eval`); headers are never printed. Its tests are `bitbucket-pipe/test/pipe.test.sh` (a fake `mcpgrader` and a mock HTTP server), and `scripts/bump.sh cli` updates the image tag in `pipe.yml` and the docs. The image is built without pushing by the `bitbucket-pipe-image` CI job.
- `docs/` holds the documentation. `README.md` stays short and links to the pages with absolute GitHub URLs (crates.io and npm render it without the folder); pages inside `docs/` link to each other with relative links. `installation.md`, `usage.md`, `grading.md`, `checks.md`, `github-action.md`, `bitbucket-pipe.md`, `agent-skill.md` and `leaderboard.md` are the user guides. `rubric.md`, `calibration.md`, `design.md`, `tui.md` and `releasing.md` are reference pages. The rule table in `checks.md` is generated from the rule registry: after changing a rule, run `UPDATE_CHECKS_DOCS=1 cargo test -p mcpgrader-checks --test checks_docs` (the same test fails when the table is stale). `scripts/check-links.sh` checks every relative link and anchor in `README.md` and `docs/`, and CI runs it.

## Rules that matter

- **Probing is separate from checking.** Probe code does the I/O. Checks are pure, synchronous functions of a `Snapshot`: no network, no filesystem, no clock.
- **Never call tools, except configured fixtures under the rules in `call_fixtures`** (`mcpgrader-probe/src/call.rs`, the only code that may send `tools/call`). Fixtures come only from `[[probe.fixture]]` in a config file named with `--config`; no flag adds one, and an implicit `./mcpgrader.toml` with fixtures is a usage error. Fixtures run only against the config's own `[server]`: a target on the command line with fixtures is a usage error, and `check` ignores them. A call needs the tool listed once, an `inputSchema` that compiles and accepts the args, and two gates (`ro` = `readOnlyHint: true`, `destr` = `destructiveHint` not `false`, `idem` = `idempotentHint: true`). Destructive gate: `ro`, or `!destr`, or `--allow-destructive` (`ro` with `destructiveHint: true` also needs it). Side-effect gate: `ro`, or `idem && !destr`, or `--allow-side-effects`. Annotations are server claims, and listing a fixture is the user's authorization. Send one unmeasured warm-up call, cancel a timed-out call with `notifications/cancelled` and stop that fixture. Print the announce line, never store or print args, text content or `structuredContent` (it is `skip_serializing`), and never put an instance path or value in a message (SPEC004 and the refusals give the keyword and schema path only). Checks and grading must never trigger side effects in the server being graded.
- **HTTP requests carry a User-Agent.** Every request the probe sends to an HTTP target (rmcp transport, raw POSTs, the `OPTIONS` baseline) uses one client built by `http::build_client`, with `User-Agent: mcpgrader/<version> (+https://github.com/mcpgrader/mcpgrader)` unless `--user-agent` (global flag), `user_agent` in `[server]` or a batch server entry says otherwise. Precedence: a `User-Agent` in `--header` or `headers`, then `--user-agent`, then config, then the default. It is for HTTP targets only (a command target with one is a usage error), is not a secret, and stays out of reports and snapshots. A 401 reads "rejected the credentials" only when an auth-like header was sent (`http::has_auth_header`).
- **`mcpgrader cli` is experimental and only runs parser-level invocations.** `mcpgrader-probe/src/cli.rs` may run a target CLI only as `--help`, `-h`, `help`, `--version`, `-V`, `version`, the unknown flag `--mcpgrader-probe-unknown-flag`, no arguments (only when root help lists commands), `<parent> help <name>` and `<parent> <name> --help`. A command run through a package manager (`npx`, `uvx`, `bunx`, `pipx run`, `pnpm dlx`, `yarn dlx`) gets one unmeasured `--help` warm-up first (up to 60 s, inside the overall limit), so a download is not graded as a timeout. A command with a risky-sounding name (the `RISKY_WORDS` list) is only read through `help <name>`, never run. Every run has stdin closed, a scrubbed environment, a throwaway HOME and cwd, capped output, a timeout and its own process group that is killed on every exit path. Tests and docs use only public open-source CLIs. CLI rules live in `mcpgrader-checks/src/cli/`, are pure functions of `CliSnapshot`, and their table in `docs/checks.md` is generated by the same `checks_docs` test. Changing a CLI weight, threshold or pattern means bumping `CLI_RUBRIC_VERSION`. See [docs/cli-grading.md](docs/cli-grading.md).
- **Raw probes are read-only.** After the rmcp collection, `mcpgrader-probe` runs a short raw JSON-RPC session (`raw.rs`) in a fresh child or with plain POSTs. It may send only `initialize` and `notifications/initialized` (legacy), `server/discover`, `tools/list`, and `resources/read` of `mcpgrader-nonexistent://probe`. Never `tools/call` or `ping`. The HTTP baseline is one series of up to 5 `OPTIONS` requests (not JSON-RPC) that carries the user's headers. A failure is a note, never an error, and never changes the exit code or the grade cap. `--no-raw` turns it off. A stdio command with an `mcp-remote` argument gets no raw probe (a note says so), because a second start opens another login session. Server strings in `Snapshot.raw` are stored as received and cleaned only when printed.
- **Timing probes.** A package-manager command (`npx`, `uvx`, `bunx`, `pipx run`, `pnpm dlx`, `yarn dlx`) is started once for a warm-up (one `initialize`, then stopped) before the measured start, so the server is started twice and its startup side effects happen twice. `docker run` and any command with an `mcp-remote` argument (its startup opens OAuth flows) are never warmed up and get no raw probe, and other commands are never warmed up either. An `mcp-remote` command waits up to `total_timeout` for the server to start instead of 15 s, so a first login can finish. `lock` never warms up. `scan --grade` and `batch` warm up unless `--no-warmup` (`scan`) or `no_warmup = true` (`batch` `args`) is set. The warm-up counts inside `total_timeout`. For HTTP, `tools/list` is timed 5 times and PERF002 subtracts a baseline: the minimum of up to 5 HTTP `OPTIONS` requests (no JSON-RPC), capped at 1000 ms, all under one 5 s timeout that counts inside `total_timeout`, stopping at the first request that times out.
- **MIG rules** live in `mcpgrader-checks/src/migration.rs`, in `Category::Migration`. Bump `MIGRATION_RULES_VERSION` when one changes. For a legacy server every MIG finding is `info` and is left out of the Spec score.
- **Stay offline.** No network access during checks. `jsonschema` is built without remote `$ref` resolution. Keep it that way.
- **Sanitize server text.** Every string that comes from a server and reaches the terminal goes through `mcpgrader_core::clean`.
- **JSON report text is cleaned, snapshots are verbatim.** `Report::new` runs `clean` (no truncation) over the server name, version, protocol version, tool names and finding `tool`/`fix`/`pointer`; snapshot files keep server text exactly as received.
- **Avoid false positives.** Security heuristics say "suspicious", never "malicious". Add a regression case to `fixtures/snapshots/false_positives.json` whenever you tighten a rule. Popular real servers must not be misgraded.
- **Version the rules.** Changing a weight, threshold or pattern means bumping `RUBRIC_VERSION`, `SECURITY_RULES_VERSION` or `PERF_RULES_VERSION`.
- **SEC008 is a registry no-op.** It needs a lockfile, so its findings come from `run_checks_locked`; the registry entry only serves `--disable` validation and metadata.
- **No `unsafe`.** The workspace forbids it.
- **Kill the whole process group.** Child servers run in their own process group, and every exit path kills that group.
- **Header values and URL query strings are secrets; userinfo in URLs is rejected.** `--header` values and URL queries never go into reports, snapshots, error messages or debug logs (use `redact_url`, and `scrub` on error text). Keep `ProbeOptions`'s redacting `Debug`, and use rustls (never native-tls) so builds need no system OpenSSL.
- **Config precedence.** `mcpgrader.toml` (`--config`, else `./mcpgrader.toml`, none with `--no-config`) holds defaults. A command line flag always overrides it, and lists such as `disable` are the union. A target on the command line replaces `[server]` completely. `check --snapshot` ignores `[server]`. `batch` ignores the config. Config header values are secrets, and config errors never echo values. Severity overrides run through `apply_overrides` before scoring and are recorded in the report as `severityOverrides`, with each changed finding keeping its `defaultSeverity`. Overrides and a config-supplied `fail_under` must stay visible in every output format. A `./mcpgrader.toml` found automatically is an implicit config (`ConfigSource::Implicit`): it prints a stderr notice when it supplies `[server]`, and it may not use `${VAR}` in `[server]` values or lower a `SEC*` severity (usage error). Only `--config` allows those. Every config boolean needs a CLI way to turn it off (`lock.locked` has `--no-locked`). Rule ids that differ only in case in `severity` or `disable` are a usage error. `batch` deletes a server's old `snapshot.json`, `report.json`, `report.md` and `error.txt` before grading it.
- **`scan` trust levels.** User-level files (the clients' own configs in the home directory, and anything named with `--source`) are started by `scan --grade`. Project-level files in the current directory (`.mcp.json`, `.cursor/mcp.json`, `.vscode/mcp.json`) are only started with `--project`. Env and header values never reach any output, command args are redacted with `redact_args` wherever recorded, and `${...}` placeholders are skipped, never expanded from the environment.
- **Exit codes:** 0 ok, 1 below `--fail-under`, 2 probe failed, 3 usage error, 4 internal error, 130 interrupted.

## Git and PRs

- Work on a branch. Never commit directly to `main`.
- One focused PR at a time. PRs are squash-merged after review and green CI.
- PR titles and commit messages describe the change itself. Roadmap milestones are called "phases".
- Releases: run `scripts/bump.sh cli patch|minor|major|pre|<version>` (or `skill ...` for the agent skill, released by `release-skill.yml`) and merge its PR. `tag-release.yml` then tags the commit once the required checks pass on `main` (non-required macOS jobs never hold it back), and `release.yml` builds the binaries, publishes the GitHub release, the npm packages and the crates (after one approval of the `release` environment). Never commit a real version into `npm/`: the packages carry `0.0.0-dev` and `scripts/npm-stage.sh` stamps them. See `docs/releasing.md`.
- **A release does not reach the leaderboard on its own.** [mcpgrader/leaderboard](https://github.com/mcpgrader/leaderboard) builds its site and grades with the version pinned in its `mcpgrader.version` (a tag and the sha256 of the extracted linux x86_64 binary), and nothing updates that pin automatically. After a release that changes `mcpgrader site` output or grading, open a "Pin mcpgrader X.Y.Z: ..." PR in the leaderboard (see [Update the leaderboard pin](docs/releasing.md#update-the-leaderboard-pin)). Until it is merged and the next daily run has deployed, the live site shows the old version. Do not call a site change shipped before that.
