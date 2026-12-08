#!/bin/sh
# Install the latest mcpgrader release binary.
#
#   sh install.sh                      # newest release (pre-releases included)
#   sh install.sh --version v0.1.0     # a specific release
#   curl -fsSL https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/install.sh | sh
#
# Downloads go through the GitHub CLI (`gh`) when it is logged in to github.com,
# otherwise through curl.
#
# Env: MCPGRADER_INSTALL_DIR (default: ~/.local/bin)
set -eu

REPO="mcpgrader/mcpgrader"
VERSION="latest"
INSTALL_DIR="${MCPGRADER_INSTALL_DIR:-$HOME/.local/bin}"

while [ $# -gt 0 ]; do
  case "$1" in
    --version) [ $# -ge 2 ] || { echo "--version needs a value" >&2; exit 2; }; VERSION="$2"; shift 2 ;;
    --dir) [ $# -ge 2 ] || { echo "--dir needs a value" >&2; exit 2; }; INSTALL_DIR="$2"; shift 2 ;;
    -h|--help) echo "usage: install.sh [--version vX.Y.Z] [--dir DIR]"; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

err() { echo "mcpgrader install: $*" >&2; exit 1; }

os="$(uname -s)"; arch="$(uname -m)"
case "$os" in
  Darwin) os_part="apple-darwin" ;;
  Linux)  os_part="unknown-linux-gnu" ;;
  *) err "unsupported OS: $os (download a release asset manually)" ;;
esac
case "$arch" in
  arm64|aarch64) arch_part="aarch64" ;;
  x86_64|amd64)  arch_part="x86_64" ;;
  *) err "unsupported architecture: $arch" ;;
esac
target="${arch_part}-${os_part}"
asset="mcpgrader-${target}.tar.gz"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

echo "Downloading $asset ($VERSION) from $REPO ..."
if command -v gh >/dev/null 2>&1 && gh auth status --hostname github.com >/dev/null 2>&1; then
  if [ "$VERSION" = "latest" ]; then
    # Newest published CLI release (tag vX.Y.Z, not skill-vX.Y.Z), pre-releases included; skip drafts still being built.
    VERSION="$(gh release list --repo "$REPO" --limit 100 --json tagName,isDraft --jq '[.[] | select((.isDraft | not) and (.tagName | test("^v[0-9]")))][0].tagName // empty')"
    [ -n "$VERSION" ] || err "no published releases found"
  fi
  # gh draws a spinner on a terminal that shows up as repeated lines, so keep its output.
  gh release download "$VERSION" --repo "$REPO" --dir "$tmp" \
    --pattern "$asset" --pattern "$asset.sha256" >"$tmp/gh.log" 2>&1 \
    || { cat "$tmp/gh.log" >&2; err "download failed"; }
else
  command -v curl >/dev/null 2>&1 || err "need gh (logged in) or curl"
  if [ "$VERSION" = "latest" ]; then
    # /releases/latest skips pre-releases, so ask the API for the newest published one.
    # The API lists releases newest first (drafts are never shown to anonymous
    # callers); take the first CLI tag_name (vX.Y.Z, not skill-vX.Y.Z), pre-releases included.
    VERSION="$(curl -fsSL "https://api.github.com/repos/$REPO/releases?per_page=100" \
      | tr -d ' \n' | grep -o '"tag_name":"v[0-9][^"]*"' | head -n 1 | sed 's/.*:"\(.*\)"/\1/')" || true
    [ -n "$VERSION" ] || err "could not find a release of $REPO"
  fi
  base="https://github.com/$REPO/releases/download/$VERSION"
  if [ -t 2 ]; then
    # --progress-bar redraws one line on stderr.
    curl -fL --progress-bar "$base/$asset" -o "$tmp/$asset" || err "download failed"
  else
    curl -fsSL "$base/$asset" -o "$tmp/$asset" || err "download failed"
  fi
  curl -fsSL "$base/$asset.sha256" -o "$tmp/$asset.sha256" || err "checksum download failed"
fi

echo "Verifying checksum ..."
(cd "$tmp" && if command -v shasum >/dev/null 2>&1; then shasum -a 256 -c "$asset.sha256"; else sha256sum -c "$asset.sha256"; fi) >/dev/null \
  || err "checksum mismatch"

tar -xzf "$tmp/$asset" -C "$tmp"
mkdir -p "$INSTALL_DIR"
install -m 0755 "$tmp/mcpgrader-${target}/mcpgrader" "$INSTALL_DIR/mcpgrader"

echo "Installed $("$INSTALL_DIR/mcpgrader" --version) to $INSTALL_DIR/mcpgrader"
case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *) echo "Note: $INSTALL_DIR is not on your PATH. Add it, e.g.: export PATH=\"$INSTALL_DIR:\$PATH\"" ;;
esac
