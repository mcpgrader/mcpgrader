#!/usr/bin/env bash
# Tests for scripts/bump.sh against a throwaway git repo with a bare origin. The repo holds copies of
# bump.sh, semver.js and sync-skill.sh plus small fixtures for every file bump.sh edits, and `gh` and
# `cargo` are stubs that record their arguments. Nothing touches the real repository or the network.
#
#   scripts/bump.test.sh
set -u

here="$(cd "$(dirname "$0")" && pwd)"
real_root="$(cd "$here/.." && pwd)"
# shellcheck source=scripts/test-lib.sh
. "$here/test-lib.sh"

command -v node >/dev/null 2>&1 || { echo "bump.test.sh needs node" >&2; exit 1; }

tmproot="$(mktemp -d)"
trap 'rm -rf "$tmproot"' EXIT

# Git must not read the developer's config or need an identity.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=tester GIT_AUTHOR_EMAIL=tester@example.com
export GIT_COMMITTER_NAME=tester GIT_COMMITTER_EMAIL=tester@example.com

# new_repo [cli version] [skill version]: sets $W (work tree), $ORIGIN (bare), $LOG (stub call log).
new_repo() {
  local cli="${1:-0.3.2}" skill="${2:-0.2.1}" base
  base="$(mktemp -d "$tmproot/r.XXXXXX")"
  ORIGIN="$base/origin.git"
  W="$base/work"
  LOG="$base/calls.log"
  STUBS="$base/stubs"
  : >"$LOG"
  git init -q --bare -b main "$ORIGIN"
  git init -q -b main "$W"
  mkdir -p "$STUBS" "$W/scripts" "$W/skills/mcpgrader" "$W/plugins/mcpgrader/.claude-plugin" "$W/plugins/mcpgrader/skills/mcpgrader"

  cp "$real_root/scripts/bump.sh" "$real_root/scripts/semver.js" "$real_root/scripts/sync-skill.sh" "$W/scripts/"
  cat >"$W/Cargo.toml" <<TOML
[workspace]
members = ["crates/*"]

[workspace.package]
version = "$cli"
edition = "2021"

[workspace.dependencies]
clap = { version = "4", features = ["derive"] }
mcpgrader-checks = { path = "crates/mcpgrader-checks", version = "=$cli" }
mcpgrader-core = { path = "crates/mcpgrader-core", version = "=$cli" }

[profile.release]
lto = true
TOML
  mkdir -p "$W/bitbucket-pipe" "$W/docs"
  printf 'name: mcpgrader\nimage: ghcr.io/mcpgrader/mcpgrader-pipe:%s\n' "$cli" >"$W/bitbucket-pipe/pipe.yml"
  printf -- '- pipe: docker://ghcr.io/mcpgrader/mcpgrader-pipe:%s\n  other: mcpgrader-pipe:0.4\n' "$cli" >"$W/bitbucket-pipe/README.md"
  printf 'pin ghcr.io/mcpgrader/mcpgrader-pipe:%s or mcpgrader-pipe:0\n' "$cli" >"$W/docs/bitbucket-pipe.md"
  printf '# lock\n' >"$W/Cargo.lock"
  printf '# Changelog\n\n## Unreleased\n\n- a change\n\n## %s\n\n- older\n' "$cli" >"$W/CHANGELOG.md"
  printf '# Skill changelog\n\n## Unreleased\n\n- a skill change\n\n## %s\n' "$skill" >"$W/skills/mcpgrader/CHANGELOG.md"
  cp "$real_root/skills/mcpgrader/SKILL.md" "$W/skills/mcpgrader/SKILL.md"
  cp "$real_root/skills/mcpgrader/SKILL.md" "$W/plugins/mcpgrader/skills/mcpgrader/SKILL.md"
  node -e '
    const fs = require("fs");
    const [src, dst, version] = process.argv.slice(1);
    const j = JSON.parse(fs.readFileSync(src, "utf8"));
    j.version = version;
    fs.writeFileSync(dst, JSON.stringify(j, null, 2) + "\n");
  ' "$real_root/skills/mcpgrader/package.json" "$W/skills/mcpgrader/package.json" "$skill"
  node -e '
    const fs = require("fs");
    const [src, dst, version] = process.argv.slice(1);
    const j = JSON.parse(fs.readFileSync(src, "utf8"));
    j.version = version;
    fs.writeFileSync(dst, JSON.stringify(j, null, 2) + "\n");
  ' "$real_root/plugins/mcpgrader/.claude-plugin/plugin.json" "$W/plugins/mcpgrader/.claude-plugin/plugin.json" "$skill"
  chmod +x "$W/scripts/bump.sh" "$W/scripts/sync-skill.sh"

  # Stubs: record the call, succeed. `cargo update` leaves a visible change in Cargo.lock, as the real one would.
  cat >"$STUBS/gh" <<'STUB'
#!/bin/sh
printf 'gh' >>"$CALLS_LOG"; for a in "$@"; do printf ' [%s]' "$a" >>"$CALLS_LOG"; done; echo >>"$CALLS_LOG"
[ "${FAKE_GH_FAIL:-0}" = 0 ] || { echo "gh: boom" >&2; exit 1; }
STUB
  cat >"$STUBS/cargo" <<'STUB'
#!/bin/sh
echo "cargo $*" >>"$CALLS_LOG"
[ "$1 $2" = "update --workspace" ] && echo "# refreshed" >>Cargo.lock
exit 0
STUB
  chmod +x "$STUBS/gh" "$STUBS/cargo"

  (cd "$W" && git add -A && git commit -q -m "initial" && git remote add origin "$ORIGIN" && git push -q origin main)
}

# bump <args...>: run the copy of bump.sh in $W with the stubs first on PATH and no terminal on stdin.
bump() {
  (cd "$W" && PATH="$STUBS:$PATH" CALLS_LOG="$LOG" bash scripts/bump.sh "$@" </dev/null)
}

git_w() { git -C "$W" "$@"; }
calls() { cat "$LOG"; }
branch_now() { git_w rev-parse --abbrev-ref HEAD; }
clean_after_dry_run() { # the dry run must change nothing
  t_eq "" "$(git_w status --porcelain)" "a dry run changed the working tree"
  t_eq "main" "$(branch_now)" "a dry run switched branches"
  t_eq "" "$(git_w branch --list 'release/*')" "a dry run created a branch"
  t_eq "" "$(calls)" "a dry run called gh or cargo"
}

# --- dry runs: the version arithmetic ----------------------------------------------------------------

check_dry() { # cli-version skill-version stream bump want-new want-tag
  t_case "dry run $3 $4 from $([ "$3" = cli ] && echo "$1" || echo "$2") -> $5"
  new_repo "$1" "$2"
  t_run bump --dry-run "$3" "$4"
  t_rc 0
  t_contains "$T_OUT" "[dry run] $3: $([ "$3" = cli ] && echo "$1" || echo "$2") -> $5 (tag $6)"
  t_contains "$T_OUT" "would commit: $7$5"
  clean_after_dry_run
}
check_dry 0.3.2 0.2.1 cli patch 0.3.3 v0.3.3 "chore: release "
check_dry 0.3.2 0.2.1 cli minor 0.4.0 v0.4.0 "chore: release "
check_dry 0.3.2 0.2.1 cli major 1.0.0 v1.0.0 "chore: release "
check_dry 0.3.2 0.2.1 cli pre 0.3.3-alpha.1 v0.3.3-alpha.1 "chore: release "
check_dry 0.4.0-alpha.7 0.2.1 cli pre 0.4.0-alpha.8 v0.4.0-alpha.8 "chore: release "
check_dry 0.4.0-alpha.7 0.2.1 cli patch 0.4.0 v0.4.0 "chore: release "
check_dry 0.4.0-alpha.7 0.2.1 cli minor 0.4.0 v0.4.0 "chore: release "
check_dry 0.3.2 0.2.1 cli 0.5.0 0.5.0 v0.5.0 "chore: release "
check_dry 0.3.2 0.2.1 cli 0.4.0-rc.1 0.4.0-rc.1 v0.4.0-rc.1 "chore: release "
check_dry 0.3.2 0.2.1 skill patch 0.2.2 skill-v0.2.2 "chore: release skill "
check_dry 0.3.2 0.2.1 skill minor 0.3.0 skill-v0.3.0 "chore: release skill "
check_dry 0.3.2 0.2.1 skill 1.0.0 1.0.0 skill-v1.0.0 "chore: release skill "

t_case "a dry run names the branch, the PR and the files for each stream"
new_repo
t_run bump --dry-run cli patch
t_contains "$T_OUT" "would run: git switch -c release/v0.3.3 origin/main --no-track"
t_contains "$T_OUT" "would run: cargo update --workspace"
t_contains "$T_OUT" "bitbucket-pipe/pipe.yml"
t_contains "$T_OUT" "gh pr create --base main --head release/v0.3.3 --title \"chore: release 0.3.3\""
t_run bump --dry-run skill patch
t_contains "$T_OUT" "would run: git switch -c release/skill-v0.2.2 origin/main --no-track"
t_not_contains "$T_OUT" "cargo update" "the skill stream does not touch Cargo.lock"
t_not_contains "$T_OUT" "bitbucket-pipe" "the skill stream does not touch the pipe"
t_contains "$T_OUT" "plugins/mcpgrader/.claude-plugin/plugin.json"

t_case "the version is read from origin/main, not from a local edit"
new_repo
git_w switch -q -c scratch
sed -i.bak 's/^version = "0.3.2"/version = "9.9.9"/' "$W/Cargo.toml" && rm "$W/Cargo.toml.bak"
git_w commit -q -am "local version change"
t_run bump --dry-run cli patch
t_rc 0
t_contains "$T_OUT" "cli: 0.3.2 -> 0.3.3"

t_case "a dry run is allowed on a dirty tree because it changes nothing"
new_repo
echo x >"$W/untracked.txt"
t_run bump --dry-run cli patch
t_rc 0
t_eq "" "$(calls)"

# --- refusals ----------------------------------------------------------------------------------------

t_case "an explicit version equal to the current one is refused"
new_repo
t_run bump --dry-run cli 0.3.2
t_rc 1
t_contains "$T_OUT" "0.3.2 is not higher than the current version 0.3.2"

t_case "an explicit version lower than the current one is refused"
new_repo
t_run bump cli 0.3.1 --yes
t_rc 1
t_contains "$T_OUT" "0.3.1 is not higher than the current version 0.3.2"
t_eq "main" "$(branch_now)"
t_eq "" "$(calls)"

t_case "an explicit release is lower than its own pre-release is refused (0.4.0-rc.1 -> 0.4.0-alpha.9)"
new_repo 0.4.0-rc.1 0.2.1
t_run bump --dry-run cli 0.4.0-alpha.9
t_rc 1
t_contains "$T_OUT" "is not higher than the current version 0.4.0-rc.1"

t_case "something that is neither a bump kind nor a version is a usage error"
new_repo
t_run bump --dry-run cli sideways
t_rc 2
t_contains "$T_OUT" "not a bump kind or a valid version: sideways"
t_contains "$T_OUT" "usage:"

t_case "an unknown stream, a missing bump and too many arguments are usage errors"
new_repo
t_run bump --dry-run docs patch;       t_rc 2
t_run bump --dry-run cli;              t_rc 2
t_run bump --dry-run cli patch minor;  t_rc 2
t_run bump;                            t_rc 2

t_case "an existing local tag refuses the bump, even as a dry run"
new_repo
git_w tag v0.3.3
t_run bump --dry-run cli patch
t_rc 1
t_contains "$T_OUT" "tag v0.3.3 already exists"
t_run bump --yes cli patch
t_rc 1
t_eq "main" "$(branch_now)"
t_eq "" "$(git_w branch --list 'release/*')"

t_case "a tag that exists only on origin refuses the bump"
new_repo
git_w tag v0.3.3 && git_w push -q origin v0.3.3 && git_w tag -d v0.3.3 >/dev/null
t_run bump --dry-run cli patch
t_rc 1
t_contains "$T_OUT" "tag v0.3.3 already exists"

t_case "a skill-v tag never blocks the CLI stream and a v tag never blocks the skill stream"
new_repo 0.2.2 0.2.1
git_w tag skill-v0.2.2
git_w tag v0.2.2
t_run bump --dry-run cli 0.3.0
t_rc 0
t_contains "$T_OUT" "(tag v0.3.0)"
t_run bump --dry-run skill patch
t_rc 1
t_contains "$T_OUT" "tag skill-v0.2.2 already exists"
git_w tag -d skill-v0.2.2 >/dev/null
t_run bump --dry-run skill patch
t_rc 0
t_contains "$T_OUT" "(tag skill-v0.2.2)" "v0.2.2 must not block skill-v0.2.2"

t_case "a dirty working tree is refused before anything is created (modified file)"
new_repo
echo "# edit" >>"$W/CHANGELOG.md"
t_run bump --yes cli patch
t_rc 1
t_contains "$T_OUT" "the working tree is not clean"
t_eq "main" "$(branch_now)"
t_eq "" "$(git_w branch --list 'release/*')"
t_eq "" "$(calls)"

t_case "a dirty working tree is refused (untracked file)"
new_repo
echo x >"$W/stray.txt"
t_run bump --yes skill patch
t_rc 1
t_contains "$T_OUT" "the working tree is not clean"
t_eq "" "$(git_w branch --list 'release/*')"

t_case "the skill stream is refused when the stream does not exist"
new_repo
git_w rm -q -r skills/mcpgrader && git_w commit -q -m "no skill" && git_w push -q origin main
t_run bump --dry-run skill patch
t_rc 1
t_contains "$T_OUT" "skills/mcpgrader/package.json does not exist"

# --- real runs ---------------------------------------------------------------------------------------

t_case "cli --yes: branch, commit, edits, push and the PR"
new_repo
t_run bump --yes cli patch
t_rc 0
t_eq "release/v0.3.3" "$(branch_now)"
t_eq "chore: release 0.3.3" "$(git_w log -1 --format=%s)"
t_eq "CHANGELOG.md
Cargo.lock
Cargo.toml
bitbucket-pipe/README.md
bitbucket-pipe/pipe.yml
docs/bitbucket-pipe.md" "$(git_w show --name-only --format= HEAD | LC_ALL=C sort)" "the commit must hold exactly these files"
cargo_toml="$(cat "$W/Cargo.toml")"
t_contains "$cargo_toml" 'version = "0.3.3"
edition' "workspace version"
t_contains "$cargo_toml" 'mcpgrader-checks = { path = "crates/mcpgrader-checks", version = "=0.3.3" }' "internal pin"
t_contains "$cargo_toml" 'mcpgrader-core = { path = "crates/mcpgrader-core", version = "=0.3.3" }' "internal pin"
t_contains "$cargo_toml" 'clap = { version = "4", features = ["derive"] }' "an unrelated dependency version must stay"
t_not_contains "$cargo_toml" "0.3.2" "no old version may remain"
t_eq "## Unreleased

## 0.3.3

- a change" "$(sed -n '3,7p' "$W/CHANGELOG.md" | sed '/^$/N;/^\n$/D')" "Unreleased notes move under the new version"
t_eq "name: mcpgrader
image: ghcr.io/mcpgrader/mcpgrader-pipe:0.3.3" "$(cat "$W/bitbucket-pipe/pipe.yml")" "pipe.yml image tag"
t_contains "$(cat "$W/bitbucket-pipe/README.md")" "docker://ghcr.io/mcpgrader/mcpgrader-pipe:0.3.3" "README example"
t_contains "$(cat "$W/bitbucket-pipe/README.md")" "mcpgrader-pipe:0.4" "a major.minor pin stays"
t_contains "$(cat "$W/docs/bitbucket-pipe.md")" 'mcpgrader-pipe:0.3.3 or mcpgrader-pipe:0' "docs pin, major pin stays"
t_not_contains "$(cat "$W/bitbucket-pipe/pipe.yml" "$W/bitbucket-pipe/README.md" "$W/docs/bitbucket-pipe.md")" "0.3.2" "no old version may remain"
t_contains "$(calls)" "cargo update --workspace"
t_contains "$(calls)" "gh [pr] [create] [--base] [main] [--head] [release/v0.3.3] [--title] [chore: release 0.3.3] [--body]"
t_contains "$(calls)" "tags \`v0.3.3\`" "the PR body names the tag"
t_eq "$(git_w rev-parse HEAD)" "$(git -C "$ORIGIN" rev-parse release/v0.3.3)" "the branch was not pushed"
t_eq "0.3.2" "$(git_w show main:Cargo.toml | awk -F'"' '/^version/ {print $2; exit}')" "main must not be touched"
t_eq "$(git_w rev-parse origin/main)" "$(git_w merge-base HEAD origin/main)" "the branch must start from origin/main"
t_eq "" "$(git_w status --porcelain)"

t_case "cli --yes from a pre-release finishes it and keeps a stable bump on the stable line"
new_repo 0.4.0-alpha.7 0.2.1
t_run bump --yes cli patch
t_rc 0
t_eq "release/v0.4.0" "$(branch_now)"
t_contains "$(cat "$W/Cargo.toml")" 'version = "=0.4.0"'
t_contains "$(cat "$W/bitbucket-pipe/pipe.yml")" "mcpgrader-pipe:0.4.0" "a pre-release image tag is replaced whole"
t_not_contains "$(cat "$W/bitbucket-pipe/pipe.yml")" "alpha"
t_not_contains "$(cat "$W/Cargo.toml")" "alpha"

t_case "cli --yes starts from origin/main even when the local checkout is on another branch"
new_repo
git_w switch -q -c feature
echo "work" >"$W/feature.txt"; git_w add feature.txt; git_w commit -q -m "feature work"
t_run bump --yes cli minor
t_rc 0
t_eq "release/v0.4.0" "$(branch_now)"
t_no_file "$W/feature.txt" "the release branch must not carry unrelated local commits"

t_case "cli --yes to a pre-release version writes the pre-release image tag"
new_repo
t_run bump --yes cli 0.4.0-rc.1
t_rc 0
t_contains "$(cat "$W/bitbucket-pipe/pipe.yml")" "mcpgrader-pipe:0.4.0-rc.1"

t_case "cli --yes without an image tag in a pipe file stops the release"
new_repo
printf 'name: mcpgrader\n' >"$W/bitbucket-pipe/pipe.yml"; git_w commit -q -am "no tag"; git_w push -q origin main
t_run bump --yes cli patch
t_rc 1
t_contains "$T_OUT" "no mcpgrader-pipe image tag to update in bitbucket-pipe/pipe.yml"

t_case "skill --yes: package.json, changelog, plugin copy and PR"
new_repo
t_run bump --yes skill patch
t_rc 0
t_eq "release/skill-v0.2.2" "$(branch_now)"
t_eq "chore: release skill 0.2.2" "$(git_w log -1 --format=%s)"
t_eq "0.2.2" "$(node -p "require('$W/skills/mcpgrader/package.json').version")"
t_eq "0.2.2" "$(node -p "require('$W/plugins/mcpgrader/.claude-plugin/plugin.json').version")" "plugin.json must be stamped"
t_contains "$(cat "$W/skills/mcpgrader/CHANGELOG.md")" "## Unreleased

## 0.2.2

- a skill change"
t_eq "plugins/mcpgrader/.claude-plugin/plugin.json
skills/mcpgrader/CHANGELOG.md
skills/mcpgrader/package.json" "$(git_w show --name-only --format= HEAD | LC_ALL=C sort)"
t_not_contains "$(calls)" "cargo" "the skill stream must not run cargo"
t_contains "$(calls)" "[--head] [release/skill-v0.2.2] [--title] [chore: release skill 0.2.2]"
t_run bash -c "cd '$W' && scripts/sync-skill.sh --check"
t_rc 0
t_eq "$(git_w rev-parse HEAD)" "$(git -C "$ORIGIN" rev-parse release/skill-v0.2.2)"

t_case "without --yes and without a terminal it refuses to push, and says how to start over"
new_repo
t_run bump cli patch
t_rc 1
t_contains "$T_OUT" "needs a terminal to ask for confirmation (or pass --yes)"
t_contains "$T_OUT" "git switch main && git branch -D release/v0.3.3"
t_not_contains "$T_OUT" "git push origin --delete" "nothing was pushed"
t_eq "" "$(git -C "$ORIGIN" branch --list 'release/*')" "nothing may be pushed without confirmation"
t_not_contains "$(calls)" "gh" "no PR without confirmation"

t_case "a changelog without an Unreleased heading stops the release and prints the recovery steps"
new_repo
printf '# Changelog\n\n## 0.3.2\n' >"$W/CHANGELOG.md"; git_w commit -q -am "drop unreleased"; git_w push -q origin main
t_run bump --yes cli patch
t_rc 1
t_contains "$T_OUT" "no '## Unreleased' heading in CHANGELOG.md"
t_contains "$T_OUT" "git switch main && git branch -D release/v0.3.3"
t_eq "" "$(git -C "$ORIGIN" branch --list 'release/*')"

t_case "a push failure exits non-zero and the recovery hint does not offer to delete a remote branch"
new_repo
git_w remote set-url --push origin "$tmproot/does-not-exist.git"
t_run bump --yes cli patch
[ "$T_RC" -ne 0 ] || t_fail "a failed push must fail the script"
t_contains "$T_OUT" "git switch main && git branch -D release/v0.3.3"
t_not_contains "$T_OUT" "git push origin --delete"
t_not_contains "$(calls)" "gh" "no PR after a failed push"

t_case "a gh failure after the push says the remote branch exists"
new_repo
(cd "$W" && PATH="$STUBS:$PATH" CALLS_LOG="$LOG" FAKE_GH_FAIL=1 bash scripts/bump.sh --yes cli patch </dev/null) >"$tmproot/out.txt" 2>&1
rc=$?
T_OUT="$(cat "$tmproot/out.txt")"
[ "$rc" -ne 0 ] || t_fail "a failed gh pr create must fail the script"
t_contains "$T_OUT" "git push origin --delete release/v0.3.3"
t_contains "$T_OUT" "close the PR first if one was opened"
t_file_exists "$ORIGIN/refs/heads/release/v0.3.3" "the branch was pushed before gh ran"

t_case "gh missing is refused before any branch is created"
new_repo
mkdir "$tmproot/nogh-bin"
# a PATH with node, git, awk, sed and friends but no gh: link just what bump.sh and sync-skill.sh call
for t in node git awk sed grep cat mktemp mv cp dirname rm bash date; do ln -sf "$(command -v "$t")" "$tmproot/nogh-bin/$t"; done
t_run bash -c "cd '$W' && PATH='$tmproot/nogh-bin' '$(command -v bash)' scripts/bump.sh --yes cli patch </dev/null"
t_rc 1
t_contains "$T_OUT" "gh (GitHub CLI) is required"
t_eq "" "$(git_w branch --list 'release/*')"
rm -rf "$tmproot/nogh-bin"

t_finish
