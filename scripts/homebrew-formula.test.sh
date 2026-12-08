#!/usr/bin/env bash
# Tests for scripts/homebrew-formula.sh: the formula for a good release, and every refusal.
#
#   scripts/homebrew-formula.test.sh
set -u

here="$(cd "$(dirname "$0")" && pwd)"
real_root="$(cd "$here/.." && pwd)"
# shellcheck source=scripts/test-lib.sh
. "$here/test-lib.sh"

tmproot="$(mktemp -d)"
trap 'rm -rf "$tmproot"' EXIT

targets="aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-gnu x86_64-unknown-linux-gnu"

# shas: $D gets a good <target>.tar.gz.sha256 for every target; the hash of target N is N repeated, so a
# wrong substitution is visible.
shas() {
  D="$(mktemp -d "$tmproot/d.XXXXXX")"
  local n=1 target digit
  for target in $targets; do
    digit="$n"
    printf '%064d  mcpgrader-%s.tar.gz\n' 0 "$target" | tr 0 "$digit" >"$D/mcpgrader-$target.tar.gz.sha256"
    n=$((n + 1))
  done
}
sha_n() { printf '%064d' 0 | tr 0 "$1"; }

script="$here/homebrew-formula.sh"

t_case "a good release fills every placeholder: version, tag and the four hashes in the right places"
shas
t_run "$script" v1.2.3 "$D"
t_rc 0
t_not_contains "$T_OUT" "@" "no placeholder may remain"
t_contains "$T_OUT" "releases/download/v1.2.3/mcpgrader-aarch64-apple-darwin.tar.gz"
t_contains "$T_OUT" "releases/download/v1.2.3/mcpgrader-x86_64-unknown-linux-gnu.tar.gz"
# the sha256 line after each url must be that target's hash
mac_arm="$(grep -A1 'mcpgrader-aarch64-apple-darwin' <<<"$T_OUT" | tail -n 1)"
mac_x86="$(grep -A1 'mcpgrader-x86_64-apple-darwin' <<<"$T_OUT" | tail -n 1)"
lin_arm="$(grep -A1 'mcpgrader-aarch64-unknown-linux-gnu' <<<"$T_OUT" | tail -n 1)"
lin_x86="$(grep -A1 'mcpgrader-x86_64-unknown-linux-gnu' <<<"$T_OUT" | tail -n 1)"
t_contains "$mac_arm" "sha256 \"$(sha_n 1)\"" "aarch64 macOS hash"
t_contains "$mac_x86" "sha256 \"$(sha_n 2)\"" "x86_64 macOS hash"
t_contains "$lin_arm" "sha256 \"$(sha_n 3)\"" "aarch64 Linux hash"
t_contains "$lin_x86" "sha256 \"$(sha_n 4)\"" "x86_64 Linux hash"

t_case "a pre-release tag works and an output file is written instead of stdout"
shas
t_run "$script" v0.4.0-alpha.1 "$D" "$D/out.rb"
t_rc 0
t_eq "" "$T_OUT" "with an output file nothing goes to stdout"
t_contains "$(cat "$D/out.rb")" "releases/download/v0.4.0-alpha.1/"
t_contains "$(cat "$D/out.rb")" "class Mcpgrader < Formula"

t_case "the hash is the first field and extra lines in the .sha256 file are ignored"
shas
printf '%s  mcpgrader-x86_64-unknown-linux-gnu.tar.gz\nsecond line\n' "$(sha_n 7)" >"$D/mcpgrader-x86_64-unknown-linux-gnu.tar.gz.sha256"
t_run "$script" v1.0.0 "$D"
t_rc 0
t_contains "$T_OUT" "sha256 \"$(sha_n 7)\""

t_case "too few or too many arguments is a usage error (2)"
shas
t_run "$script";                       t_rc 2; t_contains "$T_OUT" "usage:"
t_run "$script" v1.0.0;                t_rc 2
t_run "$script" v1.0.0 "$D" out.rb x;  t_rc 2

t_case "a tag that does not start with v and a digit is refused (2)"
shas
for bad in 1.2.3 latest vx release-v1.0.0 skill-v0.2.1 ""; do
  t_run "$script" "$bad" "$D"
  t_rc 2
  t_contains "$T_OUT" "tag must look like v0.1.0, got: $bad" "tag '$bad'"
done

t_case "a missing .sha256 file names the file and exits 1"
shas
rm "$D/mcpgrader-x86_64-apple-darwin.tar.gz.sha256"
t_run "$script" v1.0.0 "$D" "$D/out.rb"
t_rc 1
t_contains "$T_OUT" "missing $D/mcpgrader-x86_64-apple-darwin.tar.gz.sha256"
t_no_file "$D/out.rb" "no formula may be written for a partial release"

t_case "a file that does not hold a sha256 is refused: too short, too long, upper case, not hex, empty"
for content in "abc123  f" "$(sha_n 1)0  f" "$(sha_n 1 | tr 1 A)  f" "$(sha_n 1 | tr 1 g)  f" ""; do
  shas
  printf '%s\n' "$content" >"$D/mcpgrader-aarch64-unknown-linux-gnu.tar.gz.sha256"
  t_run "$script" v1.0.0 "$D" "$D/out.rb"
  t_rc 1
  t_contains "$T_OUT" "mcpgrader-aarch64-unknown-linux-gnu.tar.gz.sha256 does not hold a sha256" "content '$content'"
  t_no_file "$D/out.rb"
done

t_case "a placeholder the script does not know is caught before the formula is written"
root="$(mktemp -d "$tmproot/root.XXXXXX")"
mkdir -p "$root/scripts" "$root/packaging/homebrew"
cp "$script" "$root/scripts/"
sed 's/@TAG@/@TAG@@SURPRISE@/' "$real_root/packaging/homebrew/mcpgrader.rb.tmpl" >"$root/packaging/homebrew/mcpgrader.rb.tmpl"
shas
t_run "$root/scripts/homebrew-formula.sh" v1.0.0 "$D" "$D/out.rb"
t_rc 1
t_contains "$T_OUT" "unfilled placeholder left in the formula"
t_no_file "$D/out.rb"

t_case "the real template has no placeholder besides the ones the script fills"
shas
t_run "$script" v9.9.9 "$D"
t_rc 0

t_finish
