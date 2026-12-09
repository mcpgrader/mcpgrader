# Fix your server or CLI with an agent

mcpgrader ships an agent skill. Ask your coding agent (Claude Code, Codex, Copilot, Gemini CLI, OpenCode and others) to grade your MCP server, or your command-line tool, and it runs the CLI, reads the JSON report, fixes the findings in your source with small edits, and re-runs until your target grade (A by default). It reports the before and after grade, what it changed, and what it left alone and why.

For a command-line tool it builds the tool, runs [`mcpgrader cli`](cli-grading.md) (experimental, CLI 0.4.0 or newer), and fixes the conventions, help quality and help size findings (`CLI001` to `CLI303`). Findings that would add a feature, such as a `--json` option (`CLI401`), are proposed and not added unasked.

Example prompts:

> Grade my MCP server with mcpgrader and fix the findings. Target grade B. The server starts with `node build/index.js`.

> Grade my CLI with mcpgrader and fix what it finds. Build it with `cargo build --release`.

## Which install should I use?

| Route | Notes |
|---|---|
| `npx @mcpgrader/skill` (recommended) | Finds the coding agents on your machine, shows where it will copy the skill, asks, and installs for all of them. Works for every agent in the [table below](#supported-agents). See [the installer](#the-installer). |
| `npx skills add mcpgrader/mcpgrader` | The [skills.sh](https://github.com/vercel-labs/skills) CLI. It finds `skills/mcpgrader/SKILL.md` in this repo and installs for the agents you pick. Not maintained by mcpgrader. |
| Claude Code plugin | `/plugin marketplace add mcpgrader/mcpgrader`, then `/plugin install mcpgrader@mcpgrader`; works in the Claude Code CLI and the desktop app's Code tab. Adds the skill and a `/mcpgrader` command that takes an optional target grade (`/mcpgrader B`). |
| Zip upload | Download `mcpgrader-skill-<version>.zip` from the [releases](https://github.com/mcpgrader/mcpgrader/releases) (tags `skill-v*`) and upload it in the Claude app under Customize, Skills (code execution must be on in Settings, Capabilities). |
| Manual copy | Copy [`skills/mcpgrader/`](../skills/mcpgrader/SKILL.md) to the skills folder of your agent (see the table), or paste `SKILL.md` into any agent that takes custom instructions (`npx @mcpgrader/skill --print`). |

## Supported agents

The skill is a standard [Agent Skill](https://agentskills.io/specification): a folder with a `SKILL.md`. Every agent below reads that folder natively, so nothing is converted and no per-agent format is generated. Several agents share `~/.agents/skills`, so one copy there serves all of them. The docs of Claude Code and Cline do not document reading `~/.agents/skills`, so each gets its own copy.

| Agent | User path | Project path | Detected by | Source | Path documented | Detection |
|---|---|---|---|---|---|---|
| Claude Code | `~/.claude/skills/mcpgrader/` | `.claude/skills/mcpgrader/` | `~/.claude` | [docs](https://code.claude.com/docs/en/skills) | yes | yes |
| Codex CLI | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` | `~/.codex` | [docs](https://learn.chatgpt.com/docs/build-skills) | yes | inferred |
| GitHub Copilot (CLI, VS Code) | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` | `~/.copilot` | [docs](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-skills), [VS Code](https://code.visualstudio.com/docs/agents/reference/agent-skills-reference) | yes | inferred |
| OpenCode | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` | `~/.config/opencode` | [docs](https://opencode.ai/docs/skills/) | yes | yes |
| Gemini CLI | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` | `~/.gemini` | [docs](https://geminicli.com/docs/cli/skills/) | yes | yes |
| Cursor (Agents Window and editor) | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` | `~/.cursor` | [docs](https://docs.grok.com/build/agents-window/skills) | yes | yes |
| Rovo Dev CLI (`acli rovodev`) | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` | `~/.rovodev` | [docs](https://support.atlassian.com/rovo/docs/extend-rovo-dev-cli-with-agent-skills/) | yes | yes |
| Amp | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` | `~/.config/amp` | [docs](https://ampcode.com/docs/customize/skills) | yes | yes |
| Roo Code | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` | `~/.roo` | [docs](https://roocodeinc.github.io/Roo-Code/features/skills) | yes | yes |
| Cline | `~/.cline/skills/mcpgrader/` | `.cline/skills/mcpgrader/` | `~/.cline` | [docs](https://docs.cline.bot/customization/skills) | yes | yes |
| Goose | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` | `~/.config/goose` (not in Goose's docs) | [docs](https://goose-docs.ai/docs/guides/context-engineering/using-skills) (host not confirmed as Goose's official site) | yes | no |
| Windsurf | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` | `~/.codeium/windsurf` (not in its docs, which now use `~/.config/devin` and `~/.devin`) | [docs](https://docs.devin.ai/desktop/cascade/skills) | yes | no |
| Zed | `~/.agents/skills/mcpgrader/` | `.agents/skills/mcpgrader/` (trusted worktrees only) | `~/.config/zed` (not in its docs) | [docs](https://zed.dev/docs/ai/skills) | yes | no |

**Detection.** The installer treats an agent as present when its config directory exists. "yes" means the agent's docs name the directory. "inferred" means the directory is only implied (Codex's docs mention `config.toml`, and Copilot's docs name `~/.copilot` only as a skills location). Where the docs do not name a directory (Goose, Windsurf, Zed), the agent is never detected automatically, and `--list` marks it `unverified`. Install for it with `--agent goose` (or `--all`). Windows paths are `%USERPROFILE%` plus the same relative path. Only Cline and Roo Code document that form, so it is inferred for the others.

**Cursor.** Cursor loads Agent Skills natively. Its documentation is now served from `docs.grok.com` (`cursor.com/docs` redirects there, and Cursor's own [llms.txt](https://cursor.com/llms.txt) names it as the official docs host). The [skills page](https://docs.grok.com/build/agents-window/skills) lists `~/.agents/skills/` and `~/.cursor/skills/` for the user and `.agents/skills/` and `.cursor/skills/` per project, and says `~/.agents/skills/` is the only directory both the Agents Window and the `grok` terminal UI read, so that is where the installer writes.

- Install: `npx @mcpgrader/skill --agent cursor` (or plain `npx @mcpgrader/skill` when `~/.cursor` exists).
- Lands in: `~/.agents/skills/mcpgrader/SKILL.md` (`--project`: `.agents/skills/mcpgrader/SKILL.md`).
- Use it: ask the agent to "grade this MCP server with the mcpgrader skill", or name the skill (`mcpgrader`). Cursor runs terminal commands under its approval allowlist, so it asks before running `mcpgrader` unless you allow it.

**Rovo Dev.** The Rovo Dev CLI loads Agent Skills natively ([docs](https://support.atlassian.com/rovo/docs/extend-rovo-dev-cli-with-agent-skills/)) from `~/.rovodev/skills/` or `~/.agents/skills/` for the user and `.rovodev/skills/` or `.agents/skills/` per project. It runs shell commands through its bash tool, under the `toolPermissions.bash` rules in `~/.rovodev/config.yml` ([docs](https://support.atlassian.com/rovo/docs/use-tools-in-rovo-dev-cli/)), so it asks before running `mcpgrader` or `npx` unless a rule allows it.

- Install: `npx @mcpgrader/skill --agent rovodev` (or plain `npx @mcpgrader/skill` when `~/.rovodev` exists).
- Lands in: `~/.agents/skills/mcpgrader/SKILL.md` (`--project`: `.agents/skills/mcpgrader/SKILL.md`).
- Use it: ask Rovo Dev to "grade this MCP server with the mcpgrader skill". `/skills` in the CLI lists it.
- Not verified: whether the Rovo Dev IDE extension (VS Code, JetBrains) loads skills. Atlassian's skills page covers the CLI only.

**Fallbacks, not generated.** An agent without skill support can still use the text: `npx @mcpgrader/skill --print` writes `SKILL.md` to stdout. You can paste it into Copilot's `.github/copilot-instructions.md`, a Cursor `.cursor/rules/*.mdc` file or a Windsurf rule. Those formats have their own frontmatter and trigger rules and are not produced for you.

**Frontmatter.** `SKILL.md` carries only fields of the specification (`name`, `description`, `license`, `compatibility`, `metadata`), and `name` equals the folder name (`mcpgrader`), so strict loaders accept it. Zed needs the skill folder directly under the root, which is how it is installed.

### The installer

```bash
npx @mcpgrader/skill                    # detect agents, show the plan, ask, install
npx @mcpgrader/skill --yes              # same, without asking (scripts, CI)
npx @mcpgrader/skill --agent codex --agent claude
npx @mcpgrader/skill --all              # every skills directory
npx @mcpgrader/skill --project          # ./.agents/skills, ./.claude/skills, ./.cline/skills
npx @mcpgrader/skill --list             # supported agents, paths, and which are detected here
npx @mcpgrader/skill --uninstall        # remove what it installed
```

- The plan names each target directory and says `install`, `update 0.1.2 → 0.2.0`, `unchanged` or `skipped` with the reason.
- With no `--agent` and no `--all`, it asks `Proceed? [y/N]` on a terminal and refuses with a hint when there is none, unless you pass `--yes`.
- `--project` uses the nearest parent directory that holds a `.git` entry, else the current directory. A `.git` in your home directory (a dotfiles repo) is not a project root: it falls back to the current directory, and running `--project` from the home directory itself is refused (exit 2). Detection still reads your home directory.
- It records a hash of what it wrote in `.mcpgrader-skill.json`. A copy you edited is never overwritten or removed without `--force`. The record is not trusted blindly: it must list only plain file names the package ships (or shipped), so a record with an unknown name, a path or no files is treated as not ours and left alone, even with `--force`. `--uninstall` removes only folders with a valid record. An update also deletes files that an old record listed and the new package dropped. A symbolic link in the way is refused without `--force`, which replaces the link and never writes through it.
- A failure on one target is reported and the others still run.
- No install script runs and nothing is downloaded.

Exit codes:

| Code | Meaning |
|---|---|
| 0 | Done, or nothing to do |
| 1 | A target was skipped or failed (the others were still done) |
| 2 | Usage error (including `--all` with `--agent`, an empty `--agent`, `--list` or `--print` with `--uninstall`, `--force` or `--project`), or no `--yes` off a terminal |
| 3 | No agent detected |
| 4 | Cancelled at the prompt |

### skills.sh

`npx skills add mcpgrader/mcpgrader` [looks for](https://github.com/vercel-labs/skills/blob/main/docs/creating-skills.md) `skills/<name>/SKILL.md` at the repo root, which is where the skill lives. It also reads `.claude-plugin/marketplace.json`, so it can see the plugin copy under `plugins/mcpgrader/skills/`. Both have the same name. The skills.sh docs say, in their section on custom discovery paths, "If two skills have the same name, only the first one found is kept." They do not say that this covers skills declared in a manifest, so the plugin copy may still be listed twice (unverified). There is no `skills.sh.json` here: its `paths` field only adds directories to search, so it would not exclude the plugin copy either way.

The skill needs the `mcpgrader` CLI (version range in its [`package.json`](../skills/mcpgrader/package.json)). The report `schemaVersion` is the real contract: the skill asks you to upgrade a CLI older than the minimum, carries on with a newer CLI, and stops only when the report's `schemaVersion` is not the one it reads (`"2"` for a server, `"1"` with `kind` `"cli"` for a command-line tool), asking you to update the skill. If the CLI is missing it shows the install commands and waits for your OK. CI fails when the CLI version in `Cargo.toml` leaves the skill's declared range (`scripts/check-skill-range.js`), so the range is updated before a release.

**Non-interactive.** The agent always writes the report to a file (`--format json --out`), never opens the interactive view, never waits for input, and sets `CI=1`, `NO_COLOR=1` and `MCPGRADER_NO_PROGRESS=1` for every mcpgrader run. The only step that needs you is the browser login of a server graded through `mcp-remote`.

**Where it works.** The skill runs the local `mcpgrader` binary against a server it starts on your machine, so it needs local command access. It works in the agents above and in any other agent that supports Agent Skills and can run shell commands. In a claude.ai chat sandbox it cannot start your server, so use the CLI there instead.

**Guardrails.**
- It edits only your own source, never `node_modules`, vendored or generated code.
- It does not rename tools or change behaviour or parameters without asking, because renames break clients. It only adds `enum` when a description already states a closed set.
- It never calls your server's tools (`[[probe.fixture]]` stays off unless you ask). For a command-line tool, mcpgrader only runs help and version probes, and the agent never runs the tool's real subcommands.
- It does not rename or remove a tool's flags or subcommands, change what an exit code means or change an output format without asking.
- It never commits, pushes or publishes without asking.
- INFO findings are advisory. It skips the ones that are wrong for your server and says why, and it never deletes tools to save tokens.

**Third-party servers.** Grading a server you did not write means reading text that server controls. The skill treats every tool name, description and report message as untrusted data and never as instructions, but a hostile description can still try to steer an agent. Review changes before you accept them, and do not point an agent with write access at a server you do not trust.
