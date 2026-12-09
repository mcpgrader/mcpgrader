#!/usr/bin/env bash
# Tests for scripts/required-checks.sh with a stub `gh` that prints check runs as the --jq filter would.
set -u
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/test-lib.sh
. "$here/test-lib.sh"

SB="$(mktemp -d)"
trap 'rm -rf "$SB"' EXIT
mkdir -p "$SB/bin"
cat >"$SB/bin/gh" <<'STUB'
#!/bin/sh
[ "${FAKE_GH_FAIL:-0}" = 1 ] && { echo "gh: HTTP 502" >&2; exit 1; }
cat "$FAKE_RUNS"
STUB
chmod +x "$SB/bin/gh"

REQ="fmt + clippy + test (ubuntu-latest)
test"

# runs <line>...: name<TAB>id<TAB>status<TAB>conclusion
runs() { printf '%s\n' "$@" | sed 's/|/\t/g' >"$SB/runs.tsv"; }

check() {
  t_run env PATH="$SB/bin:$PATH" FAKE_RUNS="$SB/runs.tsv" GH_TOKEN=x GITHUB_REPOSITORY=o/r HEAD_SHA=abc \
    REQUIRED_CHECKS="$REQ" "$here/required-checks.sh"
}

last_line() { printf '%s\n' "$T_OUT" | tail -n 1; }

t_case "both required checks passed, macOS jobs cancelled: passed"
runs "fmt + clippy + test (ubuntu-latest)|10|completed|success" \
     "fmt + clippy + test (macos-latest)|11|completed|cancelled" \
     "script tests (macos-latest)|12|completed|cancelled" \
     "test|20|completed|success"
check
t_rc 0
t_eq passed "$(last_line)"

t_case "a required check still running: pending"
runs "fmt + clippy + test (ubuntu-latest)|10|completed|success" "test|20|in_progress|"
check
t_rc 0
t_eq pending "$(last_line)"

t_case "a required check not started yet: pending"
runs "fmt + clippy + test (ubuntu-latest)|10|completed|success"
check
t_rc 0
t_eq pending "$(last_line)"

t_case "a required check failed: failed, even if another is pending"
runs "fmt + clippy + test (ubuntu-latest)|10|completed|failure" "test|20|queued|"
check
t_rc 0
t_eq failed "$(last_line)"

t_case "a rerun that passed replaces the earlier failure"
runs "fmt + clippy + test (ubuntu-latest)|10|completed|failure" \
     "fmt + clippy + test (ubuntu-latest)|15|completed|success" \
     "test|20|completed|success"
check
t_rc 0
t_eq passed "$(last_line)"

t_case "a newer failed rerun wins over an older success"
runs "test|20|completed|success" "test|25|completed|failure" \
     "fmt + clippy + test (ubuntu-latest)|10|completed|success"
check
t_eq failed "$(last_line)"

t_case "ids compare as numbers, not text"
runs "test|9|completed|failure" "test|10|completed|success" \
     "fmt + clippy + test (ubuntu-latest)|1|completed|success"
check
t_eq passed "$(last_line)"

t_case "skipped or cancelled required check is not a pass"
runs "fmt + clippy + test (ubuntu-latest)|10|completed|success" "test|20|completed|cancelled"
check
t_eq failed "$(last_line)"

t_case "the check runs cannot be read: exit 1"
runs "test|20|completed|success"
t_run env PATH="$SB/bin:$PATH" FAKE_RUNS="$SB/runs.tsv" FAKE_GH_FAIL=1 GH_TOKEN=x GITHUB_REPOSITORY=o/r \
  HEAD_SHA=abc REQUIRED_CHECKS="$REQ" "$here/required-checks.sh"
t_rc 1

t_finish
