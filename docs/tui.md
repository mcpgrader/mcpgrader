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
| `/` | search (`Space` types a space, `Enter` keeps it, `Esc` clears it) |
| `PgUp` `PgDn` `Home` `End` | jump |
| `?` | help |
| `q`, `Esc` or Ctrl-C | quit |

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






↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  ? help  q quit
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
↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  ? help  q quit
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





↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  ? help  q quit
```

## Help overlay

```text
  sloppy-server 0.3.1   Grade  D  (68)

  Spec           88  ██████████████████░░  2 findings: 2 warn
  Quality         0  ░░░░░░░░░░░░░░░░░░░░  33 findings: 1 error, 16 warn, 16 info
  Security    ┌ Help ───────────────────────────────────────────────────────────────┐
  Performance │Keys                                                                 │
              │                                                                     │
  Why not A   │Up / Down, k / j       move                                          │
  - Quality 0:│Enter, Space           expand or collapse                            │
  - Spec 88: S│Right, l               expand, or go to the first child              │
  Caps        │Left, h                collapse, or go to the parent                 │
  capped at B:│e                      expand all                                    │
  Migration re│c                      collapse all                                  │
  Migration re│f                      filter (errors and warnings, or failures)     │
 Findings ────│/                      search (Enter keeps it, Esc clears it)        │───────────────
> ▸ Spec      │PgUp, PgDn, Home, End  jump                                          │
  ▸ Quality   │?                      this help                                     │
    Security  │q, Esc, Ctrl-C         quit                                          │
    Performanc│Click                  select a row and expand or collapse it        │
  ▸ Migration │Wheel                  move the selection by 3 rows                  │
              │                                                                     │
              │Shift-drag selects text (Option-drag in macOS Terminal and iTerm2).  │
              │--no-mouse turns mouse capture off.                                  │
              │                                                                     │
              │Press any key to close.                                              │
              └─────────────────────────────────────────────────────────────────────┘



↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  ? help  q quit
```
