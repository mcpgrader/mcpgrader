# Changelog

The skill is versioned on its own stream (tags `skill-vX.Y.Z`). The single source of the version is `package.json` in this directory. The plugin manifest version is stamped from it by `scripts/sync-skill.sh`.

The skill is `0.x` because it depends on the CLI's JSON report (`schemaVersion` "2"), which may still change before the CLI is stable. Each skill release declares the CLI range and report schema it supports.

## Unreleased

- "After the grade is good" offers a shareable PNG report card (`--card`, CLI 0.4.5 or newer) when the grade improved in the session, and says a self-graded card is not proof of the grade.

## 0.4.0

- Fix: the supported CLI range is now `>=0.2.0-alpha.7 <1.0.0` (was `<0.4.0`), so the skill works with CLI 0.4.x. The report `schemaVersion` is the contract: section 1 asks to upgrade only a CLI below the minimum, goes on with a newer CLI, and stops only on a `schemaVersion` mismatch (`"2"` for a server report, `"1"` with `kind` `"cli"` for a command-line tool report).
- New section "Non-interactive use": always `--format json --out <file>`, `CI=1`, `NO_COLOR=1` and `MCPGRADER_NO_PROGRESS=1` for every run (works on every supported CLI), never wait for input, and the exit codes of both modes. Every example command uses them.
- New section "Grade a CLI": build the user's tool, run `mcpgrader cli --format json --out ... -- <command>` (experimental, CLI 0.4.0 or newer), read the report and fix the `CLI001` to `CLI303` findings in the tool's source. `CLI4xx` hints and anything that changes behaviour are proposed, not applied. Never runs the tool's real subcommands. Offline regrade with `mcpgrader cli snapshot` and `mcpgrader check --snapshot`.
- "Add mcpgrader to CI" shows the Action's `cli:` input.
- The description and compatibility fields cover command-line tools.

## 0.3.0

- The installer knows Cursor and Rovo Dev: `--agent cursor` and `--agent rovodev` install into `~/.agents/skills`, which both read natively, and plain `npx @mcpgrader/skill` detects them from `~/.cursor` and `~/.rovodev`. No change to the skill text.

- New: grading a server behind a login (OAuth/SSO) through `mcp-remote`. The agent tells the user a browser will open and never completes the login itself; the login is cached by `mcp-remote`, so the fix loop does not prompt again. Only the user's own server is graded this way.
- New section "Add mcpgrader to CI": when the user asks, the agent writes `.github/workflows/mcpgrader.yml` with the server's build steps, `fail-under` set to the current grade, least-privilege permissions and fork guards, then shows it to the user without committing.

## 0.2.1

- First npm release of the 0.2.0 changes. 0.2.0 was tagged but never published to npm: its release smoke test still expected the Claude Code only installer. No change to the skill or the installer.

## 0.2.0

- The skill is agent-neutral: the wording no longer assumes Claude Code, and the frontmatter names any agent that supports Agent Skills and has shell access. The checks and guardrails are unchanged.
- `npx @mcpgrader/skill` installs for every coding agent it detects (Codex, GitHub Copilot, OpenCode, Gemini CLI, Amp, Roo Code and others via `~/.agents/skills`, Claude Code via `~/.claude/skills`, Cline via `~/.cline/skills`). New flags `--agent`, `--all`, `--list`, `--uninstall` and `--yes`; it shows a plan and asks before writing, and `--project` now uses `.agents/skills`, `.claude/skills` and `.cline/skills` under the git root.

## 0.1.2

- Install suggestions use the stable npm package (`npm i -g mcpgrader`, `npx mcpgrader`) and the Homebrew tap (`brew install mcpgrader/tap/mcpgrader`) instead of `@next` and a downloaded formula.

## 0.1.1

- Published from CI (`release-skill.yml`) with npm provenance. The skill's instructions are unchanged from 0.1.0.

## 0.1.0

- First release of the `mcpgrader` skill: checks the CLI version and report schema, finds how to start the server, runs `mcpgrader --no-config --format json`, and loops on the findings (errors, caps, warns, infos) with small edits until the target grade. Handles exit codes, `${VAR}` headers, grouped findings, `deduction` ranking and MIG rules.
- Supports CLI `>=0.2.0-alpha.7 <0.4.0` and report schema `"2"`.
- Distributed as a Claude Code plugin (`/plugin marketplace add mcpgrader/mcpgrader`), `npx @mcpgrader/skill`, and a zip for the Claude app.
