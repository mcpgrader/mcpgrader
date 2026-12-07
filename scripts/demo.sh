#!/usr/bin/env bash
# Build the release binary, capture two sample runs and render docs/demo.svg.
#
#   scripts/demo.sh
#
# The first run grades @modelcontextprotocol/server-everything live (needs npx and
# network). Without them it falls back to the saved snapshot in fixtures/snapshots.
# Output is trimmed to the header, bars, readiness and the first findings, and
# absolute paths and the user name are replaced. Only server timings vary.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

cargo build --release -q -p mcpgrader-cli
bin="$root/target/release/mcpgrader"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

command -v python3 >/dev/null 2>&1 || { echo "demo: python3 is required to render the SVG" >&2; exit 1; }

# Keep the first N lines and hide anything machine specific.
scrub() {
  local lines="$1" file="$2"
  local args=(-e "s|$root|.|g")
  if [ -n "${HOME:-}" ] && [ "$HOME" != "/" ]; then
    args+=(-e "s|${HOME}|~|g")
  fi
  args+=(-e "s|/Users/[^/ ]*|~|g" -e "s|/home/[^/ ]*|~|g")
  if [ -n "${USER:-}" ]; then
    args+=(-e "s|/${USER}/|/user/|g")
  fi
  head -n "$lines" "$file" | sed "${args[@]}"
}

# Pinned to the version resolved when the demo was last made, so reruns match.
everything="@modelcontextprotocol/server-everything@2.4.1"
first_cmd="mcpgrader -- npx -y $everything"
live=false
if command -v npx >/dev/null 2>&1 \
  && "$bin" --color always --timeout 90 -- npx -y "$everything" >"$work/live.raw" 2>/dev/null \
  && grep -q "Grade" "$work/live.raw"; then
  live=true
fi
if [ "$live" = false ]; then
  echo "demo: npx or the network is unavailable, using the saved snapshot" >&2
  first_cmd="mcpgrader check --snapshot fixtures/snapshots/everything.json"
  "$bin" --color always check --snapshot fixtures/snapshots/everything.json >"$work/live.raw"
fi
scrub 25 "$work/live.raw" >"$work/1.out"

"$bin" --color always check --snapshot fixtures/snapshots/malicious.json >"$work/malicious.raw" || true
scrub 25 "$work/malicious.raw" >"$work/2.out"

python3 scripts/demo-svg.py \
  --step "$first_cmd" "$work/1.out" \
  --step "mcpgrader check --snapshot fixtures/snapshots/malicious.json" "$work/2.out" \
  --output docs/demo.svg
echo "wrote docs/demo.svg ($(wc -c <docs/demo.svg | tr -d ' ') bytes)"
