# Changelog

The skill is versioned on its own stream (tags `skill-vX.Y.Z`). The single source of the version is `package.json` in this directory. The plugin manifest version is stamped from it by `scripts/sync-skill.sh`.

The skill is `0.x` because it depends on the CLI's JSON report (`schemaVersion` "2"), which may still change before the CLI is stable. Each skill release declares the CLI range and report schema it supports.

## Unreleased

## 0.1.2

- Install suggestions use the stable npm package (`npm i -g mcpgrader`, `npx mcpgrader`) and the Homebrew tap (`brew install mcpgrader/tap/mcpgrader`) instead of `@next` and a downloaded formula.

## 0.1.1

- Published from CI (`release-skill.yml`) with npm provenance. The skill's instructions are unchanged from 0.1.0.

## 0.1.0

- First release of the `mcpgrader` skill: checks the CLI version and report schema, finds how to start the server, runs `mcpgrader --no-config --format json`, and loops on the findings (errors, caps, warns, infos) with small edits until the target grade. Handles exit codes, `${VAR}` headers, grouped findings, `deduction` ranking and MIG rules.
- Supports CLI `>=0.2.0-alpha.7 <0.4.0` and report schema `"2"`.
- Distributed as a Claude Code plugin (`/plugin marketplace add mcpgrader/mcpgrader`), `npx @mcpgrader/skill`, and a zip for the Claude app.
