#!/usr/bin/env bash
# Publish the npm packages of a release once, from your own npm account.
#
#   scripts/first-publish-npm.sh [--dry-run] <release-tag>      e.g. v0.2.0-alpha.8
#
# npm trusted publishers can only be configured on a package that already exists, so each package
# needs one manual publish first. This downloads the release assets, stages the packages with
# scripts/npm-stage.sh, and publishes each one that is not on npm yet, asking before every publish.
# Run `npm login` first (an account that can publish to the @mcpgrader scope). Pre-releases are
# published with `--tag next`. There is no provenance here: provenance needs the CI run.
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

tag_args=()
if [[ "$version" == *-* ]]; then tag_args=(--tag next); fi

# Platform packages first, the main package last.
for dir in darwin-arm64 darwin-x64 linux-x64 linux-arm64 win32-x64 mcpgrader; do
  pkgdir="$root/npm-dist/$dir"
  name="$(node -p "require('$pkgdir/package.json').name")"
  if npm view "$name@$version" version >/dev/null 2>&1; then
    echo "$name@$version is already on npm, skipping."
    continue
  fi
  if [ "$dry" -eq 1 ]; then
    echo "[dry run] $name@$version"
    (cd "$pkgdir" && npm publish --access public --dry-run "${tag_args[@]}")
    continue
  fi
  printf 'Publish %s@%s to npm%s? [y/N] ' "$name" "$version" "${tag_args:+ (tag next)}"
  read -r answer
  case "$answer" in
    y|Y|yes) (cd "$pkgdir" && npm publish --access public "${tag_args[@]}") ;;
    *) echo "Skipped $name." ;;
  esac
done
