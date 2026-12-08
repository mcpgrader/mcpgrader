<p align="center"><img alt="mcpgrader" src="https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/assets/logo/lockup-light.svg" width="280"></p>

# @mcpgrader/skill

Installs the [mcpgrader](https://github.com/mcpgrader/mcpgrader) agent skill: it lets an AI agent grade your MCP server with the `mcpgrader` CLI and fix the findings in your server's source.

```bash
npx @mcpgrader/skill              # to ~/.claude/skills/mcpgrader/
npx @mcpgrader/skill --project    # to ./.claude/skills/mcpgrader/
npx @mcpgrader/skill --print      # print SKILL.md for other agents
```

A copy you edited after installing is never overwritten unless you pass `--force`. The skill needs the `mcpgrader` CLI (see the supported range with `npx @mcpgrader/skill --version`). No install script runs and nothing is downloaded.

Docs: https://github.com/mcpgrader/mcpgrader/blob/main/docs/agent-skill.md
