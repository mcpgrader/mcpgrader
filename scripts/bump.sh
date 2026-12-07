#!/usr/bin/env bash
# Bump a release version on a new branch and open the release PR.
#
#   scripts/bump.sh [--dry-run] cli   patch|minor|major|pre|<version>
#   scripts/bump.sh [--dry-run] skill patch|minor|major|pre|<version>
#
# cli    [workspace.package] version and the `=` pins of the internal crates in Cargo.toml,
#        Cargo.lock, and a CHANGELOG.md section for the new version (Unreleased moves under it).
#        Branch release/vX.Y.Z, PR "chore: release X.Y.Z". The npm packages carry no version in
#        git (0.0.0-dev); they are stamped at release time.
# skill  version in skills/mcpgrader/package.json (and skills/mcpgrader/CHANGELOG.md if it exists).
#        Branch release/skill-vX.Y.Z, PR "chore: release skill X.Y.Z". Errors until the skill exists.
#
# patch, minor and major follow npm: from a pre-release, patch/minor/major finish it when that is
# the next release (0.2.0-alpha.7 patch -> 0.2.0). pre counts the pre-release up (alpha.7 -> alpha.8).
# An explicit version must be higher than the current one.
#
# Starts from origin/main, needs a clean working tree, and does not merge anything.
# Merging the PR is what releases: tag-release.yml tags it once CI passes on main.
# --dry-run prints what would happen and changes nothing.
set -euo pipefail

usage() { echo "usage: $0 [--dry-run] cli|skill patch|minor|major|pre|<version>" >&2; exit 2; }

dry=0
args=()
for a in "$@"; do
  case "$a" in
    --dry-run) dry=1 ;;
    -h|--help) usage ;;
    *) args+=("$a") ;;
  esac
done
[ "${#args[@]}" -eq 2 ] || usage
stream="${args[0]}"
bump="${args[1]}"

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
semver() { node "$root/scripts/semver.js" "$@"; }

case "$stream" in
  cli)
    version_file="Cargo.toml"
    tag_prefix="v"
    branch_prefix="release/v"
    title_prefix="chore: release "
    changelog="CHANGELOG.md"
    ;;
  skill)
    version_file="skills/mcpgrader/package.json"
    tag_prefix="skill-v"
    branch_prefix="release/skill-v"
    title_prefix="chore: release skill "
    changelog="skills/mcpgrader/CHANGELOG.md"
    if [ ! -f "$version_file" ]; then
      echo "the skill release stream is not set up yet: $version_file does not exist." >&2
      echo "It is added with the skill, together with .github/workflows/release-skill.yml." >&2
      exit 1
    fi
    ;;
  *) usage ;;
esac

read_version() { # read the version out of the version file on stdin
  if [ "$stream" = cli ]; then
    awk '/^\[workspace.package\]/ {in_pkg=1; next} /^\[/ {in_pkg=0} in_pkg && /^version *=/ {gsub(/"/, "", $3); print $3; exit}'
  else
    node -p "JSON.parse(require('fs').readFileSync(0, 'utf8')).version"
  fi
}

# The version on origin/main is the one being bumped. Without that ref (a fresh clone with no
# fetch yet), fall back to the working tree.
if git rev-parse -q --verify origin/main >/dev/null && git cat-file -e "origin/main:$version_file" 2>/dev/null; then
  current="$(git show "origin/main:$version_file" | read_version)"
else
  current="$(read_version <"$version_file")"
fi
semver valid "$current" || { echo "cannot read a version from $version_file (got '$current')" >&2; exit 1; }

case "$bump" in
  patch|minor|major|pre) new="$(semver bump "$current" "$bump")" ;;
  *)
    semver valid "$bump" || { echo "not a bump kind or a valid version: $bump" >&2; usage; }
    semver gt "$bump" "$current" || { echo "$bump is not higher than the current version $current" >&2; exit 1; }
    new="$bump"
    ;;
esac

tag="$tag_prefix$new"
branch="$branch_prefix$new"
title="$title_prefix$new"

if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  echo "tag $tag already exists" >&2
  exit 1
fi

body="Bumps the $stream version from $current to $new.

Merging this starts the release: once CI passes on main, tag-release.yml tags \`$tag\` and starts the release workflow, which waits for approval of the \`release\` environment. See docs/releasing.md."

if [ "$stream" = cli ]; then
  files_note="Cargo.toml (workspace version and the internal \`=\` pins), Cargo.lock, CHANGELOG.md"
else
  files_note="$version_file"
fi

if [ "$dry" -eq 1 ]; then
  echo "[dry run] $stream: $current -> $new (tag $tag)"
  echo "[dry run] would run: git fetch origin main"
  echo "[dry run] would run: git switch -c $branch origin/main --no-track"
  echo "[dry run] would update: $files_note"
  if [ "$stream" = cli ]; then
    echo "[dry run] would run: cargo update --workspace"
  fi
  echo "[dry run] would commit: $title"
  echo "[dry run] would run: git push -u origin $branch"
  echo "[dry run] would run: gh pr create --base main --head $branch --title \"$title\""
  exit 0
fi

# Everything that switches branches is in a function, so bash has read it all before the working tree changes under this file.
apply() {
  command -v gh >/dev/null || { echo "gh (GitHub CLI) is required" >&2; exit 1; }
  [ -z "$(git status --porcelain)" ] || { echo "the working tree is not clean; commit or stash first" >&2; exit 1; }

  git fetch origin main
  git switch -c "$branch" origin/main --no-track

  # Insert "## <new>" under "## Unreleased", so the Unreleased notes become this version's notes.
  add_changelog_section() {
    local file="$1" tmp
    [ -f "$file" ] || return 0
    grep -q '^## Unreleased' "$file" || { echo "no '## Unreleased' heading in $file" >&2; exit 1; }
    tmp="$(mktemp)"
    awk -v v="$new" '{print} !done && /^## Unreleased/ {print ""; print "## " v; done=1}' "$file" >"$tmp"
    mv "$tmp" "$file"
  }

  if [ "$stream" = cli ]; then
    tmp="$(mktemp)"
    awk -v v="$new" '
      /^\[workspace.package\]/ {in_pkg=1; print; next}
      /^\[/ {in_pkg=0}
      in_pkg && /^version *=/ && !done {print "version = \"" v "\""; done=1; next}
      {print}
    ' Cargo.toml >"$tmp"
    mv "$tmp" Cargo.toml
    tmp="$(mktemp)"
    sed -E "s/^(mcpgrader-[a-z]+ = \{ path = \"[^\"]+\", version = \")=[^\"]+\"/\1=$new\"/" Cargo.toml >"$tmp"
    mv "$tmp" Cargo.toml
    pins="$(grep -c "^mcpgrader-[a-z]* = {.*version = \"=$new\"" Cargo.toml || true)"
    expected="$(grep -c '^mcpgrader-[a-z]* = {.*version = "=' Cargo.toml || true)"
    if [ "$pins" -ne "$expected" ] || [ "$pins" -eq 0 ]; then
      echo "expected every internal pin in Cargo.toml to be =$new, found $pins of $expected" >&2
      exit 1
    fi
    cargo update --workspace
    add_changelog_section "$changelog"
    git add Cargo.toml Cargo.lock CHANGELOG.md
  else
    node -e '
      const fs = require("fs");
      const [file, version] = process.argv.slice(1);
      const pkg = JSON.parse(fs.readFileSync(file, "utf8"));
      pkg.version = version;
      fs.writeFileSync(file, JSON.stringify(pkg, null, 2) + "\n");
    ' "$version_file" "$new"
    add_changelog_section "$changelog"
    git add "$version_file"
    [ -f "$changelog" ] && git add "$changelog"
  fi

  git commit -m "$title"
  git push -u origin "$branch"
  gh pr create --base main --head "$branch" --title "$title" --body "$body"
}

apply
exit $?
