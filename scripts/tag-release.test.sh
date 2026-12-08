#!/usr/bin/env bash
# Tests for scripts/tag-release.sh, the decision logic of .github/workflows/tag-release.yml. Runs it in a
# throwaway git repo with a bare origin, with the real git, node and jq and a stub `gh` that records its
# calls and answers `gh run list` from a JSON file. The script runs as the workflow runs it: `bash -e`.
#
#   scripts/tag-release.test.sh
set -u

here="$(cd "$(dirname "$0")" && pwd)"
real_root="$(cd "$here/.." && pwd)"
# shellcheck source=scripts/test-lib.sh
. "$here/test-lib.sh"

for tool in node jq git; do
  command -v "$tool" >/dev/null 2>&1 || { echo "tag-release.test.sh needs $tool" >&2; exit 1; }
done
real_git="$(command -v git)"

tmproot="$(mktemp -d)"
trap 'rm -rf "$tmproot"' EXIT

export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=tester GIT_AUTHOR_EMAIL=tester@example.com
export GIT_COMMITTER_NAME=tester GIT_COMMITTER_EMAIL=tester@example.com

# new_repo <cli version|-> <skill version|-> [existing tag]...
# "-" means no version file for that stream. Sets $W, $ORIGIN, $STUBS, $LOG, $SUMMARY, $FAKE.
new_repo() {
  local cli="$1" skill="$2" tag base
  shift 2
  base="$(mktemp -d "$tmproot/r.XXXXXX")"
  ORIGIN="$base/origin.git"; W="$base/work"; STUBS="$base/stubs"; FAKE="$base/fake"
  LOG="$base/calls.log"; SUMMARY="$base/summary.md"
  mkdir -p "$STUBS" "$FAKE" "$W/scripts"
  : >"$LOG"; : >"$SUMMARY"
  git init -q --bare -b main "$ORIGIN"
  git init -q -b main "$W"
  cp "$real_root/scripts/tag-release.sh" "$real_root/scripts/semver.js" "$W/scripts/"
  if [ "$cli" != "-" ]; then
    # A second `version =` in a later section must not be mistaken for the workspace version.
    cat >"$W/Cargo.toml" <<TOML
[workspace]
members = ["crates/*"]

[workspace.package]
version = "$cli"

[workspace.dependencies]
mcpgrader-core = { path = "crates/mcpgrader-core", version = "=$cli" }

[some.other]
version = "9.9.9"
TOML
  else
    printf '[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2021"\n' >"$W/Cargo.toml"
  fi
  if [ "$skill" != "-" ]; then
    mkdir -p "$W/skills/mcpgrader"
    printf '{"name": "@mcpgrader/skill", "version": "%s"}\n' "$skill" >"$W/skills/mcpgrader/package.json"
  fi
  (cd "$W" && git add -A && git commit -q -m "initial" && git remote add origin "$ORIGIN" && git push -q origin main)
  for tag in "$@"; do git -C "$W" tag -a "$tag" -m "fixture $tag"; done

  # gh: record every call, answer `run list` from $FAKE/runs-<workflow>.json with the real --jq filter.
  cat >"$STUBS/gh" <<'STUB'
#!/bin/sh
printf 'gh' >>"$CALLS_LOG"; for a in "$@"; do printf ' [%s]' "$a" >>"$CALLS_LOG"; done; echo >>"$CALLS_LOG"
case "$1 $2" in
  "run list")
    workflow=""; expr=""
    while [ $# -gt 0 ]; do
      case "$1" in
        --workflow) workflow="$2"; shift 2 ;;
        --jq) expr="$2"; shift 2 ;;
        *) shift ;;
      esac
    done
    [ "${FAKE_GH_RUNLIST_FAIL:-0}" = 0 ] || { echo "gh: run list failed" >&2; exit 1; }
    file="$FAKE_DIR/runs-$workflow.json"
    [ -f "$file" ] || file="$FAKE_DIR/no-runs.json"
    jq -r "$expr" "$file" ;;
  "workflow run")
    [ "${FAKE_GH_DISPATCH_FAIL:-0}" = 0 ] || { echo "gh: dispatch failed" >&2; exit 1; } ;;
  *) echo "gh stub: unexpected $*" >&2; exit 1 ;;
esac
STUB
  # git: log the calls that matter (the token only shows up as the push header), then run the real one.
  cat >"$STUBS/git" <<STUB
#!/bin/sh
echo "git \$*" >>"\$CALLS_LOG"
exec "$real_git" "\$@"
STUB
  chmod +x "$STUBS/gh" "$STUBS/git"
  echo '[]' >"$FAKE/no-runs.json"
}

# runs_for <workflow> <headBranch>...: pretend these runs exist for the workflow.
runs_for() {
  local workflow="$1" b sep="" out="["
  shift
  for b in "$@"; do out="$out$sep{\"headBranch\": \"$b\", \"event\": \"workflow_dispatch\"}"; sep=","; done
  echo "$out]" >"$FAKE/runs-$workflow.json"
}

# run_tag: the script as the workflow runs it, with HEAD_SHA = the checked out commit unless $SHA is set.
run_tag() {
  local sha="${SHA:-$(git -C "$W" rev-parse HEAD)}"
  (cd "$W" && env PATH="$STUBS:$PATH" CALLS_LOG="$LOG" FAKE_DIR="$FAKE" \
    GH_TOKEN=s3cret-token HEAD_SHA="$sha" GITHUB_REPOSITORY=acme/mcpgrader GITHUB_STEP_SUMMARY="$SUMMARY" \
    FAKE_GH_RUNLIST_FAIL="${FAKE_GH_RUNLIST_FAIL:-0}" FAKE_GH_DISPATCH_FAIL="${FAKE_GH_DISPATCH_FAIL:-0}" \
    bash -e scripts/tag-release.sh) >"$tmproot/out.txt" 2>&1
  T_RC=$?
  T_OUT="$(cat "$tmproot/out.txt")"
}

origin_tags() { git -C "$ORIGIN" tag --list | LC_ALL=C sort | tr '\n' ' '; }
gh_calls() { grep '^gh ' "$LOG" || true; }
dispatches() { gh_calls | grep -c '^gh \[workflow\] \[run\]' || true; }
summary() { cat "$SUMMARY"; }

# --- a new version is tagged and released -------------------------------------------------------------

t_case "a CLI version above the latest tag is tagged, pushed and released"
new_repo 0.3.3 - v0.3.2
git -C "$W" push -q origin v0.3.2
run_tag
t_rc 0
t_eq "v0.3.2 v0.3.3 " "$(origin_tags)" "the new tag must reach origin"
t_eq "$(git -C "$W" rev-parse HEAD)" "$(git -C "$ORIGIN" rev-parse 'refs/tags/v0.3.3^{commit}')" "the tag must point at HEAD_SHA"
t_eq "tag" "$(git -C "$W" cat-file -t refs/tags/v0.3.3)" "the tag must be annotated"
t_eq "cli 0.3.3" "$(git -C "$W" tag -l --format='%(contents:subject)' v0.3.3)" "tag message"
t_contains "$(gh_calls)" "gh [workflow] [run] [release.yml] [--repo] [acme/mcpgrader] [--ref] [v0.3.3] [-f] [tag=v0.3.3]"
t_eq "1" "$(dispatches)" "exactly one release must be started"
t_contains "$(summary)" "cli: latest tag v0.3.2, version file 0.3.3"
t_contains "$(summary)" "cli: tagged v0.3.3 and started release.yml. To start it again by hand: \`gh workflow run release.yml --ref v0.3.3 -f tag=v0.3.3\`"
t_contains "$T_OUT" "skills/mcpgrader/package.json does not exist, skipping the skill stream"
t_eq "github-actions[bot]" "$(git -C "$W" config user.name)" "the tagger identity"
t_eq "41898282+github-actions[bot]@users.noreply.github.com" "$(git -C "$W" config user.email)"

t_case "the token is given to the tag push only, as a basic-auth header, and is never echoed"
new_repo 0.3.3 - v0.3.2
run_tag
t_rc 0
expected_auth="$(printf 'x-access-token:%s' s3cret-token | base64 | tr -d '\n')"
push_line="$(grep '^git .*push' "$LOG")"
t_contains "$push_line" "http.https://github.com/.extraheader=AUTHORIZATION: basic $expected_auth"
t_contains "$push_line" "push origin refs/tags/v0.3.3"
t_not_contains "$T_OUT" "s3cret-token"
t_not_contains "$(summary)" "s3cret-token"
t_eq "1" "$(grep -c '^git .*extraheader' "$LOG")" "only one git command may carry the token"

t_case "the very first release (no tags at all) is tagged"
new_repo 0.1.0 -
run_tag
t_rc 0
t_eq "v0.1.0 " "$(origin_tags)"
t_contains "$(summary)" "cli: latest tag none, version file 0.1.0"

t_case "the tag goes on HEAD_SHA, not on whatever main has moved to"
new_repo 0.3.3 - v0.3.2
first="$(git -C "$W" rev-parse HEAD)"
echo more >"$W/more.txt"; git -C "$W" add more.txt; git -C "$W" commit -q -m "later commit"
git -C "$W" checkout -q "$first"
SHA="$first" run_tag
t_rc 0
t_eq "$first" "$(git -C "$ORIGIN" rev-parse 'refs/tags/v0.3.3^{commit}')"
SHA=""

t_case "the version is read from [workspace.package], not from a later section"
new_repo 0.3.3 -
run_tag
t_rc 0
t_eq "v0.3.3 " "$(origin_tags)" "9.9.9 in [some.other] must be ignored"

t_case "both streams are released independently in one run"
new_repo 0.3.3 0.2.2 v0.3.2 skill-v0.2.1
run_tag
t_rc 0
t_eq "skill-v0.2.2 v0.3.3 " "$(origin_tags)"
t_contains "$(gh_calls)" "[workflow] [run] [release.yml] [--repo] [acme/mcpgrader] [--ref] [v0.3.3] [-f] [tag=v0.3.3]"
t_contains "$(gh_calls)" "[workflow] [run] [release-skill.yml] [--repo] [acme/mcpgrader] [--ref] [skill-v0.2.2] [-f] [tag=skill-v0.2.2]"
t_eq "2" "$(dispatches)"
t_contains "$(summary)" "skill: latest tag skill-v0.2.1, version file 0.2.2"
t_eq "skill 0.2.2" "$(git -C "$W" tag -l --format='%(contents:subject)' skill-v0.2.2)"

t_case "only the skill stream moves when only its version is ahead"
new_repo 0.3.2 0.2.2 v0.3.2 skill-v0.2.1
runs_for release.yml v0.3.2
run_tag
t_rc 0
t_eq "skill-v0.2.2 " "$(origin_tags)" "only the skill tag is new"
t_eq "1" "$(dispatches)"
t_contains "$(gh_calls)" "[release-skill.yml] [--repo] [acme/mcpgrader] [--ref] [skill-v0.2.2]"
t_contains "$T_OUT" "cli: tag v0.3.2 already exists and release.yml has run for it"

# --- tag exists ---------------------------------------------------------------------------------------

t_case "tag exists and the release workflow already ran for it: nothing is started"
new_repo 0.3.3 - v0.3.3
runs_for release.yml v0.3.3
run_tag
t_rc 0
t_eq "0" "$(dispatches)" "a rerun must not start a second release"
t_contains "$T_OUT" "tag v0.3.3 already exists and release.yml has run for it, nothing to release"
t_contains "$(summary)" "v0.3.3 already released. To rebuild it by hand: \`gh workflow run release.yml --ref v0.3.3 -f tag=v0.3.3\`"
t_eq "" "$(origin_tags)" "no tag may be pushed again"
t_not_contains "$(cat "$LOG")" "push" "no push at all"

t_case "tag exists but the release workflow never ran for it: it is started, without a new tag"
new_repo 0.3.3 - v0.3.3
git -C "$W" push -q origin v0.3.3
run_tag
t_rc 0
t_contains "$T_OUT" "tag v0.3.3 exists but release.yml never ran for it, starting it"
t_eq "1" "$(dispatches)"
t_contains "$(gh_calls)" "[workflow] [run] [release.yml] [--repo] [acme/mcpgrader] [--ref] [v0.3.3] [-f] [tag=v0.3.3]"
t_contains "$(summary)" "cli: tag v0.3.3 existed with no release run, started release.yml"
t_not_contains "$(cat "$LOG")" "push" "the existing tag must not be pushed or recreated"

t_case "runs for other tags do not count as a run for this tag"
new_repo 0.3.3 - v0.3.3
runs_for release.yml v0.3.2 v0.3.4 skill-v0.3.3 main
run_tag
t_rc 0
t_eq "1" "$(dispatches)" "only a run whose headBranch is v0.3.3 counts"

t_case "run list is asked for the right workflow and repo"
new_repo 0.3.3 - v0.3.3
run_tag
t_contains "$(gh_calls)" "gh [run] [list] [--repo] [acme/mcpgrader] [--workflow] [release.yml] [--limit] [200] [--json] [headBranch,event]"

t_case "the same skill version tag is checked against release-skill.yml, not release.yml"
new_repo 0.3.2 0.2.2 v0.3.2 skill-v0.2.2
runs_for release.yml v0.3.2 skill-v0.2.2
run_tag
t_rc 0
t_eq "1" "$(dispatches)" "a run of the other workflow must not count"
t_contains "$(gh_calls)" "[--workflow] [release-skill.yml]"
t_contains "$(gh_calls)" "[release-skill.yml] [--repo] [acme/mcpgrader] [--ref] [skill-v0.2.2]"

t_case "a failed dispatch after the push fails the run, and the rerun finds the tag and starts the release"
new_repo 0.3.3 - v0.3.2
FAKE_GH_DISPATCH_FAIL=1 run_tag
[ "$T_RC" -ne 0 ] || t_fail "a failed gh workflow run must fail the script"
t_eq "v0.3.3 " "$(origin_tags)" "the tag was pushed before the dispatch"
git -C "$W" fetch -q origin
FAKE_GH_DISPATCH_FAIL=0 run_tag
t_rc 0
t_contains "$T_OUT" "tag v0.3.3 exists but release.yml never ran for it, starting it"

# --- not higher ---------------------------------------------------------------------------------------

check_not_released() { # label cli-version existing-tags...
  local label="$1" ver="$2"
  shift 2
  t_case "not released: $label"
  new_repo "$ver" - "$@"
  run_tag
  t_rc 0
  t_contains "$T_OUT" "$ver is not higher than the latest tag"
  t_eq "" "$(origin_tags)" "nothing may be tagged"
  t_eq "0" "$(dispatches)" "nothing may be started"
}
check_not_released "version below the latest tag" 0.3.1 v0.3.2
check_not_released "a release is not re-tagged below a higher one even when its own tag is missing" 0.3.1 v0.3.2 v0.3.0
check_not_released "numeric, not lexical, ordering (0.9.5 < 0.10.0)" 0.9.5 v0.9.0 v0.10.0
check_not_released "pre-release below the release it leads to" 0.3.3-rc.1 v0.3.3
check_not_released "alpha below rc" 0.3.3-alpha.5 v0.3.3-rc.1
check_not_released "alpha.9 below alpha.10" 0.3.3-alpha.9 v0.3.3-alpha.10

check_released() { # label cli-version existing-tags...
  local label="$1" ver="$2"
  shift 2
  t_case "released: $label"
  new_repo "$ver" - "$@"
  run_tag
  t_rc 0
  t_eq "v$ver " "$(origin_tags)"
  t_eq "1" "$(dispatches)"
}
check_released "first pre-release after a stable one" 0.3.3-alpha.1 v0.3.2
check_released "alpha.10 above alpha.9 (numeric)" 0.3.3-alpha.10 v0.3.3-alpha.9
check_released "rc above alpha" 0.3.3-rc.1 v0.3.3-alpha.12
check_released "release above its rc" 0.3.3 v0.3.3-rc.1 v0.3.3-alpha.1
check_released "0.10.0 above 0.9.0 (numeric)" 0.10.0 v0.9.0 v0.9.9
check_released "a pre-release of the next line above the last stable" 0.4.0-alpha.1 v0.3.9

t_case "the latest tag is the highest by semver, not the newest or the last in sort order"
new_repo 0.3.3 - v0.3.2 v0.3.10 v0.3.9
run_tag
t_rc 0
t_contains "$(summary)" "cli: latest tag v0.3.10, version file 0.3.3"
t_eq "" "$(origin_tags)"

# --- skill-v and v are never confused ----------------------------------------------------------------

t_case "a skill-v tag above the CLI version does not count as a CLI tag"
new_repo 0.3.3 - v0.3.2 skill-v9.9.9
run_tag
t_rc 0
t_contains "$(summary)" "cli: latest tag v0.3.2, version file 0.3.3"
t_eq "v0.3.3 " "$(origin_tags)" "the CLI release must not be blocked by skill-v9.9.9"

t_case "only skill tags exist: the CLI stream has no latest tag"
new_repo 0.3.3 - skill-v0.2.1 skill-v0.3.3
run_tag
t_rc 0
t_contains "$(summary)" "cli: latest tag none, version file 0.3.3"
t_contains "$(gh_calls)" "[--ref] [v0.3.3]"

t_case "a v tag above the skill version does not count as a skill tag, and skill-v0.2.2 is not satisfied by v0.2.2"
new_repo 0.3.2 0.2.2 v9.0.0 v0.2.2 skill-v0.2.1
run_tag
t_rc 0
t_contains "$(summary)" "skill: latest tag skill-v0.2.1, version file 0.2.2"
t_eq "skill-v0.2.2 " "$(origin_tags)"
t_contains "$(gh_calls)" "[release-skill.yml] [--repo] [acme/mcpgrader] [--ref] [skill-v0.2.2]"

t_case "a CLI tag with the same number does not make the skill tag exist"
new_repo 0.3.3 0.3.3 v0.3.3
runs_for release.yml v0.3.3
run_tag
t_rc 0
t_eq "skill-v0.3.3 " "$(origin_tags)"
t_contains "$(summary)" "skill: latest tag none, version file 0.3.3"

# --- skipped and broken streams ---------------------------------------------------------------------

t_case "a missing skill package.json skips only the skill stream"
new_repo 0.3.3 -
run_tag
t_rc 0
t_contains "$T_OUT" "::notice::skill: skills/mcpgrader/package.json does not exist, skipping the skill stream."
t_eq "v0.3.3 " "$(origin_tags)"

t_case "an invalid CLI version is an error, and the skill stream still runs"
new_repo not-a-version 0.2.2
run_tag
t_eq "1" "$T_RC" "exit code"
t_contains "$T_OUT" "::error::cli version 'not-a-version' is not a semver version"
t_eq "skill-v0.2.2 " "$(origin_tags)" "the other stream must still be released"

t_case "a missing workspace version is an error, not a tag named 'v'"
new_repo - -
run_tag
t_eq "1" "$T_RC" "exit code"
t_contains "$T_OUT" "::error::cli version '' is not a semver version"
t_eq "" "$(origin_tags)"

t_case "an invalid skill version is an error and the CLI stream still runs"
new_repo 0.3.3 latest
run_tag
t_eq "1" "$T_RC"
t_contains "$T_OUT" "::error::skill version 'latest' is not a semver version"
t_eq "v0.3.3 " "$(origin_tags)"

# --- failures ----------------------------------------------------------------------------------------

t_case "a failing 'gh run list' fails the run and starts nothing"
new_repo 0.3.3 - v0.3.3
FAKE_GH_RUNLIST_FAIL=1 run_tag
t_eq "1" "$T_RC"
t_eq "0" "$(dispatches)" "an unknown run history must not trigger a release"

t_case "a failed tag push fails the run and starts no release"
new_repo 0.3.3 - v0.3.2
git -C "$W" remote set-url origin "$tmproot/does-not-exist.git"
run_tag
t_eq "1" "$T_RC"
t_eq "0" "$(dispatches)" "no release may start for a tag that is not on the remote"

t_case "a failure in one stream does not stop the other, but the exit code is 1"
new_repo 0.3.3 0.2.2 v0.3.3 skill-v0.2.1
FAKE_GH_RUNLIST_FAIL=1 run_tag
t_eq "1" "$T_RC"
t_contains "$T_OUT" "run list failed" "the gh error is shown"

t_finish
