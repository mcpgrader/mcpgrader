# Installation

Every way to get the `mcpgrader` binary. The [README](../README.md#quick-start) has the one-line version of each.

## npm

```bash
npx mcpgrader@next --help
npm i -g mcpgrader@next
```

Until the first stable release, `mcpgrader` without `@next` installs an empty placeholder. Drop `@next` once a stable version is out.

The package downloads nothing and runs no install script. It depends on a prebuilt binary package for your platform (macOS arm64 and x64, Linux arm64 and x64 with glibc, Windows x64), so `--omit=optional` breaks it. On Alpine or other musl systems, use `cargo install`.

## Install script

macOS and Linux (x86_64 and arm64):

```bash
curl -fsSL https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/install.sh | sh
```

It downloads the archive for your platform, verifies its SHA-256 checksum and
installs `mcpgrader` to `~/.local/bin` (override with `MCPGRADER_INSTALL_DIR`,
or pass `--dir`). `--version vX.Y.Z` picks a release.

## cargo

```bash
cargo install mcpgrader --locked
```

Pre-releases are skipped by `cargo install` unless you pass an explicit
version, e.g. `cargo install mcpgrader --version <version> --locked` with a version listed on [crates.io](https://crates.io/crates/mcpgrader/versions) (crates.io can lag behind Releases)
(see [releases](https://github.com/mcpgrader/mcpgrader/releases) for the latest). The `--git` form still works:

```bash
cargo install --git https://github.com/mcpgrader/mcpgrader mcpgrader --locked
```

## In CI

```yaml
- uses: mcpgrader/mcpgrader@v0
```

See [GitHub Action](github-action.md) for the inputs.

## Release download

Download the archive for your platform from the
[Releases](https://github.com/mcpgrader/mcpgrader/releases) page, check it
against the `.sha256` file next to it, and put `mcpgrader` on your `PATH`.

## Verifying checksums

Each archive (`mcpgrader-<target>.tar.gz`, or `.zip` on Windows) has a `.sha256` file next to it in the same release. Put both in one directory and run:

```bash
shasum -a 256 -c mcpgrader-aarch64-apple-darwin.tar.gz.sha256      # macOS (Apple silicon)
sha256sum -c mcpgrader-x86_64-unknown-linux-gnu.tar.gz.sha256      # Linux x64
```

The install script does this check itself and stops when it fails.

## Homebrew

```bash
brew install mcpgrader/tap/mcpgrader
```

The tap follows stable releases only, so this works from the first stable release. Each release also attaches the formula (`mcpgrader.rb`) to its [Releases](https://github.com/mcpgrader/mcpgrader/releases) page.

## Build from source

```bash
git clone https://github.com/mcpgrader/mcpgrader && cd mcpgrader
cargo install --path crates/mcpgrader --locked
```
