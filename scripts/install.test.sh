#!/usr/bin/env bash
# Tests for install.sh. Runs it with `sh` in a sandbox whose PATH holds only symlinks to the few tools it
# needs plus stubs for uname, curl and gh that serve a local fake release (a tiny tar.gz holding a fake
# `mcpgrader` script and its .sha256). No network, nothing outside a temp directory is touched.
#
#   scripts/install.test.sh
set -u

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/test-lib.sh
. "$here/test-lib.sh"
install_sh="$here/../install.sh"
sh_bin="$(command -v sh)"
env_bin="$(command -v env)"

root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT

targets="aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-gnu x86_64-unknown-linux-gnu"

have_jq=1
command -v jq >/dev/null 2>&1 || have_jq=0
sha_tools=""
for t in shasum sha256sum; do
  command -v "$t" >/dev/null 2>&1 && sha_tools="${sha_tools:+$sha_tools }$t"
done

# --- sandbox -----------------------------------------------------------------------------------------

# new_sandbox [sha tool]: a fresh $SB with bin/, home/, tmp/ and rel/ (the fake release server).
new_sandbox() {
  local sha="${1:-${sha_tools%% *}}" sha_tool_path t
  sha_tool_path="${sha:+$(command -v "$sha")}"
  SB="$(mktemp -d "$root/sb.XXXXXX")"
  mkdir "$SB/bin" "$SB/home" "$SB/tmp" "$SB/rel" "$SB/stage"
  for t in mktemp rm tar gzip install mkdir tr grep head sed cat cp jq; do
    ln -s "$(command -v "$t")" "$SB/bin/$t" 2>/dev/null || true
  done
  [ -z "$sha_tool_path" ] || ln -s "$sha_tool_path" "$SB/bin/$sha"
  : >"$SB/log"
  write_stubs
  EXTRA_ENV=()
}

write_stubs() {
  cat >"$SB/bin/uname" <<'STUB'
#!/bin/sh
case "$1" in
  -s) echo "$FAKE_UNAME_S" ;;
  -m) echo "$FAKE_UNAME_M" ;;
  *) echo "uname stub: unexpected $*" >&2; exit 1 ;;
esac
STUB
  cat >"$SB/bin/curl" <<'STUB'
#!/bin/sh
echo "curl $*" >>"$FAKE_LOG"
out=""; url=""
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    http*) url="$1"; shift ;;
    *) shift ;;
  esac
done
case "$url" in
  https://api.github.com/repos/mcpgrader/mcpgrader/releases*)
    src="$FAKE_RELEASE/api-releases.json"
    # Like the API: only per_page releases (default 30) come back.
    per_page=30
    case "$url" in *per_page=*) per_page="${url##*per_page=}"; per_page="${per_page%%&*}" ;; esac
    if command -v jq >/dev/null 2>&1; then
      jq ".[:$per_page]" "$src" >"$FAKE_RELEASE/api-page.json"; src="$FAKE_RELEASE/api-page.json"
    fi ;;
  https://github.com/mcpgrader/mcpgrader/releases/download/*) src="$FAKE_RELEASE/${url#https://github.com/mcpgrader/mcpgrader/releases/download/}" ;;
  *) echo "curl stub: unexpected url $url" >&2; exit 22 ;;
esac
[ -f "$src" ] || { echo "curl: (22) 404 for $url" >&2; exit 22; }
if [ -n "$out" ]; then cp "$src" "$out"; else cat "$src"; fi
STUB
  cat >"$SB/bin/gh" <<'STUB'
#!/bin/sh
echo "gh $*" >>"$FAKE_LOG"
case "$1 $2" in
  "auth status") [ "${FAKE_GH_AUTH:-1}" = 1 ]; exit $? ;;
  "release list")
    expr=""; limit=30
    while [ $# -gt 0 ]; do
      [ "$1" = "--jq" ] && expr="$2"
      [ "$1" = "--limit" ] && limit="$2"
      shift
    done
    # Like gh: only the newest --limit releases (default 30) are listed.
    jq -r ".[:$limit] | $expr" "$FAKE_RELEASE/gh-releases.json" ;;
  "release download")
    tag="$3"; dir=""; patterns=""
    shift 3
    while [ $# -gt 0 ]; do
      case "$1" in
        --dir) dir="$2"; shift 2 ;;
        --pattern) patterns="$patterns $2"; shift 2 ;;
        *) shift ;;
      esac
    done
    for p in $patterns; do
      [ -f "$FAKE_RELEASE/$tag/$p" ] || { echo "no assets match $p in release $tag" >&2; exit 1; }
      cp "$FAKE_RELEASE/$tag/$p" "$dir/$p"
    done ;;
  *) echo "gh stub: unexpected $*" >&2; exit 1 ;;
esac
STUB
  chmod +x "$SB/bin/uname" "$SB/bin/curl" "$SB/bin/gh"
}

# --- fake releases -----------------------------------------------------------------------------------

sha_of_dir() { # write <file>.sha256 next to each file passed, with whichever tool the host has
  local f
  for f in "$@"; do
    if command -v shasum >/dev/null 2>&1; then (cd "$(dirname "$f")" && shasum -a 256 "$(basename "$f")" >"$(basename "$f").sha256")
    else (cd "$(dirname "$f")" && sha256sum "$(basename "$f")" >"$(basename "$f").sha256"); fi
  done
}

# mkrelease <tag>: rel/<tag>/mcpgrader-<target>.tar.gz (+ .sha256) for every target. The fake binary
# prints which target and tag it came from, so a test can tell what was installed.
mkrelease() {
  local tag="$1" target dir
  mkdir -p "$SB/rel/$tag"
  for target in $targets; do
    dir="$SB/stage/$tag-$target/mcpgrader-$target"
    mkdir -p "$dir"
    printf '#!/bin/sh\necho "mcpgrader-fake %s %s"\n' "$target" "$tag" >"$dir/mcpgrader"
    chmod +x "$dir/mcpgrader"
    tar -czf "$SB/rel/$tag/mcpgrader-$target.tar.gz" -C "$SB/stage/$tag-$target" "mcpgrader-$target"
    sha_of_dir "$SB/rel/$tag/mcpgrader-$target.tar.gz"
  done
}

# releases_json <tag[:draft]>...: the two listings, newest first. gh gets tagName/isDraft, the REST API gets tag_name.
releases_json() {
  local item tag draft gh_sep="" api_sep=""
  { echo "["; } >"$SB/rel/gh-releases.json"
  { echo "["; } >"$SB/rel/api-releases.json"
  for item in "$@"; do
    tag="${item%%:*}"; draft=false
    [ "$item" = "$tag:draft" ] && draft=true
    printf '%s{"tagName": "%s", "isDraft": %s}\n' "$gh_sep" "$tag" "$draft" >>"$SB/rel/gh-releases.json"
    gh_sep=","
    # Drafts are never listed to anonymous callers.
    [ "$draft" = false ] || continue
    printf '%s  {\n    "url": "https://api.github.com/x",\n    "tag_name": "%s",\n    "name": "release %s",\n    "draft": false\n  }\n' "$api_sep" "$tag" "$tag" >>"$SB/rel/api-releases.json"
    api_sep=","
  done
  echo "]" >>"$SB/rel/gh-releases.json"
  echo "]" >>"$SB/rel/api-releases.json"
}

# --- running -----------------------------------------------------------------------------------------

# run_install <args...>: install.sh under `sh` with the sandbox PATH and a clean environment.
# Control with UNAME_S, UNAME_M, GH_AUTH (1/0), SANDBOX_PATH_EXTRA and EXTRA_ENV (array of VAR=value).
run_install() {
  t_run "$env_bin" -i \
    "PATH=$SB/bin${SANDBOX_PATH_EXTRA:+:$SANDBOX_PATH_EXTRA}" "HOME=$SB/home" "TMPDIR=$SB/tmp" \
    "FAKE_UNAME_S=${UNAME_S:-Linux}" "FAKE_UNAME_M=${UNAME_M:-x86_64}" "FAKE_GH_AUTH=${GH_AUTH:-1}" \
    "FAKE_LOG=$SB/log" "FAKE_RELEASE=$SB/rel" \
    ${EXTRA_ENV[@]+"${EXTRA_ENV[@]}"} \
    "$sh_bin" "$install_sh" "$@"
}

used_curl() { grep -q '^curl ' "$SB/log"; }
used_gh_download() { grep -q '^gh release download' "$SB/log"; }
tmp_left() { find "$SB/tmp" -mindepth 1 | head -n 1; }

default_bin="home/.local/bin/mcpgrader"

# --- OS and architecture mapping ---------------------------------------------------------------------

check_mapping() { # os arch expected-target
  t_case "$1 $2 installs the $3 asset"
  new_sandbox; mkrelease v1.0.0; releases_json v1.0.0
  UNAME_S="$1" UNAME_M="$2" GH_AUTH=0 run_install --version v1.0.0
  t_rc 0
  t_contains "$T_OUT" "Downloading mcpgrader-$3.tar.gz (v1.0.0)"
  t_eq "mcpgrader-fake $3 v1.0.0" "$("$SB/$default_bin" 2>&1)" "the installed binary came from the wrong asset"
}
check_mapping Darwin arm64 aarch64-apple-darwin
check_mapping Darwin x86_64 x86_64-apple-darwin
check_mapping Linux x86_64 x86_64-unknown-linux-gnu
check_mapping Linux aarch64 aarch64-unknown-linux-gnu
check_mapping Linux arm64 aarch64-unknown-linux-gnu
check_mapping Linux amd64 x86_64-unknown-linux-gnu

check_unsupported() { # os arch message
  t_case "$1 $2 is refused: $3"
  new_sandbox; mkrelease v1.0.0
  UNAME_S="$1" UNAME_M="$2" run_install --version v1.0.0
  t_rc 1
  t_contains "$T_OUT" "$3"
  t_no_file "$SB/$default_bin" "nothing may be installed for an unsupported platform"
  t_eq "" "$(grep -v '^$' "$SB/log")" "an unsupported platform must fail before any download"
}
check_unsupported FreeBSD x86_64 "unsupported OS: FreeBSD"
check_unsupported "MINGW64_NT-10.0" x86_64 "unsupported OS: MINGW64_NT-10.0"
check_unsupported Linux riscv64 "unsupported architecture: riscv64"
check_unsupported Darwin i386 "unsupported architecture: i386"

# --- version, directory, environment -----------------------------------------------------------------

t_case "--version fetches that tag and never asks for the release list (curl)"
new_sandbox; mkrelease v1.0.0; mkrelease v2.0.0; releases_json v2.0.0 v1.0.0
GH_AUTH=0 run_install --version v1.0.0
t_rc 0
t_contains "$T_OUT" "Installed mcpgrader-fake x86_64-unknown-linux-gnu v1.0.0 to $SB/$default_bin"
t_contains "$(cat "$SB/log")" "releases/download/v1.0.0/mcpgrader-x86_64-unknown-linux-gnu.tar.gz"
t_not_contains "$(cat "$SB/log")" "api.github.com" "--version must not list releases"

t_case "--version fetches that tag and never lists releases (gh)"
new_sandbox; mkrelease v1.0.0; mkrelease v2.0.0; releases_json v2.0.0 v1.0.0
run_install --version v1.0.0
t_rc 0
t_contains "$T_OUT" "mcpgrader-fake x86_64-unknown-linux-gnu v1.0.0"
t_not_contains "$(cat "$SB/log")" "gh release list"
t_contains "$(cat "$SB/log")" "gh release download v1.0.0 --repo mcpgrader/mcpgrader"

t_case "--dir installs there, creating missing parent directories, and wins over MCPGRADER_INSTALL_DIR"
new_sandbox; mkrelease v1.0.0
EXTRA_ENV=("MCPGRADER_INSTALL_DIR=$SB/from-env")
GH_AUTH=0 run_install --version v1.0.0 --dir "$SB/a/b/c"
t_rc 0
t_file_exists "$SB/a/b/c/mcpgrader" "--dir target"
t_no_file "$SB/from-env/mcpgrader" "--dir must beat the environment variable"
t_no_file "$SB/$default_bin" "the default dir must stay untouched"
[ -x "$SB/a/b/c/mcpgrader" ] || t_fail "installed file is not executable"

t_case "MCPGRADER_INSTALL_DIR is used when --dir is absent"
new_sandbox; mkrelease v1.0.0
EXTRA_ENV=("MCPGRADER_INSTALL_DIR=$SB/from-env")
GH_AUTH=0 run_install --version v1.0.0
t_rc 0
t_file_exists "$SB/from-env/mcpgrader"
t_no_file "$SB/$default_bin"

t_case "the default directory is \$HOME/.local/bin and a PATH note is printed when it is not on PATH"
new_sandbox; mkrelease v1.0.0
GH_AUTH=0 run_install --version v1.0.0
t_rc 0
t_file_exists "$SB/$default_bin"
t_contains "$T_OUT" "Note: $SB/home/.local/bin is not on your PATH"

t_case "no PATH note when the directory is already on PATH"
new_sandbox; mkrelease v1.0.0
SANDBOX_PATH_EXTRA="$SB/home/.local/bin" GH_AUTH=0 run_install --version v1.0.0
t_rc 0
t_not_contains "$T_OUT" "is not on your PATH"
SANDBOX_PATH_EXTRA=""

t_case "a successful install leaves nothing behind in TMPDIR"
new_sandbox; mkrelease v1.0.0
GH_AUTH=0 run_install --version v1.0.0
t_rc 0
t_eq "" "$(tmp_left)" "temp files left behind"

t_case "re-running replaces an existing binary"
new_sandbox; mkrelease v1.0.0; mkrelease v1.1.0
GH_AUTH=0 run_install --version v1.0.0
GH_AUTH=0 run_install --version v1.1.0
t_rc 0
t_eq "mcpgrader-fake x86_64-unknown-linux-gnu v1.1.0" "$("$SB/$default_bin")" "second install did not replace the first"

# --- checksums ---------------------------------------------------------------------------------------

check_checksum_mismatch() { # label gh-auth
  t_case "checksum mismatch installs nothing ($1)"
  new_sandbox; mkrelease v1.0.0
  printf '%064d  mcpgrader-x86_64-unknown-linux-gnu.tar.gz\n' 0 >"$SB/rel/v1.0.0/mcpgrader-x86_64-unknown-linux-gnu.tar.gz.sha256"
  GH_AUTH="$2" run_install --version v1.0.0 --dir "$SB/out"
  t_rc 1
  t_contains "$T_OUT" "mcpgrader install: checksum mismatch"
  t_no_file "$SB/out" "the install dir must not even be created after a mismatch"
  t_eq "" "$(tmp_left)" "temp files left behind after a mismatch"
}
check_checksum_mismatch "curl" 0
check_checksum_mismatch "gh" 1

t_case "a tampered archive with the original checksum is refused"
new_sandbox; mkrelease v1.0.0
printf 'not the archive that was hashed' >>"$SB/rel/v1.0.0/mcpgrader-x86_64-unknown-linux-gnu.tar.gz"
GH_AUTH=0 run_install --version v1.0.0 --dir "$SB/out"
t_rc 1
t_contains "$T_OUT" "checksum mismatch"
t_no_file "$SB/out"

t_case "a missing .sha256 file fails the download (curl)"
new_sandbox; mkrelease v1.0.0
rm "$SB/rel/v1.0.0/mcpgrader-x86_64-unknown-linux-gnu.tar.gz.sha256"
GH_AUTH=0 run_install --version v1.0.0 --dir "$SB/out"
t_rc 1
t_contains "$T_OUT" "checksum download failed"
t_no_file "$SB/out"

for sha in $sha_tools; do
  t_case "checksum verification works with only $sha on PATH"
  new_sandbox "$sha"; mkrelease v1.0.0
  GH_AUTH=0 run_install --version v1.0.0
  t_rc 0
  t_file_exists "$SB/$default_bin"
done

# --- latest ------------------------------------------------------------------------------------------

if [ "$have_jq" = 1 ]; then
  t_case "latest (gh) skips skill-v tags and drafts, and takes a pre-release"
  new_sandbox; mkrelease v0.4.0; mkrelease v0.3.3-alpha.1; mkrelease v0.3.2
  releases_json skill-v0.2.2 v0.4.0:draft v0.3.3-alpha.1 v0.3.2
  run_install
  t_rc 0
  t_contains "$T_OUT" "Installed mcpgrader-fake x86_64-unknown-linux-gnu v0.3.3-alpha.1"
  t_eq "mcpgrader-fake x86_64-unknown-linux-gnu v0.3.3-alpha.1" "$("$SB/$default_bin")"

  t_case "latest (gh) finds the CLI release behind 30 newer skill releases"
  new_sandbox; mkrelease v0.3.2
  many=""; i=1; while [ $i -le 30 ]; do many="$many skill-v0.9.$i"; i=$((i + 1)); done
  # shellcheck disable=SC2086 # word splitting is the point: one argument per tag
  releases_json $many v0.3.2
  run_install
  t_rc 0
  t_contains "$T_OUT" "Installed mcpgrader-fake x86_64-unknown-linux-gnu v0.3.2"

  t_case "latest (curl) finds the CLI release behind 30 newer skill releases"
  new_sandbox; mkrelease v0.3.2
  # shellcheck disable=SC2086
  releases_json $many v0.3.2
  GH_AUTH=0 run_install
  t_rc 0
  t_contains "$T_OUT" "Installed mcpgrader-fake x86_64-unknown-linux-gnu v0.3.2"

  t_case "latest (gh) with only skill releases and drafts is an error"
  new_sandbox; releases_json skill-v0.2.2 v0.4.0:draft
  run_install --dir "$SB/out"
  t_rc 1
  t_contains "$T_OUT" "no published releases found"
  t_no_file "$SB/out"

  t_case "latest (gh) with no releases at all is an error"
  new_sandbox; releases_json
  run_install --dir "$SB/out"
  t_rc 1
  t_contains "$T_OUT" "no published releases found"

  t_case "latest (gh) does not match a tag that merely contains v (for example a prefixed tag)"
  new_sandbox; mkrelease v0.3.2; releases_json "nightly-v9.9.9" v0.3.2
  run_install
  t_rc 0
  t_contains "$T_OUT" "Installed mcpgrader-fake x86_64-unknown-linux-gnu v0.3.2"
else
  echo "SKIP: jq is not installed, the gh 'latest' cases need it to evaluate the --jq filter" >&2
fi

t_case "latest (curl) skips skill-v tags and takes the first CLI release, a pre-release included"
new_sandbox; mkrelease v0.4.0-rc.1; mkrelease v0.3.2
releases_json skill-v0.2.2 v0.4.0-rc.1 v0.3.2
GH_AUTH=0 run_install
t_rc 0
t_contains "$T_OUT" "Installed mcpgrader-fake x86_64-unknown-linux-gnu v0.4.0-rc.1"
t_eq "mcpgrader-fake x86_64-unknown-linux-gnu v0.4.0-rc.1" "$("$SB/$default_bin")"

t_case "latest (curl) with only skill releases is an error"
new_sandbox; releases_json skill-v0.2.2 skill-v0.2.1
GH_AUTH=0 run_install --dir "$SB/out"
t_rc 1
t_contains "$T_OUT" "could not find a release of mcpgrader/mcpgrader"
t_no_file "$SB/out"

t_case "latest (curl) when the API call fails is an error, not a half install"
new_sandbox
rm -f "$SB/rel/api-releases.json"
GH_AUTH=0 run_install --dir "$SB/out"
t_rc 1
t_contains "$T_OUT" "could not find a release"
t_no_file "$SB/out"

# --- gh path versus curl path -----------------------------------------------------------------------

t_case "a logged-in gh does every download and curl is never used"
new_sandbox; mkrelease v1.0.0
GH_AUTH=1 run_install --version v1.0.0
t_rc 0
used_gh_download || t_fail "gh release download was not called"
used_curl && t_fail "curl was used although gh is logged in"

t_case "gh that is not logged in falls back to curl and never downloads with gh"
new_sandbox; mkrelease v1.0.0
GH_AUTH=0 run_install --version v1.0.0
t_rc 0
used_curl || t_fail "curl was not used"
used_gh_download && t_fail "gh release download was used although gh is not logged in"

t_case "gh absent entirely falls back to curl"
new_sandbox; mkrelease v1.0.0
rm "$SB/bin/gh"
run_install --version v1.0.0
t_rc 0
used_curl || t_fail "curl was not used"

t_case "neither gh nor curl is an error"
new_sandbox; mkrelease v1.0.0
rm "$SB/bin/gh" "$SB/bin/curl"
run_install --version v1.0.0 --dir "$SB/out"
t_rc 1
t_contains "$T_OUT" "need gh (logged in) or curl"
t_no_file "$SB/out"

t_case "a gh download failure shows gh's own output and installs nothing"
new_sandbox; mkrelease v1.0.0
run_install --version v9.9.9 --dir "$SB/out"
t_rc 1
t_contains "$T_OUT" "no assets match"
t_contains "$T_OUT" "mcpgrader install: download failed"
t_no_file "$SB/out"
t_eq "" "$(tmp_left)" "temp files left behind after a failed download"

t_case "a curl download failure (unknown tag) installs nothing"
new_sandbox; mkrelease v1.0.0
GH_AUTH=0 run_install --version v9.9.9 --dir "$SB/out"
t_rc 1
t_contains "$T_OUT" "mcpgrader install: download failed"
t_no_file "$SB/out"

# --- flags -------------------------------------------------------------------------------------------

t_case "an unknown option exits 2 and downloads nothing"
new_sandbox
run_install --frobnicate
t_rc 2
t_contains "$T_OUT" "unknown option: --frobnicate"
t_eq "" "$(grep -v '^$' "$SB/log")" "a bad flag must not reach the network"

t_case "a stray positional argument exits 2"
new_sandbox
run_install v1.0.0
t_rc 2
t_contains "$T_OUT" "unknown option: v1.0.0"

t_case "--version without a value exits 2"
new_sandbox
run_install --version
t_rc 2
t_contains "$T_OUT" "--version needs a value"

t_case "--dir without a value exits 2"
new_sandbox
run_install --dir
t_rc 2
t_contains "$T_OUT" "--dir needs a value"

for flag in -h --help; do
  t_case "$flag prints usage and exits 0 without touching anything"
  new_sandbox
  run_install "$flag"
  t_rc 0
  t_contains "$T_OUT" "usage: install.sh [--version vX.Y.Z] [--dir DIR]"
  t_eq "" "$(grep -v '^$' "$SB/log")"
done

t_finish
