#!/usr/bin/env bash
# Tests for scripts/check-action-runtimes.sh. It reads .github/workflows/*.yml and action.yml relative to the
# directory above its own, so each case builds a tiny tree with a copy of the script and feeds it bad input.
#
#   scripts/check-action-runtimes.test.sh
set -u

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/test-lib.sh
. "$here/test-lib.sh"

tmproot="$(mktemp -d)"
trap 'rm -rf "$tmproot"' EXIT

# tree <workflow body> [action.yml body]: sets $T (the tree root)
tree() {
  T="$(mktemp -d "$tmproot/t.XXXXXX")"
  mkdir -p "$T/scripts" "$T/.github/workflows"
  cp "$here/check-action-runtimes.sh" "$T/scripts/"
  printf '%s\n' "$1" >"$T/.github/workflows/ci.yml"
  printf '%s\n' "${2:-name: x}" >"$T/action.yml"
}
check() { t_run bash "$T/scripts/check-action-runtimes.sh"; }

wf() { # one step line -> a workflow with that single step (line 6 of the file)
  printf 'name: t\non: push\njobs:\n  j:\n    runs-on: ubuntu-latest\n    steps:\n      - %s\n' "$1"
}

t_case "known actions at or above their minimum major pass silently"
tree "$(wf 'uses: actions/checkout@v5')
      - uses: actions/checkout@v7
      - uses: actions/setup-node@v5.1.0
      - uses: Swatinem/rust-cache@v2
      - uses: actions/upload-artifact@v6"
check
t_rc 0
t_eq "" "$T_OUT" "a clean tree must print nothing"

t_case "a major below the minimum is reported with file and line"
tree "$(wf 'uses: actions/checkout@v4')"
check
t_rc 1
t_contains "$T_OUT" ".github/workflows/ci.yml:7: actions/checkout@v4 is older than v5, which is the first major on Node 24"

t_case "an old full version (v4.9.1) is judged by its major"
tree "$(wf 'uses: actions/setup-node@v4.9.1')"
check
t_rc 1
t_contains "$T_OUT" "actions/setup-node@v4.9.1 is older than v5"

t_case "an action that is not in the table is reported, telling the author what to do"
tree "$(wf 'uses: someone/shiny-action@v9')"
check
t_rc 1
t_contains "$T_OUT" "someone/shiny-action is not in scripts/check-action-runtimes.sh; add it with the oldest major that runs on Node 24"

t_case "a reference without @version is reported"
tree "$(wf 'uses: actions/checkout')"
check
t_rc 1
t_contains "$T_OUT" "actions/checkout has no @version"

t_case "a branch reference for an action that needs a version tag is reported"
tree "$(wf 'uses: actions/checkout@main')"
check
t_rc 1
t_contains "$T_OUT" "actions/checkout@main is not pinned to a version tag like v5"

t_case "dtolnay/rust-toolchain may use a branch or tag selector, other unknown dtolnay actions may not"
tree "$(wf 'uses: dtolnay/rust-toolchain@stable')
      - uses: dtolnay/rust-toolchain@1.88.0"
check
t_rc 0
tree "$(wf 'uses: dtolnay/other-action@stable')"
check
t_rc 1
t_contains "$T_OUT" "dtolnay/other-action is not in scripts/check-action-runtimes.sh"

t_case "local actions and docker references are not checked"
tree "$(wf 'uses: ./.github/actions/mine')
      - uses: docker://alpine:3.20
      - uses: ./"
check
t_rc 0
t_eq "" "$T_OUT"

t_case "a trailing comment and quotes around the reference are ignored"
tree "$(wf 'uses: actions/checkout@v7 # newest')
      - uses: \"actions/setup-node@v5\"
      - uses: 'actions/cache@v5'"
check
t_rc 0
t_eq "" "$T_OUT"

t_case "a trailing comment does not rescue an old version"
tree "$(wf 'uses: actions/checkout@v3 # was v7')"
check
t_rc 1
t_contains "$T_OUT" "actions/checkout@v3 is older than v5"

t_case "action.yml is checked too, under its own name"
tree "$(wf 'uses: actions/checkout@v7')" "name: a
runs:
  using: composite
  steps:
    - uses: actions/upload-artifact@v4"
check
t_rc 1
t_contains "$T_OUT" "action.yml:5: actions/upload-artifact@v4 is older than v6"

t_case "every problem is reported, not just the first, and each workflow file is scanned"
tree "$(wf 'uses: actions/checkout@v3')
      - uses: nobody/knows@v1"
printf 'name: u\non: push\njobs:\n  j:\n    runs-on: x\n    steps:\n      - uses: actions/cache@v1\n' >"$T/.github/workflows/other.yml"
check
t_rc 1
t_contains "$T_OUT" "ci.yml:7: actions/checkout@v3 is older"
t_contains "$T_OUT" "ci.yml:8: nobody/knows is not in"
t_contains "$T_OUT" "other.yml:7: actions/cache@v1 is older than v5"

t_case "the word uses inside a run script or a description is not a reference"
tree "name: t
on: push
jobs:
  j:
    runs-on: x
    steps:
      - run: echo 'uses: actions/checkout@v1'
      - name: this uses: nothing
        run: true"
check
t_rc 0
t_eq "" "$T_OUT"

t_case "the repository's own workflows and action.yml pass (the same check CI runs)"
t_run "$here/check-action-runtimes.sh"
t_rc 0

t_finish
