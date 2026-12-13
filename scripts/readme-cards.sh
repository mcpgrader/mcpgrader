#!/usr/bin/env bash
# Draws the README hero banner (assets/readme/hero.png by default, or the path given): the lockup and
# tagline, and three report cards from the snapshots in fixtures/readme/, fanned on a rounded panel.
# With the default output it also draws the same design as the repository's social preview
# (assets/readme/social-preview.png, 1280x640). GitHub does not take it from the repository: upload
# it by hand under Settings > General > Social preview after it changes. The card date is pinned with
# MCPGRADER_CARD_DATE, so the output is the same every day and on every machine (the renderer uses only
# its embedded font). With --check nothing is written: the image is drawn again into a temporary file
# and compared with assets/readme/hero.png and assets/readme/social-preview.png (CI runs this). The comparison allows a few levels of
# difference per channel, for rounding differences between CPU architectures.
#
# Usage: scripts/readme-cards.sh [OUT.png | --check]
set -euo pipefail
cd "$(dirname "$0")/.."

committed="assets/readme/hero.png"
social="assets/readme/social-preview.png"
lockup="assets/logo/lockup-light.svg"
out="${1:-$committed}"
date="2026-12-10"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# Two builds: --example limits a build to examples, so the mcpgrader binary needs its own.
cargo build -q --locked -p mcpgrader
cargo build -q --locked -p mcpgrader-report --example readme_cards
bin="${CARGO_TARGET_DIR:-target}/debug"

for name in notes-a notes-c jq; do
  MCPGRADER_CARD_DATE="$date" "$bin/mcpgrader" check --snapshot "fixtures/readme/$name.json" \
    --card "$tmp/$name.png" --card-theme dark --no-interactive >/dev/null 2>"$tmp/$name.log" \
    || { echo "grading fixtures/readme/$name.json failed:" >&2; cat "$tmp/$name.log" >&2; exit 1; }
done

if [ "$out" = "--check" ]; then
  "$bin/examples/readme_cards" "$tmp/cards.png" "$lockup" "$tmp/notes-a.png" "$tmp/notes-c.png" "$tmp/jq.png"
  "$bin/examples/readme_cards" --compare "$committed" "$tmp/cards.png" \
    || { echo "$committed is out of date: run scripts/readme-cards.sh and commit the result" >&2; exit 1; }
  "$bin/examples/readme_cards" --social "$tmp/social.png" "$lockup" "$tmp/notes-a.png" "$tmp/notes-c.png" "$tmp/jq.png"
  "$bin/examples/readme_cards" --compare "$social" "$tmp/social.png" \
    || { echo "$social is out of date: run scripts/readme-cards.sh, commit the result and upload it as the social preview" >&2; exit 1; }
  exit 0
fi

mkdir -p "$(dirname "$out")"
"$bin/examples/readme_cards" "$out" "$lockup" "$tmp/notes-a.png" "$tmp/notes-c.png" "$tmp/jq.png"
if [ "$out" = "$committed" ]; then
  "$bin/examples/readme_cards" --social "$social" "$lockup" "$tmp/notes-a.png" "$tmp/notes-c.png" "$tmp/jq.png"
fi
