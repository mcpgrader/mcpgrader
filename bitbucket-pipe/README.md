# Bitbucket Pipe: mcpgrader

Grade an MCP server A to F in Bitbucket Pipelines with [mcpgrader](https://github.com/mcpgrader/mcpgrader).
The pipe starts or reads your server, checks it for spec conformance, tool quality, security and token
cost, and fails the step when the grade is below the letter you set. It also grades a command-line tool
(experimental). The full guide is in [docs/bitbucket-pipe.md](https://github.com/mcpgrader/mcpgrader/blob/main/docs/bitbucket-pipe.md).

## YAML Definition

Add the following to the `script` section of a step in your `bitbucket-pipelines.yml`:

```yaml
- step:
    name: Grade the MCP server
    script:
      - npm ci && npm run build
      - pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:0.4.12
        variables:
          COMMAND: "node build/index.js"
          FAIL_UNDER: "B"
    artifacts:
      - mcpgrader-reports/**
```

## Variables

Set exactly one of `COMMAND`, `URL`, `SNAPSHOT` or `CLI`.

| Variable | Usage |
|---|---|
| COMMAND (*) | Shell command that starts a stdio MCP server, run as `bash -c`. For example `node build/index.js` |
| URL (*) | URL of a Streamable HTTP MCP server |
| SNAPSHOT (*) | Path of a saved snapshot JSON to grade offline |
| CLI (*) | EXPERIMENTAL. Command line of a command-line tool to grade, for example `node ./dist/cli.js`. Split on whitespace, no quoting, no shell |
| HEADERS | HTTP headers for a `URL` target, one `Name: Value` per line. Use a secured repository variable |
| FAIL_UNDER | Fail the step when the grade is below this letter: A, B, C, D or F |
| LOCKED | `true` to compare the tools with a lockfile and report changes as SEC008 errors. Default: `false`. Not with `CLI` |
| LOCKFILE | Lockfile path. Default: `mcpgrader.lock`. Only with `LOCKED`. Not with `CLI` |
| ARGS | Extra mcpgrader arguments, one argument per line, with no shell word splitting |
| CARD | Path of a report card PNG to write, relative to the clone directory. Empty means no card |
| CARD_THEME | Card colour scheme, `dark` or `light`. Default: `dark` |
| KEEP_HOME | `true` to run a `CLI` target with your real `HOME` instead of a throwaway one. Default: `false`. Only with `CLI` |
| REPORT_DIR | Directory for `mcpgrader.md` and `mcpgrader.json`, relative to the clone directory. Default: `mcpgrader-reports` |
| CODE_INSIGHTS | `true` to send a Code Insights report for the commit. Default: `true` |
| COMMENT | `true` to post or update one comment on the pull request. Default: `true` |
| BITBUCKET_ACCESS_TOKEN | Repository access token with the `pullrequest:write` scope. Only needed for the pull request comment |
| DEBUG | `true` to log more detail (`-v`). Default: `false` |

_(*) = required variable. Exactly one of the four targets is required._

## Details

The pipe writes `mcpgrader.md` and `mcpgrader.json` to `REPORT_DIR`, and a JUnit file to
`test-results/mcpgrader.xml` (not for `CLI`), which Pipelines shows in the Tests tab. It sends a
Code Insights report with the grade, the score and up to 100 findings to the commit, so they show on the
pull request. With a repository access token it also posts the markdown report as a pull request comment
and updates that comment on later pushes.

The step fails with mcpgrader's exit code: 0 ok, 1 grade below `FAIL_UNDER`, 2 probe failed, 3 usage
error, 4 internal error. A failed Code Insights call or comment is a warning and never fails the step.

The image has Node.js 22 (with `npx`), Python 3 and `uv` (with `uvx`), so a server started with
`npx -y <package>` or `uvx <package>` works. Build your own server in an earlier command of the same step.

## Prerequisites

- A Bitbucket Pipelines step that has your repository checked out. Build the server before the pipe.
- For the pull request comment only: a repository access token with the `pullrequest:write` scope, stored
  as a secured repository variable named `BITBUCKET_ACCESS_TOKEN`.

## Examples

Grade a remote server on every pull request, with a secret header:

```yaml
pipelines:
  pull-requests:
    "**":
      - step:
          script:
            - pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:0.4.12
              variables:
                URL: "https://example.com/mcp"
                HEADERS: "Authorization: Bearer $MCP_TOKEN"
                FAIL_UNDER: "B"
                BITBUCKET_ACCESS_TOKEN: $BITBUCKET_ACCESS_TOKEN
```

Grade a command-line tool (experimental):

```yaml
- step:
    script:
      - npm ci && npm run build
      - pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:0.4.12
        variables:
          CLI: "node ./dist/cli.js"
          FAIL_UNDER: "B"
```

## Support

Report a problem or ask a question at [github.com/mcpgrader/mcpgrader/issues](https://github.com/mcpgrader/mcpgrader/issues).
