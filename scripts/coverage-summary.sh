#!/usr/bin/env bash
# Prints a Markdown table of test coverage, for the job summary of the `coverage` job in ci.yml.
# Usage: scripts/coverage-summary.sh <cargo-llvm-cov-summary.json> [js.lcov ...]
# Make the JSON with: cargo llvm-cov report --json --summary-only --output-path <file>
# Rust numbers are summed per crate (the crate is the directory under crates/). JS numbers come from
# the LF/LH and FNF/FNH counters of each lcov file.
set -euo pipefail

json="${1:?usage: coverage-summary.sh <summary.json> [js.lcov ...]}"
shift

echo "## Test coverage"
echo
echo "### Rust"
echo
echo "| Crate | Lines | Functions | Regions |"
echo "|---|---|---|---|"
jq -r '
  def pct($c; $t): if $t == 0 then "n/a" else ($c * 1000 / $t | round) as $x | "\($x / 10 | floor).\($x % 10)%" end;
  def row($name; $files):
    "| \($name) | \(pct($files | map(.summary.lines.covered) | add; $files | map(.summary.lines.count) | add)) (\($files | map(.summary.lines.covered) | add)/\($files | map(.summary.lines.count) | add)) | \(pct($files | map(.summary.functions.covered) | add; $files | map(.summary.functions.count) | add)) | \(pct($files | map(.summary.regions.covered) | add; $files | map(.summary.regions.count) | add)) |";
  .data[0].files
  | map(. + {crate: (.filename | capture("/crates/(?<c>[^/]+)/").c)})
  | group_by(.crate)
  | (map(row("`\(.[0].crate)`"; .)) | .[]),
    row("**Workspace**"; add)
' "$json"

if [ "$#" -gt 0 ]; then
  echo
  echo "### JavaScript"
  echo
  echo "| Package | Lines | Functions |"
  echo "|---|---|---|"
  for f in "$@"; do
    name="$(basename "$f" .lcov)"
    awk -v name="${name#js-}" '
      function pct(c, t) { return t == 0 ? "n/a" : sprintf("%.1f%%", c * 100 / t) }
      /^LF:/ { lf += substr($0, 4) }
      /^LH:/ { lh += substr($0, 4) }
      /^FNF:/ { fnf += substr($0, 5) }
      /^FNH:/ { fnh += substr($0, 5) }
      END { printf "| `%s` | %s (%d/%d) | %s |\n", name, pct(lh, lf), lh, lf, pct(fnh, fnf) }
    ' "$f"
  done
  echo
  echo "The \`skill\` figure is a lower bound: the installer tests start it as a child process that the built-in reporter does not merge."
fi
