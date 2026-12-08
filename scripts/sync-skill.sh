#!/usr/bin/env bash
# Keep the Claude Code plugin in step with the skill.
#
#   scripts/sync-skill.sh            copy skills/mcpgrader/SKILL.md into the plugin and stamp the plugin version
#   scripts/sync-skill.sh --check    change nothing, exit 1 when anything has drifted (CI runs this)
#
# skills/mcpgrader/ is the only place SKILL.md is edited and skills/mcpgrader/package.json is the only place
# the version and the supported CLI range are written. Everything below is derived from them:
#   plugins/mcpgrader/skills/mcpgrader/SKILL.md          a copy (a plugin installed from a marketplace is
#                                                        copied to a cache, so a symlink out of the plugin is not relied on)
#   plugins/mcpgrader/.claude-plugin/plugin.json         "version" stamped from package.json
# The check also requires the CLI range and report schema in the SKILL.md frontmatter and text to equal the
# "mcpgrader" field of package.json.
set -euo pipefail

check=0
case "${1:-}" in
  "") ;;
  --check) check=1 ;;
  *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

root="$(cd "$(dirname "$0")/.." && pwd)"
src="$root/skills/mcpgrader/SKILL.md"
pkg="$root/skills/mcpgrader/package.json"
dst="$root/plugins/mcpgrader/skills/mcpgrader/SKILL.md"
manifest="$root/plugins/mcpgrader/.claude-plugin/plugin.json"

version="$(node -p "require('$pkg').version")"
cli="$(node -p "require('$pkg').mcpgrader.cli")"
schema="$(node -p "require('$pkg').mcpgrader.reportSchema")"
if [ -z "$version" ] || [ -z "$cli" ] || [ -z "$schema" ]; then
  echo "$pkg needs version, mcpgrader.cli and mcpgrader.reportSchema" >&2
  exit 1
fi

status=0
drift() { echo "drift: $*" >&2; status=1; }

grep -qF "mcpgrader-cli: \"$cli\"" "$src" || drift "SKILL.md frontmatter metadata mcpgrader-cli is not \"$cli\" (package.json)"
grep -qF "mcpgrader-report-schema: \"$schema\"" "$src" || drift "SKILL.md frontmatter metadata mcpgrader-report-schema is not \"$schema\" (package.json)"
grep -qF "Supported CLI: \`$cli\`" "$src" || drift "SKILL.md text does not say 'Supported CLI: \`$cli\`'"
grep -qF "\`schemaVersion\`: \`\"$schema\"\`" "$src" || drift "SKILL.md text does not say the report schema \"$schema\""

if [ "$check" -eq 1 ]; then
  cmp -s "$src" "$dst" || drift "plugins/mcpgrader/skills/mcpgrader/SKILL.md differs from skills/mcpgrader/SKILL.md (run scripts/sync-skill.sh)"
  plugin_version="$(node -p "require('$manifest').version")"
  [ "$plugin_version" = "$version" ] || drift "plugin.json version $plugin_version differs from package.json version $version (run scripts/sync-skill.sh)"
  [ "$status" -eq 0 ] && echo "skill and plugin are in sync (version $version)"
  exit "$status"
fi

[ "$status" -eq 0 ] || exit "$status"
mkdir -p "$(dirname "$dst")"
cp "$src" "$dst"
node -e '
  const fs = require("fs");
  const [file, version] = process.argv.slice(1);
  const manifest = JSON.parse(fs.readFileSync(file, "utf8"));
  manifest.version = version;
  fs.writeFileSync(file, JSON.stringify(manifest, null, 2) + "\n");
' "$manifest" "$version"
echo "synced plugin to skill version $version"
