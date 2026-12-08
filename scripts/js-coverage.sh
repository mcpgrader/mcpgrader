#!/usr/bin/env bash
# Runs the node tests of one package with coverage and writes an lcov file for Codecov.
# Usage: scripts/js-coverage.sh <package-dir> <out.lcov>   (for example npm/mcpgrader js-mcpgrader.lcov)
#
# Paths in the lcov file are made relative to the repository root. Test files, and the copies of the
# package that the installer tests stage in a temporary directory (their paths start with `..`), are dropped.
# The tests of npm/skill start the installer as a child process, so the parent process measures only part
# of it: that package's number is a lower bound.
set -euo pipefail
cd "$(dirname "$0")/.."

dir="${1:?usage: js-coverage.sh <package-dir> <out.lcov>}"
out="$PWD/${2:?usage: js-coverage.sh <package-dir> <out.lcov>}"
raw="$(mktemp)"
trap 'rm -f "$raw"' EXIT

(
  cd "$dir"
  node --test --experimental-test-coverage \
    --test-reporter=lcov --test-reporter-destination="$raw" \
    --test-reporter=spec --test-reporter-destination=stdout
)

awk -v prefix="${dir%/}/" '
  /^SF:/ {
    path = substr($0, 4)
    keep = (path !~ /^(\.\.|\/)/ && path !~ /^test\//)
    rec = "SF:" prefix path "\n"
    next
  }
  /^end_of_record/ { if (keep) printf "%s%s\n", rec, $0; rec = ""; next }
  { rec = rec $0 "\n" }
' "$raw" >"$out"
