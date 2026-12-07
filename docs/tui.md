# Interactive view

Text renderings of the interactive view, drawn on ratatui's `TestBackend` from the
fixtures in `fixtures/`. `cargo test -p mcpgrader tui::tests::docs_are_current` checks that they
are current; `UPDATE_TUI_DOCS=1` rewrites this file. The selected row starts with `>`.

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






↑↓ move  Enter expand  e/c all  f filter  / search  ? help  q quit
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
↑↓ move  Enter expand  e/c all  f filter  / search  ? help  q quit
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





↑↓ move  Enter expand  e/c all  f filter  / search  ? help  q quit
```

## Help overlay

```text
  sloppy-server 0.3.1   Grade  D  (68)

  Spec           88  ██████████████████░░  2 findings: 2 warn
  Quality         0  ░░░░░░░░░░░░░░░░░░░░  33 findings: 1 error, 16 warn, 16 info
  Security      100  ████████████████████  no findings
  Performance   100  ████████████████████  tools/list = 535 tokens (o200k)

  Why not A     ┌ Help ────────────────────────────────────────────────────────────┐
  - Quality 0: Q│Keys                                                              │
  - Spec 88: SPE│                                                                  │
  Caps          │Up / Down, k / j       move                                       │
  capped at B: 1│Enter, Right, l        expand                                     │
  Migration read│Left, h                collapse, or go to the parent              │
  Migration read│e                      expand all                                 │
 Findings ──────│c                      collapse all                               │────────────────
> ▸ Spec        │f                      filter (errors and warnings, or failures)  │
  ▸ Quality     │/                      search (Enter keeps it, Esc clears it)     │
    Security    │PgUp, PgDn, Home, End  jump                                       │
    Performance │?                      this help                                  │
  ▸ Migration   │q, Esc, Ctrl-C         quit                                       │
                │                                                                  │
                │Press any key to close.                                           │
                └──────────────────────────────────────────────────────────────────┘






↑↓ move  Enter expand  e/c all  f filter  / search  ? help  q quit
```
