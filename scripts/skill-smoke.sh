#!/usr/bin/env bash
# Smoke test a packed @mcpgrader/skill tarball the way a user runs it: installed from the
# tarball in an empty project, with an empty home directory.
#
#   scripts/skill-smoke.sh <path to mcpgrader-skill-<version>.tgz>
#
# Used by release-skill.yml before publishing and by the CI `skill` job on every PR, so a
# change in the installer's behaviour fails CI instead of a release.
set -euo pipefail

if [ $# -ne 1 ]; then
  echo "usage: $0 <tarball>" >&2
  exit 2
fi
tarball="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
root="$(cd "$(dirname "$0")/.." && pwd)"
skill="$root/skills/mcpgrader/SKILL.md"

smoke="$(mktemp -d)"
trap 'rm -rf "$smoke"' EXIT
cd "$smoke"
# Anonymous install: a CI user config may carry a placeholder auth token.
: > npmrc
export NPM_CONFIG_USERCONFIG="$smoke/npmrc"
npm init -y >/dev/null
npm install --no-audit --no-fund "$tarball" >/dev/null

fresh_home() {
  rm -rf "${smoke:?}/home"
  mkdir "$smoke/home"
  export HOME="$smoke/home"
  export MCPGRADER_SKILL_HOME="$smoke/home"
}

fail() { echo "skill smoke test: $*" >&2; exit 1; }

# 1. No agent installed and no --agent/--all: exit 3 with a hint, nothing written.
fresh_home
rc=0
out="$(npx --no-install mcpgrader-skill --yes 2>&1)" || rc=$?
[ "$rc" -eq 3 ] || fail "a run with no agent detected exited $rc, expected 3: $out"
case "$out" in
  *--agent*) ;;
  *) fail "a run with no agent detected did not mention --agent: $out" ;;
esac
for dir in .agents .claude .cline; do
  [ ! -e "$HOME/$dir" ] || fail "a run with no agent detected created ~/$dir"
done

# 2. --agent claude: only ~/.claude/skills, identical to the source.
fresh_home
npx --no-install mcpgrader-skill --agent claude --yes
cmp "$HOME/.claude/skills/mcpgrader/SKILL.md" "$skill" || fail "\$HOME/.claude/skills/mcpgrader/SKILL.md differs from skills/mcpgrader/SKILL.md"
[ ! -e "$HOME/.agents/skills/mcpgrader" ] || fail "--agent claude also wrote ~/.agents/skills"

# 2b. --agent cursor and --agent rovodev write ~/.agents/skills, which both read.
for agent in cursor rovodev; do
  fresh_home
  npx --no-install mcpgrader-skill --agent "$agent" --yes
  cmp "$HOME/.agents/skills/mcpgrader/SKILL.md" "$skill" || fail "--agent $agent did not write ~/.agents/skills/mcpgrader/SKILL.md"
  [ ! -e "$HOME/.claude/skills/mcpgrader" ] || fail "--agent $agent also wrote ~/.claude/skills"
done

# 2c. Detection: with ~/.cursor present, a plain run installs for it.
fresh_home
mkdir "$HOME/.cursor"
npx --no-install mcpgrader-skill --yes
cmp "$HOME/.agents/skills/mcpgrader/SKILL.md" "$skill" || fail "a detected Cursor did not get ~/.agents/skills/mcpgrader/SKILL.md"

# 3. --all: every skills directory.
fresh_home
npx --no-install mcpgrader-skill --all --yes
for dir in .agents/skills .claude/skills .cline/skills; do
  cmp "$HOME/$dir/mcpgrader/SKILL.md" "$skill" || fail "--all did not write ~/$dir/mcpgrader/SKILL.md"
done

# 4. A second run changes nothing and succeeds.
npx --no-install mcpgrader-skill --all --yes

# 5. --uninstall removes what it installed.
npx --no-install mcpgrader-skill --uninstall --all --yes
for dir in .agents/skills .claude/skills .cline/skills; do
  [ ! -e "$HOME/$dir/mcpgrader" ] || fail "--uninstall left ~/$dir/mcpgrader"
done

echo "skill smoke test passed"
