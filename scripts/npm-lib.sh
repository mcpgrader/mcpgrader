#!/usr/bin/env bash
# Helpers shared by .github/workflows/release.yml and scripts/first-publish-npm.sh. Source it, do not run it.
# Plain strings only (no arrays), so it also works in the bash 3.2 that macOS ships.

_npm_lib_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# npm_view <spec> <field>
# Looks the field up on the registry with an empty user config, so a stale or placeholder auth token
# cannot change the answer. Prints the value and returns 0 when it exists, returns 1 on E404 (not
# published), and returns 2 with npm's error on stderr for anything else (network, 5xx, bad config).
npm_view() {
  local out err_file
  err_file="$(mktemp)"
  if out="$(npm view --userconfig /dev/null "$1" "$2" 2>"$err_file")"; then
    rm -f "$err_file"
    printf '%s\n' "$out"
    return 0
  fi
  if grep -q 'E404' "$err_file"; then
    rm -f "$err_file"
    return 1
  fi
  cat "$err_file" >&2
  rm -f "$err_file"
  return 2
}

# npm_publish_tag <package name> <version>
# Prints the dist-tag to publish with:
#   next          pre-releases
#   latest        a stable version above the package's current latest (or a package with none)
#   v<maj>.<min>  any other stable version, so a patch to an old line never takes latest
npm_publish_tag() {
  local name="$1" version="$2" current rc=0 rest
  case "$version" in
    *-*) echo next; return 0 ;;
  esac
  current="$(npm_view "$name" dist-tags.latest)" || rc=$?
  case "$rc" in
    0) ;;
    1) echo latest; return 0 ;;
    *) return 1 ;;
  esac
  if [ -z "$current" ] || node "$_npm_lib_dir/semver.js" gt "$version" "$current"; then
    echo latest
  else
    rest="${version#*.}"
    echo "v${version%%.*}.${rest%%.*}"
  fi
}

# npm_move_next <package name> <version>
# After a stable publish, points the `next` dist-tag at the version unless `next` is already at that
# version or above, so `next` is the newest version including pre-releases. Pre-releases are left alone
# (they publish with --tag next). Needs "Allow npm dist-tag" on the package's trusted publisher. Never
# fails: any problem is a ::warning:: and the return is 0. Appends a line to $GITHUB_STEP_SUMMARY.
npm_move_next() {
  local name="$1" version="$2" current rc=0 err_file err summary
  summary="${GITHUB_STEP_SUMMARY:-/dev/null}"
  case "$version" in
    *-*) return 0 ;;
  esac
  err_file="$(mktemp)"
  current="$(npm_view "$name" dist-tags.next 2>"$err_file")" || rc=$?
  if [ "$rc" -ne 0 ]; then
    err="$(tr '\n' ' ' <"$err_file")"
    rm -f "$err_file"
    echo "::warning::could not move next for $name: could not read its dist-tags: $err"
    echo "- $name: next not moved (could not read dist-tags)" >>"$summary"
    return 0
  fi
  if [ -n "$current" ] && ! node "$_npm_lib_dir/semver.js" gt "$version" "$current"; then
    rm -f "$err_file"
    echo "$name: next is already $current, not moving it to $version."
    echo "- $name: next stays at $current" >>"$summary"
    return 0
  fi
  if npm dist-tag add "$name@$version" next >"$err_file" 2>&1; then
    rm -f "$err_file"
    echo "$name: next moved from ${current:-nothing} to $version."
    echo "- $name: next moved from ${current:-(none)} to $version" >>"$summary"
    return 0
  fi
  err="$(tr '\n' ' ' <"$err_file")"
  rm -f "$err_file"
  echo "::warning::could not move next for $name: $err"
  echo "- $name: next not moved (npm dist-tag add failed)" >>"$summary"
  return 0
}
