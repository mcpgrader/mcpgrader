# Releasing

A release is two independent streams. Each has its own version, its own tag and its own release workflow.

| Stream | Version lives in | Tag | Release workflow | Publishes |
|---|---|---|---|---|
| `cli` | `[workspace.package] version` in `Cargo.toml` | `vX.Y.Z` or `vX.Y.Z-pre` | `release.yml` | GitHub release with binaries, Homebrew formula asset, 6 npm packages, 6 crates |
| `skill` | `skills/mcpgrader/package.json` | `skill-vX.Y.Z` | `release-skill.yml` (coming with the skill) | see [Skill releases](#skill-releases) |

How a CLI release flows:

1. `scripts/bump.sh cli ...` opens a "chore: release X.Y.Z" PR.
2. You merge it. CI runs on `main`.
3. [`tag-release.yml`](../.github/workflows/tag-release.yml) sees CI pass on that commit, tags it `vX.Y.Z` and starts `release.yml` on the tag.
4. `release.yml` builds the binaries, publishes the GitHub release, then the `npm` and `crates` jobs wait for **one approval** of the `release` environment and publish.

There is no npm token and no crates.io token to create or rotate. Both registries trust the `release.yml` workflow through GitHub OIDC (trusted publishing).

## Versioning

- There is one CLI version, `[workspace.package] version` in the root `Cargo.toml`. Every crate inherits it.
- The internal dependencies in `[workspace.dependencies]` pin the same version with `=`. `scripts/bump.sh` changes both and refreshes `Cargo.lock`.
- The git tag is `v<version>` and must match the workspace version. `release.yml` fails when it does not.
- The npm packages carry the placeholder version `0.0.0-dev` in git. `scripts/npm-stage.sh` stamps the real version into every package at release time, and pins the five platform packages in `mcpgrader`'s `optionalDependencies` to that exact version. Never commit a real version into `npm/`.
- `tag-release.yml` releases a stream only when its version is **higher than the latest tag of that stream by semver order, pre-releases included** (`0.2.0-alpha.10` is above `0.2.0-alpha.9`, and `0.2.0` is above `0.2.0-rc.1`), and its tag does not exist yet. The comparator is `scripts/semver.js` (tested by `scripts/semver.test.js`). Other merges to `main` do nothing.

## What gets published

npm, all with `--provenance --access public`:

| Package | Contents |
|---|---|
| `mcpgrader` | `bin/mcpgrader.js` launcher, the README and the licences. `optionalDependencies` on the five below, pinned to the same version. No postinstall script, no download. |
| `@mcpgrader/darwin-arm64` | `bin/mcpgrader`, a README, the licences |
| `@mcpgrader/darwin-x64` | same |
| `@mcpgrader/linux-x64` | same, `"libc": ["glibc"]` |
| `@mcpgrader/linux-arm64` | same, `"libc": ["glibc"]` |
| `@mcpgrader/win32-x64` | `bin/mcpgrader.exe`, a README, the licences |

Pre-release versions (containing `-`) are published with `--tag next`, so `npm i mcpgrader` keeps the previous stable version. Stable versions use the default `latest` tag.

crates.io: `mcpgrader-core`, `mcpgrader-tokens`, `mcpgrader-checks`, `mcpgrader-probe`, `mcpgrader-report`, then `mcpgrader`, in that order (`mcpgrader-probe` has a dev-dependency on `mcpgrader-checks`, so checks goes first). `mcpgrader-fixture-server` is test-only and has `publish = false`.

### Linux: glibc only

The Linux binaries are built for `*-unknown-linux-gnu`, so the Linux npm packages set `"libc": ["glibc"]` and npm skips them on musl systems such as Alpine. There, `npx mcpgrader` prints an error with other install options. **Musl users should run `cargo install mcpgrader --locked`.** The curl installer downloads the same gnu build, so it is not a fix for musl.

Why not add `x86_64-unknown-linux-musl` to the release matrix: the build pulls in rustls with `aws-lc-sys` (C code), so a musl target needs a musl C toolchain (`cross` or `musl-tools`) and its own CI job to keep it from breaking. That is a change to the binary everyone gets, not to the packaging, and it is untested here. Add it later as its own PR if there is demand: a new matrix entry, a new `@mcpgrader/linux-x64-musl` package with `"libc": ["musl"]`, and a launcher change to pick it.

## One-time setup

Do this once, in order. Steps 1 and 2 are bootstrap, steps 3 to 5 should be done **right before** the first automated release (see [Expiry](#expiry)).

### 1. npm scope

The platform packages live in the `@mcpgrader` scope. Create the `mcpgrader` organisation on npmjs.com (or make sure your account owns the scope). The unscoped `mcpgrader` package already exists on npm (a `0.0.1` placeholder), so it needs no bootstrap, but the five platform packages do not exist yet.

### 2. First publish (bootstrap)

A trusted publisher can only be configured on a package that exists. Publish the packages once by hand from the latest published GitHub release:

```bash
npm login
scripts/first-publish-npm.sh --dry-run v0.2.0-alpha.7   # downloads, stages, runs `npm publish --dry-run` for each
scripts/first-publish-npm.sh v0.2.0-alpha.7              # asks y/N before each publish
```

The script skips any `package@version` already on npm, publishes the platform packages first and `mcpgrader` last, and uses `--tag next` for pre-releases. It publishes without provenance (that needs the CI run). Use any release tag that has all five platform archives (the Windows build is best-effort, so check the release assets).

The six crates already exist on crates.io (0.2.0-alpha.4 and later), so crates.io needs no bootstrap.

### 3. npm trusted publishers

For each of the 6 packages: npmjs.com, the package, **Settings**, **Trusted Publisher**, **GitHub Actions**. Fill in:

| Field | Value |
|---|---|
| Organization or user | `mcpgrader` |
| Repository | `mcpgrader` |
| Workflow filename | `release.yml` (exact, with the extension) |
| Environment name | `release` |
| Allowed actions | `npm stage publish` is always allowed. **Also allow `npm publish`** (direct publish). |
| Allow `npm dist-tag` | leave off |

Repeat for all six:

| Package | Org or user | Repository | Workflow | Environment |
|---|---|---|---|---|
| `mcpgrader` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `@mcpgrader/darwin-arm64` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `@mcpgrader/darwin-x64` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `@mcpgrader/linux-x64` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `@mcpgrader/linux-arm64` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `@mcpgrader/win32-x64` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |

npm does not check the configuration when you save it. A mistake only shows up when a release runs, as `ENEEDAUTH`.

Requirements the workflow already meets: npm 11.5.1 or newer (it installs 11.15.0), Node 22.14.0 or newer, `permissions: id-token: write` on the job, a GitHub-hosted runner, and a `repository.url` in each `package.json` that matches this repository (`git+https://github.com/mcpgrader/mcpgrader.git`).

### 4. crates.io trusted publishers

For each of the 6 crates: crates.io, the crate, **Settings**, **Trusted Publishing**, add a GitHub configuration. Fields:

| Crate | Owner | Repository | Workflow | Environment |
|---|---|---|---|---|
| `mcpgrader` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `mcpgrader-core` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `mcpgrader-tokens` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `mcpgrader-checks` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `mcpgrader-probe` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `mcpgrader-report` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |

The workflow file name and the environment must match the workflow exactly, or the token exchange is refused.

### 5. GitHub environment

Repository **Settings**, **Environments**, **New environment**, named `release`:

- **Required reviewers:** the maintainer. This is the single approval gate for npm and crates.io.
- **Deployment branches and tags:** "Selected branches and tags", with two **tag** rules: `v*` and `skill-v*`. Releases run on tags, so no branch is needed.
- Leave "Prevent self-review" off if the maintainer might start a release by hand with `workflow_dispatch`, otherwise they cannot approve their own run. Runs started by `tag-release.yml` come from the bot and are not affected.

The `npm` and `crates` jobs both name this environment, are ready at the same time and wait together, so one review in the run's "Review pending deployments" dialog releases both.

### Expiry

A newly created npm trusted publisher must complete its first successful publish within **2 days**, or it expires and can no longer be used or edited (it has to be deleted and created again). So do steps 3 to 5 right before the release that will first publish through `release.yml`, not days ahead. This is stated in the npm trusted publishers docs (see Sources). The crates.io docs page could not be fetched, so a similar expiry there is not verified.

## Our deviation: direct publish, one approval

npm's trusted publishers can also use **staged publishing** (`npm stage publish`): the CI run uploads the version to a staging area and a maintainer approves it on npmjs.com with 2FA before it goes live. That is the safest option but needs a second manual step per package, which means six approvals for six packages, and a second step after the GitHub release is already out.

We publish **directly** with `npm publish --provenance --access public`, gated by one approval of the protected `release` GitHub environment instead:

- Trade-off, worse: nobody types a 2FA code for each package, and a published version is live at once. An approved run that has a bad package cannot be rejected package by package.
- Trade-off, better: one click releases npm and crates.io together, and it is a click on a review that GitHub records and restricts to the maintainer and to `v*` and `skill-v*` tags. The OIDC identity is also bound to the `release` environment on both registries, so a workflow run that did not pass the approval cannot publish.
- This is why each npm trusted publisher must tick the direct `npm publish` option under **Allowed actions**. Without it, the publish fails.

## Releasing a version

1. From an up to date checkout, with a clean tree:

   ```bash
   scripts/bump.sh cli patch --dry-run   # look first
   scripts/bump.sh cli patch             # patch | minor | major | pre | an explicit version such as 0.3.0
   ```

   `patch`, `minor` and `major` follow npm, so from a pre-release they finish it when that is the next release (`0.2.0-alpha.7` patch gives `0.2.0`). `pre` counts the pre-release up (`alpha.7` to `alpha.8`). An explicit version must be higher than the current one.

   The script starts from `origin/main`, updates the workspace version, the `=` pins and `Cargo.lock`, moves the CHANGELOG "Unreleased" notes under the new version, creates `release/vX.Y.Z`, commits, pushes and opens the PR "chore: release X.Y.Z".

2. Merge the PR once the required checks pass.
3. Nothing more to do until the approval: CI runs on `main`, `tag-release.yml` tags the commit and starts `release.yml`.
4. Watch the run and approve the `release` environment once.

   ```bash
   gh run list -R mcpgrader/mcpgrader --workflow "Release" --limit 3
   gh run watch -R mcpgrader/mcpgrader
   ```

`tag-release.yml` has `contents: write` (to push the tag) and `actions: write` (to start the release workflow), and nothing else. It does not publish anything.

There is no workflow that runs `scripts/bump.sh` for you. A `workflow_dispatch` bump workflow would open its PR with the default `GITHUB_TOKEN`, and PRs created that way do not start CI, so the required checks would never run and the PR could not merge without extra token setup. Run the script locally.

## What `release.yml` does

On a push of a `v[0-9]+.[0-9]+.[0-9]+*` tag, or `workflow_dispatch` with an existing tag:

1. Checks that the tag equals the workspace version, and creates a draft GitHub release.
2. Builds the binaries for the five targets and uploads the archives and checksums.
3. Publishes the GitHub release, moves the `v0` tag forward (push only), and attaches the Homebrew formula.
4. `npm` job (environment `release`): downloads the release assets, runs `scripts/npm-stage.sh`, packs the six packages, installs the packed `mcpgrader` tarball and the matching `linux-x64` tarball in an empty project and runs `npx mcpgrader --version`, then publishes the five platform packages and finally `mcpgrader`. A `package@version` that is already on npm is skipped, so re-running the workflow is safe.
5. `crates` job (environment `release`): gets a short-lived token from `rust-lang/crates-io-auth-action` and runs `cargo publish --locked -p <crate>` for each crate in dependency order, skipping any crate version already on crates.io.

Both registry jobs run after the GitHub release is published, because the npm packages are built from its assets (a draft release cannot be downloaded by tag). If the Windows build fails (it is allowed to), `npm-stage.sh` fails on the missing archive and nothing is published to npm. The crates job does not depend on it.

## Tag by hand

If `tag-release.yml` did not run or you need to redo a tag, tag the merged commit on `main` and start the workflow yourself:

```bash
git checkout main && git pull
git tag -a vX.Y.Z -m "cli X.Y.Z"
git push origin vX.Y.Z      # a push from your account starts release.yml on its own
```

A tag pushed with the default `GITHUB_TOKEN` (as `tag-release.yml` does) does not start the push trigger, which is why that workflow also calls `gh workflow run release.yml --ref vX.Y.Z -f tag=vX.Y.Z`. To rebuild an existing tag: `gh workflow run release.yml --ref vX.Y.Z -f tag=vX.Y.Z`.

Re-do a tag that **failed before anything was published** (safe because nothing reached a registry):

```bash
git push origin :refs/tags/vX.Y.Z   # delete the remote tag
git tag -d vX.Y.Z                   # delete the local tag
gh release delete vX.Y.Z --yes      # if a release was created
```

Never do this for a version that is already on npm or crates.io. Registry versions can never be reused.

## Publishing by hand

Only needed if the workflow cannot run. Run from the root of a clean checkout of the tagged commit.

```bash
cargo login            # a crates.io API token with the publish-new and publish-update scopes
cargo publish --workspace --dry-run
cargo publish --workspace
```

`cargo publish --workspace` publishes the crates in dependency order and waits for each to appear in the index. If it stops part way, publish the rest one at a time in the order above with `cargo publish -p <crate>`. For npm use `scripts/first-publish-npm.sh <tag>`, which skips what is already published.

## Verify a release

```bash
cd "$(mktemp -d)"
npm view mcpgrader@X.Y.Z version
npm view @mcpgrader/linux-x64@X.Y.Z version
npx mcpgrader@X.Y.Z --version
cargo search mcpgrader --limit 1
```

On npmjs.com each package page shows a **Provenance** badge. The GitHub **Releases** page has the release and its assets.

## Bad version

Versions are never reused. Ship a fixed version, then mark the bad one.

npm (needs your own login and 2FA, trusted publishing cannot deprecate):

```bash
BAD=X.Y.Z
for p in mcpgrader @mcpgrader/darwin-arm64 @mcpgrader/darwin-x64 @mcpgrader/linux-x64 @mcpgrader/linux-arm64 @mcpgrader/win32-x64; do
  npm deprecate "$p@$BAD" "broken, use <fixed version>"
done
```

crates.io (yank hides the version from new resolution but keeps existing lockfiles working):

```bash
BAD=X.Y.Z
for c in mcpgrader-core mcpgrader-tokens mcpgrader-checks mcpgrader-probe mcpgrader-report mcpgrader; do
  cargo yank --version "$BAD" "$c"      # undo with: cargo yank --version "$BAD" --undo "$c"
done
```

## Skill releases

Coming with the skill PR. The plan, so that this stream and the CLI stream do not collide:

- The version lives in `skills/mcpgrader/package.json`, and the tag is `skill-vX.Y.Z`.
- `tag-release.yml` already handles it: while that file does not exist the stream is skipped, and once it exists a higher version is tagged and `release-skill.yml` is started with `gh workflow run release-skill.yml --ref skill-vX.Y.Z -f tag=skill-vX.Y.Z`.
- `release-skill.yml` is **not** part of this change. The skill PR adds it, with its own trusted publisher entries (workflow filename `release-skill.yml`, environment `release`) wherever the skill is published, and the `release` environment already allows `skill-v*` tags.
- `scripts/bump.sh skill patch|minor|major|pre|<version>` does the same as for the CLI on the skill version file. It errors clearly until the skill exists.
- The CLI workflow `release.yml` contains no skill steps.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| Nothing was tagged after the merge | CI on `main` must pass first, `tag-release.yml` must be on `main`, and the version must be higher than the latest tag of its stream. The job summary says which. |
| `tag-release.yml` fails to push the tag | A tag ruleset blocks the Actions bot. Allow it to create `v*` and `skill-v*` tags. |
| `npm` or `crates` job stays "Waiting" | It is waiting for the `release` environment approval. |
| Job fails to start: "not allowed to deploy to release" | The environment's deployment rules do not include the tag (`v*` and `skill-v*`). |
| `ENEEDAUTH`, `401` or `403` on npm publish | The trusted publisher is missing, expired (2 days without a successful publish) or does not match. Check owner, repository, workflow `release.yml`, environment `release`, and that direct `npm publish` is allowed. |
| `E404` on `npm publish` of a platform package | The package has never been published. Run the bootstrap. |
| Provenance error | The repository must be public, the runner GitHub-hosted, the job must have `id-token: write`, and `repository.url` must match. |
| crates.io token exchange refused | The crate's trusted publisher is missing or its workflow filename or environment does not match `release.yml` and `release`. |
| `npm-stage.sh` says an archive is missing | A matrix build failed (Windows is best-effort). Fix the build and re-run the workflow on the tag. |
| `npx mcpgrader` says the platform package is not installed | npm ran with `--omit=optional`, the lockfile came from another platform, or the system is Linux without glibc. Use the curl installer or `cargo install mcpgrader --locked`. |

## Sources

Checked while writing this:

- npm trusted publishing: https://docs.npmjs.com/trusted-publishers (npm 11.5.1 or newer and Node 22.14.0 or newer, `id-token: write`, provenance generated automatically, `npm publish` needing no token under OIDC in the docs' example, the "Allowed actions" setting where `npm stage publish` is always allowed and direct `npm publish` is a separate choice, "Allow npm dist-tag", the optional environment name, and the 2 day expiry of a new configuration)
- npm provenance: https://docs.npmjs.com/generating-provenance-statements (`id-token: write`, GitHub-hosted runner, `--provenance`, `repository` must match)
- crates.io trusted publishing, usage and workflow: https://blog.rust-lang.org/2025/07/11/crates-io-development-update-2025-07 (`rust-lang/crates-io-auth-action@v1`, step `id: auth`, `id-token: write`, optional `environment`, token passed to `cargo publish` as `CARGO_REGISTRY_TOKEN: ${{ steps.auth.outputs.token }}`)
- the action: https://github.com/rust-lang/crates-io-auth-action (token in the `token` output, revoked automatically when the job ends)
- crates.io configuration fields and token lifetime: https://rust-lang.github.io/rfcs/3691-trusted-publishing-cratesio.html (owner, repository, workflow file name, optional environment; only after a first manual publish; a short-lived token)

Not verified:

- https://crates.io/docs/trusted-publishing is a client-rendered page and could not be fetched, so the crates.io settings labels in step 4 come from the RFC and the blog post and may differ slightly in the UI.
- The npm docs have no checkbox label that reads exactly "npm publish". The setting is described as "Allowed actions", so tick whatever option allows publishing directly with `npm publish`.
- The npm docs do not say whether `NODE_AUTH_TOKEN` must be unset under OIDC. Their example publishes with no token, and the workflow keeps `actions/setup-node` with `registry-url`, which sets a placeholder token. If a publish fails with an auth error despite a correct trusted publisher, remove `registry-url` from the `npm` job.
- That one review approves both the `npm` and `crates` jobs is how GitHub treats jobs that wait on the same environment at the same time. It was not checked against the GitHub docs.
