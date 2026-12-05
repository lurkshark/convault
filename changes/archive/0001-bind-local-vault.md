---
module: vault
phase: applied
run: 20261205T031142-fc4c4c62c5c83d8fe090ce2b
---

## Motivation

A planner and a worker start in separate processes. Each needs to bind to the
same explicitly selected local vault, even if another vault was used more
recently. Their records and change cursors depend on a durable vault identity.
See SYSTEM.md and the Vaults section of handoff/docs/01-product-and-model.md.

## Interface

Expose Rust library operations to initialize a vault at a caller-supplied
directory and to open an existing vault at a caller-supplied directory.
Expose the selected vault's opaque ID and change-log epoch on the returned
handle. Callers must be able to distinguish a missing vault from a successful
open without parsing a diagnostic message.

## Added

### VLT-001
Initializing a new local vault MUST assign it a host-generated vault ID and
change-log epoch. Opening that directory through an independent handle after
closing the initializer MUST return the same two values. Initializing another
vault MUST give it its own ID and epoch and preserve the first vault's identity.

### VLT-002
Opening MUST select only the supplied directory. If that directory has no
initialized vault, open MUST report a distinguishable missing-vault failure,
leave it uninitialized, and preserve the identity of any existing vault.

## Modified

## Removed

## Decisions

Vault IDs and change-log epochs are distinct Rust types with opaque string views
for use across processes. Opening an uninitialized directory returns the typed
`VaultError::MissingVault` variant.

Initializing an already initialized directory returns its existing identity.

## Notes

- `cargo test --offline -p vault --test bind_local_vault` compiled and ran three
  evals. The VLT-001 eval and the VLT-002 competing-vault eval failed at vault
  initialization. The independent VLT-002 missing-vault eval expected
  `VaultError::MissingVault` and received the temporary storage error.
- `fireweed verify bind-local-vault` passed the evals phase and reported a
  nonblocking eval-to-disposable line-ratio warning.
- `packages/vault/src/internal.rs` contains the disposable initialization and open
  stubs for both IDs. The implementation step can replace them there.
- All three retained vault evals passed with `cargo test --offline --workspace`
  and `fireweed verify bind-local-vault --quick`. A temporary probe also verified
  that opening missing vaults creates no filesystem entries and that eight
  concurrent initializers return the same stored identity.
- Full Fireweed verification passed with a temporary Cargo metadata adapter that
  supplies `"path": null` for registry dependencies. Without the adapter, the
  existing boundary hook raises `KeyError('path')` when Cargo omits that field.

## Provenance

- evals 2026-12-05T03:15:37.03914Z agent=codex fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=3 failing=3 passing=0
- audit 2026-12-05T03:15:52.637637Z agent=codex fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T03:21:16.773346Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=3 failing=0 passing=3

## Audit

No findings; checked VLT-001, VLT-002
