# Interactive view

Text renderings of the interactive view, drawn on ratatui's `TestBackend` from the
fixtures in `fixtures/`. `cargo test -p mcpgrader tui::tests::docs_are_current` checks that they
are current; `UPDATE_TUI_DOCS=1` rewrites this file. The selected row starts with `>`.

## Keys

| Key | Action |
|---|---|
| `↑` `↓` or `k` `j` | move |
| `Enter` or `Space` | expand a closed row, collapse an open one (a row without children stays as it is) |
| `→` or `l` | expand, or on an open row move to its first child |
| `←` or `h` | collapse, or go to the parent |
| `e` / `c` | expand all / collapse all |
| `f` | filter |
| `s` | save a report card PNG of the report, or of the selected server in a `scan` or `batch` list |
| `/` | search (`Space` types a space, `Enter` keeps it, `Esc` clears it) |
| `PgUp` `PgDn` `Home` `End` | jump |
| `?` | help |
| `q`, `Esc` or Ctrl-C | quit |

## Saving a report card

`s` saves a report card (the PNG that `--card` writes, see [Report cards](report-cards.md)) of what is on screen: the report of a single server, the report of `mcpgrader cli`, or in a `scan --grade` or `batch` list the selected server (on the server row or any row under it). A server that failed or was skipped has no report, and the key line says `No report to save for this row`.

- The file is `./mcpgrader-card-<name>-<YYYYMMDD-HHMMSS>.png` in the current directory. The time is UTC. `<name>` is the server or CLI name in lower case ASCII letters and digits, any other run of characters as one `-`, cut to 40 characters, or `card` when nothing is left. A name never reaches the path in any other form.
- A file is never overwritten: when the name exists, `-2`, `-3` and so on go before `.png`.
- The card is the same as `--card` draws, in the dark scheme or the one of `--card-theme` (given to `mcpgrader`, `mcpgrader cli` or `mcpgrader check`; `scan` and `batch` have no `--card-theme` and use dark). Its provenance is `self-graded` unless `MCPGRADER_CARD_PROVENANCE` says otherwise, and `mcpgrader card verify` accepts it. A card from a `scan` or `batch` row carries no snapshot hash, because those runs keep no snapshot.
- The key line shows `Saved card: <path>` for 4 seconds, or `Could not save card: <reason>` (a read-only directory, for instance). The view stays open either way.

## Mouse

The view captures the mouse, in the single-server tree and in the `scan` and `batch` list.

- A left click anywhere on a row, including its `▸` or `▾` marker, selects it and toggles it.
A click on the header, the key line, the empty space under the last row, or with the help open
(it only closes the help) changes nothing.
- The wheel moves the selection by 3 rows, like pressing `↑` or `↓` three times, and the list
scrolls to follow. It does not scroll the view on its own.
- With capture on, the terminal no longer selects text by dragging. Hold Shift while dragging
(Option in macOS Terminal and iTerm2) to select as usual.
- `--no-mouse` turns capture off. So does `MCPGRADER_NO_MOUSE` set to anything but empty, `0`,
`false`, `no` or `off`. Either one is enough, and neither can be turned back on by the other.
- Capture is switched off again however the view ends: quit, error, panic, Ctrl-C, or the end of a
`scan` or `batch`.

## `mcpgrader cli`

`mcpgrader cli` opens the same view, under the same rules, with the keys and mouse above. The header has the CLI name and version, the grade with an `(experimental)` tag, four score bars (the Performance line shows the root help tokens), the `Why not A` and `Caps` lines and the probe notes. The tree has the categories (Conventions, Quality, Security, Performance, and Agent hints for the unscored `CLI4xx` rules), each with its score and finding counts. Under a category are the command paths that have findings, with their help tokens (o200k), and under a path its findings, each with its fix. A last node, `Commands (N probed)`, lists every probed command with its tokens, framework or parse confidence and quality, most tokens first. `f` narrows the tree to errors and warnings.

## Progress spinner

Before the view opens, a one-line spinner on stderr names the phase of the probe. It is cleared before the view takes the screen, so it never shows inside the view. See [the usage guide](usage.md#progress-spinner) for when it shows and how to turn it off (`--no-progress`, `MCPGRADER_NO_PROGRESS`).

## Single server, collapsed (`mcp-atlassian`)

```text
  Atlassian MCP 3.4.13   Grade  C  (77)

  Spec          100  ████████████████████  no findings
  Quality        81  ████████████████░░░░  10 findings: 5 warn, 5 info
  Security      100  ████████████████████  no findings
  Performance    30  ██████░░░░░░░░░░░░░░  tools/list = 29,143 tokens (o200k), 2 findings: 1 error,…

  Why not A
  - Tokens: tools/list is 29,143 tokens (-70)
  - Quality 81: QUAL013 on 36 of 98 tools (-7), QUAL002 on jira_update_sprint (-4)
  Caps
  capped at C: 29,143-token tool list (over 20,000)
  also capped at B: 1 error (PERF004)
  Migration readiness for 2026-07-28: 0/3
  Migration readiness is tracked separately and does not affect the grade.
 Findings ──────────────────────────────────────────────────────────────────────────────────────────
>   Spec        100  no findings
  ▸ Quality      81  10 findings: 5 warn, 5 info
    Security    100  no findings
  ▸ Performance  30  2 findings: 1 error, 1 info
  ▸ Migration   n/a  0/3 ready for 2026-07-28, 3 findings: 3 info






↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  s save  ? help  q quit
```

## Single server, Quality opened down to one rule (`jlj`)

```text
  Atlassian MCP 3.4.13   Grade  C  (77)

  Spec          100  ████████████████████  no findings
  Quality        81  ████████████████░░░░  10 findings: 5 warn, 5 info
  Security      100  ████████████████████  no findings
  Performance    30  ██████░░░░░░░░░░░░░░  tools/list = 29,143 tokens (o200k), 2 findings: 1 error,…

  Why not A
  - Tokens: tools/list is 29,143 tokens (-70)
  - Quality 81: QUAL013 on 36 of 98 tools (-7), QUAL002 on jira_update_sprint (-4)
  Caps
  capped at C: 29,143-token tool list (over 20,000)
  also capped at B: 1 error (PERF004)
  Migration readiness for 2026-07-28: 0/3
  Migration readiness is tracked separately and does not affect the grade.
 Findings ──────────────────────────────────────────────────────────────────────────────────────────
    Spec        100  no findings
  ▾ Quality      81  10 findings: 5 warn, 5 info
>   ▸ QUAL002 × 1 tool (-4)
    ▸ QUAL004 × 1 tool (-2)
    ▸ QUAL008 × 1 tool (-2)
    ▸ QUAL012 × 2 tools (-3)
    ▸ QUAL007 × 4 findings on 2 tools (-1)
    ▸ QUAL013 × 36 tools (-7)
    Security    100  no findings
  ▸ Performance  30  2 findings: 1 error, 1 info
  ▸ Migration   n/a  0/3 ready for 2026-07-28, 3 findings: 3 info
↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  s save  ? help  q quit
```

## `scan --grade`, mixed results, with the error row opened

```text
  mcpgrader   4/6 graded  (1 failed)   ⠋ grading
 Servers ───────────────────────────────────────────────────────────────────────────────────────────
  ▸ ✓ good-server          A (100)  3 tools  357 tokens
  ▸ ✓ claude-code: sloppy  D (68)  9 tools  535 tokens
> ▾ ✗ remote-wiki          The server asked for a login (HTTP 401). Pass a token with --header.
        error: The server asked for a login (HTTP 401). Pass a token with --header.
        detail: HTTP status client error (401 Unauthorized) for url (https://wiki.example/mcp)
  ▸ - project-server       project-level server from the current directory, not started; add --proj…





↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  s save  ? help  q quit
```

## CLI report, collapsed

```text
  gh version 2.4.0   CLI grade  C  (74)  (experimental)

  Conventions    62  ████████████░░░░░░░░  1 finding: 1 error
  Quality        70  ██████████████░░░░░░  2 findings: 2 warn
  Security      100  ████████████████████  no findings
  Performance    91  ██████████████████░░  root help = 1,204 tokens (o200k), 1 finding: 1 info

  Why not A
  - Conventions 62: CLI004 (-20)
  - Quality 70: CLI103 on 2 of 3 commands (-24)
  Caps
  - capped at C: 1 error (CLI004)
  note: Stopped at 50 commands (6 not probed).
 Findings ──────────────────────────────────────────────────────────────────────────────────────────
> ▸ Conventions  62  1 finding: 1 error
  ▸ Quality      70  2 findings: 2 warn
    Security    100  no findings
  ▸ Performance  91  1 finding: 1 info
  ▸ Agent hints n/a  1 finding: 1 info, not scored
  ▸ Commands (3 probed)  most help tokens first





↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  s save  ? help  q quit
```

## CLI report, Quality opened down to one command (`jlj`)

```text
  gh version 2.4.0   CLI grade  C  (74)  (experimental)

  Conventions    62  ████████████░░░░░░░░  1 finding: 1 error
  Quality        70  ██████████████░░░░░░  2 findings: 2 warn
  Security      100  ████████████████████  no findings
  Performance    91  ██████████████████░░  root help = 1,204 tokens (o200k), 1 finding: 1 info

  Why not A
  - Conventions 62: CLI004 (-20)
  - Quality 70: CLI103 on 2 of 3 commands (-24)
  Caps
  - capped at C: 1 error (CLI004)
  note: Stopped at 50 commands (6 not probed).
 Findings ──────────────────────────────────────────────────────────────────────────────────────────
  ▸ Conventions  62  1 finding: 1 error
  ▾ Quality      70  2 findings: 2 warn
>   ▸ gh issue  · 612 tokens
    ▸ gh pr  · 305 tokens
    Security    100  no findings
  ▸ Performance  91  1 finding: 1 info
  ▸ Agent hints n/a  1 finding: 1 info, not scored
  ▸ Commands (3 probed)  most help tokens first



↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  s save  ? help  q quit
```

## CLI report, everything expanded (`e`)

```text
  gh version 2.4.0   CLI grade  C  (74)  (experimental)

  Conventions    62  ████████████░░░░░░░░  1 finding: 1 error
  Quality        70  ██████████████░░░░░░  2 findings: 2 warn
  Security      100  ████████████████████  no findings
  Performance    91  ██████████████████░░  root help = 1,204 tokens (o200k), 1 finding: 1 info

  Why not A
  - Conventions 62: CLI004 (-20)
  - Quality 70: CLI103 on 2 of 3 commands (-24)
  Caps
  - capped at C: 1 error (CLI004)
  note: Stopped at 50 commands (6 not probed).
 Findings ──────────────────────────────────────────────────────────────────────────────────────────
> ▾ Conventions  62  1 finding: 1 error
    ▾ gh  · 1,204 tokens
        error CLI004 An unknown flag exits 0, so a typo in a flag looks like success.
          fix: Reject unknown flags with a non-zero exit code.
  ▾ Quality      70  2 findings: 2 warn
    ▾ gh issue  · 612 tokens
        warn  CLI103 3 of 5 listed options have no description: --web, --jq, -L
          fix: Describe every option in one line.
    ▾ gh pr  · 305 tokens
        warn  CLI103 1 of 4 listed options have no description: --web
          fix: Describe every option in one line.
    Security    100  no findings
  ▾ Performance  91  1 finding: 1 info
    ▾ gh  · 1,204 tokens
        info  CLI302 Root help is 1,204 tokens
          fix: Move detail into subcommand help.
  ▾ Agent hints n/a  1 finding: 1 info, not scored
    ▾ gh issue  · 612 tokens
        info  CLI403 No machine readable output option is listed
          fix: Offer a `--json` flag.
  ▾ Commands (3 probed)  most help tokens first
      gh  · 1,204 tokens · cobra (high confidence) · quality 88
      gh issue  · 612 tokens · cobra (high confidence) · quality 64
      gh pr  · 305 tokens · low confidence · quality 70
      gh delete  · skipped: risky name, and the parent lists no `help` command, so it is only read …
↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  s save  ? help  q quit
```

## Help overlay

```text
  sloppy-server 0.3.1   Grade  D  (68)

  Spec           88  ██████████████████░░  2 findings: 2 warn
  Quality    ┌ Help ──────────────────────────────────────────────────────────────────┐
  Security   │Keys                                                                    │
  Performance│                                                                        │
             │Up / Down, k / j       move                                             │
  Why not A  │Enter, Space           expand or collapse                               │
  - Quality 0│Right, l               expand, or go to the first child                 │
  - Spec 88: │Left, h                collapse, or go to the parent                    │
  Caps       │e                      expand all                                       │
  capped at B│c                      collapse all                                     │
  Migration r│f                      filter (errors and warnings, or failures)        │
  Migration r│s                      save a report card PNG in the current directory  │
 Findings ───│/                      search (Enter keeps it, Esc clears it)           │─────────────
> ▸ Spec     │PgUp, PgDn, Home, End  jump                                             │
  ▸ Quality  │?                      this help                                        │
    Security │q, Esc, Ctrl-C         quit                                             │
    Performan│Click                  select a row and expand or collapse it           │
  ▸ Migration│Wheel                  move the selection by 3 rows                     │
             │                                                                        │
             │Shift-drag selects text (Option-drag in macOS Terminal and iTerm2).     │
             │--no-mouse turns mouse capture off.                                     │
             │                                                                        │
             │Press any key to close.                                                 │
             └────────────────────────────────────────────────────────────────────────┘



↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  s save  ? help  q quit
```
