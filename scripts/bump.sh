#!/usr/bin/env bash
# Bump a release version on a new branch and open the release PR.
#
#   scripts/bump.sh [--dry-run] [--yes] cli   patch|minor|major|pre|<version>
#   scripts/bump.sh [--dry-run] [--yes] skill patch|minor|major|pre|<version>
#
# cli    [workspace.package] version and the `=` pins of the internal crates in Cargo.toml,
#        Cargo.lock, a CHANGELOG.md section for the new version (Unreleased moves under it), and the
#        `mcpgrader-pipe:<version>` image tag in bitbucket-pipe/pipe.yml, bitbucket-pipe/README.md and
#        docs/bitbucket-pipe.md. Branch release/vX.Y.Z, PR "chore: release X.Y.Z". The npm packages
#        carry no version in git (0.0.0-dev); they are stamped at release time.
# skill  version in skills/mcpgrader/package.json, a skills/mcpgrader/CHANGELOG.md section for the new
#        version (Unreleased moves under it), and the plugin copy: scripts/sync-skill.sh stamps the version into
#        plugins/mcpgrader/.claude-plugin/plugin.json. Branch release/skill-vX.Y.Z, PR "chore: release skill X.Y.Z".
#
# patch, minor and major follow npm: from a pre-release, patch/minor/major finish it when that is
# the next release (0.2.0-alpha.7 patch -> 0.2.0). pre counts the pre-release up (alpha.7 -> alpha.8).
# An explicit version must be higher than the current one.
#
# Fetches origin main and its tags first (forced, because the v0 tag moves; also with --dry-run), so the version and the existing tags
# are never stale, starts from origin/main, needs a clean working tree, and does not merge anything.
# Merging the PR is what releases: tag-release.yml tags it once CI passes on main.
# It asks y/N before pushing the branch and opening the PR; --yes skips the question.
# --dry-run prints what would happen and changes nothing in your working tree.
set -euo pipefail

usage() { echo "usage: $0 [--dry-run] [--yes] cli|skill patch|minor|major|pre|<version>" >&2; exit 2; }

dry=0
yes=0
args=()
for a in "$@"; do
  case "$a" in
    --dry-run) dry=1 ;;
    --yes) yes=1 ;;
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
    [ -f "$version_file" ] || { echo "$version_file does not exist" >&2; exit 1; }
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

# A stale origin/main or tag list would bump the wrong version or miss a tag, so fetch first.
git fetch --force origin main --tags

# The version on origin/main is the one being bumped. Fall back to the working tree only when the
# version file is not on origin/main (a stream that does not exist there yet).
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
if [ -n "$(git ls-remote --tags origin "refs/tags/$tag")" ]; then
  echo "tag $tag already exists on origin" >&2
  exit 1
fi

# Files that name the Bitbucket Pipe image with the full CLI version.
pipe_files="bitbucket-pipe/pipe.yml bitbucket-pipe/README.md docs/bitbucket-pipe.md"

body="Bumps the $stream version from $current to $new.

Merging this starts the release: once CI passes on main, tag-release.yml tags \`$tag\` and starts the release workflow, which waits for approval of the \`release\` environment. See docs/releasing.md."

if [ "$stream" = cli ]; then
  files_note="Cargo.toml (workspace version and the internal \`=\` pins), Cargo.lock, CHANGELOG.md, $pipe_files (the mcpgrader-pipe image tag)"
else
  files_note="$version_file, $changelog, plugins/mcpgrader/.claude-plugin/plugin.json (stamped by scripts/sync-skill.sh)"
fi

if [ "$dry" -eq 1 ]; then
  echo "[dry run] $stream: $current -> $new (tag $tag)"
  echo "[dry run] would run: git switch -c $branch origin/main --no-track"
  echo "[dry run] would update: $files_note"
  if [ "$stream" = cli ]; then
    echo "[dry run] would run: cargo update --workspace"
  fi
  echo "[dry run] would commit: $title"
  echo "[dry run] would ask: push $branch and open the PR? [y/N]"
  echo "[dry run] would run: git push -u origin $branch"
  echo "[dry run] would run: gh pr create --base main --head $branch --title \"$title\""
  exit 0
fi

created=0
pushed=0
start=""
# shellcheck disable=SC2317,SC2329 # invoked by the EXIT trap below (older shellcheck calls this SC2317)
recovery_hint() {
  local code=$?
  if [ "$code" -ne 0 ] && [ "$created" -eq 1 ]; then
    echo >&2
    echo "The release did not finish. To start over:" >&2
    echo "  git switch $start && git branch -D $branch" >&2
    if [ "$pushed" -eq 1 ]; then
      echo "  git push origin --delete $branch    # it was pushed; close the PR first if one was opened" >&2
    fi
  fi
}
trap recovery_hint EXIT

# Everything that switches branches is in a function, so bash has read it all before the working tree changes under this file.
apply() {
  command -v gh >/dev/null || { echo "gh (GitHub CLI) is required" >&2; exit 1; }
  [ -z "$(git status --porcelain)" ] || { echo "the working tree is not clean; commit or stash first" >&2; exit 1; }

  git fetch origin main
  start="$(git rev-parse --abbrev-ref HEAD)"
  [ "$start" != HEAD ] || start="$(git rev-parse HEAD)"
  git switch -c "$branch" origin/main --no-track
  created=1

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
    for f in $pipe_files; do
      tmp="$(mktemp)"
      sed -E "s/mcpgrader-pipe:[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?/mcpgrader-pipe:$new/g" "$f" >"$tmp"
      mv "$tmp" "$f"
      grep -q "mcpgrader-pipe:$new" "$f" || { echo "no mcpgrader-pipe image tag to update in $f" >&2; exit 1; }
    done
    # shellcheck disable=SC2086 # pipe_files is a fixed list of paths without spaces
    git add Cargo.toml Cargo.lock CHANGELOG.md $pipe_files
  else
    node -e '
      const fs = require("fs");
      const [file, version] = process.argv.slice(1);
      const pkg = JSON.parse(fs.readFileSync(file, "utf8"));
      pkg.version = version;
      fs.writeFileSync(file, JSON.stringify(pkg, null, 2) + "\n");
    ' "$version_file" "$new"
    add_changelog_section "$changelog"
    "$root/scripts/sync-skill.sh"
    git add "$version_file" plugins/mcpgrader/.claude-plugin/plugin.json plugins/mcpgrader/skills/mcpgrader/SKILL.md
    [ -f "$changelog" ] && git add "$changelog"
  fi

  git commit -m "$title"

  if [ "$yes" -eq 0 ]; then
    [ -t 0 ] || { echo "needs a terminal to ask for confirmation (or pass --yes)" >&2; exit 1; }
    printf 'Push %s and open the PR "%s"? [y/N] ' "$branch" "$title"
    read -r answer
    case "$answer" in
      y|Y|yes) ;;
      *) echo "Not pushed." >&2; exit 1 ;;
    esac
  fi

  git push -u origin "$branch"
  pushed=1
  gh pr create --base main --head "$branch" --title "$title" --body "$body"
}

apply
exit $?
