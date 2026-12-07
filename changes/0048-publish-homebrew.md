---
module: convault
---

## Motivation

Users should be able to install and upgrade the CLI and its matching Monty
worker with Homebrew. The locked source installer already builds both for the
two arm64 platforms covered by the M4 release checks.

## Interface

Pushing a stable `vMAJOR.MINOR.PATCH` tag that matches the Cargo package
version builds and checks macOS and Linux arm64 archives. The workflow builds
and tests bottles for macOS 15, macOS 26, and Linux arm64. A manual Actions run
without a tag checks the packages without publishing. A manual run with a
released tag bottles the existing archives and uploads missing bottle assets.
The release publishes its assets before updating the `lurkshark/tap/convault`
formula with their SHA-256 checksums. Rerunning a tag can repair a failed tap
update without replacing published assets or downgrading a newer formula.

On bottled platforms, Homebrew uses its binary install path. It installs `cv`
on PATH and keeps its version-matched worker beside the resolved executable.
The package includes both license notices and
`cv doctor` resolves the bundled worker without an environment override.

## Added

## Modified

## Removed

## Decisions

- Use the repository's public GitHub Releases for archives and publish
  `Formula/convault.rb` alongside `Formula/fireweed.rb` in the public
  `lurkshark/homebrew-tap`. Keep the cross-repository write credential
  scoped to that tap.

## Notes

- All 223 release-profile Rust tests passed on macOS arm64 and Debian arm64.
  Both archives resolved their bundled worker and completed the guest round
  trip. An isolated macOS Homebrew install linked `cv`, kept `monty` in
  `libexec`, and installed both notices. Its linked CLI passed `cv doctor`
  and the guest round trip. The local SDK prevented running `brew test`.
- Mocked GitHub release calls and a local Git tap exercised draft publish,
  retry, and the newer-version check. GitHub publishing awaits a public
  Convault repository and the tap credential.
