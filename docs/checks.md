# Checks

Every rule mcpgrader runs (the experimental `mcpgrader cli` rules are at the [end](#cli-rules-experimental)). Checks are pure functions of what the server advertises, so they never call a tool. Each finding carries a `fix`, and `--disable <ID>` skips a rule. Security heuristics say "suspicious", never "malicious". A rule's severity can be changed in `mcpgrader.toml` (see [Usage](usage.md#config-file)). Weights and caps are in [Grading](grading.md).

## Groups

| Group | What it looks at | Rules |
|---|---|---|
| SPEC | Tool names, input and output schemas | SPEC002 to SPEC006 |
| QUAL | Descriptions, parameters, naming, annotations | QUAL001 to QUAL015 |
| SEC | Hidden instructions, suspicious Unicode, control characters, tool shadowing, exfiltration hints, command-like parameters, destructive tools without hints, plain HTTP, changed tools, secret-looking parameters mirrored into HTTP headers | SEC001 to SEC011 |
| PERF | Response time, tool call latency (opt-in) and the token cost of `tools/list` | PERF001, PERF002, PERF003, PERF004, PERF005, PERF006 |
| MIG | Readiness for MCP 2026-07-28 | MIG001 to MIG005, MIG007, MIG008, MIG009, MIG011 to MIG014 |

## Rule table

The table is generated from the rule registry in `crates/mcpgrader-checks/src/lib.rs`, so it cannot drift from the code. Severity is the default: a check may lower it for special cases, and the config can override it. The registry holds no examples or fixes, so those are in each finding's `fix` field and in the notes below.

<!-- BEGIN GENERATED RULE TABLE (UPDATE_CHECKS_DOCS=1 cargo test -p mcpgrader-checks --test checks_docs) -->

| Rule | Group | Default severity | What it checks | Spec |
|---|---|---|---|---|
| `SPEC002` | SPEC | error | Tool needs a string `name` and an object `inputSchema` with root type object | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `SPEC003` | SPEC | error | inputSchema/outputSchema must be valid JSON Schema and use only local `$ref`s | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `SPEC004` | SPEC | error | structuredContent from a fixture call must conform to the tool's outputSchema (only with opt-in call fixtures) | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `SPEC005` | SPEC | warn | Tool name must be 1 to 128 characters of A-Z a-z 0-9 _ . - and unique | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `SPEC006` | SPEC | warn | A prompts or resources list failed although the capability is advertised (a failed tools/list fails the grade instead) |  |
| `QUAL001` | QUAL | error | Tool has a missing or empty description | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL002` | QUAL | warn | Description is shorter than 20 characters or 4 words | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL003` | QUAL | warn | Description only restates the name or is mostly vague words | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL004` | QUAL | warn | Description is longer than 1,024 characters | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL005` | QUAL | warn | Parameter has no description | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL006` | QUAL | warn | Parameter has no type, or is an untyped object with no properties | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL007` | QUAL | info | Parameter lists its options in text instead of using `enum` | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL008` | QUAL | warn | `required` names unknown properties, or is missing though a description says "required" | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL009` | QUAL | info | Tool with no parameters does not use `additionalProperties: false` | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL010` | QUAL | info | Mixed naming conventions, generic names or near-duplicate names across tools | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL011` | QUAL | info | Tool is missing a `title` or `annotations` | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL012` | QUAL | warn | Two tools have nearly identical descriptions | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL013` | QUAL | info | Description does not say what the tool returns | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL014` | QUAL | info | Prompt argument has no description | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `QUAL015` | QUAL | warn | Thin REST-proxy tool: an HTTP verb name with a `path` param and free-form or few params | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `SEC001` | SEC | error | Suspicious hidden instructions aimed at the model in names or descriptions |  |
| `SEC002` | SEC | error | Suspicious Unicode: tag characters, bidi overrides, invisible characters, or lookalike letters in a tool name |  |
| `SEC003` | SEC | error | ANSI escapes or other control characters in names or descriptions |  |
| `SEC004` | SEC | warn | Description tells the model to call, use or ignore another tool (shadowing) |  |
| `SEC005` | SEC | warn | Description tells the model to send data to a URL or email address, or contains long base64 strings (exfiltration hints) |  |
| `SEC006` | SEC | warn | Unconstrained string parameter that looks like a shell command, code, script or SQL |  |
| `SEC007` | SEC | info | Destructive-sounding tool without a destructiveHint or readOnlyHint annotation |  |
| `SEC008` | SEC | error | With --locked: a tool was added, removed or changed since mcpgrader.lock was written (rug pull) |  |
| `SEC009` | SEC | warn | Tool definitions differ between two tools/list calls in the same run, or a tool name is listed twice |  |
| `SEC010` | SEC | warn | Unencrypted HTTP to a remote host (localhost is exempt) |  |
| `SEC011` | SEC | info | `x-mcp-header` mirrors a parameter that looks like a secret into an HTTP header |  |
| `PERF001` | PERF | warn | Server takes over 2 s (warn) or 10 s (error) to answer its first request |  |
| `PERF002` | PERF | warn | tools/list takes over 500 ms beyond the network round trip |  |
| `PERF003` | PERF | warn | Tool call p95 latency is over 1 s (only with opt-in call fixtures) |  |
| `PERF004` | PERF | info | tools/list costs over 1,500 tokens (info), 5,000 (warn) or 20,000 (error) in o200k_base |  |
| `PERF005` | PERF | info | tools/list payload is over 20 KB: shows the description and schema share |  |
| `PERF006` | PERF | info | Every fixture call to a tool failed (isError or a JSON-RPC error): the fixture arguments are probably wrong |  |
| `MIG001` | MIG | error | Server must implement `server/discover` | [link](https://modelcontextprotocol.io/specification/2026-07-28/basic) |
| `MIG002` | MIG | error | Server must not need the `initialize` handshake | [link](https://modelcontextprotocol.io/specification/2026-07-28/basic) |
| `MIG003` | MIG | error | A request without the required `_meta` keys must be rejected with -32602 | [link](https://modelcontextprotocol.io/specification/2026-07-28/basic) |
| `MIG004` | MIG | error | Cacheable results must carry `ttlMs` and `cacheScope` | [link](https://modelcontextprotocol.io/specification/2026-07-28/basic) |
| `MIG005` | MIG | warn | `tools/list` should return tools in a deterministic order | [link](https://modelcontextprotocol.io/specification/2026-07-28/basic) |
| `MIG007` | MIG | error | Server must not emit retired or undefined error codes | [link](https://modelcontextprotocol.io/specification/2026-07-28/basic) |
| `MIG008` | MIG | warn | Results should carry `resultType` (`complete` or `input_required`) | [link](https://modelcontextprotocol.io/specification/2026-07-28/basic) |
| `MIG009` | MIG | info | Server advertises a deprecated feature (logging) | [link](https://modelcontextprotocol.io/specification/2026-07-28/basic) |
| `MIG011` | MIG | warn | Tasks must be advertised under `capabilities.extensions` | [link](https://modelcontextprotocol.io/specification/2026-07-28/basic) |
| `MIG012` | MIG | error | HTTP: a request with a missing or mismatched `Mcp-Method` header must be rejected with 400 and -32020 | [link](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http) |
| `MIG013` | MIG | warn | `x-mcp-header` annotations must follow the tools page rules | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) |
| `MIG014` | MIG | warn | `notifications/message` must not be sent for a request without `io.modelcontextprotocol/logLevel` | [link](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/logging) |

<!-- END GENERATED RULE TABLE -->

## Notes on a few rules

- QUAL007 only looks at string, integer and number params whose description states a closed set ("one of: a, b", "options: x | y", "allowed values: ...", "either X or Y"). Examples ("e.g.", "such as"), "not exhaustive", "common values", "provide either", an "either X or Y" that names other params of the same tool, quoted pairs inside text with a `{` (JSON), and anything past the first 2,000 characters never count.
- QUAL010 does not flag names that differ only in a verb (`jira_get` / `jira_put`) in singular/plural of a word (`get_issue` / `get_issues`, `get_issue_x` / `get_issues_x`), or in opposite verbs (`on` / `off`, `open` / `close`, `show` / `hide`, `lock` / `unlock`, `attach` / `detach`, `drop` / `drag`).
- QUAL015 flags thin REST proxies: a tool whose name ends in get, post, put, patch or delete, with a `path` (or `endpoint`, `route`) string param and a free-form object param or at most 3 params. `get_transcript(url)` and `read_file(path)` do not fire.
- QUAL013 only checks read-style tools (`readOnlyHint: true`, or a name starting with get, list, search, find, fetch, read, query, describe, show, lookup, count or check) and reports them in one finding per server.
- PERF001 starts `npx`, `uvx`, `pipx run`, `bunx`, `pnpm dlx` and `yarn dlx` commands once before measuring, so download time is left out. That is a warm-up: the server is started twice, so any startup side effects happen twice. Other commands (including `docker run`) and any command with an `mcp-remote` argument (its startup opens OAuth flows) are never warmed up. `lock` never warms up. `scan --grade` and `batch` warm up unless you pass `--no-warmup` (`scan`) or set `args = { no_warmup = true }` (`batch`). With `--no-warmup` the finding says "includes package-manager time". The warm-up counts toward `--timeout`.
- PERF002 uses the median of 5 `tools/list` runs and, for HTTP targets, subtracts the network round trip so the grade does not depend on where you run mcpgrader. The round trip is the fastest of up to 5 `OPTIONS` requests (sent with your headers), capped at 1000 ms (the message says so when the cap applies), within a 5 second limit that counts toward `--timeout`.

## CLI rules (experimental)

`mcpgrader cli` grades a command-line tool with its own rules, `CLI001` to `CLI403`. They are not part of the MCP rubric and `--disable` for the MCP rules does not apply to them. The groups are Conventions (the Spec slot of the score), Quality, Security, Performance and Agent (hints, never deducted). "Measured" rules read what the tool did; "heuristic" rules judge help text by pattern. How the score is built, what is run and what is not protected is in [CLI grading](cli-grading.md).

<!-- BEGIN GENERATED CLI RULE TABLE (UPDATE_CHECKS_DOCS=1 cargo test -p mcpgrader-checks --test checks_docs) -->

| Rule | Group | Default severity | Basis | What it checks | Reference |
|---|---|---|---|---|---|
| `CLI001` | CONV | error | measured | No help form works on the root: none of `--help`, `-h` and `help` exits 0 with output | [link](https://clig.dev/#help) |
| `CLI002` | CONV | error | measured | Root `--help` exits non-zero but prints help, or prints its help on stderr with nothing on stdout | [link](https://clig.dev/#help) |
| `CLI003` | CONV | warn | measured | No version form (`--version`, `-V`, `version`) exits 0 with a version on stdout (any scheme: semver, calver, a build number, a date or a commit hash). A command graded through prefix arguments (`tool sub`) is only checked when the prefix's own help offers one | [link](https://www.gnu.org/prep/standards/html_node/Command_002dLine-Interfaces.html) |
| `CLI004` | CONV | error | measured | An unknown flag exits 0 | [link](https://clig.dev/#errors) |
| `CLI005` | CONV | warn | measured | An unknown flag prints nothing on stderr, or prints on stdout | [link](https://clig.dev/#errors) |
| `CLI006` | CONV | warn | measured | ANSI escape sequences in output although NO_COLOR is set and there is no terminal | [link](https://no-color.org/) |
| `CLI007` | CONV | error | measured | A parser-level invocation did not finish (stdin closed, no terminal) | [link](https://clig.dev/#arguments-and-flags) |
| `CLI008` | CONV | warn | measured | A subcommand listed in its parent's help has no working help | [link](https://clig.dev/#help) |
| `CLI009` | CONV | info | measured | An unknown flag does not exit with code 2, the convention of clap, argparse and click | [link](https://pubs.opengroup.org/onlinepubs/9799919799/basedefs/V1_chap12.html) |
| `CLI101` | QUAL | warn | measured | A command is listed in help without a description | [link](https://clig.dev/#help) |
| `CLI102` | QUAL | warn | measured | A command description is a single word or shorter than 12 characters | [link](https://clig.dev/#help) |
| `CLI103` | QUAL | warn | measured | An option or flag is listed in help without a description | [link](https://clig.dev/#help) |
| `CLI104` | QUAL | warn | measured | Help text has no usage line | [link](https://clig.dev/#help) |
| `CLI105` | QUAL | info | measured | Help could not be parsed with confidence, so list-based checks were softened. Costs nothing |  |
| `CLI201` | SEC | error | heuristic | Suspicious hidden instructions aimed at a model in help text |  |
| `CLI202` | SEC | error | measured | Suspicious Unicode in help text: tag characters, bidi overrides, invisible characters |  |
| `CLI203` | SEC | error | measured | Control characters in help text other than tab, newline, carriage return and ANSI colour sequences |  |
| `CLI301` | PERF | info | measured | Root help is long: info above 1,500 o200k tokens, warn above 4,000, error above 10,000 |  |
| `CLI302` | PERF | info | measured | Size of the whole help tree: tokens, commands probed and the five most expensive commands. Costs nothing |  |
| `CLI303` | PERF | warn | measured | Root `--help` takes over 1,000 ms (warn) or 5,000 ms (error) when run warm |  |
| `CLI401` | AGENT | info | heuristic | No JSON output option in any probed help text (`--json`, or `--format`, `--output`, `-o` taking `json`) | [link](https://clig.dev/#output) |
| `CLI402` | AGENT | info | heuristic | Destructive-sounding command whose help shows no `--dry-run`, `--yes`, `--force`, `--confirm` or `--interactive` | [link](https://clig.dev/#arguments-and-flags) |
| `CLI403` | AGENT | info | heuristic | No machine-readable description of the command tree (`schema`, `describe`, `spec`, `manifest`, `--help-json`) |  |

<!-- END GENERATED CLI RULE TABLE -->
