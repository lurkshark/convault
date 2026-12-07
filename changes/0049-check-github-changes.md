---
module: convault
---

## Motivation

Contributors and reviewers need the repository checks to run automatically
when a pull request changes and after changes land on `main`.

## Interface

GitHub Actions runs the **CI** workflow on pull requests targeting `main`
and pushes to `main`. The **Fireweed CI** job checks the incoming commit range
and runs Fireweed spec validation, integration tests, boundary checks and
doctor canaries. A failed check fails the job.

## Added

## Modified

## Removed

## Decisions

- Use one Ubuntu runner with the repository's pinned Rust toolchain,
  cargo-nextest and Monty runtime. Fetch the locked Cargo dependencies before
  running Fireweed's offline hooks.
