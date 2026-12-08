#!/usr/bin/env bash
# Decide which release streams to tag, tag them and start their release workflows.
# Run by .github/workflows/tag-release.yml after CI passes on a push to main, from a full checkout
# (tags fetched, no stored credentials) of the commit CI ran on. See docs/releasing.md.
#
# Env (set by the workflow, all required):
#   GH_TOKEN             token for `gh` and for the one tag push (the checkout keeps no credentials)
#   HEAD_SHA             the commit to tag
#   GITHUB_REPOSITORY    owner/name, for `gh`
#   GITHUB_STEP_SUMMARY  file the summary lines are appended to
#
# `set -e` and not `-u -o pipefail` on purpose: this is the body of a `run:` step without `shell:`, which
# GitHub runs as `bash -e {0}`. The tests (scripts/tag-release.test.sh) run it the same way.
set -e
cd "$(dirname "$0")/.."

git config user.name "github-actions[bot]"
git config user.email "41898282+github-actions[bot]@users.noreply.github.com"

# release_stream <name> <tag prefix> <version> <release workflow file>
release_stream() {
  local name="$1" prefix="$2" new="$3" workflow="$4"
  if ! node scripts/semver.js valid "$new"; then
    echo "::error::$name version '$new' is not a semver version"
    return 1
  fi
  local last
  last="$(git tag --list "${prefix}[0-9]*" | sed "s/^${prefix}//" | node scripts/semver.js max)"
  local latest="${last:+$prefix$last}"
  echo "$name: latest tag ${latest:-none}, version file $new" | tee -a "$GITHUB_STEP_SUMMARY"

  local manual="gh workflow run $workflow --ref $prefix$new -f tag=$prefix$new"
  if git rev-parse -q --verify "refs/tags/$prefix$new" >/dev/null; then
    # The tag may exist because an earlier run pushed it and then failed before starting the
    # release. Start the release only when no run exists for it, so a rerun cannot double up.
    local runs
    runs="$(gh run list --repo "$GITHUB_REPOSITORY" --workflow "$workflow" --limit 200 --json headBranch,event \
      --jq "[.[] | select(.headBranch == \"$prefix$new\")] | length")" || return 1
    if [ "$runs" = 0 ]; then
      echo "::notice::$name: tag $prefix$new exists but $workflow never ran for it, starting it."
      gh workflow run "$workflow" --repo "$GITHUB_REPOSITORY" --ref "$prefix$new" -f "tag=$prefix$new" || return 1
      echo "$name: tag $prefix$new existed with no release run, started $workflow" | tee -a "$GITHUB_STEP_SUMMARY"
    else
      echo "::notice::$name: tag $prefix$new already exists and $workflow has run for it, nothing to release."
      echo "$name: $prefix$new already released. To rebuild it by hand: \`$manual\`" | tee -a "$GITHUB_STEP_SUMMARY"
    fi
    return 0
  fi
  # Only a version that goes up releases, by semver order (pre-releases included).
  if [ -n "$last" ] && ! node scripts/semver.js gt "$new" "$last"; then
    echo "::notice::$name: $new is not higher than the latest tag $prefix$last, not releasing."
    return 0
  fi

  # set -e does not apply inside a function that is called with ||, so check each step.
  git tag -a "$prefix$new" -m "$name $new" "$HEAD_SHA" || return 1
  # The checkout keeps no credentials, so the token is given to this one push.
  local auth
  auth="$(printf 'x-access-token:%s' "$GH_TOKEN" | base64 | tr -d '\n')"
  git -c "http.https://github.com/.extraheader=AUTHORIZATION: basic $auth" push origin "refs/tags/$prefix$new" || return 1
  gh workflow run "$workflow" --repo "$GITHUB_REPOSITORY" --ref "$prefix$new" -f "tag=$prefix$new" || return 1
  echo "$name: tagged $prefix$new and started $workflow. To start it again by hand: \`$manual\`" | tee -a "$GITHUB_STEP_SUMMARY"
}

status=0

cli="$(awk '/^\[workspace.package\]/ {in_pkg=1; next} /^\[/ {in_pkg=0} in_pkg && /^version *=/ {gsub(/"/, "", $3); print $3; exit}' Cargo.toml)"
release_stream cli v "$cli" release.yml || status=1

if [ -f skills/mcpgrader/package.json ]; then
  skill="$(node -p "require('./skills/mcpgrader/package.json').version")"
  release_stream skill skill-v "$skill" release-skill.yml || status=1
else
  echo "::notice::skill: skills/mcpgrader/package.json does not exist, skipping the skill stream."
fi

exit "$status"
