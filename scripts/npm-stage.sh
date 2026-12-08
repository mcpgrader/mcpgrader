#!/usr/bin/env bash
# Build the publishable npm packages from the archives of a release.
#
#   scripts/npm-stage.sh <version> <dist-dir>
#
# <version> is the bare version, e.g. 0.2.0-alpha.8 (no leading v).
# <dist-dir> holds the release archives: mcpgrader-<target>.tar.gz and mcpgrader-<target>.zip,
# for example from `gh release download vX.Y.Z --pattern 'mcpgrader-*' -D <dist-dir>`.
# A .sha256 file next to an archive is checked when present.
# Every platform is required except those in OPTIONAL_PLATFORMS (the Windows build is best-effort):
# a missing optional archive skips that package, removes it from the optionalDependencies of
# mcpgrader, and prints a warning (also written to $GITHUB_STEP_SUMMARY when set).
#
# Writes one directory per package into npm-dist/ (replaced on every run):
#   npm-dist/<platform>/   @mcpgrader/<platform>: bin/mcpgrader[.exe], README, licences
#   npm-dist/mcpgrader/    mcpgrader: the launcher, README, licences
# stamps the version into every package.json (and into the optionalDependencies of
# mcpgrader), then checks what `npm pack --dry-run` would publish.
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <version> <dist-dir>" >&2
  exit 2
fi
version="$1"
dist="$2"
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/npm-dist"

node "$root/scripts/semver.js" valid "$version" || {
  echo "not a valid version: $version (pass it without a leading v)" >&2
  exit 2
}
[ -d "$dist" ] || { echo "no such directory: $dist" >&2; exit 2; }
dist="$(cd "$dist" && pwd)"

# <npm platform dir>:<rust target>:<archive extension>
platforms=(
  "darwin-arm64:aarch64-apple-darwin:tar.gz"
  "darwin-x64:x86_64-apple-darwin:tar.gz"
  "linux-x64:x86_64-unknown-linux-gnu:tar.gz"
  "linux-arm64:aarch64-unknown-linux-gnu:tar.gz"
  "win32-x64:x86_64-pc-windows-msvc:zip"
)

# Platforms whose archive may be missing. Space separated npm platform dirs.
OPTIONAL_PLATFORMS="win32-x64"

rm -rf "$out"
mkdir -p "$out"
skipped=""
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

verify_sha() {
  local archive="$1"
  [ -f "$archive.sha256" ] || return 0
  (cd "$(dirname "$archive")" && if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 -c "$(basename "$archive").sha256"
  else
    sha256sum -c "$(basename "$archive").sha256"
  fi) >/dev/null || { echo "checksum mismatch: $archive" >&2; exit 1; }
}

for entry in "${platforms[@]}"; do
  IFS=: read -r dir target ext <<<"$entry"
  archive="$dist/mcpgrader-$target.$ext"
  if [ ! -f "$archive" ]; then
    case " $OPTIONAL_PLATFORMS " in
      *" $dir "*)
        msg="@mcpgrader/$dir is not published: the release has no $(basename "$archive"). The mcpgrader package no longer lists it, so $dir users get the 'platform package is not installed' message."
        echo "::warning::$msg"
        if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then echo "Warning: $msg" >>"$GITHUB_STEP_SUMMARY"; fi
        skipped="$skipped $dir"
        continue
        ;;
    esac
    echo "missing release archive: $archive" >&2
    exit 1
  fi
  verify_sha "$archive"

  exe="mcpgrader"
  [ "$ext" = "zip" ] && exe="mcpgrader.exe"

  extract="$work/$dir"
  mkdir -p "$extract"
  if [ "$ext" = "zip" ]; then
    unzip -q "$archive" -d "$extract"
  else
    tar -xzf "$archive" -C "$extract"
  fi
  binary="$(find "$extract" -type f -name "$exe" | head -n 1)"
  [ -n "$binary" ] || { echo "no $exe inside $archive" >&2; exit 1; }

  pkg="$out/$dir"
  cp -R "$root/npm/$dir" "$pkg"
  mkdir -p "$pkg/bin"
  cp "$binary" "$pkg/bin/$exe"
  chmod 755 "$pkg/bin/$exe"
  cp "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$pkg/"
done

main="$out/mcpgrader"
cp -R "$root/npm/mcpgrader" "$main"
rm -rf "$main/test"
chmod 755 "$main/bin/mcpgrader.js"
cp "$root/README.md" "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$main/"

# Stamp the version everywhere. The main package pins every platform package to the same version.
node - "$out" "$version" "$skipped" <<'NODE'
const fs = require('node:fs');
const path = require('node:path');
const [out, version, skippedList] = process.argv.slice(2);
const skipped = skippedList.split(' ').filter(Boolean).map((dir) => `@mcpgrader/${dir}`);
for (const dir of fs.readdirSync(out)) {
  const file = path.join(out, dir, 'package.json');
  const pkg = JSON.parse(fs.readFileSync(file, 'utf8'));
  pkg.version = version;
  if (pkg.optionalDependencies) {
    for (const name of Object.keys(pkg.optionalDependencies)) {
      if (skipped.includes(name)) delete pkg.optionalDependencies[name];
      else pkg.optionalDependencies[name] = version;
    }
  }
  fs.writeFileSync(file, JSON.stringify(pkg, null, 2) + '\n');
}
NODE

# Check what would be published. Nothing is uploaded.
check_pack() {
  local dir="$1"; shift
  local expected="$*"
  local json
  json="$(cd "$out/$dir" && npm pack --dry-run --json 2>/dev/null)"
  # shellcheck disable=SC2016 # the single quotes hold JavaScript for node, not shell
  EXPECTED="$expected" node -e '
    const [info] = JSON.parse(require("fs").readFileSync(0, "utf8"));
    const got = info.files.map((f) => f.path).sort().join(" ");
    const want = process.env.EXPECTED.split(" ").sort().join(" ");
    console.log(`${info.name}@${info.version}  ${info.files.length} files, ${info.size} bytes packed`);
    for (const f of info.files) console.log(`  ${f.path}`);
    if (got !== want) {
      console.error(`unexpected package contents for ${info.name}\n  want: ${want}\n  got:  ${got}`);
      process.exit(1);
    }
  ' <<<"$json"
}

common="LICENSE-APACHE LICENSE-MIT README.md package.json"
for entry in "${platforms[@]}"; do
  IFS=: read -r dir _ ext <<<"$entry"
  [ -d "$out/$dir" ] || continue
  exe="mcpgrader"
  [ "$ext" = "zip" ] && exe="mcpgrader.exe"
  check_pack "$dir" "$common bin/$exe"
done
check_pack mcpgrader "$common bin/mcpgrader.js"

echo "Staged mcpgrader $version in $out"
