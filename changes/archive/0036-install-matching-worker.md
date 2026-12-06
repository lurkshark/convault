---
module: context-vault
phase: applied
run: 20261206T074850-51d9cdd4b90de9b8d91c4ac2
---

## Motivation

Chapter 7 requires a clean installation that finds the matching native Monty worker and reports runtime and SQLite provenance outside the checkout.

## Interface

Provide a reproducible locked source release installation for macOS arm64 and Linux arm64, using the pinned pydantic-monty-runtime 1.7.0 wheel or a supplied matching native executable. Install cv and a colocated worker. CLI worker precedence is explicit absolute --worker path, then absolute MONTY_BINARY, then matching worker beside the actual installed executable. An invalid higher-priority input fails without fallback. Keep the version probe bounded and use it for cv doctor, which reports CLI build target/version, actual linked SQLite version and verified worker path/version/hash. Missing and mismatched workers return distinguishable actionable diagnostics. Add a release/install eval invoking cv from outside the checkout with a minimal environment and exercise worker precedence and failure. The release report records installed binary, worker and distribution hashes, platform runs and limitations.

## Added

### CV-041
An installed CLI MUST resolve a matching Monty worker in documented precedence order from explicit absolute paths or a colocated executable, and report linked SQLite, worker identity and actionable startup failures.

## Modified

## Removed

## Decisions

- Use `cv doctor [--worker /absolute/path]` without a vault. It reports the CLI version, build target, linked SQLite version and verified worker path, version and SHA-256. Missing worker and incompatible version diagnostics use `WORKER_NOT_FOUND` and `WORKER_MISMATCH` respectively.
- The POSIX source installer takes a fresh prefix and optionally an absolute native worker path. Its default worker comes from the pinned platform wheel. Build the CLI with the workspace lockfile and place it with the verified worker under the prefix's `bin` directory.

## Notes

- The production CLI evals copy a real host binary and worker into a clean prefix and run outside the checkout with an empty environment apart from the installed path. The retained Rust version check delegates to an implementation-writable stub until the existing bounded startup probe is shared with diagnostics.
## Provenance

- evals 2026-12-06T07:50:22.09646Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=208 failing=2 passing=206
- audit 2026-12-06T07:51:08.387921Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T07:55:30.589531Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=208 failing=0 passing=208

## Audit

No findings; checked CV-041
