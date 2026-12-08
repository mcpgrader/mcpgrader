#!/usr/bin/env bash
# Publish the npm packages of a release once, from your own npm account.
#
#   scripts/first-publish-npm.sh [--dry-run] <release-tag>      e.g. v0.2.0-alpha.8
#
# npm trusted publishers can only be configured on a package that already exists, so each package
# needs one manual publish first. This downloads the release assets, stages the packages with
# scripts/npm-stage.sh, and publishes each one that is not on npm yet, asking before every publish.
# Run `npm login` first (an account that can publish to the @mcpgrader scope). Every package is
# required here (unlike release.yml, which tolerates a missing Windows build). The dist-tag is
# explicit: `next` for pre-releases, `latest` for a stable version above the current latest,
# otherwise `v<major>.<minor>` (see scripts/npm-lib.sh). There is no provenance here: provenance
# needs the CI run.
# After this, the packages are published by release.yml, see docs/releasing.md.
#
# --dry-run downloads and stages, then runs `npm publish --dry-run` for every package and asks nothing.
set -euo pipefail

dry=0
tag=""
for a in "$@"; do
  case "$a" in
    --dry-run) dry=1 ;;
    -h|--help) echo "usage: $0 [--dry-run] <release-tag>"; exit 0 ;;
    -*) echo "unknown option: $a" >&2; exit 2 ;;
    *) tag="$a" ;;
  esac
done
[ -n "$tag" ] || { echo "usage: $0 [--dry-run] <release-tag>" >&2; exit 2; }

root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=scripts/npm-lib.sh
. "$root/scripts/npm-lib.sh"
version="${tag#v}"
repo="mcpgrader/mcpgrader"

if [ "$dry" -eq 0 ]; then
  npm whoami >/dev/null 2>&1 || { echo "not logged in to npm: run 'npm login' first" >&2; exit 1; }
  [ -t 0 ] || { echo "needs a terminal to ask for confirmation" >&2; exit 1; }
  echo "Publishing as npm user: $(npm whoami)"
fi

assets="$(mktemp -d)"
trap 'rm -rf "$assets"' EXIT
gh release download "$tag" --repo "$repo" --pattern 'mcpgrader-*' --dir "$assets"
"$root/scripts/npm-stage.sh" "$version" "$assets"

# Platform packages first, the main package last. All of them are required.
for dir in darwin-arm64 darwin-x64 linux-x64 linux-arm64 win32-x64 mcpgrader; do
  [ -d "$root/npm-dist/$dir" ] || { echo "npm-dist/$dir was not staged: every package is required here" >&2; exit 1; }
done

for dir in darwin-arm64 darwin-x64 linux-x64 linux-arm64 win32-x64 mcpgrader; do
  pkgdir="$root/npm-dist/$dir"
  name="$(node -p "require('$pkgdir/package.json').name")"
  rc=0
  npm_view "$name@$version" version >/dev/null || rc=$?
  case "$rc" in
    0) echo "$name@$version is already on npm, skipping."; continue ;;
    1) ;;
    *) echo "could not check whether $name@$version is on npm" >&2; exit 1 ;;
  esac
  npm_tag="$(npm_publish_tag "$name" "$version")"
  if [ "$dry" -eq 1 ]; then
    echo "[dry run] $name@$version (tag $npm_tag)"
    (cd "$pkgdir" && npm publish --access public --dry-run --tag "$npm_tag")
    continue
  fi
  printf 'Publish %s@%s to npm (tag %s)? [y/N] ' "$name" "$version" "$npm_tag"
  read -r answer
  case "$answer" in
    y|Y|yes) (cd "$pkgdir" && npm publish --access public --tag "$npm_tag") ;;
    *) echo "Skipped $name." ;;
  esac
done
