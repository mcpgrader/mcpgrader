# Releasing

A release is two independent streams. Each has its own version, its own tag and its own release workflow.

| Stream | Version lives in | Tag | Release workflow | Publishes |
|---|---|---|---|---|
| `cli` | `[workspace.package] version` in `Cargo.toml` | `vX.Y.Z` or `vX.Y.Z-pre` | `release.yml` | GitHub release with binaries, Homebrew formula asset, 6 npm packages (5 when the Windows build failed), 6 crates, the Bitbucket Pipe image on GHCR |
| `skill` | `skills/mcpgrader/package.json` | `skill-vX.Y.Z` | `release-skill.yml` | GitHub release with `mcpgrader-skill-<version>.zip`, the npm package `@mcpgrader/skill`. See [Releasing the skill](#releasing-the-skill) |

How a CLI release flows:

1. `scripts/bump.sh cli ...` opens a "chore: release X.Y.Z" PR.
2. You merge it. CI runs on `main`.
3. [`tag-release.yml`](../.github/workflows/tag-release.yml) runs when CI or the Action self-test finishes on that commit. Once the required checks (`fmt + clippy + test (ubuntu-latest)` and `test`, the same as the branch protection) have passed, it tags the commit `vX.Y.Z` and starts `release.yml` on the tag. Jobs that are not required, such as the macOS ones, do not hold the tag back. A schedule also runs it every 15 minutes (and it can be started by hand with `gh workflow run tag-release.yml`), so a run that found the checks still pending is always followed up; tagging is idempotent, so a run with nothing new to tag does nothing. A scheduled run tags the head of `main` at that time. The list lives in `REQUIRED_CHECKS` in the workflow and is checked by `scripts/required-checks.sh`: keep it in sync with the branch protection.
4. `release.yml` builds the binaries, publishes the GitHub release, then the `npm`, `crates` and `bitbucket-pipe` jobs wait for approval of the `release` environment and publish. Approve within the 2-day window of a new trusted publisher (see [Expiry](#expiry)). One approval dialog should cover both jobs if GitHub groups them, which is **not verified** (see [Our deviation](#our-deviation-direct-publish-one-approval)).

Before relying on this, do a first automated release with an alpha (for example `scripts/bump.sh cli pre`) to confirm the points marked "not verified" below.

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

The dist-tag is always passed explicitly (`scripts/npm-lib.sh`, `npm_publish_tag`), per package:

- A pre-release (containing `-`) gets `next`, so `npm i mcpgrader` keeps the previous stable version.
- A stable version gets `latest` only if it is greater than the package's current `dist-tags.latest` by `scripts/semver.js` (or the package has no `latest`). Otherwise, for example a patch to an older line, it gets `v<major>.<minor>` and `latest` does not move backwards.

The unscoped `mcpgrader` package has a `0.0.1` placeholder as `latest`, so until the first stable release the README tells people to use `mcpgrader@next`. Change the README to the plain `npx mcpgrader` and `npm i -g mcpgrader` after the first stable release.

crates.io: `mcpgrader-core`, `mcpgrader-tokens`, `mcpgrader-checks`, `mcpgrader-probe`, `mcpgrader-report`, then `mcpgrader`, in that order (`mcpgrader-probe` has a dev-dependency on `mcpgrader-checks`, so checks goes first). `mcpgrader-fixture-server` is test-only and has `publish = false`.

Container registry, from the `bitbucket-pipe` job (see [Bitbucket Pipe image](#bitbucket-pipe-image)):

| Image | Tags |
|---|---|
| `ghcr.io/mcpgrader/mcpgrader-pipe` (linux/amd64 and linux/arm64) | `<version>`, and for a stable version also `<major>.<minor>`, `<major>` and `latest`. A pre-release only gets its own `<version>` tag |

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

The script skips any `package@version` already on npm (it asks the registry with an empty user config: a found version is skipped, E404 means publish, any other error stops it), and publishes the platform packages first and `mcpgrader` last. It publishes without provenance (that needs the CI run). This script is strict: it needs all five platform archives (the Windows build is best-effort, so check the release assets) and stops if one is missing. It publishes with an explicit `--tag` (`next`, `latest` or `v<major>.<minor>`, as above).

The six crates already exist on crates.io (0.2.0-alpha.4 and later), so crates.io needs no bootstrap.

### 3. npm trusted publishers

For each of the 6 packages: npmjs.com, the package, **Settings**, **Trusted Publisher**, **GitHub Actions**. Fill in:

| Field | Value |
|---|---|
| Organization or user | `mcpgrader` |
| Repository | `mcpgrader` |
| Workflow filename | `release.yml` (exact, with the extension) |
| Environment name | `release` |
| Allowed actions | `npm stage publish` is always allowed. **Also allow `npm publish`** (direct publish). The label "Allowed actions" and these options are **not verified** against the npmjs.com UI. |
| Allow `npm dist-tag` | **tick it** (needed to move the `next` tag, see [The `next` tag](#the-next-tag)) |

Repeat for all six:

| Package | Org or user | Repository | Workflow | Environment |
|---|---|---|---|---|
| `mcpgrader` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `@mcpgrader/darwin-arm64` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `@mcpgrader/darwin-x64` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `@mcpgrader/linux-x64` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `@mcpgrader/linux-arm64` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `@mcpgrader/win32-x64` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |

Each of the 6 CLI packages (with `release.yml`) and `@mcpgrader/skill` (with `release-skill.yml`) must have **both** "Allow `npm publish`" and "Allow `npm dist-tag`" ticked. The dist-tag permission is off by default, also on existing configurations, and publish permission does not grant it.

npm does not check the configuration when you save it. A mistake only shows up when a release runs, as `ENEEDAUTH`.

Requirements the workflow already meets: npm 11.5.1 or newer (it installs 11.21.0, the first 11.x with dist-tag under OIDC), Node 22.14.0 or newer, `permissions: id-token: write` on the job, a GitHub-hosted runner, and a `repository.url` in each `package.json` that matches this repository (`git+https://github.com/mcpgrader/mcpgrader.git`). The `npm` job also uses `actions/setup-node` with `registry-url`, which writes a placeholder `NODE_AUTH_TOKEN`; that this does not get in the way of OIDC is **not verified**.

### 4. crates.io trusted publishers

For each of the 6 crates: crates.io, the crate, **Settings**, **Trusted Publishing**, add a GitHub configuration. **Done for all six crates (configured 2026-12-07)**, and the field names (owner and repository, workflow filename, environment) are confirmed by that setup. crates.io's verifier found `release.yml`. Fields:

| Crate | Owner | Repository | Workflow | Environment |
|---|---|---|---|---|
| `mcpgrader` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `mcpgrader-core` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `mcpgrader-tokens` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `mcpgrader-checks` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `mcpgrader-probe` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |
| `mcpgrader-report` | `mcpgrader` | `mcpgrader` | `release.yml` | `release` |

The workflow file name and the environment must match the workflow exactly, or the token exchange is refused.

"Require trusted publishing for all new versions" is still off, so a manual `cargo publish` keeps working. After the first successful automated release, enable "Require trusted publishing" on each crate.

### 5. GitHub environment

Repository **Settings**, **Environments**, **New environment**, named `release`:

- **Required reviewers:** the maintainer. This is the single approval gate for npm and crates.io.
- **Deployment branches and tags:** "Selected branches and tags", with two **tag** rules: `v*` and `skill-v*`. Releases run on tags, so no branch is needed.
- Leave "Prevent self-review" off if the maintainer might start a release by hand with `workflow_dispatch`, otherwise they cannot approve their own run. Runs started by `tag-release.yml` are attributed to the bot, so they should not be affected, but **this attribution is not verified** (the actor of a `workflow_dispatch` made with `GITHUB_TOKEN` was not checked).

The `npm` and `crates` jobs both name this environment and are ready at the same time. If GitHub groups them, one review in the run's "Review pending deployments" dialog covers both pending deployments. **That grouping is not verified.** If it does not group them, approve each job once, still within the 2-day window.

### Expiry

A newly created npm trusted publisher must complete its first successful publish within **2 days**, or it expires and can no longer be used or edited (it has to be deleted and created again). So do steps 3 to 5 right before the release that will first publish through `release.yml`, not days ahead, and approve the `release` environment within that window. This is stated in the npm trusted publishers docs (see Sources). The crates.io docs page could not be fetched, so a similar expiry there is not verified.

### The `next` tag

`next` means the newest version including pre-releases. Pre-releases publish with `--tag next`. After a stable release publishes, the last step of the `npm` job (`Move the next tag` in `release.yml` and `release-skill.yml`) runs `npm dist-tag add <name>@<version> next` for each package at that version, whether it was just published or already on npm. It does so only when `next` is missing or lower than the version (`npm_move_next` in `scripts/npm-lib.sh`, compared with `scripts/semver.js`), and writes one line per package to the job summary.

npm authenticates `npm dist-tag` through the same OIDC identity as `npm publish`, but only for a trusted publisher with "Allow `npm dist-tag`" ticked, and only with npm 11.21.0 or newer (11.x) or 12.2.0 or newer. A failure here is only a `::warning::could not move next for <name>` and the release still succeeds. Fix it by ticking the option, or move the tag by hand with an account that can publish:

```bash
npm dist-tag add <name>@<version> next
```

## Our deviation: direct publish, one approval

The claim that one approval releases both jobs is **not verified** (see above).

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

   The script first runs `git fetch --force origin main --tags` (also with `--dry-run`, and forced because the `v0` tag moves), so the version it bumps and the tags it checks are current, and it refuses a tag that exists locally or on `origin`. It then starts from `origin/main`, updates the workspace version, the `=` pins and `Cargo.lock`, moves the CHANGELOG "Unreleased" notes under the new version, creates `release/vX.Y.Z`, commits, asks "y/N" (skip with `--yes`), then pushes and opens the PR "chore: release X.Y.Z". If it fails after creating the branch it prints how to delete the branch and start over.

2. Merge the PR once the required checks pass.
3. Nothing more to do until the approval: CI runs on `main`, `tag-release.yml` tags the commit and starts `release.yml`.
4. Watch the run and approve the `release` environment (within the 2-day window of a new trusted publisher).

   ```bash
   gh run list -R mcpgrader/mcpgrader --workflow "Release" --limit 3
   gh run watch -R mcpgrader/mcpgrader
   ```

`tag-release.yml` has `contents: write` (to push the tag), `actions: write` (to start the release workflow) and `checks: read` (to read the required check runs), and nothing else. It does not publish anything. It only runs for a CI or Action test run on a push to `main` of this repository (not a fork), its checkout keeps no credentials, and the token is given to the one `git push`.

There is no workflow that runs `scripts/bump.sh` for you. A `workflow_dispatch` bump workflow would open its PR with the default `GITHUB_TOKEN`, and PRs created that way do not start CI, so the required checks would never run and the PR could not merge without extra token setup. Run the script locally.

## What `release.yml` does

On a push of a `v[0-9]+.[0-9]+.[0-9]+*` tag, or `workflow_dispatch` with an existing tag:

0. `create-release`, `npm` and `crates` first check that `GITHUB_REF` is `refs/tags/<tag>` (the `tag` input must equal the ref the run was started on, so the environment and OIDC identity the run is gated on are the ones that built the tag) and that the tag looks like `vX.Y.Z...`, so the moving `v0` tag is refused.
1. Checks that the tag equals the workspace version, and creates a draft GitHub release.
2. Builds the binaries for the five targets and uploads the archives and checksums.
3. Publishes the GitHub release, moves the major tag (`v0`) forward for both push and `workflow_dispatch` runs (automated releases are dispatched, so a push-only step would never move it; the ancestry check stops it moving backwards on a rebuild of an older tag), and attaches the Homebrew formula.
4. `npm` job (environment `release`): downloads the release assets, runs `scripts/npm-stage.sh`, packs the six packages, installs the packed `mcpgrader` tarball and the matching `linux-x64` tarball in an empty project and runs `npx mcpgrader --version`, then publishes those same tarballs (`npm publish <file>.tgz --provenance --access public --tag <tag>`): the staged platform packages first and `mcpgrader` last. A `package@version` that is already on npm is skipped (checked with an empty user config: found means skip, E404 means publish, anything else fails the job), so re-running the workflow is safe.
5. `crates` job (environment `release`): gets a short-lived token from `rust-lang/crates-io-auth-action` and runs `cargo publish --locked -p <crate>` for each crate in dependency order, skipping any crate version already on crates.io.

6. `homebrew` job (environment `release`, stable versions only): downloads the release's `mcpgrader.rb` and commits it to `Formula/mcpgrader.rb` in `mcpgrader/homebrew-tap`, so `brew install mcpgrader/tap/mcpgrader` gets the new version. Pre-releases never update the tap. It needs the `HOMEBREW_TAP_TOKEN` secret (see "Homebrew tap" below) and skips with a notice while that secret is missing.

The registry jobs and the tap job run after the GitHub release is published, because the npm packages are built from its assets (a draft release cannot be downloaded by tag). The Windows build is best-effort (`OPTIONAL_PLATFORMS="win32-x64"` in `scripts/npm-stage.sh`). If its archive is missing, `npm-stage.sh` skips `@mcpgrader/win32-x64`, removes it from `mcpgrader`'s `optionalDependencies`, and writes a warning to the log and the job summary, and the rest is published. The trade-off: that version ships without Windows support (Windows users get the "platform package is not installed" message), and because the version is then published, it cannot be added later. To get Windows for that version, do not approve the environment, fix the build and re-run. Any other missing archive still fails the job. `first-publish-npm.sh` stays strict. The crates job does not depend on any of this.

7. `bitbucket-pipe` job (environment `release`, `packages: write`): builds `bitbucket-pipe/` for `linux/amd64` and `linux/arm64` with `MCPGRADER_VERSION` set to the tag without the `v` (the Dockerfile downloads and checks that release's Linux archives) and pushes the image tags above to `ghcr.io/mcpgrader/mcpgrader-pipe`. It uses the job's `github.token` to log in to GHCR, so it has no stored secret.

## Bitbucket Pipe image

`bitbucket-pipe/` holds the Bitbucket Pipe (see [Bitbucket Pipe](bitbucket-pipe.md)). It is not a stream of its own: its version is the CLI version, and the image carries the matching `mcpgrader` binary.

- `scripts/bump.sh cli ...` updates the `mcpgrader-pipe:<version>` image tag in `bitbucket-pipe/pipe.yml`, `bitbucket-pipe/README.md` and `docs/bitbucket-pipe.md` in the release PR. Those examples name the new image for a short time before it exists, until the `bitbucket-pipe` job has pushed it.
- The `bitbucket-pipe` job waits for the same approval of the `release` environment as `npm`, `crates` and `homebrew`, and runs after `publish`, because the image downloads the release archives.
- Nothing is published on a pull request. The `bitbucket-pipe-image` CI job (not required) builds the Dockerfile without pushing and grades `fixtures/snapshots/good.json` with it. It builds the workspace version when that release exists and falls back to the newest stable release when the asset returns 404, as on a release PR. Any other failure to check the asset fails the job.
- Only the newest stable tag moves `<major>.<minor>`, `<major>` and `latest`. Rebuilding an older tag pushes just its own version tag, with a notice in the job log.

**One-time setup after the first push: make the package public.** The first push creates the GHCR package `mcpgrader-pipe` and it is **private** by default, and Bitbucket cannot pull a private image without credentials. On GitHub open the `mcpgrader` organisation, **Packages**, `mcpgrader-pipe`, **Package settings**, **Change visibility**, and set it to **Public**. Also check that **Manage Actions access** lists `mcpgrader/mcpgrader` with **Write**, so later pushes from the workflow work. Then check it from a machine that is not logged in to GHCR: `docker pull ghcr.io/mcpgrader/mcpgrader-pipe:<version>`.

## Homebrew tap

One-time setup:

1. Create the public repository `mcpgrader/homebrew-tap` (the `homebrew-` prefix is what lets `brew install mcpgrader/tap/mcpgrader` find it). A README is enough; the release job creates `Formula/` and handles an empty repository by starting `main`.
2. Create a fine-grained personal access token (or a GitHub App token) limited to `mcpgrader/homebrew-tap` with **Contents: read and write**. No other repositories, no other permissions.
3. Store it as the secret `HOMEBREW_TAP_TOKEN` in the `release` environment of `mcpgrader/mcpgrader` (Settings, Environments, release, Environment secrets), so only approved release runs can use it.

The tap is updated by the next stable release. To seed it earlier, copy `mcpgrader.rb` from a release into `Formula/` by hand. While the repository is new, check `brew install mcpgrader/tap/mcpgrader` and `brew test mcpgrader` once on macOS.

## Tag by hand

If `tag-release.yml` did not run or you need to redo a tag, tag the merged commit on `main` and start the workflow yourself:

```bash
git checkout main && git pull
git tag -a vX.Y.Z -m "cli X.Y.Z"
git push origin vX.Y.Z      # a push from your account starts release.yml on its own
```

If `tag-release.yml` pushed the tag and then failed before starting the release, the next run on `main` finds the tag, checks `gh run list --workflow release.yml` for a run on it, and starts the release only when there is none (otherwise it skips). The job summary prints the manual `gh workflow run` command either way.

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

## Update the leaderboard pin

The [leaderboard](https://github.com/mcpgrader/leaderboard) does not follow new releases. It installs the version pinned in its `mcpgrader.version`, so a release that changes `mcpgrader site` output (pages, meta tags, the sitemap) or grading is not on the live site until that pin is bumped. Nothing bumps it automatically.

After the release is published:

1. In the leaderboard repository, branch from the latest `main`.
2. Download the linux x86_64 tarball and check it against the release's own `.sha256`:

   ```bash
   gh release download vX.Y.Z -R mcpgrader/mcpgrader -p 'mcpgrader-x86_64-unknown-linux-gnu.tar.gz*'
   shasum -a 256 -c mcpgrader-x86_64-unknown-linux-gnu.tar.gz.sha256
   ```

3. Extract it and take the sha256 of the `mcpgrader` binary inside, not of the tarball. That is the value `scripts/install-mcpgrader.sh` compares:

   ```bash
   tar -xzf mcpgrader-x86_64-unknown-linux-gnu.tar.gz
   shasum -a 256 mcpgrader-x86_64-unknown-linux-gnu/mcpgrader
   ```

4. Set `tag=vX.Y.Z` and `binary_sha256_linux_x86_64=<that hash>` in `mcpgrader.version`, and open a PR titled "Pin mcpgrader X.Y.Z: <what changes on the site>". Its CI regrades the stored snapshots and shows the grade diff in the job summary: review it before merging.
5. After the merge, the next daily run (06:00 UTC) deploys the site with the new version. Start `daily.yml` by hand to deploy sooner. Check a page the release added on `https://mcpgrader.github.io/leaderboard/` before calling the change live.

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

## Releasing the skill

The agent skill has its own stream, so a skill release never rebuilds or republishes the CLI, and `release.yml` contains no skill steps.

| What | Where |
|---|---|
| Version, and the CLI range and report schema it supports | `skills/mcpgrader/package.json` (the single source) |
| The skill itself | `skills/mcpgrader/SKILL.md` (edit only here) |
| Release notes | the `## <version>` section of `skills/mcpgrader/CHANGELOG.md` |
| Claude Code plugin copy | `plugins/mcpgrader/` (generated by `scripts/sync-skill.sh`, never edited by hand) |
| npm installer | `npm/skill/` (`@mcpgrader/skill`, staged at release time) |
| Tag | `skill-vX.Y.Z` |

Releasing:

1. Add the notes under `## Unreleased` in `skills/mcpgrader/CHANGELOG.md`, then:

   ```bash
   scripts/bump.sh skill patch --dry-run   # look first
   scripts/bump.sh skill patch             # patch | minor | major | pre | an explicit version
   ```

   It updates the version in `skills/mcpgrader/package.json`, moves the CHANGELOG notes under the new version, and runs `scripts/sync-skill.sh`, which copies `SKILL.md` into the plugin and stamps the version into `plugins/mcpgrader/.claude-plugin/plugin.json`. It opens the PR "chore: release skill X.Y.Z".
2. Merge it. `tag-release.yml` (which already reads `skills/mcpgrader/package.json`) tags `skill-vX.Y.Z` once the required checks pass on `main` and starts `release-skill.yml` with `gh workflow run release-skill.yml --ref skill-vX.Y.Z -f tag=skill-vX.Y.Z`.
3. `release-skill.yml`:
   - checks `GITHUB_REF` is `refs/tags/<tag>` and that the tag looks like `skill-vX.Y.Z...`, that the tag equals the version in `skills/mcpgrader/package.json`, and that `scripts/sync-skill.sh --check` finds no drift;
   - builds `mcpgrader-skill-<version>.zip` with the layout the Claude app expects: one top-level folder `mcpgrader/` holding `SKILL.md`;
   - creates the GitHub release "mcpgrader skill v<version>" with the changelog section and the zip attached (not marked "Latest", so the CLI's "latest release" lookups in `install.sh` and `action.yml` are unaffected; both also ignore `skill-v*` tags);
   - the `npm` job (environment `release`, so it waits for approval) runs the installer tests, stages `@mcpgrader/skill` with `npm/skill/scripts/stage.js`, packs it, installs the tarball into an empty home and checks the installed `SKILL.md`, then publishes the same tarball with `npm publish --provenance --access public --tag <tag>` (`next` for a pre-release, see `scripts/npm-lib.sh`). A version already on npm is skipped.

CI (`ci.yml`, job `skill`) runs `node --test` in `npm/skill`, `scripts/sync-skill.sh --check` and `node scripts/check-skill-range.js`. A PR that edits `skills/mcpgrader/SKILL.md` without running `scripts/sync-skill.sh` fails, and so does a CLI version in `Cargo.toml` that is outside the CLI range in `skills/mcpgrader/package.json` (for example a `1.0.0` bump): widen the range, after checking that the skill still works with the new CLI, in `package.json` and in `SKILL.md`, then run `scripts/sync-skill.sh`.

Why `0.1.0`: the skill reads the CLI's JSON report (`schemaVersion` "2"), which may still change before the CLI is stable. The skill stays `0.x` until the report schema is settled, and each release declares the CLI range it supports.

### Bootstrap and the npm trusted publisher for `@mcpgrader/skill`

Like the CLI packages, `@mcpgrader/skill` must exist on npm before a trusted publisher can be configured. Publish the first version once from your own account, from a checkout of the skill tag:

```bash
git checkout skill-vX.Y.Z
node npm/skill/scripts/stage.js npm-dist/skill
. scripts/npm-lib.sh && npm_publish_tag @mcpgrader/skill X.Y.Z    # prints the dist-tag to use: latest, or next for a pre-release
npm login
(cd npm-dist/skill && npm publish --access public --dry-run --tag <that tag>)
(cd npm-dist/skill && npm publish --access public --tag <that tag>)
```

Then add the trusted publisher for `@mcpgrader/skill` as in [npm trusted publishers](#3-npm-trusted-publishers), but **the workflow filename is `release-skill.yml`, not `release.yml`**:

| Package | Org or user | Repository | Workflow | Environment |
|---|---|---|---|---|
| `@mcpgrader/skill` | `mcpgrader` | `mcpgrader` | `release-skill.yml` | `release` |

A configuration that names `release.yml` fails with `ENEEDAUTH` when the skill is released. The same 2-day expiry applies to a new configuration. The `release` environment already allows `skill-v*` tags.

The first merge of the skill makes `tag-release.yml` tag `skill-v0.1.0` (no `skill-v*` tag exists yet) and start `release-skill.yml`. The GitHub release and zip are created without approval. The `npm` job waits for the `release` environment and fails until the bootstrap and the trusted publisher above exist, so either bootstrap first or reject that approval and re-run the workflow after.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| Nothing was tagged after the merge | CI on `main` must pass first, `tag-release.yml` must be on `main`, and the version must be higher than the latest tag of its stream. The job summary says which. |
| `tag-release.yml` fails to push the tag | A tag ruleset blocks the Actions bot. Allow it to create `v*` and `skill-v*` tags. |
| Warning `could not move next for <name>` | The package's trusted publisher does not have "Allow `npm dist-tag`" ticked, or npm is older than 11.21.0. Tick it, then run `npm dist-tag add <name>@<version> next` by hand. The release itself is fine. |
| `ENEEDAUTH` publishing `@mcpgrader/skill` | Its trusted publisher must name `release-skill.yml`, not `release.yml`. See [Releasing the skill](#releasing-the-skill). |
| `npm` or `crates` job stays "Waiting" | It is waiting for the `release` environment approval. |
| Job fails to start: "not allowed to deploy to release" | The environment's deployment rules do not include the tag (`v*` and `skill-v*`). |
| `ENEEDAUTH`, `401` or `403` on npm publish | The trusted publisher is missing, expired (2 days without a successful publish) or does not match. Check owner, repository, workflow `release.yml`, environment `release`, and that direct `npm publish` is allowed. |
| `E404` on `npm publish` of a platform package | The package has never been published. Run the bootstrap. |
| Provenance error | The repository must be public, the runner GitHub-hosted, the job must have `id-token: write`, and `repository.url` must match. |
| crates.io token exchange refused | The crate's trusted publisher is missing or its workflow filename or environment does not match `release.yml` and `release`. |
| `npm-stage.sh` says an archive is missing | A non-Windows matrix build failed. Fix the build and re-run the workflow on the tag. A missing Windows archive is only a warning: `@mcpgrader/win32-x64` is skipped and left out of `mcpgrader`'s `optionalDependencies` (Windows users cannot use that version). |
| `npx mcpgrader` says the platform package is not installed | npm ran with `--omit=optional`, the lockfile came from another platform, or the system is Linux without glibc. Use the curl installer or `cargo install mcpgrader --locked`. |

## Sources

Checked while writing this:

- npm trusted publishing: https://docs.npmjs.com/trusted-publishers (dist-tag under OIDC needs npm 11.21.0 or newer, or 12.2.0 or newer, and the CLI authenticates automatically; npm 11.5.1 or newer and Node 22.14.0 or newer, `id-token: write`, provenance generated automatically, `npm publish` needing no token under OIDC in the docs' example, the "Allowed actions" setting where `npm stage publish` is always allowed and direct `npm publish` is a separate choice, "Allow npm dist-tag", the optional environment name, and the 2 day expiry of a new configuration)
- npm provenance: https://docs.npmjs.com/generating-provenance-statements (`id-token: write`, GitHub-hosted runner, `--provenance`, `repository` must match)
- crates.io trusted publishing, usage and workflow: https://blog.rust-lang.org/2025/07/11/crates-io-development-update-2025-07 (`rust-lang/crates-io-auth-action@v1`, step `id: auth`, `id-token: write`, optional `environment`, token passed to `cargo publish` as `CARGO_REGISTRY_TOKEN: ${{ steps.auth.outputs.token }}`)
- the action: https://github.com/rust-lang/crates-io-auth-action (token in the `token` output, revoked automatically when the job ends)
- crates.io configuration fields and token lifetime: https://rust-lang.github.io/rfcs/3691-trusted-publishing-cratesio.html (owner, repository, workflow file name, optional environment; only after a first manual publish; a short-lived token)

Not verified:

- https://crates.io/docs/trusted-publishing is a client-rendered page and could not be fetched. The crates.io field names were since confirmed by the real setup, but an expiry for a new crates.io configuration is still not verified.
- The npm docs have no checkbox label that reads exactly "npm publish". The setting is described as "Allowed actions", so tick whatever option allows publishing directly with `npm publish`.
- The npm docs do not say whether `NODE_AUTH_TOKEN` must be unset under OIDC, and **that setup-node's placeholder token is harmless under OIDC is not verified**. Their example publishes with no token, and the workflow keeps `actions/setup-node` with `registry-url`, which sets a placeholder token. If a publish fails with an auth error despite a correct trusted publisher, remove `registry-url` from the `npm` job.
- That one approval dialog covers both the `npm` and `crates` jobs is **not verified**. It was not checked against the GitHub docs.
- The npm "Allowed actions" label and that runs started by `tag-release.yml` are attributed to the bot for "Prevent self-review" are likewise not verified. The first automated alpha release is the check.
