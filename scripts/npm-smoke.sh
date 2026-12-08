#!/usr/bin/env bash
# Smoke test packed npm tarballs the way a user installs them: the mcpgrader launcher plus the
# linux-x64 platform package, in an empty project, then `npx mcpgrader --version`.
#
#   scripts/npm-smoke.sh <version> <tarball-dir>
#
# Used by release.yml before publishing and by the CI `npm packages` job on every PR.
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <version> <tarball-dir>" >&2
  exit 2
fi
version="$1"
tarballs="$(cd "$2" && pwd)"

smoke="$(mktemp -d)"
trap 'rm -rf "$smoke"' EXIT
cd "$smoke"
# Anonymous install: a CI user config may carry a placeholder auth token.
: > npmrc
export NPM_CONFIG_USERCONFIG="$smoke/npmrc"
npm init -y >/dev/null
npm install --no-audit --no-fund \
  "$tarballs/mcpgrader-$version.tgz" \
  "$tarballs/mcpgrader-linux-x64-$version.tgz" >/dev/null
out="$(npx --no-install mcpgrader --version)"
echo "$out"
case "$out" in
  *"$version"*) ;;
  *) echo "::error::expected the version output to contain $version" >&2; exit 1 ;;
esac
echo "npm smoke test passed"
