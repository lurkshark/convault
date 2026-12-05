---
module: vault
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

### new:durable-vault-identity
Initializing a new local vault MUST assign it a host-generated vault ID and
change-log epoch. Opening that directory through an independent handle after
closing the initializer MUST return the same two values. Initializing another
vault MUST give it its own ID and epoch and preserve the first vault's identity.

### new:explicit-vault-selection
Opening MUST select only the supplied directory. If that directory has no
initialized vault, open MUST report a distinguishable missing-vault failure,
leave it uninitialized, and preserve the identity of any existing vault.

## Modified

## Removed

## Decisions
