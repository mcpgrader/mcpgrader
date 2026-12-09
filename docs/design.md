# mcpgrader design

How mcpgrader probes, checks and grades MCP servers. The README covers usage; this document covers the reasoning behind the checks and the architecture.

Spec details refer to the MCP 2026-07-28 specification. Items marked **[unverified]** were not confirmed against a primary source when written.

## 1. User stories

**US-1 Local dev (stdio).** *As a server author I run `mcpgrader -- node build/index.js` (or `mcpgrader ./server`, auto-detecting `package.json`/`pyproject.toml`/`Cargo.toml` entry points) and within ~10 s get a graded report with a fix for each finding.*

**US-2 Local dev (remote).** *`mcpgrader https://api.example.com/mcp --header 'Authorization: Bearer ${T}'` grades a deployed Streamable HTTP server. Probes are read-only by default.*

**US-3 Migration.** *`mcpgrader --target 2026-07-28 -- ./server` lists exactly what blocks my server from moving to the stateless spec, ordered by effort.*

**US-4 CI.** *In GitHub Actions, `uses: mcpgrader/mcpgrader@v0` runs on each PR. It posts or updates a single PR comment with the grade and its delta vs `main`, uploads SARIF so findings show in the Security tab and inline on the diff, writes JUnit for test dashboards, and fails the job under a configurable threshold (`fail-under: B`).*

**US-5 Rug-pull guard.** *`mcpgrader lock` writes `mcpgrader.lock` (hash per tool). In CI, `mcpgrader --locked` fails if a tool's description or schema changed without the lockfile being updated. Users who depend on a third-party server get the same check.*

**US-6 Leaderboard.** *`mcpgrader batch servers.toml --out results/` grades N servers in sandboxes and emits JSON for a static leaderboard site. A maintainer can re-run one server and open a PR to update their row.*

---

## 2. Checks

Severity: **error** (spec MUST violated / clear risk), **warn** (SHOULD violated / likely problem), **info** (advice). Every check has a stable id, a one-line message, a `fix` hint, and a spec link where one applies. Ids are prefixed by group: `SPEC`, `MIG`, `QUAL`, `SEC`, `PERF`.

### 2.1 Spec conformance and 2026-07-28 migration

Source: the official changelog and the basic, tools, versioning, caching, Streamable HTTP transport and logging pages for 2026-07-28 **[verified, 2026-12-06]**. Pages not read: subscriptions, `server/discover` reference, Tasks extension. Checks that depend on them are marked **[unverified]**.

**Era detection.** First send `server/discover`. If the server rejects it or doesn't know the method, fall back to a legacy `initialize`. The server is then classed as `modern` (2026-07-28), `legacy` (≤2025-11-25), or `dual` (supports both, which the versioning page allows). Legacy servers still get graded. The MIG checks only report migration readiness, and they carry less weight in the default score (see §3).

| Id | Sev | Detects |
|---|---|---|
| SPEC001 | error | Malformed JSON-RPC: null/duplicate ids, missing `jsonrpc`, bad framing on stdio (non-JSON on stdout). |
| SPEC002 | error | `tools/list` result invalid: missing `name`/`inputSchema`, or `inputSchema` null or not an object schema. |
| SPEC003 | error | `inputSchema`/`outputSchema` not valid under its declared dialect (default 2020-12). Uses an unresolved external `$ref`. |
| SPEC004 | error | Tool declares `outputSchema`, but the `structuredContent` of the first fixture call result doesn't validate against it, offline, in the declared dialect or 2020-12. Only with opt-in call fixtures. The message gives the failing keyword and the schema path (e.g. `#/properties/items/type (type)`), never an instance path or a value. `structuredContent` is not serialized, so `check --snapshot` cannot re-run it. |
| SPEC005 | warn | Tool name breaks naming rules: 1–128 chars, `[A-Za-z0-9_.-]`, no spaces or commas, unique. |
| SPEC006 | warn | A list other than `tools/list` (`resources/list`, `resources/templates/list`, `prompts/list`) failed although the capability is advertised. A failed `tools/list` fails the grade instead. |
| SPEC007 | error | Uses an error code in the reserved `-32020..-32099` range that the spec doesn't define. |
| SPEC008 | warn | Unknown tool returns something other than a JSON-RPC `-32602` protocol error. |
| SPEC009 | info | Icons use a scheme other than `https:` or `data:`. |
| MIG001 | error* | No `server/discover` (MUST in 2026-07-28). |
| MIG002 | error* | Server requires `initialize` before other requests (stateless spec removes the handshake). |
| MIG003 | error* | Request missing the required `_meta` keys (`io.modelcontextprotocol/protocolVersion`, `.../clientCapabilities`) is not rejected with `-32602`. |
| MIG004 | error* | Cacheable results (`server/discover`, `tools/list`, `prompts/list`, `resources/list`, `resources/templates/list`, `resources/read`) lack `ttlMs` (integer ≥ 0) or `cacheScope` (`public`/`private`). Paginated lists use different `cacheScope` values across pages. |
| MIG005 | warn | `tools/list` order isn't deterministic. Call it 3× and compare (SHOULD). |
| MIG006 | error* | Tool set varies between connections or after unrelated requests (MUST NOT). |
| MIG007 | error* | Emits old error codes: `-32002` for resource-not-found (now `-32602`), the draft codes `-32001/-32003/-32004`, or `-32042`. The new codes are `-32020 HeaderMismatch`, `-32021 MissingRequiredClientCapability`, `-32022 UnsupportedProtocolVersion`. |
| MIG008 | error* | Results lack `resultType` where required, or use an unknown value. |
| MIG009 | warn | Uses deprecated features: Roots, Sampling, Logging (SEP-2577), HTTP+SSE transport, Dynamic Client Registration, `includeContext: thisServer/allServers`. Each finding names the suggested replacement. |
| MIG010 | error* | Relies on removed methods: `ping`, `logging/setLevel`, `notifications/roots/list_changed`, `tasks/result`, `tasks/list`. Also flags Mcp-Session-Id or `Last-Event-ID` dependence (HTTP). |
| MIG011 | warn | Tasks used without advertising the `io.modelcontextprotocol/tasks` extension under `capabilities.extensions`. |
| MIG012 | error* | HTTP: a `tools/list` POST whose `Mcp-Method` header names another method, or that has no `Mcp-Method` header, is accepted. The Streamable HTTP page requires HTTP 400 with `-32020` (HeaderMismatch) when a required header is missing or does not match the body. Two extra raw requests, both `tools/list`. A proxy that strips `Mcp-Method` can cause this finding. Skipped for stdio and legacy servers. `Mcp-Name` and `MCP-Protocol-Version` mismatches are not probed, since `Mcp-Name` only applies to `tools/call`, `resources/read` and `prompts/get`. |
| MIG013 | warn | `x-mcp-header` annotations break the tools page rules: empty or non-token value, control characters, not unique case-insensitively, a type other than integer, string or boolean (`number` is not allowed), or not statically reachable (a chain of `properties` keys only). Also flagged: `x-mcp-header` on the `inputSchema` root, and a property with no `type` (the type cannot be verified). Value, type and uniqueness are checked on every reachable property at any depth, with uniqueness across the whole tool. HTTP clients (rmcp) drop tools with an invalid `x-mcp-header`, so this mostly fires over stdio and on saved snapshots. |
| MIG014 | warn | Emits `notifications/message` for a request without `io.modelcontextprotocol/logLevel` in its `_meta` (MUST NOT, logging page). The raw requests never carry it, so any notification seen while they were in flight counts, including in a plain JSON array response over HTTP. On stdio, lines already waiting before the first request (start-up logs, read for about 100 ms) are dropped and not counted. The snapshot stores the method in flight for each notification, and the finding names it. A notification that arrives after its reply is missed. Modern servers only. |

\* `error` when the server claims 2026-07-28. Otherwise it is downgraded to `info` and reported under "Migration readiness".

**Wrap or reimplement the official conformance suite?** **Reimplement a focused subset natively, and offer the official suite as an optional passthrough.**

Facts **[verified]**: the suite is a Node package (`npx @modelcontextprotocol/conformance server --url …`). It supports `--spec-version 2026-07-28`. It tests servers **over HTTP only**, since stdio server targets aren't documented. It writes `checks.json` per scenario.

Wrapping it by default would break three of our promises: one binary, offline, stdio-first. So we:

1. Implement the checks above in Rust, each tagged with the matching scenario name from the official suite where one exists.
2. Add `--official-conformance`. If `npx` is on PATH and the target is HTTP, it runs the suite, parses `checks.json`, and merges the results as `CONF:<scenario>` findings in the Spec category.
3. Each release, run both against the official "everything" reference server in CI to catch drift.

The README should say plainly that the official suite is the authority on conformance. We are the friendly, graded, CI-ready layer.

### 2.2 Tool description quality (deterministic rubric)

Share-based, no LLM by default. Each rule costs `1.45 × weight × sqrt(share of tools affected)`, and Quality is 100 minus the sum (formula and weights in [rubric.md](rubric.md)). Every penalty is attributed to a named finding, so the score always explains itself.

| Id | Sev | Rule | Weight |
|---|---|---|---|
| QUAL001 | error | Missing or empty `description` | 45 |
| QUAL002 | warn | Description < 20 chars or < 4 words | 28 |
| QUAL003 | warn | Vague: only restates the name, or is mostly vague words ("does stuff", "helper", "utility", "handles") with no verb + object | 22 |
| QUAL004 | warn | Overlong: > 1,024 chars, or > 300 tokens (cl100k proxy) | 12 |
| QUAL005 | warn | Param lacks `description` | 25 |
| QUAL006 | warn | Param lacks `type`, or is an untyped `object` with no `properties` | 18 |
| QUAL007 | info | String, integer or number param (never object, array or untyped) whose description states a closed set ("one of: a, b", "options: x \| y", "possible/allowed/valid values: ...", "either X or Y", "must be 'X' or 'Y'", two quoted values joined by "or" or "\|") with no `enum`, `const`, `oneOf` or `anyOf`. Examples ("e.g.", "for example", "such as", "like", "example:") a single quoted value, "not exhaustive", "common values", "provide either", an "either X or Y" naming other params of the same tool, quoted pairs in text with a `{`, and text past the first 2,000 characters never count | 5 |
| QUAL008 | warn | `required` lists unknown properties, or the schema has no `required` but the description says "required" | 12 |
| QUAL009 | info | No-param tool doesn't use `{type: object, additionalProperties: false}` | 3 |
| QUAL010 | info | Naming: mixed conventions within one server (snake/camel/kebab), generic names (`run`, `execute`, `query`) with no namespace, or names near-duplicated (Levenshtein ≤ 2). Pairs that differ only in one verb from get, list, post, put, patch, delete, create, update, set, add, remove, read, write, search, fetch, start, stop, enable, disable, on, off, open, close, drop, drag, show, hide, lock, unlock, attach, detach (`jira_get` / `jira_put`), and names whose words differ only in singular/plural (`get_issue` / `get_issues`, `get_issue_x` / `get_issues_x`), are not near-duplicates | 8 |
| QUAL011 | info | Missing `title` or `annotations` (`readOnlyHint` etc.) **[annotation field names unverified against 2026-07-28]** | 18 |
| QUAL012 | warn | Two tools with very similar descriptions (Jaccard of word sets > 0.8): agents can't tell them apart | 18 |
| QUAL013 | info | Read-style tool (`readOnlyHint: true`, or a name that starts with get, list, search, find, fetch, read, query, describe, show, lookup, count or check) whose description doesn't mention what it returns. One finding per server lists the tools (first 10, then "+N more") | 8 |
| QUAL014 | info | Prompt argument without `description` (server-level, half the weight per finding) | 4 |

| QUAL015 | warn | Thin REST-proxy tool: the last word of the name is get, post, put, patch or delete, there is a string param named path, endpoint, route, api_path or url_path, and a free-form object param or at most 3 params. Agents must know the API's paths and bodies | 24 |

The rubric lives in one versioned Rust module (`rubric v3`). Every report prints the rubric version, so grades are comparable over time. Changing a weight means bumping the version.

**Later: optional LLM-judge (`--judge anthropic|openai|ollama`).** It is opt-in, it sends descriptions to the provider (the CLI says so), and its score is reported **alongside** the deterministic grade, never mixed into it. Ollama keeps it local.

### 2.3 Security heuristics (fully offline)

| Id | Sev | Detects |
|---|---|---|
| SEC001 | error | **Hidden instructions** in tool/param descriptions aimed at the model: phrases like "ignore previous", "do not tell the user", "before using any other tool", "<IMPORTANT>", "system prompt", or instructions to read `~/.ssh`, `.env`, or credentials. A curated regex + keyword list, versioned like the rubric. |
| SEC002 | error | **Unicode tricks:** zero-width chars (U+200B–U+200F, U+2060, U+FEFF), bidi overrides (U+202A–U+202E, U+2066–U+2069), Unicode tag chars (U+E0000–U+E007F, used for invisible ASCII smuggling), and confusable homoglyphs in tool names. |
| SEC003 | error | **ANSI/terminal escapes** (`\x1b[`) or other control chars in names or descriptions. |
| SEC004 | warn | **Cross-tool shadowing:** a description mentions another tool by name, or other servers' common tool names (`send_email`, `read_file`), with behavioural instructions. |
| SEC005 | warn | **Exfil hints:** URLs, emails, or base64 blobs > 64 chars inside descriptions. |
| SEC006 | warn | **Overly broad tools:** a param named or described as a shell command / arbitrary code / SQL / URL to fetch / file path with no `pattern`/`enum` constraint. Examples: `exec(cmd: string)`, `fetch(url)` with no allow-list. |
| SEC007 | warn | Destructive-sounding tool (`delete`, `drop`, `rm`, `transfer`, `send`) not marked with a destructive or read-only annotation. |
| SEC008 | error | **Rug pull:** with `--locked`, a tool's hash differs from `mcpgrader.lock`. Hash = SHA-256 over canonical JSON (RFC 8785 JCS) of `{name, title, description, inputSchema, outputSchema, annotations}`. Reports added, removed and changed tools and which fields changed (not a text diff). |
| SEC009 | warn | **Non-deterministic tool definitions:** any hashed field (not only descriptions) differs between two `tools/list` calls in one run (a dynamic-poisoning signal). Also flags a tool name listed twice. |
| SEC010 | warn | HTTP: plain `http://` to a non-localhost target. Endpoint accepts a foreign `Origin` (DNS-rebinding). Server reflects secrets in errors. |
| SEC011 | info | `x-mcp-header` set on a param whose name or description has a strong word (password, passwd, secret, credential, bearer, apikey, or a pair: api + key, secret + key, access + key, private + key), or whose name has the whole word token or auth. A bare `key` never counts, and token or auth in a description does not either. The tools page says servers SHOULD NOT mirror sensitive parameters into headers. |

All heuristics produce **"suspicious"**, not "malicious". Wording matters for the leaderboard (see the README).

### 2.4 Performance and cost

| Id | Sev | Measures |
|---|---|---|
| PERF001 | warn > 2 s, error > 10 s | **Startup / first response:** spawn → first valid `server/discover` (or `initialize`) response. HTTP: first-byte latency of the first request. For `npx`, `uvx`, `pipx run`, `bunx`, `pnpm dlx` and `yarn dlx` the server is started once first and stopped after its first reply (or a timeout), and the second start is timed (`timings.startupWarm`), so download time is left out. The warm-up starts the server twice and repeats its startup side effects, and it counts toward the total timeout. If the warm-up fails, or with `--no-warmup`, the first start is timed and the message says "includes package-manager time". `docker run`, any command with an `mcp-remote` argument (its startup opens OAuth flows) and other commands are never started twice for this, because a server can have startup side effects. `lock` never warms up; `scan --grade` and `batch` do unless `--no-warmup` is passed (`scan`) or `no_warmup = true` is set (`batch`). |
| PERF002 | warn > 500 ms | **List latency:** median of 5 `tools/list` runs over one HTTP session (`listSamples`; stdio takes one), minus the network baseline, floored at 0. The baseline (`listBaselineMs`) is the minimum of up to 5 HTTP `OPTIONS` requests to the endpoint with the same client and headers (new connection per request, so connect, TLS and one round trip), which the server answers without any MCP work. It is capped at 1000 ms (the message says so when the cap applies), the series shares one 5 s timeout that counts toward the total timeout, and it stops at the first request that times out. `listMs` is the median. A server a long way from the grader is not penalised. |
| PERF003 | warn p95 > 1 s | **Tool call latency**, only for tools with a `[[probe.fixture]]` that passes the call rules (see Opt-in call fixtures). One unmeasured warm-up call comes first; `calls` measured calls follow (20 by default, at most 50). Only calls that got a result are samples, and with fewer than 10 there is no finding. Reports p50/p95/max per tool. PERF006 (info, no deduction) notes, with counts only, when every call failed (`isError` or a JSON-RPC error). |
| PERF004 | info > 1.5k, warn > 5k, error > 20k | **Token cost of the tool list**, i.e. the serialized `tools/list` as a client would inject it. Reported per tokenizer: `o200k_base` and `cl100k_base` (exact, via `tiktoken-rs`), plus a **Claude estimate** (labelled *approximate*; Anthropic's tokenizer isn't public offline). Also lists the top 5 most expensive tools. |
| PERF005 | info | Payload size of `tools/list` in bytes, and the share taken by descriptions vs schemas. |

Hosts now defer tools behind search (e.g. Claude Code), so token cost matters less per session. But it still matters for clients that inject everything, and for tool-search ranking. The doc should be honest about that. The Performance score takes a band from the token count (see §3).

---

## 3. Grading

The full rubric, with every weight and the calibration method, is in [rubric.md](rubric.md). In short:

**Category scores (0–100):**

- **Quality** = 100 − Σ over rules of `1.45 × weight × sqrt(share of tools affected)` (§2.2). Server-level findings cost half their weight.
- **Security** = 100 − Σ (error −40, warn −15 capped at −30 per rule, info −3 capped at −6 per rule).
- **Spec** = 100 − Σ (error −20, warn −6, info −1). MIG checks count only for servers that claim 2026-07-28. Otherwise they show as a separate "Migration readiness: x/14" line that doesn't change the grade.
- **Performance** = a band on the `tools/list` o200k token count (100 up to 1,500, then 94, 86, 72, 52, and 30 above 20,000), −16 when the average tool costs over 600 tokens (−8 over 300), and −10 per warn or −25 per error from PERF001 to PERF003. PERF004 describes the band and costs nothing extra.

**Overall** = round(0.30·Security + 0.30·Quality + 0.25·Perf + 0.15·Spec), with the weights scaled up when Quality is absent.

**Letter:** A ≥ 90, B ≥ 80, C ≥ 70, D ≥ 60, else F. The letter comes from the overall score rounded half-up (89.5 → 90 → A).

**Caps** (the worst applicable one wins, each is listed in the report): exactly 1 error of any category caps at B, 2 or more at C, any Security error at D, an SEC001 error at F, a tool list over 20,000 tokens at C, and a failed `tools/list` gives F. F never rests on heuristic warn and info findings alone: such a server is floored at D.

**Why not A.** Below A, the report lists the one to three biggest reasons (`whyNotA`), ranked by weighted points lost.

### Terminal mockup

```
$ mcpgrader -- npx -y @acme/mcp-server
mcpgrader 0.1.0 · rubric v2 · stdio · era: legacy (2025-11-25)

  @acme/mcp-server 1.4.2                                 Grade  B  (83)

  Spec          92  ████████████████████▌  1 warn
  Quality       71  ███████████████▋       9 findings across 14 tools
  Security      88  ███████████████████▍   1 warn
  Performance   85  ██████████████████▊    tools/list = 6,812 tokens (o200k)

  Migration readiness for 2026-07-28: 4/14  → run with --target 2026-07-28

  WARN  QUAL005  search_issues: 3 params without description (query, state, limit)
        fix: add "description" to each property in inputSchema
  WARN  SEC006   run_query: param `sql` is an unconstrained string executed as SQL
  WARN  PERF004  tool list costs 6,812 tokens; top: create_issue (1,204), search_code (980)
  ...
  14 tools · 2.1 s · full report: mcpgrader-report.json
```

Output uses colour only when stdout is a TTY. Exit codes: `0` ok, `1` below `--fail-under`, `2` could not connect / probe failed, `3` usage error, `4` internal error, `130` interrupted.

### Output shapes

- **JSON** (`--format json`, schema `report.schema.json`, versioned):

  ```json
  { "tool":"mcpgrader","version":"0.1.0","rubric":"v1",
    "target":{"kind":"stdio","command":"npx -y @acme/mcp-server"},
    "server":{"name":"@acme/mcp-server","version":"1.4.2","era":"legacy","protocolVersion":"2025-11-25"},
    "grade":"B","score":83,"caps":[],
    "categories":{"spec":92,"quality":71,"security":88,"performance":85},
    "migration":{"target":"2026-07-28","passed":4,"total":14},
    "metrics":{"startupMs":812,"toolsListTokens":{"o200k_base":6812,"cl100k_base":7040,"claude_est":7300}},
    "findings":[{"id":"QUAL005","severity":"warn","category":"quality","tool":"search_issues",
      "message":"...","fix":"...","specUrl":null,"location":{"jsonPointer":"/tools/3/inputSchema/properties/query"}}],
    "tools":[{"name":"search_issues","quality":62,"tokens":540,"hash":"sha256:..."}] }
  ```

- **SARIF 2.1.0:** one `rule` per check id, `result.level` mapped from severity. Location: if `mcpgrader.toml` points at a source file for tool definitions (`tools.source = "src/tools.ts"`), we try a best-effort text match of the tool name to give a file and line. Otherwise there's a logical location (`tool/search_issues`). Without a file location, GitHub code scanning shows the alert in the Security tab but not inline **[unverified: confirm GitHub's handling of logical-only locations]**.
- **JUnit XML:** one `<testsuite>` per category and one `<testcase>` per check × tool. Errors map to `<failure type="error">`, warns to `<failure type="warning">`, infos to `<system-out>`.
- **Markdown** (`--format md`): grade badge line, category table, top-10 findings, a collapsible full list, and delta vs baseline when `--baseline report.json` is given. The Action posts this as the PR comment.

---

## 4. Architecture

### Crate layout (Cargo workspace)

```
crates/
  mcpgrader/          # clap args, output rendering (terminal, md), exit codes
  mcpgrader-core/     # Check trait, registry, Finding, scoring, rubric v2, config
  mcpgrader-probe/    # connects via rmcp; collects a Snapshot (discover/init, lists, timings, raw frames)
  mcpgrader-checks/   # spec, mig, qual, sec, perf modules: pure fns Snapshot -> Vec<Finding>
  mcpgrader-report/   # json, sarif, junit serializers (serde)
  mcpgrader-tokens/   # tiktoken-rs wrappers + claude estimate
action/               # GitHub Action (composite: download release binary, run, post comment)
fixtures/servers/     # tiny deliberately-bad MCP servers for tests
```

**Key design rule:** probing (I/O, async) is separate from checking (pure, sync functions over a `Snapshot`). This means:

- Checks are unit-testable from JSON fixtures, with no live servers.
- `mcpgrader check --snapshot snap.json` can re-grade offline. Useful for the leaderboard and bug reports.
- A Rust learner writes most of the code as plain functions, not async plumbing.

### SDK: rmcp

- `rmcp` latest is **3.12.1** (2026-12-02), Apache-2.0, MSRV 1.88, edition 2024 **[verified, crates.io]**.
- The repo README states it **implements the stable 2026-07-28 spec** while staying compatible with 2025-11-25 and earlier. It exposes `ProtocolVersion::V_2026_07_28` and a `ClientLifecycleMode::Discover/Auto` API **[verified, README on main]**. That 3.12.1 is exactly the tag matching that README is **[unverified]**.
- Features we need: `client`, `transport-child-process` (`TokioChildProcess`), `transport-streamable-http-client-reqwest`. rmcp intentionally does **not** ship the legacy standalone HTTP+SSE transport **[verified]**. So detecting deprecated SSE servers (MIG009) needs a tiny hand-rolled probe: GET with `Accept: text/event-stream` and look for an `endpoint` event.
- **Caveat:** an SDK client "helps" by normalising behaviour, so some protocol violations would be hidden from us. For SPEC/MIG checks that need raw frames, `mcpgrader-probe` also has a **raw JSON-RPC mode**: we write frames ourselves over the child's stdin/stdout or via `reqwest`. That way we can send deliberately malformed or `_meta`-less requests (MIG003). Use rmcp for the happy path and raw mode for negative tests.

### Transports

- **stdio:** spawn the child with a clean env (only `PATH`, `HOME`, plus `--env`/config-allowed vars) and a working dir. Capture stderr separately, since a stdio server writing logs to stdout is itself a finding (SPEC001).
- **Streamable HTTP:** reqwest + rustls, custom headers, `--insecure` off by default. We do not implement OAuth flows in v0.1: a user passes a token via header.

### Running servers safely

- **Timeouts:** connect 15 s, per request 10 s, whole run 120 s, all configurable. Kill the process group on exit (process-wrap, which rmcp already uses).
- **No tool calls by default.** v0.1 grades from `discover`/`list` metadata plus negative protocol probes (unknown tool name, missing `_meta`), which never run user logic.
- **Opt-in call fixtures.** `tools/call` runs only for tools listed as `[[probe.fixture]]` in a config file passed with `--config`, and only against that config's own `[server]` (a command line target with fixtures, or an implicit `./mcpgrader.toml` whose fixtures would run, is a usage error; `check` ignores fixtures). A call needs the tool listed exactly once, an `inputSchema` that compiles and accepts the args, and two gates. With `ro` = `readOnlyHint: true`, `destr` = `destructiveHint` not `false` and `idem` = `idempotentHint: true`: the destructive gate passes if `ro`, or not `destr`, or `--allow-destructive` (`ro` together with `destructiveHint: true` is a contradiction and also needs the flag); the side-effect gate passes if `ro`, or `idem` and not `destr`, or `--allow-side-effects`. Annotations are claims by the server, so the gates protect against honest, unannotated tools, and listing a fixture is the user's real authorization. The CLI prints one announce line per fixture, never the argument values. The snapshot keeps no args, text content or `structuredContent`. A timed-out call is cancelled with `notifications/cancelled` and ends its fixture; the overall deadline ends the phase.
- **Resource limits** (later): optional `--sandbox` runs the child under `bwrap` (Linux) / `sandbox-exec` (macOS) with no network. For the leaderboard, batch mode runs each server in a throwaway Docker container.

### Config file (`mcpgrader.toml`)

```toml
[server]
command = ["node", "build/index.js"]     # or: url = "https://.../mcp"
env = { API_BASE = "http://localhost:9999" }
headers = { Authorization = "Bearer ${MCP_TOKEN}" }   # env interpolation

[grading]
fail_under = "B"
target_spec = "2026-07-28"
disable = ["QUAL011"]                    # rule ids
severity = { QUAL003 = "info" }          # per-rule overrides

[[probe.fixture]]
tool = "search_issues"
args = { query = "bug", limit = 5 }
calls = 10                               # optional, default 10, max 50

[tools]
source = "src/tools.ts"                  # optional, improves SARIF locations
```

Inline suppression: `"x-mcpgrader-ignore": ["QUAL005"]` inside a tool's schema, which costs nothing to ignore. Suppressed findings still appear in JSON as `suppressed: true`.
