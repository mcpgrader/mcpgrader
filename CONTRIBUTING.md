# Contributing to mcpgrader

Thanks for helping. mcpgrader is a Rust CLI that tests, lints and grades MCP servers A to F, offline. This page covers the practical steps. [AGENTS.md](AGENTS.md) is the reference for the workspace layout and the rules the code follows, and applies to human contributors as much as to agents. Read its "Rules that matter" section before you change a check or the probe code.

## Dev setup

You need a Rust toolchain at the version in `rust-version` in [Cargo.toml](Cargo.toml) or newer. Node is only needed for the npm launcher and scripts (`node --test`), and `npx` plus network for the tests marked `--ignored`.

```bash
git clone https://github.com/mcpgrader/mcpgrader && cd mcpgrader
cargo build
cargo run -q -p mcpgrader -- check --snapshot fixtures/snapshots/sloppy.json
```

## Gates

CI enforces these on every pull request. Run them before you push:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`cargo test --workspace -- --ignored` runs extra tests that need `npx` and network. They are not part of the required gates.

[docs/testing.md](docs/testing.md) says how to run every suite (Rust, `--ignored`, Node, smoke scripts, the Action test, coverage), what each feature's tests are, and which gaps are open.

Snapshot tests use [`insta`](https://insta.rs). When a `.snap` file changes, review the diff of every changed file, then accept it with `cargo insta review` or `INSTA_UPDATE=always`. Do not accept a snapshot diff you have not read.

## Adding or changing a rule

1. Say what the rule catches, or what it gets wrong, with a snapshot or a real server. Checks are pure functions of a `Snapshot`: no network, no filesystem, no clock (see AGENTS.md).
2. Add the rule in the matching module under `crates/mcpgrader-checks/src/` and register it in the `RULES` list in `crates/mcpgrader-checks/src/lib.rs`.
3. Bump the version constant for what you changed:

   | Change | Constant | File |
   |---|---|---|
   | Quality weight, threshold or scoring | `RUBRIC_VERSION` | `crates/mcpgrader-checks/src/rubric.rs` |
   | Security rule or pattern | `SECURITY_RULES_VERSION` | `crates/mcpgrader-checks/src/security_rules.rs` |
   | Performance rule or band | `PERF_RULES_VERSION` | `crates/mcpgrader-checks/src/performance.rs` |
   | MIG rule | `MIGRATION_RULES_VERSION` | `crates/mcpgrader-checks/src/migration.rs` |

4. Add a test, and when you tighten a rule add a regression case to `fixtures/snapshots/false_positives.json`. Popular real servers must not be misgraded. Security heuristics say "suspicious", never "malicious".
5. Document it: the rule list in [docs/checks.md](docs/checks.md) (the table is generated: run `UPDATE_CHECKS_DOCS=1 cargo test -p mcpgrader-checks --test checks_docs`, and write any notes by hand), [docs/design.md](docs/design.md) and, for weights, bands and caps, [docs/rubric.md](docs/rubric.md). A change that moves grades needs the calibration check described under "Proposing a change" in docs/rubric.md, including a regenerated [docs/calibration.md](docs/calibration.md).
6. Add a line to `## Unreleased` in [CHANGELOG.md](CHANGELOG.md).

## Reporting a false positive

If a finding or grade looks wrong for a server, open an issue with the "False positive" form (`.github/ISSUE_TEMPLATE/false-positive.yml`). Give the rule id, the server, the mcpgrader version and why the finding is wrong. Do not paste tokens or other secrets. A false positive that is confirmed becomes a regression case in `fixtures/snapshots/false_positives.json`.

For a vulnerability in mcpgrader itself, do not open an issue. Follow [SECURITY.md](SECURITY.md).

## Pull requests

- Branch from `main`. Never commit directly to `main`.
- One focused change per pull request. Pull requests are squash-merged after review and green CI.
- The title and commit messages describe the change itself. Roadmap milestones are called "phases".
- Update [CHANGELOG.md](CHANGELOG.md) and the docs the change touches.
- Do not commit a real version into `npm/` or bump versions by hand. Releases go through `scripts/bump.sh`, described in [docs/releasing.md](docs/releasing.md).

## Licence

mcpgrader is dual licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
