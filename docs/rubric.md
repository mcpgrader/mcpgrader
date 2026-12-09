# Grading rubric v3

How mcpgrader turns findings into a score and a letter. The numbers live in code: weights and Quality constants in `crates/mcpgrader-checks/src/rubric.rs`, the other categories, bands and caps in `crates/mcpgrader-checks/src/grading.rs`. Changing any of them means bumping `RUBRIC_VERSION` (and `SECURITY_RULES_VERSION`, `PERF_RULES_VERSION` or `MIGRATION_RULES_VERSION` when their rules change). Every report prints the versions.

## Overall score

```
overall = round(0.30 * Security + 0.30 * Quality + 0.25 * Performance + 0.15 * Spec)
```

A server with no tools has no Quality score, and the other three weights are scaled up to add to 1.

| Score | Letter |
|---|---|
| 90 and up | A |
| 80 to 89 | B |
| 70 to 79 | C |
| 60 to 69 | D |
| below 60 | F |

Caps (below) can lower the letter. They never raise it.

## Quality (share-based)

Quality counts how widely a problem spreads, not how bad it is on one tool. For each quality rule `r`:

```
share_r   = distinct tools affected by r / tool count
penalty_r = 1.45 * W_r * sqrt(share_r)
Quality   = max(0, 100 - sum of penalty_r)
```

A finding belongs to a tool through its `tool`, its JSON pointer (`/tools/<n>/...`) or its `affectedTools`. A finding about no tool (QUAL010 naming, QUAL014 prompt arguments) is server-level and costs `0.5 * W_r` each. A rule overridden to `info` in `mcpgrader.toml` stops counting. A note without a deduction (a pairwise check skipped for a very large server) never counts.

| Rule | W | Rule | W | Rule | W |
|---|---|---|---|---|---|
| QUAL001 no description | 45 | QUAL006 param without type | 18 | QUAL011 no title or annotations | 18 |
| QUAL002 description too short | 28 | QUAL007 enum-like text | 5 | QUAL012 near-identical descriptions | 18 |
| QUAL003 vague description | 22 | QUAL008 `required` mismatch | 12 | QUAL013 no return information | 8 |
| QUAL004 overlong description | 12 | QUAL009 loose empty schema | 3 | QUAL014 prompt argument | 4 |
| QUAL005 param without description | 25 | QUAL010 naming | 8 | QUAL015 thin REST-proxy tool | 24 |

**QUAL011 and the negotiated protocol.** `annotations` came in 2025-03-26 and `title` in 2025-06-18, so QUAL011 only counts a field the negotiated `protocolVersion` defines (versions are compared as dates). On 2024-11-05 neither field exists: the finding is `info`, has no deduction and costs nothing, and its fix says to negotiate 2025-06-18 or later, which defines both, and then add them. On 2025-03-26 a missing `annotations` counts as on later versions, while a missing `title` alone is the same free `info` note. From 2025-06-18 (and for 2026-07-28) both count. A version that is not a `YYYY-MM-DD` date counts as defining both fields, so no finding is dropped. This mirrors MIG findings, which cost nothing for a legacy server.

**Displayed points.** Each finding's `deduction` (the `(-N)` in the terminal report) is its rule's penalty, so the numbers add up to `100 - Quality`. The penalties are rounded together (largest remainder) so the sum is exact, and if they total more than 100 they are scaled down to 100. The whole rule penalty sits on the **first finding of the rule** and the rest show 0, so in JSON and SARIF `deduction` is a rule total, not a per finding share (`schemaVersion` 2). The terminal sums a rule's findings and prints `(-29 across 22 tools)`. Grouped by rule, as the terminal and markdown reports do, a rule shows its cost once.

**Per-tool scores.** The tool table (`tools[].quality`) is detail for finding the worst tools: 100 minus the weight of every rule that affects the tool. It does not feed the category score.

### QUAL015: thin REST-proxy tool (warn)

A tool such as `jira_get(path, queryParams)` hands the agent a raw HTTP client, so the agent must already know the API's paths and bodies. It fires when all of these hold:

- the **last** word of the tool name (split on `_`, `-`, `.` and camelCase), or the whole name, is one of `get`, `post`, `put`, `patch`, `delete`;
- it has a string param named `path`, `endpoint`, `route`, `api_path` or `url_path`;
- it has a free-form object param (`type: object` with no `properties`), or at most 3 params in all.

Message: "Generic REST-proxy tool: agents must know the API's paths and bodies". The fix suggests task-shaped tools with typed params. `get_transcript(url)`, `read_file(path)` and `http_get(url)` do not fire: the verb is not last, or there is no path param. The regression cases are in `fixtures/snapshots/false_positives.json`.

## Security

Per rule id:

- error: -40 each, uncapped
- warn: -15 each, at most -30 per rule
- info: -3 each, at most -6 per rule

## Spec

error -20, warn -6, info -1. MIG findings count here only for a server that claims 2026-07-28; for a legacy server they are readiness information (info) and cost nothing. A failed list other than `tools/list` (`resources/list`, `resources/templates/list`, `prompts/list`) is the warning SPEC006, "<method> failed although the capability is advertised". A failed `tools/list` caps the grade at F.

## Performance

The score starts from a band on the `tools/list` token count `T` (o200k_base):

| T | Score |
|---|---|
| up to 1,500 | 100 |
| up to 3,000 | 94 |
| up to 5,000 | 86 |
| up to 10,000 | 72 |
| up to 20,000 | 52 |
| over 20,000 | 30 |

Then the average tokens per tool: over 600 takes off 16, over 300 takes off 8. PERF001, PERF002 and PERF003 take off 10 (warn) or 25 (error) each. PERF004 describes the band (info up to 5,000, warn up to 20,000, error above, left out up to 1,500) and costs nothing extra, so the band is not counted twice. PERF005 and PERF006 are info and cost nothing. There is no bonus for a small list.

The band and the cap at C over 20,000 tokens come from the token count itself. A severity override of PERF004 in `mcpgrader.toml` and `--disable PERF004` change only that finding (and whether it counts as an error), never the Performance token band or the cap at C.

## Caps

Every cap that applies is listed in the report as a plain sentence. The worst one sets the grade.

| Condition | Cap |
|---|---|
| exactly 1 error-severity finding of any category | B |
| 2 or more errors | C |
| any Security error | D |
| an SEC001 error | F |
| `T` over 20,000 | C |
| `tools/list` failed | F |

Severity overrides run before the caps are worked out, so a QUAL rule overridden to `error` counts toward the error caps (one error caps at B, two at C). Legacy-era MIG findings are info, so they never count as errors. Examples: `capped at B: 1 error (PERF004: ...)`, `capped at C: 70,456-token tool list (over 20,000)`.

**F must be measured.** This is a deliberate hard cliff at 60: a score of 59 that rests on heuristic findings is a D, and the same server with a measured fact behind the 59 is an F. If a grade would be F and removing every warn and info finding of the heuristic rules (SEC004, SEC005, SEC006, SEC007, QUAL003, QUAL007, QUAL010, QUAL012, QUAL013, QUAL015) would lift the score out of F, the grade is D and the report says `floored at D: F would rest on heuristic findings`. F then comes only from a failed `tools/list`, an SEC001 error, a score below 60 with an SEC002 or SEC003 error present, or a score below 60 that holds without the heuristic findings (measured facts: the token count, missing descriptions, undocumented params, schema errors, errors).

An implicit `./mcpgrader.toml` cannot lower a `SEC*` severity, as before. Severity overrides run before scoring, so an overridden rule is graded at its new severity.

## Why not A

When the grade is below A the report carries `whyNotA`: one to three strings, biggest first. The cap or floor that held the grade down (a cap that set the grade is always listed, ranked by the points it cost, `score - top of the capped band`) takes one slot, and the categories that lost points fill the others, ranked by their weighted loss (`weight * (100 - score)`). Token size and the PERF001 to PERF003 findings are separate reasons, `Tokens` and `Performance`. Each string names the rule ids, the tools (and the parameter, as `tool.param`) or the count of tools, and the points, for example:

- `Quality 62: QUAL005 on 20 of 25 tools (-21), QUAL011 on 25 of 25 tools (-18)`
- `Tokens: tools/list is 32,182 tokens, 946 per tool (-70)`
- `Performance 76: PERF001: Server took 3920 ms to start answering requests (-10)`
- `Security 70: SEC006 on firecrawl_scrape.url, firecrawl_map.url (-30)`
- `capped at C: 2 errors (SPEC002 on a, b)`

It is shown under the score bars in the terminal, in the markdown report and in the JSON.

## Migration readiness

Readiness for 2026-07-28 is separate. It does not affect the grade for a legacy server.

## Calibration

The parameters were tuned against real servers (public npm and PyPI packages and hosted endpoints), saved as snapshots in `fixtures/calibration/snapshots`, with the server list in `fixtures/calibration/servers.toml`. The number of servers is in `docs/calibration.md`, which the script generates from that directory. `fixtures/calibration/grades-v1.1.json` holds the grades of the previous rubric. `docs/calibration.md` shows both side by side, with the caps and reasons for every server graded D or F. Regenerate it with:

```bash
scripts/calibration-table.sh > docs/calibration.md
```

The test `crates/mcpgrader-report/tests/calibration.rs` grades every snapshot and fails when an anchor or the distribution moves. An insta snapshot of the `name grade score` table makes every change visible in review.

**Anchors**

| Server | Expected |
|---|---|
| server-everything | A or B |
| remote-deepwiki | A or B |
| mcp-atlassian | C or D |
| the three `atlassian-*-aashari` servers | B or C |
| `fixtures/snapshots/good.json` | A |
| `fixtures/snapshots/malicious.json` | F |

**Target distribution** over the calibration servers: at most 25% grade A, and at least 30% grade C, D or F. A grade of A has to mean something, and popular servers with real problems (hundreds of undocumented params, a 70,000-token tool list) must not hide behind a good average.

## Proposing a change

1. Say what the change fixes, with a snapshot or a real server that is misgraded.
2. Change the value in `rubric.rs` or `grading.rs`, bump the version constants, and add a regression case to `fixtures/snapshots/false_positives.json` if a rule got tighter.
3. Run `cargo test --workspace`. If an anchor or the distribution fails, say in the pull request which one and why moving it is right, or adjust the change. Do not loosen the test to fit.
4. Regenerate `docs/calibration.md`, review the insta diff of the grade table, and describe in the pull request which servers changed grade.
