# How grading works

## Rubric v2 summary

- Overall score = 30% Security + 30% Quality + 25% Performance + 15% Spec, rounded.
- Quality is share-based: each rule costs `1.45 × weight × sqrt(share of tools it affects)`, so a problem on every tool costs far more than one on a single tool. Security takes 40 per error, 15 per warning (at most 30 per rule) and 3 per info (at most 6 per rule). Spec takes 20 per error, 6 per warning and 1 per info. Performance starts from a band on the `tools/list` token count (100 up to 1,500 tokens, 30 above 20,000) and loses points for heavy tools and slow responses. MIG findings only count for a server that claims 2026-07-28.
- Letters: A from 90, B from 80, C from 70, D from 60, otherwise F.

## Ranking

The leaderboard ranks servers by the unrounded overall score (`scoreExact` in `report.json`, to 4 decimals), then by fewer errors, warnings and info findings (in that order), then by a lower `tools/list` token count. Servers level on all of these share a rank (`=3`, then 5). See [leaderboard.md](leaderboard.md#ranking).

## Caps

- Caps: one error caps the grade at B and two at C. Any security error caps it at D, an SEC001 error at F, a tool list over 20,000 tokens at C, and a failed `tools/list` gives F. F never rests on heuristic warnings alone: such a server gets a D. Caps are listed under the score bars.

## Why not A

- Below A, the report says why: up to three reasons naming the rules, tools and token counts that cost the most (`whyNotA` in the JSON). The cap that set the grade is always one of them.

## Overrides and migration

- Severity overrides and `--disable` run before scoring. A QUAL rule overridden to `error` counts toward the error caps. A PERF004 override or `--disable PERF004` does not change the Performance token band or the cap at C over 20,000 tokens: both come from the token count, not from the finding.
- Migration readiness is tracked separately and does not affect the grade of a legacy server. A server that claims 2026-07-28 has its MIG findings counted under Spec, and the reports label them `migration` there.

The weights, bands, caps and how they were tuned against real servers are in [docs/rubric.md](rubric.md); the grades are in [docs/calibration.md](calibration.md).

## Token cost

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

## Migration readiness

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
