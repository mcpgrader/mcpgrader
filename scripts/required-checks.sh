#!/usr/bin/env bash
# Decide whether the required checks of a commit have passed, for .github/workflows/tag-release.yml.
#
#   scripts/required-checks.sh
#
# Env:
#   GH_TOKEN            token for `gh`
#   GITHUB_REPOSITORY   owner/name
#   HEAD_SHA            the commit
#   REQUIRED_CHECKS     the check names, one per line (the required status checks of main)
#
# Prints one of `passed`, `pending` or `failed` on stdout (reasons go to stderr) and exits 0, or exits 1
# when the check runs cannot be read. Only the newest run of each name counts, so a rerun that passed
# replaces an earlier failure. Jobs that are not required, such as the macOS ones, are ignored: a macOS job
# that never gets a runner cannot hold back a release tag.
set -euo pipefail

: "${HEAD_SHA:?}" "${GITHUB_REPOSITORY:?}" "${REQUIRED_CHECKS:?}"

runs="$(gh api --paginate "repos/$GITHUB_REPOSITORY/commits/$HEAD_SHA/check-runs?per_page=100" \
  --jq '.check_runs[] | [.name, (.id | tostring), .status, (.conclusion // "")] | @tsv')"

state=passed
while IFS= read -r name; do
  [ -n "$name" ] || continue
  # The newest run of this name: the highest id.
  newest="$(printf '%s\n' "$runs" | awk -F '\t' -v n="$name" '$1 == n' | sort -t "$(printf '\t')" -k2,2n | tail -n 1)"
  if [ -z "$newest" ]; then
    echo "required check '$name' has not started" >&2
    [ "$state" = failed ] || state=pending
    continue
  fi
  status="$(printf '%s' "$newest" | cut -f3)"
  conclusion="$(printf '%s' "$newest" | cut -f4)"
  if [ "$status" != completed ]; then
    echo "required check '$name' is $status" >&2
    [ "$state" = failed ] || state=pending
  elif [ "$conclusion" != success ]; then
    echo "required check '$name' ended $conclusion" >&2
    state=failed
  else
    echo "required check '$name' passed" >&2
  fi
done <<EOF
$REQUIRED_CHECKS
EOF

echo "$state"
