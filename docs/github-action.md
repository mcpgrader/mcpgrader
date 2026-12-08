# GitHub Action

```yaml
name: MCP grade
on: pull_request

permissions:
  contents: read
  pull-requests: write      # the PR comment
  security-events: write    # only with sarif: true

jobs:
  grade:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: npm ci && npm run build
      - uses: mcpgrader/mcpgrader@v0
        with:
          command: node build/index.js   # or url: https://..., or snapshot: path.json
          fail-under: B
          sarif: true
```

On pull requests the action posts one comment with the markdown report and
updates it on later pushes. It only edits comments that start with the mcpgrader
marker and were written by `github-actions[bot]` or by the user the token belongs
to, so other people's comments are never touched. Pull requests from forks have
a read-only token: the comment is skipped with a warning. The report is also
written to the job summary. The job fails with mcpgrader's exit code (1 when the
grade is below `fail-under`, 2 when the probe failed), after the comment and the
SARIF upload.

With `sarif: true` the SARIF report is uploaded to code scanning with
`github/codeql-action/upload-sarif` (category `mcpgrader`). That needs the
`security-events: write` permission.

For a remote server, pass headers one per line. Their values are masked in logs:

```yaml
- uses: mcpgrader/mcpgrader@v0
  with:
    url: https://example.com/mcp
    headers: |
      Authorization: Bearer ${{ secrets.MCP_TOKEN }}
```

## Inputs

Set exactly one of `command`, `url` or `snapshot`.

| Input | Default | Meaning |
|---|---|---|
| `command` | | Shell command for a stdio server, run as `mcpgrader -- bash -c "$command"` |
| `url` | | Streamable HTTP server URL |
| `snapshot` | | Saved snapshot JSON to grade offline |
| `headers` | | Newline-separated `Name: Value` lines, each passed as `--header` (URL targets only) |
| `fail-under` | | Fail when the grade is below this letter |
| `locked` | `false` | Compare the tools with a lockfile (SEC008) |
| `lockfile` | | Lockfile path (default `mcpgrader.lock`) |
| `args` | | Extra CLI arguments, one per line, with no shell word splitting |
| `version` | `latest` | Release tag to install. `latest` is the newest published release, pre-releases included |
| `binary` | | Path to a prebuilt mcpgrader. Skips the download |
| `comment` | `true` | Post or update the PR comment. Only acts on `pull_request` events |
| `sarif` | `false` | Write SARIF and upload it to code scanning |
| `sarif-file` | | Repo-relative file SARIF results point at (`--sarif-file`) |
| `working-directory` | | Directory to run in |
| `github-token` | `github.token` | Token for the release download and the comment |

## Outputs

| Output | Meaning |
|---|---|
| `grade` | Letter grade, A to F |
| `score` | Numeric score, 0 to 100 |
| `report-json` | Path to the JSON report |
