<p align="center"><img src="https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/assets/readme/hero.png" alt="mcpgrader: report cards for MCP servers and CLIs. Three example report cards: an MCP server graded A 100, the same server graded C, and the jq command-line tool graded A 100" width="100%"></p>

<h1 align="center">mcpgrader</h1>

[![CI](https://github.com/mcpgrader/mcpgrader/actions/workflows/ci.yml/badge.svg)](https://github.com/mcpgrader/mcpgrader/actions/workflows/ci.yml)
[![coverage](https://img.shields.io/codecov/c/github/mcpgrader/mcpgrader?label=coverage)](https://codecov.io/gh/mcpgrader/mcpgrader)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/mcpgrader/mcpgrader#license)
[![npm](https://img.shields.io/npm/v/mcpgrader?label=npm)](https://www.npmjs.com/package/mcpgrader)
[![cargo](https://img.shields.io/crates/v/mcpgrader?label=cargo)](https://crates.io/crates/mcpgrader)
[![homebrew](https://img.shields.io/github/v/release/mcpgrader/mcpgrader?label=homebrew&logo=homebrew)](https://github.com/mcpgrader/homebrew-tap)
[![skill](https://img.shields.io/npm/v/@mcpgrader/skill?label=skill)](https://github.com/mcpgrader/mcpgrader/blob/main/docs/agent-skill.md)
[![GitHub Action](https://img.shields.io/github/v/release/mcpgrader/mcpgrader?label=GitHub%20Action&logo=githubactions&logoColor=white)](https://github.com/marketplace/actions/mcpgrader)
[![Bitbucket Pipe](https://img.shields.io/github/v/release/mcpgrader/mcpgrader?label=Bitbucket%20Pipe&logo=bitbucket&logoColor=white)](https://github.com/mcpgrader/mcpgrader/blob/main/docs/bitbucket-pipe.md)

Report cards for MCP servers. One offline binary that grades your
[Model Context Protocol](https://modelcontextprotocol.io) server A to F on spec
conformance, tool quality, security and token cost, in your terminal and in CI.
It can also grade command-line tools ([experimental](#grade-a-cli-experimental)).

See it on real servers: the [leaderboard](https://mcpgrader.github.io/leaderboard/), a demo of report cards
for a selection of popular MCP servers, re-checked daily.

![mcpgrader grading an MCP server in the terminal](https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/docs/demo.svg)

## Why

An agent only knows your server through what `tools/list` says. Vague names and
descriptions lead to the wrong tool or the wrong arguments. Every tool definition
costs context tokens in every session, so a bloated list makes the agent slower
and more expensive. Tool descriptions also go straight into the model's prompt, so
hidden instructions or lookalike Unicode in them are an attack surface. These
problems are easy to miss by hand, and mcpgrader points to each one with a fix.

- **Offline, single binary.** No account, no service, no network during grading. Checks are pure functions of what the server advertises, and mcpgrader never calls a tool unless you list fixtures in a config file ([details](https://github.com/mcpgrader/mcpgrader/blob/main/docs/usage.md#measuring-call-latency-opt-in)).
- **An A to F report card.** Spec conformance, tool quality, security and token cost roll up into one letter, with the findings and fixes behind it.
- **CI native.** Exit codes, `--fail-under`, markdown, SARIF and JUnit output, a lockfile for changed tools, a GitHub Action and a Bitbucket Pipe that comment on pull requests.

## Quick start

Pick one way to get the binary (all of them are described in [Installation](https://github.com/mcpgrader/mcpgrader/blob/main/docs/installation.md)):

```bash
# npm (no install script, prebuilt binary)
npx mcpgrader --help
npm i -g mcpgrader

# macOS and Linux install script
curl -fsSL https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/install.sh | sh

# Homebrew (stable releases)
brew install mcpgrader/tap/mcpgrader

# Rust (add --version <x.y.z-alpha.n> for a pre-release; see crates.io for published versions)
cargo install mcpgrader --locked
```

Or download a binary from [Releases](https://github.com/mcpgrader/mcpgrader/releases).

Then grade a server:

```bash
# A local stdio server
mcpgrader -- npx -y @modelcontextprotocol/server-everything

# A remote Streamable HTTP server
# (single quotes: mcpgrader reads MCP_TOKEN itself and never prints it)
mcpgrader --header 'Authorization: Bearer ${MCP_TOKEN}' https://example.com/mcp

# A remote server behind a login (OAuth/SSO through mcp-remote: log in once in the browser)
mcpgrader -- npx -y mcp-remote https://mcp.example.com/mcp

# In CI: exit with code 1 when the grade is below B
mcpgrader --fail-under B -- node build/index.js
```

For servers behind a login, see [Grading servers behind OAuth/SSO](https://github.com/mcpgrader/mcpgrader/blob/main/docs/oauth-servers.md): mcpgrader waits up to `--timeout` (default 120s) while you log in.

mcpgrader starts the command you give it, reads what the server advertises and grades it. It does not call tools unless you configure fixtures. Every finding comes with a fix.

## Run it in CI

Grade your server on every pull request and fail the build below a grade you choose. Both can post the report as a pull request comment that is updated on each run.

**GitHub Actions.** The [GitHub Action](https://github.com/mcpgrader/mcpgrader/blob/main/docs/github-action.md) ([Marketplace](https://github.com/marketplace/actions/mcpgrader)) also uploads SARIF to code scanning and can save a report card:

```yaml
- uses: mcpgrader/mcpgrader@v0
  with:
    command: node build/index.js   # or url: https://..., or snapshot: path.json
    fail-under: B
```

**Bitbucket Pipelines.** The [Bitbucket Pipe](https://github.com/mcpgrader/mcpgrader/blob/main/docs/bitbucket-pipe.md) also shows JUnit results in the Tests tab and a Code Insights report on the pull request:

```yaml
- pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:0
  variables:
    COMMAND: "node build/index.js"   # or URL: https://..., or SNAPSHOT: path.json
    FAIL_UNDER: "B"
```

Any other CI can run the binary directly: `mcpgrader --fail-under B -- node build/index.js` exits with code 1 below B, and `--report junit=results.xml` or `--report sarif=results.sarif` writes a file your CI can pick up.

## Grade a CLI (experimental)

The same A to F grade works for a command-line tool, judged on how people and coding agents can use it: help, version and error conventions, help text quality, and how many tokens an agent spends reading the help. Only parser-level invocations are run (help, version, one unknown flag), never a real subcommand, with stdin closed, a scrubbed environment and a throwaway HOME (`--keep-home` runs a tool that needs its own config or plugins with your real one).

```bash
# Grade an installed CLI
npx -y mcpgrader cli -- gh

# Save a JSON report
mcpgrader cli --format json --out cli-report.json -- uv

# A CLI you are developing
mcpgrader cli -- ./target/release/mytool

# In CI: exit with code 1 when the grade is below B
mcpgrader cli --fail-under B -- ./target/release/mytool
```

```text
  gh version 2.69.0 (2025-03-19) | CLI grade A  (97)  (experimental)

  Conventions   100  ####################  1 info
  Quality        90  ##################..  7 warn, 6 info
  Security      100  ####################  no findings
  Performance   100  ####################  root help = 504 tokens (o200k), 1 info

  warn  CLI102 Quality
      issue: 3 of 15 listed commands have a one-word or very short description: close, edit, pin
      fix: Describe what each command does in a short sentence.
```

Some popular CLIs, graded with default options (the [full table](https://github.com/mcpgrader/mcpgrader/blob/main/docs/cli-grading.md#sample-grades) has more):

| CLI | Grade | Why not A |
|---|---|---|
| `gh` 2.69 | A (97) | a few very short command descriptions |
| `npm` 10.9 | B (91) | `npm --help` exits 1 (CLI002), and an unknown flag prints its error on stdout, not stderr (CLI005) |
| `aws` 2.38 | B (89) | `aws --help` is a usage error; help is `aws help` (CLI002) |
| `node` 22.22 | B (87) | root help costs over 4,000 tokens, many flags have no description |

This is experimental: rules and scores may change. See [CLI grading](https://github.com/mcpgrader/mcpgrader/blob/main/docs/cli-grading.md) for what is run, the sandbox and its limits. In CI, the [GitHub Action](https://github.com/mcpgrader/mcpgrader/blob/main/docs/github-action.md) grades a tool with `cli: node ./dist/cli.js`.

## What it checks

- **Spec conformance:** tool names, input and output schemas.
- **Tool quality:** descriptions, parameters, naming and annotations.
- **Security heuristics:** hidden instructions, suspicious Unicode, tool shadowing, exfiltration hints, command-like parameters, plain HTTP and changed tools. They say "suspicious", never "malicious".
- **Performance and token cost:** response time and the size of `tools/list`, plus readiness for MCP 2026-07-28.

Every rule, with its severity, is listed in [Checks](https://github.com/mcpgrader/mcpgrader/blob/main/docs/checks.md).

## How grading works

The overall score is 30% Security, 30% Quality, 25% Performance and 15% Spec, and maps to a letter: A from 90, B from 80, C from 70, D from 60, otherwise F. Errors cap the grade (one error caps it at B, two at C, a security error at D, an SEC001 error at F), and a `tools/list` over 20,000 tokens caps it at C. Below A, the report says why in up to three reasons. Severity overrides and `--disable` run before scoring. See [Grading](https://github.com/mcpgrader/mcpgrader/blob/main/docs/grading.md) for the details, [the rubric](https://github.com/mcpgrader/mcpgrader/blob/main/docs/rubric.md) for the weights and [the calibration](https://github.com/mcpgrader/mcpgrader/blob/main/docs/calibration.md) for how they were tuned against real servers.

## Share your report card

Add `--card` to any grade to also write a 1200x630 PNG card (grade, score, category bars, finding counts) for your README or a post:

```bash
mcpgrader --card card.png -- node build/index.js
mcpgrader cli --card card.png -- gh
mcpgrader card verify card.png   # check a card against the data embedded in it
```

The card never shows a URL, path, header or description. See [Report cards](https://github.com/mcpgrader/mcpgrader/blob/main/docs/report-cards.md).

## Fix your server with an agent

mcpgrader ships an agent skill. Ask your coding agent to grade your MCP server or your command-line tool and it runs the CLI, fixes the findings in your source with small edits, and re-runs until your target grade (A by default). It works with Claude Code, Codex, GitHub Copilot, Cursor, Rovo Dev, Gemini CLI, OpenCode and other agents that read Agent Skills. Run `npx @mcpgrader/skill` to install it for the agents it finds on your machine, or use the Claude Code plugin (`/plugin marketplace add mcpgrader/mcpgrader`). See [Agent skill](https://github.com/mcpgrader/mcpgrader/blob/main/docs/agent-skill.md) for every agent's path, every install route and the guardrails.

## How it compares

Other tools cover nearby ground and complement mcpgrader. MCP Inspector lets you
connect to a server and try its tools by hand. The official MCP conformance
suite tests a server's protocol behaviour against the specification, and there
are other scanners focused on MCP security. mcpgrader's niche is a single
offline report card that combines spec conformance, tool quality, security
heuristics and token cost, and fits into CI. It does not call tools, so it does
not test what a tool does when it runs.

## Docs

- [Installation](https://github.com/mcpgrader/mcpgrader/blob/main/docs/installation.md): every install channel, checksums, build from source.
- [Usage](https://github.com/mcpgrader/mcpgrader/blob/main/docs/usage.md): flags, targets, output formats, config file, lockfile, `batch`, `scan`, the interactive view and exit codes.
- [Grading](https://github.com/mcpgrader/mcpgrader/blob/main/docs/grading.md): score, caps, token cost and migration readiness.
- [Checks](https://github.com/mcpgrader/mcpgrader/blob/main/docs/checks.md): every rule.
- [CLI grading](https://github.com/mcpgrader/mcpgrader/blob/main/docs/cli-grading.md): `mcpgrader cli`, the experimental grade for command-line tools.
- [GitHub Action](https://github.com/mcpgrader/mcpgrader/blob/main/docs/github-action.md): inputs, outputs and examples.
- [Bitbucket Pipe](https://github.com/mcpgrader/mcpgrader/blob/main/docs/bitbucket-pipe.md): the same for Bitbucket Pipelines, with Code Insights and the Tests tab.
- [Report cards](https://github.com/mcpgrader/mcpgrader/blob/main/docs/report-cards.md): `--card`, a shareable PNG of a grade, and `mcpgrader card verify`.
- [Agent skill](https://github.com/mcpgrader/mcpgrader/blob/main/docs/agent-skill.md): the plugin, the fix loop and guardrails.
- [OAuth/SSO servers](https://github.com/mcpgrader/mcpgrader/blob/main/docs/oauth-servers.md): grading servers behind a browser login through `mcp-remote`.
- [Leaderboard](https://github.com/mcpgrader/mcpgrader/blob/main/docs/leaderboard.md): the `site` command and the publishing workflow. The live demo is at [mcpgrader.github.io/leaderboard](https://mcpgrader.github.io/leaderboard/).
- [Rubric](https://github.com/mcpgrader/mcpgrader/blob/main/docs/rubric.md), [calibration](https://github.com/mcpgrader/mcpgrader/blob/main/docs/calibration.md), [design](https://github.com/mcpgrader/mcpgrader/blob/main/docs/design.md), [interactive view frames](https://github.com/mcpgrader/mcpgrader/blob/main/docs/tui.md) and [releasing](https://github.com/mcpgrader/mcpgrader/blob/main/docs/releasing.md).

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](https://github.com/mcpgrader/mcpgrader/blob/main/CONTRIBUTING.md) for the dev setup and how to add a rule, and
[AGENTS.md](https://github.com/mcpgrader/mcpgrader/blob/main/AGENTS.md) for the build and test commands. To report
a wrong finding, open a "False positive" issue. To report a vulnerability, see [SECURITY.md](https://github.com/mcpgrader/mcpgrader/blob/main/SECURITY.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/mcpgrader/mcpgrader/blob/main/LICENSE-APACHE))
- MIT license ([LICENSE-MIT](https://github.com/mcpgrader/mcpgrader/blob/main/LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

For LLMs and coding agents, a short index of these docs is in [llms.txt](https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/llms.txt).
