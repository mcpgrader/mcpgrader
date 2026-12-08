# Fix your server with an agent

mcpgrader ships an agent skill. Ask your coding agent to grade your MCP server and it runs the CLI, reads the JSON report, fixes the findings in your server's source with small edits, and re-runs until your target grade (A by default). It reports the before and after grade, what it changed, and what it left alone and why.

Example prompt:

> Grade my MCP server with mcpgrader and fix the findings. Target grade B. The server starts with `node build/index.js`.

## Which install should I use?

| Route | Notes |
|---|---|
| Claude Code plugin (recommended) | `/plugin marketplace add mcpgrader/mcpgrader`, then `/plugin install mcpgrader@mcpgrader`; works in the Claude Code CLI and the desktop app's Code tab. Adds the skill and a `/mcpgrader` command that takes an optional target grade (`/mcpgrader B`). |
| `npx @mcpgrader/skill` | Copies the skill to `~/.claude/skills/mcpgrader/` (`--project` for `./.claude/skills/mcpgrader/`, `--print` to print `SKILL.md` for other agents). It never overwrites a copy you edited unless you pass `--force`. |
| Zip upload | Download `mcpgrader-skill-<version>.zip` from the [releases](https://github.com/mcpgrader/mcpgrader/releases) (tags `skill-v*`) and upload it in the Claude app under Customize, Skills (code execution must be on in Settings, Capabilities). |
| Manual copy | Copy [`skills/mcpgrader/SKILL.md`](../skills/mcpgrader/SKILL.md) to `~/.claude/skills/mcpgrader/SKILL.md`, or paste it into any agent that reads `SKILL.md` files or custom instructions. |

The skill needs the `mcpgrader` CLI (version range in its [`package.json`](../skills/mcpgrader/package.json)) and checks the version and the report schema before it does anything. If the CLI is missing it shows the install commands and waits for your OK.

**Where it works.** The skill runs the local `mcpgrader` binary against a server it starts on your machine, so it needs local command access. It works in Claude Code. In a claude.ai chat sandbox it cannot start your server, so use the CLI there instead.

**Guardrails.**
- It edits only your own server source, never `node_modules`, vendored or generated code.
- It does not rename tools or change behaviour or parameters without asking, because renames break clients. It only adds `enum` when a description already states a closed set.
- It never calls your server's tools (`[[probe.fixture]]` stays off unless you ask).
- It never commits, pushes or publishes without asking.
- INFO findings are advisory. It skips the ones that are wrong for your server and says why, and it never deletes tools to save tokens.

**Third-party servers.** Grading a server you did not write means reading text that server controls. The skill treats every tool name, description and report message as untrusted data and never as instructions, but a hostile description can still try to steer an agent. Review changes before you accept them, and do not point an agent with write access at a server you do not trust.
