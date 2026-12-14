# Bitbucket Pipe

Grade an MCP server on every pull request in Bitbucket Pipelines. The pipe is a Docker image
(`ghcr.io/mcpgrader/mcpgrader-pipe`) with `mcpgrader`, Node.js, Python and `uv` in it. It grades your
server, writes the reports, shows the result in the Tests tab and as Code Insights on the commit, and can
post one comment on the pull request. It is the Bitbucket counterpart of the [GitHub Action](github-action.md).

```yaml
pipelines:
  default:
    - step:
        name: Grade the MCP server
        script:
          - npm ci && npm run build
          - pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:0.4.12
            variables:
              COMMAND: "node build/index.js"   # or URL: https://..., or SNAPSHOT: path.json
              FAIL_UNDER: "B"
        artifacts:
          - mcpgrader-reports/**
  pull-requests:
    "**":
      - step:
          name: Grade the MCP server
          script:
            - npm ci && npm run build
            - pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:0.4.12
              variables:
                COMMAND: "node build/index.js"
                FAIL_UNDER: "B"
                BITBUCKET_ACCESS_TOKEN: $BITBUCKET_ACCESS_TOKEN   # only for the PR comment
          artifacts:
            - mcpgrader-reports/**
```

The pipe runs in your clone (`$BITBUCKET_CLONE_DIR`), so build the server in an earlier command of the
same step. The step fails with mcpgrader's exit code (1 when the grade is below `FAIL_UNDER`, 2 when the
probe failed), after the reports and the Code Insights report are written.

## Variables

Set exactly one of `COMMAND`, `URL`, `SNAPSHOT` or `CLI`. Each variable reaches the pipe as an environment
variable and is passed on as an argument, never run through a shell (except `COMMAND`, which is the shell command you wrote).

| Variable | Default | Meaning |
|---|---|---|
| `COMMAND` | | Shell command for a stdio server, run as `mcpgrader -- bash -c "$COMMAND"` |
| `URL` | | Streamable HTTP server URL |
| `SNAPSHOT` | | Saved snapshot JSON to grade offline |
| `CLI` | | Command line of a command-line tool to grade (experimental), run as `mcpgrader cli -- <words>`. See [Grade a CLI tool](#grade-a-cli-tool) |
| `HEADERS` | | Newline-separated `Name: Value` lines, each passed as `--header` (`URL` targets only). Never printed. Take the values from secured repository variables |
| `FAIL_UNDER` | | Fail when the grade is below this letter: A, B, C, D or F |
| `LOCKED` | `false` | Compare the tools with a lockfile (SEC008). Not with `CLI` |
| `LOCKFILE` | | Lockfile path (default `mcpgrader.lock`). Not with `CLI` |
| `ARGS` | | Extra mcpgrader arguments, one per line, with no shell word splitting |
| `CARD` | | Path of a [report card](report-cards.md) PNG to write, relative to the clone directory. Empty means no card |
| `CARD_THEME` | `dark` | Card colour scheme, `dark` or `light`. Only with `CARD` |
| `KEEP_HOME` | `false` | Run a `CLI` target with your real `HOME` instead of a throwaway one. Only with `CLI` |
| `REPORT_DIR` | `mcpgrader-reports` | Where `mcpgrader.md` and `mcpgrader.json` are written, relative to the clone directory |
| `CODE_INSIGHTS` | `true` | Send a Code Insights report for the commit |
| `COMMENT` | `true` | Post or update one comment on the pull request. Needs `BITBUCKET_ACCESS_TOKEN` |
| `BITBUCKET_ACCESS_TOKEN` | | Repository access token with the `pullrequest:write` scope. Only for the comment |
| `DEBUG` | `false` | Log more detail (`-v`) |

A value that does not fit (two targets, `LOCKED` on a `CLI` target, a letter outside A to F, a boolean that is not
`true` or `false`, a `REPORT_DIR` outside the clone directory) is a usage error with exit code 3, before anything is graded.

## Reports

Every run writes these files in the clone directory:

| File | Contents |
|---|---|
| `mcpgrader-reports/mcpgrader.md` | The markdown report, starting with the `<!-- mcpgrader-report -->` marker line |
| `mcpgrader-reports/mcpgrader.json` | The JSON report |
| `test-results/mcpgrader.xml` | JUnit, for the Tests tab. Not written for `CLI`, which has no JUnit report |
| the `CARD` path | The report card PNG, with `CARD` |

The terminal report is printed in the step log as usual.

- **Tests tab.** Pipelines picks up JUnit files under `test-results/`, so the findings show in the step's
  Tests tab without more setup.
- **Code Insights.** With `CODE_INSIGHTS: "true"` the pipe sends a report named `mcpgrader` to the commit
  (grade, score, the `tools/list` tokens, `PASSED` or `FAILED`) and up to 100 findings as annotations, errors
  first. A finding in the `security` category is a vulnerability, the others are code smells. Annotations have no file
  path, so they show on the report and not on a line. Bitbucket shows them on the commit and in the pull request's reports. The
  request goes through the Pipelines proxy (`host.docker.internal:29418`) and needs no token. A failed call is a
  warning and never fails the step.
- **Pull request comment.** In a pull request pipeline the pipe posts the markdown report as a comment and
  updates it on later pushes (it looks for a comment that starts with the marker). Create a
  [repository access token](https://support.atlassian.com/bitbucket-cloud/docs/repository-access-tokens/) with the
  `pullrequest:write` scope and store it as a secured repository variable named `BITBUCKET_ACCESS_TOKEN`, then pass it
  to the pipe as in the example above. Without a token the pipe prints a notice and skips the comment. Set
  `COMMENT: "false"` to hide the notice. A failed comment is a warning and never fails the step.
- **Artifacts.** Pipelines keeps only what you declare. Add `artifacts:` to the step for the report directory and
  the card, for example `mcpgrader-reports/**` and `card.png`, to use them in a later step or download them.

## Grade a Node or Python server

The image has Node.js 22 with `npx`, Python 3 and `uv` with `uvx`. A published server needs no build step:

```yaml
- pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:0.4.12
  variables:
    COMMAND: "npx -y @modelcontextprotocol/server-memory"
    FAIL_UNDER: "B"
```

```yaml
- pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:0.4.12
  variables:
    COMMAND: "uvx mcp-server-fetch"
    FAIL_UNDER: "B"
```

A server in your repository is built first (`npm ci && npm run build`, or `uv sync --locked` before `COMMAND: "uv run my-mcp-server"`).
The pipe runs in its own container with only the clone directory mounted, so build into the clone directory and point
`COMMAND` at the result. A stdio server only gets `PATH` and
`HOME` from mcpgrader. To pass it more environment, add `--env` through `ARGS`, one argument per line:

```yaml
    ARGS: |
      --env
      MY_SERVER_MODE=test
```

A server that needs other tools (a compiler, a database) is better graded from a saved snapshot:
`mcpgrader snapshot --out snapshots/server.json -- <your command>`, then `SNAPSHOT: snapshots/server.json`.

### Remote server with headers

```yaml
- pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:0.4.12
  variables:
    URL: "https://example.com/mcp"
    HEADERS: |
      Authorization: Bearer $MCP_TOKEN
      X-Org: acme
    FAIL_UNDER: "B"
```

`MCP_TOKEN` is a secured repository variable, so Bitbucket masks it in the log. mcpgrader never writes a header value to a report.

### Grade a CLI tool

CLI grading is experimental: see [CLI grading](cli-grading.md) for what is run and for the sandbox and its limits.

```yaml
- pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:0.4.12
  variables:
    CLI: "node ./dist/cli.js"
    FAIL_UNDER: "B"
```

`CLI` is one line, split on spaces and never run through a shell. A word with a `/` that names an existing file is made
absolute against the clone directory, because the probe runs the tool in an empty temporary directory. `HEADERS`, `LOCKED`
and `LOCKFILE` do not apply. Set `KEEP_HOME: "true"` (mcpgrader 0.4.10 or newer, which every pipe version from 0.4.11 has) for
a tool that needs its own config, at the cost of isolation.

## Exit codes

The pipe exits with the code of mcpgrader.

| Code | Meaning |
|---|---|
| 0 | OK |
| 1 | The grade is below `FAIL_UNDER` |
| 2 | The probe failed (the server did not start or answer) |
| 3 | Usage error, including a bad pipe variable |
| 4 | Internal error |

## Pinning

The image is tagged `<version>`, `<major>.<minor>` and `<major>`, and `latest` for stable releases. A pre-release only
has its own version tag. The tag is also the mcpgrader version inside the image.

| Pin | Example | Trade-off |
|---|---|---|
| Exact version | `mcpgrader-pipe:0.4.12` | A known version and known grades. Update it yourself |
| Minor or major | `mcpgrader-pipe:0.4`, `mcpgrader-pipe:0` | Gets fixes with no change on your side. A release can change rules and grades (the report records the rule versions) |
| `latest` | `mcpgrader-pipe:latest` | Newest stable release. Do not use it for a build that must be repeatable |

For the strictest pin use the image digest: `docker://ghcr.io/mcpgrader/mcpgrader-pipe@sha256:<digest>`.

## Troubleshooting

- **Build the server first**, in an earlier command of the same step. Exit code 2 and "could not probe the server" usually mean the command failed to start. Run the same command locally.
- **Timeouts.** The probe has an overall limit of 120 seconds. Raise it with `--timeout` and `300` on two lines of `ARGS`.
- **OAuth-only servers.** mcpgrader does not run OAuth flows. Grade a saved snapshot (see [Grading servers behind OAuth/SSO](oauth-servers.md)).
- **No comment on the pull request.** The pipe needs a pull request pipeline (`pull-requests:`) and `BITBUCKET_ACCESS_TOKEN` with `pullrequest:write`. The log says which is missing.
- **A `mcpgrader.toml` in the repository** is read as a config. Config found automatically cannot lower a `SEC*` severity or use `${VAR}` in `[server]`.
