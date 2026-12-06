---
module: context-vault
---

## Motivation

Chapter 7 requires a clean installation that finds the matching native Monty worker and reports runtime and SQLite provenance outside the checkout.

## Interface

Provide a reproducible locked source release installation for macOS arm64 and Linux arm64, using the pinned pydantic-monty-runtime 1.7.0 wheel or a supplied matching native executable. Install cv and a colocated worker. CLI worker precedence is explicit absolute --worker path, then absolute MONTY_BINARY, then matching worker beside the actual installed executable. An invalid higher-priority input fails without fallback. Keep the version probe bounded and use it for cv doctor, which reports CLI build target/version, actual linked SQLite version and verified worker path/version/hash. Missing and mismatched workers return distinguishable actionable diagnostics. Add a release/install eval invoking cv from outside the checkout with a minimal environment and exercise worker precedence and failure. The release report records installed binary, worker and distribution hashes, platform runs and limitations.

## Added

### new:installed-worker
An installed CLI MUST resolve a matching Monty worker in documented precedence order from explicit absolute paths or a colocated executable, and report linked SQLite, worker identity and actionable startup failures.

## Modified

## Removed

## Decisions
