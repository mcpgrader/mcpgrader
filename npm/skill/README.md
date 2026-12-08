<p align="center"><img alt="mcpgrader" src="https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/assets/logo/lockup-card.svg" width="300"></p>

# @mcpgrader/skill

Installs the [mcpgrader](https://github.com/mcpgrader/mcpgrader) agent skill: it lets a coding agent grade your MCP server with the `mcpgrader` CLI and fix the findings in your server's source.

```bash
npx @mcpgrader/skill                          # detect your agents, show the plan, ask, install
npx @mcpgrader/skill --yes                    # same, without asking
npx @mcpgrader/skill --agent codex,claude     # only these agents
npx @mcpgrader/skill --all                    # every skills directory
npx @mcpgrader/skill --project                # into the project (git root, else the current directory)
npx @mcpgrader/skill --list                   # agents, paths, and which are detected
npx @mcpgrader/skill --uninstall              # remove what it installed
npx @mcpgrader/skill --print                  # print SKILL.md for agents that take pasted text
```

It installs into the skills directory each agent reads: `~/.agents/skills/mcpgrader/` (Codex, GitHub Copilot, Cursor, Rovo Dev, OpenCode, Gemini CLI, Goose, Amp, Windsurf, Roo Code, Zed), `~/.claude/skills/mcpgrader/` (Claude Code) and `~/.cline/skills/mcpgrader/` (Cline). Cursor reportedly reads `~/.agents/skills` too (unverified). With `--project` the same folders are used under the project.

A copy you edited after installing is never overwritten or removed unless you pass `--force`, and `--uninstall` removes only folders it installed. The skill needs the `mcpgrader` CLI (see the supported range with `npx @mcpgrader/skill --version`). No install script runs and nothing is downloaded.

Docs: https://github.com/mcpgrader/mcpgrader/blob/main/docs/agent-skill.md
