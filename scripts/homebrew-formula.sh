#!/usr/bin/env bash
# Generate a Homebrew formula from the .sha256 files of a release.
#
#   scripts/homebrew-formula.sh <tag> <dir-with-sha256-files> [output]
#
# Example:
#   gh release download v0.1.0 --pattern '*.sha256' -D shas
#   scripts/homebrew-formula.sh v0.1.0 shas mcpgrader.rb
#
# The template is packaging/homebrew/mcpgrader.rb.tmpl. Output defaults to stdout.
set -euo pipefail

if [ $# -lt 2 ] || [ $# -gt 3 ]; then
  echo "usage: $0 <tag> <dir-with-sha256-files> [output]" >&2
  exit 2
fi
tag="$1"
dir="$2"
out="${3:-}"
root="$(cd "$(dirname "$0")/.." && pwd)"
template="$root/packaging/homebrew/mcpgrader.rb.tmpl"

case "$tag" in
  v[0-9]*) ;;
  *) echo "tag must look like v0.1.0, got: $tag" >&2; exit 2 ;;
esac
version="${tag#v}"

formula="$(cat "$template")"
formula="${formula//@VERSION@/$version}"
formula="${formula//@TAG@/$tag}"

for target in aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-gnu x86_64-unknown-linux-gnu; do
  file="$dir/mcpgrader-$target.tar.gz.sha256"
  [ -f "$file" ] || { echo "missing $file" >&2; exit 1; }
  sha="$(awk '{print $1; exit}' "$file")"
  if ! printf '%s' "$sha" | grep -Eq '^[0-9a-f]{64}$'; then
    echo "$file does not hold a sha256" >&2
    exit 1
  fi
  key="$(printf '%s' "$target" | tr 'a-z-' 'A-Z_')"
  formula="${formula//@SHA_${key}@/$sha}"
done

if printf '%s' "$formula" | grep -q '@[A-Z_0-9]*@'; then
  echo "unfilled placeholder left in the formula" >&2
  exit 1
fi

if [ -n "$out" ]; then
  printf '%s\n' "$formula" >"$out"
else
  printf '%s\n' "$formula"
fi
