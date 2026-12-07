# Releasing

## Versioning

- There is one version, `[workspace.package] version` in the root `Cargo.toml`. Every crate inherits it.
- The internal dependencies in `[workspace.dependencies]` pin the same version with `=`. Change both together when you bump.
- The git tag is `v<version>` and must match the workspace version. The release workflow fails when it does not.
- A release is: bump the version in `Cargo.toml`, update `Cargo.lock`, merge, push the tag.

## Published crates

`mcpgrader` (the binary), `mcpgrader-core`, `mcpgrader-tokens`, `mcpgrader-checks`, `mcpgrader-probe` and `mcpgrader-report`. `mcpgrader-fixture-server` is test-only and has `publish = false`.

Dependency order: `mcpgrader-core`, `mcpgrader-tokens`, `mcpgrader-checks`, `mcpgrader-probe`, `mcpgrader-report`, then `mcpgrader`. (`mcpgrader-probe` has a dev-dependency on `mcpgrader-checks`, so checks goes first.)

## Publishing by hand

Run from the repository root, on a clean checkout of the tagged commit.

```bash
cargo login            # paste a crates.io API token with the publish-new and publish-update scopes
cargo publish --workspace --dry-run
cargo publish --workspace
```

`cargo publish --workspace` publishes the crates in dependency order and waits for each to appear in the index before the next. If it stops part way, publish the remaining crates one at a time as below.

Without `--workspace`, publish one crate at a time in the order above:

```bash
cargo publish -p mcpgrader-core
cargo publish -p mcpgrader-tokens
cargo publish -p mcpgrader-checks
cargo publish -p mcpgrader-probe
cargo publish -p mcpgrader-report
cargo publish -p mcpgrader
```

A published version cannot be overwritten. It can only be yanked.

## Follow-up: Trusted Publishing

crates.io Trusted Publishing needs each crate to exist first, so do the first publish by hand. Then, for each crate, add this repository and the `release.yml` workflow as a trusted publisher in the crate settings on crates.io. Then add these steps to `release.yml`:

1. Give the publish job `permissions: id-token: write` (and `contents: read`).
2. Check out the repository and install the Rust toolchain.
3. Run `rust-lang/crates-io-auth-action` to exchange the OIDC token for a short-lived publish token.
4. Run `cargo publish --workspace` with `CARGO_REGISTRY_TOKEN` set to the action's `token` output.

Run the publish job after the tag-matches-version check, and keep a long-lived token out of the repository secrets.

### Notes

- In CI you can skip `cargo login` and set the `CARGO_REGISTRY_TOKEN` environment variable instead. With trusted publishing there's no stored token at all.
- When registering a trusted publisher, the workflow file name (and the environment, if you set one) must match the workflow exactly, or the token exchange is refused.
- Some `#[cfg(test)]` modules in `mcpgrader-checks` and `mcpgrader-report` read fixtures from the repository root. That means `cargo test` only works from a repository checkout, not from the published `.crate` files. Users of the crates are not affected.
