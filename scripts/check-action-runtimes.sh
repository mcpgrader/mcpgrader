#!/usr/bin/env bash
# Fails when a workflow or action.yml uses a GitHub Action below the major that runs on Node 24, or one
# that is not in the table below. GitHub is retiring Node 20 for actions, and every Node 20 action prints a
# deprecation warning in each run (for users of our composite Action too).
#
# The table is static on purpose: asking the API for each action's `runs.using` needs a token and is flaky
# in CI. A new action must be added here consciously, with the oldest major that runs on Node 24 (or is a
# composite action that depends only on such actions). Check `runs.using` in the action's action.yml at
# that tag. Local actions (`./`) and `docker://` references are not checked.
set -euo pipefail
cd "$(dirname "$0")/.."

# owner/repo[/path] minimum-major
MIN_MAJORS='
actions/checkout 5
actions/setup-node 5
actions/upload-artifact 6
actions/download-artifact 7
actions/upload-pages-artifact 5
actions/deploy-pages 5
actions/cache 5
github/codeql-action/upload-sarif 4
astral-sh/setup-uv 7
Swatinem/rust-cache 2
rust-lang/crates-io-auth-action 1
dtolnay/rust-toolchain 1
taiki-e/install-action 2
codecov/codecov-action 7
actions/attest-build-provenance 4
docker/setup-qemu-action 4
docker/setup-buildx-action 4
docker/login-action 4
docker/build-push-action 7
'

# dtolnay/rust-toolchain is a composite action selected by branch or tag (@stable), and Swatinem/rust-cache
# and rust-lang/crates-io-auth-action use moving tags that already resolve to Node 24, so they only need
# to be known. taiki-e/install-action and codecov/codecov-action are composite actions, and the actions
# they use internally run on Node 24 (checked 2026-12-08). actions/attest-build-provenance is a composite
# action whose v4 tag uses actions/attest, which runs on Node 24 (checked 2026-12-10). The docker/* actions run
# on Node 24 from the majors listed (checked 2026-12-14).
status=0
while IFS=: read -r file line ref; do
  ref="${ref#"${ref%%[![:space:]]*}"}"
  ref="${ref%%#*}"
  ref="${ref%"${ref##*[![:space:]]}"}"
  ref="${ref%\"}"; ref="${ref#\"}"; ref="${ref%\'}"; ref="${ref#\'}"
  case "$ref" in ./* | docker://*) continue ;; esac
  name="${ref%@*}"
  version="${ref#*@}"
  if [ "$name" = "$ref" ]; then
    echo "$file:$line: $ref has no @version"
    status=1
    continue
  fi
  min="$(awk -v n="$name" '$1 == n { print $2 }' <<<"$MIN_MAJORS")"
  if [ -z "$min" ]; then
    echo "$file:$line: $name is not in scripts/check-action-runtimes.sh; add it with the oldest major that runs on Node 24"
    status=1
    continue
  fi
  case "$name" in
    dtolnay/rust-toolchain) continue ;;
  esac
  major="${version#v}"
  major="${major%%.*}"
  if ! [[ "$major" =~ ^[0-9]+$ ]]; then
    echo "$file:$line: $ref is not pinned to a version tag like v$min"
    status=1
  elif [ "$major" -lt "$min" ]; then
    echo "$file:$line: $ref is older than v$min, which is the first major on Node 24"
    status=1
  fi
done < <(grep -rEn '^[[:space:]-]*uses:[[:space:]]*' .github/workflows action.yml | sed -E 's/^([^:]+):([0-9]+):[[:space:]-]*uses:[[:space:]]*/\1:\2:/')

exit "$status"
