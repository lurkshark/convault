---
audit_rounds: 1
module: app
phase: applied
run: 20261205T165858-03697b9c7fbd8474874f98ca
set:
    depends_on:
        - interchange
        - runtime
        - vault
---

## Motivation

An operator needs to move and recover work from an installed CLI and resume the original worker workflow.

## Interface

Add export DIRECTORY, import-plan DIRECTORY --output FILE, import-apply --plan FILE, backup FILE and restore from a backup to a fresh vault directory. Document actor/mode and explicit policy adoption. Provide a repeatable source installation that pins the host and worker and exercises the M1 Sentry suite outside the development checkout. Identify supported operating system and architecture from actual runs.

## Added

### APP-009
Independent CLI processes MUST round-trip historical content, reject stale plans and changed inputs, keep unrelated live claims and epoch on same-vault apply, reconcile formerly claimed work on new-vault apply and enforce policy adoption. Verify imported code executes only on explicit invocation. Backup, restore and migration must expose fresh identity/ownership outcomes to subsequent CLI processes.

### APP-010
A cleanly installed CLI MUST discover the pinned real Monty worker outside the development checkout and run the original M1 work loop through normal CLI entry points on each claimed supported system.

## Modified

## Removed

## Decisions

- Vault-bound portability commands take explicit `--actor LABEL --mode read|work|policy`. Use `import-plan DIRECTORY --output FILE [--adopt-policy]` and `import-apply --plan FILE` with a saved plan that carries its bundle location and adoption choice. Apply requires write authority, and adopting foreign policy requires policy mode on both review and apply.
- Run recovery as `context-vault restore BACKUP DIRECTORY`, targeting a directory that does not exist. Portability commands report one JSON envelope. Report rejected import conflicts as `IMPORT_REJECTED` with the provider's conflict codes and subjects under `error.details.conflicts`, and changed bundle bytes as `IMPORT_INPUT_CHANGED` with the path under `error.details.path`.
- The source install entry point is `sh packages/app/src/internal/operations/install.sh PREFIX` in the selected source tree. Install the locked host and matching Monty worker into `PREFIX/bin` for discovery together on `PATH`. Record verified systems in `packages/app/src/internal/operations/README.md`.

## Notes

- `fireweed verify operate-portable-vaults` accepted 17 passing and four fail-first cases on macOS arm64. The three APP-009 failures reached the CLI parser with missing `export` or `backup` commands. The APP-010 failure found the missing source installer. The APP-009 migration case passed through the existing open path.
- A temporary adapter to the existing interchange and vault public APIs exercised the portability assertions. A separate manual prefix installation using locked Cargo source with Rust 1.98.0 and the real Monty 1.7.0 wheel passed the original Sentry planner, worker and assessment scenarios on macOS arm64. The scenarios ran from a temporary directory with the install prefix as their entire `PATH` and `MONTY_BINARY` unset. The retained installer eval still requires the source install entry point.
- Implementation can add CLI parsing, dispatch and diagnostics in `packages/app/src/internal.rs` or under `packages/app/src/internal/`. The installer and operator guide go under `packages/app/src/internal/operations/`, also in the disposable zone. The app manifest and workspace lockfile already declare interchange. No stub is needed.
## Provenance

- evals 2026-12-05T17:06:17.594081Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=21 failing=4 passing=17
- audit 2026-12-05T17:07:54.401855Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-05T17:08:25.06838Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=21 failing=4 passing=17
- audit 2026-12-05T17:09:05.599432Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T17:15:34.098972Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=21 failing=0 passing=21

## Audit

No findings; checked APP-009, APP-010
