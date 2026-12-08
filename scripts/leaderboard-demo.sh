#!/usr/bin/env bash
# Build the demo leaderboard site offline from the hand-written snapshots in fixtures/snapshots.
# Nothing is probed and nothing touches the network: the snapshots are copied into a batch
# directory, graded again with `batch --regrade`, and turned into a site.
#
#   scripts/leaderboard-demo.sh [OUT_DIR]      # default: leaderboard-demo; writes OUT_DIR/batch and OUT_DIR/site
#   python3 -m http.server -d leaderboard-demo/site
#
# MCPGRADER=/path/to/mcpgrader uses a built binary instead of `cargo run`.
# BASE_URL, ISSUES_URL, SITE_URL, POLICY_URL and SITE_DATE (YYYY-MM-DD) are passed on to `site` when set.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-leaderboard-demo}"

if [ -n "${MCPGRADER:-}" ]; then
  run=("$MCPGRADER")
else
  cargo build -q --manifest-path "$root/Cargo.toml" -p mcpgrader
  run=("$root/target/debug/mcpgrader")
fi

# <batch name>:<snapshot file>. Batch names only use a-z, 0-9 and -.
servers=(
  good:good
  sloppy:sloppy
  malicious:malicious
  everything:everything
  memory:memory
  filesystem:filesystem
  modern-migration:modern_migration
  qual015-positive:qual015_positive
)

rm -rf "$out/batch" "$out/site"
mkdir -p "$out/batch"
for entry in "${servers[@]}"; do
  name="${entry%%:*}"
  file="${entry#*:}"
  mkdir -p "$out/batch/$name"
  cp "$root/fixtures/snapshots/$file.json" "$out/batch/$name/snapshot.json"
done

"${run[@]}" batch --regrade "$out/batch" >/dev/null

site_args=(--out "$out/site" --title "mcpgrader leaderboard (demo data from test fixtures, not real servers)")
[ -z "${BASE_URL:-}" ] || site_args+=(--base-url "$BASE_URL")
[ -z "${ISSUES_URL:-}" ] || site_args+=(--issues-url "$ISSUES_URL")
[ -z "${SITE_URL:-}" ] || site_args+=(--site-url "$SITE_URL")
[ -z "${POLICY_URL:-}" ] || site_args+=(--policy-url "$POLICY_URL")
[ -z "${SITE_DATE:-}" ] || site_args+=(--date "$SITE_DATE")
"${run[@]}" site "$out/batch" "${site_args[@]}"
