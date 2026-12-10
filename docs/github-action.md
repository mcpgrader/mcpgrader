# GitHub Action

Grade an MCP server on every pull request. The action installs a released
`mcpgrader`, grades your server, writes the report to the job summary, posts one
comment on the pull request and can upload SARIF to code scanning. A complete,
runnable example is in [mcpgrader/action-example](https://github.com/mcpgrader/action-example).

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
      - uses: actions/checkout@v7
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
`security-events: write` permission. Set `sarif-upload: false` to write the file
without uploading it, for example to upload it yourself or to keep it as an artifact.

## Inputs

Set exactly one of `command`, `url`, `snapshot` or `cli`.

| Input | Default | Meaning |
|---|---|---|
| `command` | | Shell command for a stdio server, run as `mcpgrader -- bash -c "$command"` |
| `url` | | Streamable HTTP server URL |
| `snapshot` | | Saved snapshot JSON to grade offline |
| `cli` | | Command line of a command-line tool to grade (experimental), run as `mcpgrader cli -- <words>`. See [Grade a CLI tool](#grade-a-cli-tool) |
| `headers` | | Newline-separated `Name: Value` lines, each passed as `--header` (URL targets only) |
| `fail-under` | | Fail when the grade is below this letter |
| `locked` | `false` | Compare the tools with a lockfile (SEC008). Not with `cli` |
| `lockfile` | | Lockfile path (default `mcpgrader.lock`). Not with `cli` |
| `args` | | Extra CLI arguments, one per line, with no shell word splitting |
| `version` | `latest` | Release tag to install. `latest` is the newest published release, pre-releases included |
| `binary` | | Path to a prebuilt mcpgrader. Skips the download |
| `comment` | `true` | Post or update the PR comment. Only acts on `pull_request` events |
| `sarif` | `false` | Write SARIF and upload it to code scanning |
| `sarif-upload` | `true` | `false` to write the SARIF file but skip the upload (no `security-events: write` needed) |
| `sarif-file` | | Repo-relative file SARIF results point at (`--sarif-file`) |
| `card` | | Path of a [report card](report-cards.md) PNG to write, relative to `working-directory`. Empty means no card |
| `card-theme` | `dark` | Card colour scheme, `dark` or `light`. Only with `card` |
| `card-artifact-name` | `mcpgrader-card` | Name of the artifact the card is uploaded as. Empty means do not upload. Only with `card` |
| `attest` | `false` | Attest the card with `actions/attest-build-provenance` and label it `CI-attested`. Needs `card`, and see [Permissions](#permissions) |
| `working-directory` | | Directory to run in |
| `github-token` | `github.token` | Token for the release download and the comment |

## Outputs

| Output | Meaning |
|---|---|
| `grade` | Letter grade, A to F |
| `score` | Numeric score, 0 to 100 |
| `report-json` | Path to the JSON report |
| `card` | Absolute path of the report card PNG. Empty when `card` is not set or the probe failed |

The markdown report (`mcpgrader.md`) and, with `sarif: true`, the SARIF file
(`mcpgrader.sarif`) are written next to the JSON report. Read an output in a later
step through `env`, never by putting `${{ }}` inside a `run` script:

```yaml
- uses: mcpgrader/mcpgrader@v0
  id: mcpgrader
  with:
    command: node dist/index.js
- name: Show the grade
  env:
    GRADE: ${{ steps.mcpgrader.outputs.grade }}
    SCORE: ${{ steps.mcpgrader.outputs.score }}
  run: echo "Grade $GRADE ($SCORE/100)"
```

The `grade` and `score` outputs need `jq`, which every GitHub-hosted runner has.
They are empty when the probe failed, because no report is written then.

## Workflows to copy

Every workflow here grades with `fail-under: B`. Pick the letter that suits you.

### Node stdio server

Build the server first, then point `command` at the built entry point.

```yaml
name: MCP grade
on: pull_request

permissions:
  contents: read
  pull-requests: write

jobs:
  grade:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: actions/setup-node@v7
        with:
          node-version: 22
          cache: npm
      - run: npm ci
      - run: npm run build
      - uses: mcpgrader/mcpgrader@v0
        with:
          command: node dist/index.js
          fail-under: B
```

### Python (uv) server

```yaml
name: MCP grade
on: pull_request

permissions:
  contents: read
  pull-requests: write

jobs:
  grade:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: astral-sh/setup-uv@v10.4.2
      - run: uv sync --locked
      - uses: mcpgrader/mcpgrader@v0
        with:
          command: uv run my-mcp-server
          fail-under: B
```

A stdio server only gets `PATH` and `HOME` from mcpgrader. To pass it more
environment, add `--env` through `args`, one argument per line:

```yaml
          args: |
            --env
            MY_SERVER_MODE=test
```

### Remote server with headers from secrets

`headers` takes one `Name: Value` per line. The action masks every value in the
logs and mcpgrader never writes a header value to a report.

```yaml
name: MCP grade
on:
  push:
    branches: [main]
  schedule:
    - cron: "0 6 * * 1"

permissions:
  contents: read

jobs:
  grade:
    runs-on: ubuntu-latest
    steps:
      - uses: mcpgrader/mcpgrader@v0
        with:
          url: https://example.com/mcp
          headers: |
            Authorization: Bearer ${{ secrets.MCP_TOKEN }}
            X-Org: acme
          fail-under: B
```

Secrets are not available to pull requests from forks (see
[Fork pull requests](#fork-pull-requests)), so run this on `push` and `schedule`, or
guard the job with `if: github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository` (true on push and schedule, false only for a fork pull request).

### SARIF upload to code scanning

```yaml
name: MCP grade
on:
  push:
    branches: [main]
  pull_request:

permissions:
  contents: read
  pull-requests: write
  security-events: write

jobs:
  grade:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: npm ci && npm run build
      - uses: mcpgrader/mcpgrader@v0
        with:
          command: node dist/index.js
          sarif: true
          sarif-file: package.json
```

A server has no source file, so each result points at line 1 of one repo file.
`sarif-file` picks it. Without it mcpgrader uses the first of `mcpgrader.toml`,
`mcpgrader.lock` and `README.md` in the working directory. The upload runs even
when the grade fails `fail-under`, and a failed upload (for example on a
repository without code scanning) is a warning and does not fail the job.

### Grade a CLI tool

CLI grading is experimental: the rules, scores and report layout may change. See
[CLI grading](cli-grading.md) for what is run and for the sandbox and its limits.
`cli` runs `mcpgrader cli -- <command>` and grades the tool from its help, version and
error behaviour. It never runs a real subcommand, but a tool that ignores `--help`
still acts, so grade only tools you built or trust.

```yaml
name: CLI grade
on: pull_request

permissions:
  contents: read
  pull-requests: write      # the PR comment

jobs:
  grade:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: npm ci && npm run build
      - uses: mcpgrader/mcpgrader@v0
        with:
          cli: node ./dist/cli.js   # or ./target/release/mytool after cargo build --release
          fail-under: B
```

How `cli` differs from `command`:

- `command` is run through `bash -c`, so it may use pipes, variables and quotes. `cli` is
  never run through a shell. It is split on whitespace into the program and its fixed
  arguments (`cli: python3 -m pip` grades `python3 -m pip`), with no quoting, no
  variable expansion and no globbing. Put a tool whose path has a space in a wrapper script.
- The probe runs the tool in an empty temporary directory, so the action turns each word
  that contains a `/` and names an existing file or directory (like `./dist/cli.js`) into an
  absolute path. Write `node ./cli.js`, not `node cli.js`. Use forward slashes on Windows.
- Build the tool first. The tool is started in a scrubbed environment (see
  [CLI grading](cli-grading.md#the-sandbox-and-what-it-does-not-protect-against)),
  and `PATH` is kept.
- `headers`, `locked` and `lockfile` do not apply and are input errors (exit code 3), like an
  empty `cli`. `sarif` works: the SARIF file is written and uploaded as for a server.
  `args` are passed to `mcpgrader cli` before `--`, so only its options (for example
  `--disable`, `--max-depth`, `--env`) are valid.
- The `grade`, `score` and `report-json` outputs, the job summary, the pull request comment
  and `fail-under` work as for a server. The JSON report has `kind: cli` and a different
  layout: see [CLI grading](cli-grading.md#output).

### Share a report card

`card` also writes a 1200x630 PNG of the grade (see [Report cards](report-cards.md)),
and the action uploads it as an artifact. With `attest: true` it is attested too, so
anyone can check with `gh attestation verify` that a workflow in your repository made it.

```yaml
name: MCP card
on:
  push:
    branches: [main]

permissions:
  contents: read
  id-token: write       # attest: true
  attestations: write   # attest: true

jobs:
  card:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: npm ci && npm run build
      - uses: mcpgrader/mcpgrader@v0
        with:
          command: node dist/index.js
          card: card.png
          card-theme: dark
          attest: true
          comment: false
```

How it works:

- The card is written for every target (`command`, `url`, `snapshot` and `cli`) even when
  `fail-under` trips, and not when the probe failed (there is nothing to draw). A relative
  `card` path is relative to `working-directory`. The `card` output is its absolute path.
- `card` needs mcpgrader 0.4.5 or newer: with an older `version` the action stops with an
  input error. Any file already at the `card` path is deleted before grading, so a card left by
  an earlier step is never uploaded or attested. The path must not contain `[`, `]`, `*` or `?`.
- The card is uploaded with `actions/upload-artifact` under `card-artifact-name`, with
  `overwrite: true` so that a re-run of the same workflow replaces it. An artifact name
  is unique per workflow run, so give each job of a matrix its own `card-artifact-name`
  (for example `card-${{ matrix.name }}`), or the last one wins. Set it to an empty
  string to keep the file only on the runner, for example to commit it or attach it to a
  release yourself.
- Artifacts expire (90 days by default). To publish the card, copy it from the artifact or
  from the `card` output to a release asset or to your repository, and keep the PNG
  itself: image hosts and social networks re-encode it and drop the embedded data.
- Without `attest` the card says `self-graded`. With `attest: true` the action sets
  `MCPGRADER_CARD_PROVENANCE=ci-attested` for that run, so the card says `CI-attested`,
  and then runs `actions/attest-build-provenance` on the card. The label alone proves
  nothing, the attestation does: see
  [Verification levels](report-cards.md#verification-levels).
- `attest: true` without `card` is an input error. It also fails right away, before
  grading, when the job lacks the `id-token: write` permission (the message names the
  permissions). A missing `attestations: write` fails the attestation step, which is
  not `continue-on-error`: a card you asked to attest never silently stays unattested.
- Pull requests from forks get neither permission. Guard `attest` like the other
  write features, which is `false` for a fork pull request and `true` everywhere else:
  `attest: ${{ github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository }}`.
  Attesting on pull requests also means a pull request can mint an attested card, so
  usually attest on `push` to your default branch only.

### Lockfile check

Pin the tool definitions you reviewed, then fail CI when a server changes them
(a "rug pull", reported as SEC008, which caps the grade at D).

```bash
mcpgrader lock -- node dist/index.js   # writes mcpgrader.lock
git add mcpgrader.lock
git commit -m "Pin the MCP tool definitions"
```

```yaml
name: MCP grade
on: pull_request

permissions:
  contents: read
  pull-requests: write

jobs:
  grade:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: npm ci && npm run build
      - uses: mcpgrader/mcpgrader@v0
        with:
          command: node dist/index.js
          locked: true
          # lockfile: path/to/other.lock   # default: mcpgrader.lock
          fail-under: B
```

A missing lockfile is a usage error (exit code 3). When a tool changes on purpose,
run `mcpgrader lock` again, review the diff of the lockfile and commit it.

### Monorepo with several servers

Run one job per server. Set `comment: false`: there is one comment per pull
request, so parallel jobs would overwrite each other. Each job still writes its
own report to its job summary.

```yaml
name: MCP grade
on: pull_request

permissions:
  contents: read

jobs:
  grade:
    name: grade ${{ matrix.server.name }}
    runs-on: ubuntu-latest
    strategy:
      fail-fast: false
      matrix:
        server:
          - { name: files, dir: servers/files, command: node dist/index.js }
          - { name: search, dir: servers/search, command: node dist/index.js }
          - { name: notes, dir: servers/notes, command: uv run notes-server }
    steps:
      - uses: actions/checkout@v7
      - uses: actions/setup-node@v7
        with:
          node-version: 22
      - uses: astral-sh/setup-uv@v10.4.2
      - name: Build
        working-directory: ${{ matrix.server.dir }}
        run: |
          if [ -f package.json ]; then npm ci && npm run build; else uv sync --locked; fi
      - uses: mcpgrader/mcpgrader@v0
        with:
          command: ${{ matrix.server.command }}
          working-directory: ${{ matrix.server.dir }}
          fail-under: B
          comment: false
```

The comment holds the report of one run only. To get a comment, give one step
`comment: true`: grading several servers in one job with `comment: true` on the last
step posts the last report, and the earlier reports are only in the job summary.

## Permissions

Set `permissions:` on the workflow or the job. Once you set any permission,
every one you leave out is `none`.

| You use | Needed |
|---|---|
| Any grading | `contents: read` (for `actions/checkout`) |
| The pull request comment (`comment: true`, the default) | `pull-requests: write` |
| `sarif: true` (without `sarif-upload: false`) | `security-events: write`, and `actions: read` as well in a private repository |
| `attest: true` | `id-token: write` and `attestations: write`, with `contents: read`. A private repository needs a plan that supports attestations |
| `card` (without `attest`) | nothing more |
| `locked: true`, `fail-under`, `headers`, `version` | nothing more |

Set `comment: false` when you do not grant `pull-requests: write`, or the action
prints a warning each time it cannot post.

## Fork pull requests

A `pull_request` workflow started from a fork runs with a read-only token and no
secrets. So on a fork pull request:

- The comment is skipped with a warning. The report is still in the job summary,
  and the job still fails on `fail-under`.
- The SARIF upload fails and is reported as a warning. Guard it if you prefer a
  clean log: `sarif: ${{ github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository }}`
  (`false` for a fork pull request, `true` for a branch of your own repository and for
  push and schedule events, where there is no pull request).
- `attest: true` fails: a fork pull request gets no `id-token`, so the action stops
  with an input error before grading. Guard it as in
  [Share a report card](#share-a-report-card), or attest only on `push`.
- Anything built on `secrets.*`, such as `headers` for a remote server, is empty.
  Skip that job for forks with `if: github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository`.

Do not switch to `pull_request_target` to get a write token for forks, and above
all do not check out the pull request code in a `pull_request_target` workflow.
That event runs with a write token and your secrets, and the code you check out
and build or run (`npm run build`, the server itself) is written by the stranger
who opened the pull request. mcpgrader starts the server it grades, so this lets
them run code with your secrets. If you need comments on fork pull requests, grade
in a normal `pull_request` workflow, upload the report as an artifact, and post
the comment from a separate `workflow_run` workflow that treats the artifact as data
and never runs anything from it.

## Pinning

You pin two things: the action code and the mcpgrader binary it installs.

| Pin | Example | Trade-off |
|---|---|---|
| Moving major tag | `mcpgrader/mcpgrader@v0` | Gets fixes with no change on your side. A new release can change grades or rules (the report records the rule versions), and while the major version is 0 the tag moves on every release. |
| Release tag | `mcpgrader/mcpgrader@v0.3.0` | A known version. A tag can be moved by whoever controls the repository. |
| Full commit SHA | `mcpgrader/mcpgrader@<40-character SHA>` | Immutable, so the strictest choice for supply-chain safety. Updating it is manual, so let Dependabot raise the pull requests for you. |

The `version` input is separate and defaults to `latest`, the newest published
release including pre-releases. For stable grades, set it as well, for example
`version: v0.3.0`. The downloaded archive is checked against its SHA-256 file.

## Troubleshooting

- **Build the server first.** The action runs your `command` as it is. A stdio
  server that needs `npm run build`, `uv sync` or `cargo build` must be built in an
  earlier step, and `command` runs from the repository root unless you set
  `working-directory`. Exit code 2 and "could not probe the server" usually mean
  the command failed to start. Run the same command locally.
- **Timeouts.** The probe has an overall limit of 120 seconds. Slow starts, such as
  a first `npx` download, can hit it. Raise it with `--timeout` and `300` on two
  lines of `args`, or install the server in an earlier step so that it starts fast.
- **The server needs environment variables.** A stdio server only gets `PATH` and
  `HOME`. Pass the rest with `--env` and `NAME=VALUE` lines in `args` (see the
  Python example above).
- **OAuth-only servers.** mcpgrader does not run OAuth flows, and a CI job cannot
  open a browser. If the provider offers API tokens or personal access tokens, use
  `headers` with a secret. Otherwise grade a saved snapshot: run
  `mcpgrader snapshot --out snapshots/server.json -- <your command>` on a machine
  where you are logged in (see [Grading servers behind OAuth/SSO](oauth-servers.md)),
  commit the file and set `snapshot: snapshots/server.json`. A snapshot grades
  offline, so refresh it when the server changes.
- **Exactly one target.** Set one of `command`, `url` and `snapshot`. `headers`
  only works with `url`.
- **No grade output.** `grade` and `score` are empty when the probe failed or when
  `jq` is missing from a self-hosted runner.
- **A `mcpgrader.toml` in the repository** is read as a config. Config found
  automatically cannot lower a `SEC*` severity or use `${VAR}` in `[server]`,
  so a pull request cannot weaken the checks that way.
- **Self-hosted runners** other than Linux (x64, arm64), macOS (x64, arm64) or
  Windows (x64) need a prebuilt binary: install it and set `binary`.
