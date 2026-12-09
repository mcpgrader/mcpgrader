#!/usr/bin/env bash
# Print the calibration table as markdown: the v1.1 grades (the committed baseline in
# fixtures/calibration/grades-v1.1.json) next to the grades of the current build.
#
#   scripts/calibration-table.sh > docs/calibration.md
#
# MCPGRADER=/path/to/mcpgrader uses a built binary instead of `cargo run`.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
snapshots="$root/fixtures/calibration/snapshots"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

if [ -n "${MCPGRADER:-}" ]; then
  run=("$MCPGRADER")
else
  cargo build -q --manifest-path "$root/Cargo.toml" -p mcpgrader
  run=("$root/target/debug/mcpgrader")
fi

for snapshot in "$snapshots"/*.json; do
  name="$(basename "$snapshot" .json)"
  # Exit code 1 is only --fail-under, which is not used here.
  "${run[@]}" check --snapshot "$snapshot" --format json --no-config >"$work/$name.json"
done

python3 -I - "$work" "$root/fixtures/calibration/grades-v1.1.json" <<'PY'
import glob
import json
import os
import sys

work, baseline_path = sys.argv[1], sys.argv[2]
baseline = json.load(open(baseline_path))["servers"]


def cell(text):
    return text.replace("|", "\\|")


rows = []
for path in sorted(glob.glob(os.path.join(work, "*.json"))):
    name = os.path.basename(path)[:-5]
    report = json.load(open(path))
    rows.append((name, report))
rows.sort(key=lambda row: (-row[1]["score"], row[0]))

counts = {letter: 0 for letter in "ABCDF"}
for _, report in rows:
    counts[report["grade"]] += 1
total = len(rows)

print("# Calibration")
print()
print(
    f"Rubric {rows[0][1]['rubric']} graded against {total} real servers "
    "(`fixtures/calibration/snapshots`), next to the v1.1 grades "
    "(`fixtures/calibration/grades-v1.1.json`). "
    "Regenerate with `scripts/calibration-table.sh > docs/calibration.md`."
)
print()
print(
    "Distribution: "
    + ", ".join(f"{letter} {counts[letter]} ({round(100 * counts[letter] / total)}%)" for letter in "ABCDF")
)
print()
print("| Server | Tools | Tokens | v1.1 | current | caps | Why not A |")
print("|---|---|---|---|---|---|---|")
for name, report in rows:
    old = baseline[name]
    print(
        "| {} | {} | {:,} | {} {} | {} {} | {} | {} |".format(
            name,
            len(report["tools"]),
            report["metrics"]["toolsListTokens"]["o200k_base"],
            old["grade"],
            old["score"],
            report["grade"],
            report["score"],
            cell("; ".join(report["caps"])) or "none",
            cell("; ".join(report.get("whyNotA", []))) or "none",
        )
    )

print()
print("## Servers graded D or F")
print()
print("Every reason is a rule id, the tools or parameters it names, a count or a token figure, so it can be reproduced with `mcpgrader check --snapshot <file>`.")
for name, report in rows:
    if report["grade"] not in ("D", "F"):
        continue
    print()
    print(f"### {name}: {report['grade']} ({report['score']})")
    print()
    scores = report["scores"]
    quality = scores.get("quality", "n/a")
    print(
        f"Spec {scores['spec']}, Quality {quality}, Security {scores['security']}, "
        f"Performance {scores['performance']}"
    )
    print()
    for cap in report["caps"]:
        print(f"- {cap}")
    for why in report.get("whyNotA", []):
        print(f"- {why}")
PY
