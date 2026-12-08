#!/usr/bin/env bash
# Compile crates/mcpgrader-report/site/input.css into site.css with the pinned standalone Tailwind CLI.
# The mcpgrader binary never runs Tailwind: it embeds the committed site.css.
#
#   scripts/build-site-css.sh           # rewrite site/site.css
#   scripts/build-site-css.sh --check   # fail when site/site.css is not what input.css compiles to
#
# The CLI (v4.3.5, tailwindlabs/tailwindcss release) is downloaded once for this platform into
# ${XDG_CACHE_HOME:-~/.cache}/mcpgrader/tailwindcss-4.3.5/ and verified against the sha256 pinned below.
# TAILWIND=/path/to/tailwindcss uses that binary instead and skips the download and the checksum.
set -euo pipefail

version="4.3.5"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
site="$root/crates/mcpgrader-report/site"

check=0
case "${1:-}" in
  "") ;;
  --check) check=1 ;;
  *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

if [ -n "${TAILWIND:-}" ]; then
  tailwind="$TAILWIND"
else
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64)  asset="tailwindcss-macos-arm64";  sum="f3f4f5d1727e2b693b8f1c9a1492b5dd87008c86ea286bee1589cb458e6235fc" ;;
    Darwin-x86_64) asset="tailwindcss-macos-x64";    sum="a63702686a3ed048b3135d84a73be49ea9d47f880c9b20e54b3ef60934ad8cdf" ;;
    Linux-aarch64) asset="tailwindcss-linux-arm64";  sum="ffcd0d21dbd7c605dc12743ff0c0b47debc963c86b399674084c1c8f2c96ecad" ;;
    Linux-x86_64)  asset="tailwindcss-linux-x64";    sum="e47695cee3f0d90623a91f3939b08bdee610eb5ad99340adff9d4145b284d6cc" ;;
    *) echo "no pinned Tailwind CLI for $(uname -s)-$(uname -m); set TAILWIND=/path/to/tailwindcss" >&2; exit 2 ;;
  esac
  cache="${XDG_CACHE_HOME:-$HOME/.cache}/mcpgrader/tailwindcss-$version"
  tailwind="$cache/$asset"
  if [ ! -x "$tailwind" ] || [ "$(sha256 "$tailwind")" != "$sum" ]; then
    mkdir -p "$cache"
    tmp="$(mktemp "$cache/download.XXXXXX")"
    trap 'rm -f "$tmp"' EXIT
    curl -fsSL -o "$tmp" "https://github.com/tailwindlabs/tailwindcss/releases/download/v$version/$asset"
    if [ "$(sha256 "$tmp")" != "$sum" ]; then
      echo "checksum mismatch for $asset (expected $sum)" >&2
      exit 1
    fi
    chmod +x "$tmp"
    mv "$tmp" "$tailwind"
    trap - EXIT
  fi
fi

if [ "$check" = 1 ]; then
  out="$(mktemp)"
  trap 'rm -f "$out"' EXIT
  (cd "$site" && "$tailwind" -i input.css -o "$out" --minify >/dev/null 2>&1)
  if ! cmp -s "$out" "$site/site.css"; then
    echo "crates/mcpgrader-report/site/site.css is out of date: run scripts/build-site-css.sh" >&2
    exit 1
  fi
else
  (cd "$site" && "$tailwind" -i input.css -o site.css --minify)
fi
