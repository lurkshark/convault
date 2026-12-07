# Publishing Convault to Homebrew

## One-time setup

1. Make `lurkshark/convault` public so Homebrew can download its release assets.
2. Add `HOMEBREW_TAP_TOKEN` to the Actions secrets in `lurkshark/convault`.
   Use a fine-grained GitHub personal access token with **Contents** set to
   **Read and write** for `lurkshark/homebrew-tap` only. An existing token
   with that scope can be used. The workflow pushes to the tap's `main`
   branch and uses GitHub's built-in token for the Convault release.

## Verify and publish

Run **Homebrew release** from the Actions tab with the release tag left blank
to build both native archives and test the bottles without publishing. The
workflow pours and tests bottles on macOS 15, macOS 26, and Linux arm64.

To publish, tag a commit on `main` that has the workflow and the matching
version in `packages/convault/Cargo.toml`. For example, for Cargo version
`0.1.0`, use `git tag v0.1.0` and `git push origin v0.1.0`.

The tag run builds from the workspace lockfile and checks the colocated worker
with `cv doctor`, a guest round trip, and the Rust suite. The workflow builds
and pours each bottle before publishing the release archives and bottles. It
then commits `Formula/convault.rb` alongside `Formula/fireweed.rb` in
`lurkshark/homebrew-tap`, with the published assets' URLs and SHA-256 checksums.

To add bottles to an existing release, run **Homebrew release** manually with
its tag, such as `v0.1.0`. This builds bottles using the original release
archives, uploads missing bottle assets, and refreshes the tap formula.

If a run fails after publishing the release, rerun the failed job. The job
reuses the published archives to update the formula and leaves a newer
Convault formula in place. If another tap update wins the push race, rerun
the failed job to pick up that commit. Publish corrections to released
binaries under a new version to keep existing Homebrew checksums valid.

Each archive includes both license notices under `convault/bin/`. The formula
installs them under `$(brew --prefix convault)/share/convault`.
