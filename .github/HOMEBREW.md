# Publishing Convault to Homebrew

## One-time setup

1. Make `lurkshark/convault` public so Homebrew can download its release assets.
2. Add `HOMEBREW_TAP_TOKEN` to the Actions secrets in `lurkshark/convault`.
   Use a fine-grained GitHub personal access token with **Contents** set to
   **Read and write** for `lurkshark/homebrew-tap` only. An existing token
   with that scope can be used. The workflow pushes to the tap's `main`
   branch and uses GitHub's built-in token for the Convault release.

## Verify and publish

Run **Homebrew release** from the Actions tab to build and test both native
archives and install the generated formula from a local tap. A manual run
leaves the GitHub Release and public tap untouched.

To publish, tag a commit on `main` that has the workflow and the matching
version in `packages/convault/Cargo.toml`. For example, for Cargo version
`0.1.0`, use `git tag v0.1.0` and `git push origin v0.1.0`.

The tag run builds from the workspace lockfile and checks the colocated worker
with `cv doctor`, a guest round trip, and the Rust suite. After testing the
formula, it uploads both archives before publishing the GitHub Release. It
then commits `Formula/convault.rb` alongside `Formula/fireweed.rb` in
`lurkshark/homebrew-tap`, with the published archives' versioned URLs
and SHA-256 checksums.

If a run fails after publishing the release, rerun the failed job. The job
reuses the published archives to update the formula and leaves a newer
Convault formula in place. If another tap update wins the push race, rerun
the failed job to pick up that commit. Publish corrections to released
binaries under a new version to keep existing Homebrew checksums valid.

Each archive includes both license notices under `convault/bin/`. The formula
installs them under `$(brew --prefix convault)/share/convault`.
