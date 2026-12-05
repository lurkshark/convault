---
depends_on: []
id_prefix: CV
interface:
    - src/lib.rs
    - src/bin/cv.rs
name: context-vault
---

# context-vault

## Specs

### CV-001
With a matching worker, a checked program MUST be able to import ctx, use its supplied module stub, and pass the caller's bound args body to fixture_add_observation. A subsequent fixture_read_record in the same invocation returns the same plain nested record including body, integer revision, tags and source provenance. The host returns the guest's final plain value. The cv probe exits successfully on the supplied roundtrip.py fixture and reports its result.

### CV-002
The host MUST require an existing absolute worker executable whose successful version response matches monty-runtime 1.7.0. Missing, relative and incompatible worker paths fail before guest execution. An oversized version reply MUST fail with a bounded diagnostic, before starting a session.

### CV-003
A mistyped fixture_add_observation(17) MUST produce a typing failure before any fixture callback runs when checking is enabled. With checking disabled the same call MUST reach host validation and fail with a type error before creating a record. A request for an unknown callback and an attempt to read a host file MUST both fail without performing the requested operation.

### CV-004
The host MUST produce a bounded failure for excessive source, bound input bytes, result size or nesting, printed output, fixture call count and guest computation. A program within the limits can still complete and return its ordinary result.

### CV-005
Invocations MUST start with fresh globals. Interrupting an executing worker MUST return an interruption outcome with its observed exit confirmation. After confirmed cleanup the next session can complete a typed callback without access to the interrupted session's globals. Caller interruption and the active checkout deadline MUST remain effective through host value conversion, including when the deadline has already elapsed before the first turn.

### CV-006
A Rust caller MUST be able to supply the two fixture operations for one invocation. A checked program receives their plain nested results. Invalid arguments and unregistered operations MUST fail before calling either supplied operation. The probe and default runners continue to use a fresh in-memory fixture.

### CV-007
Independent processes initializing and reopening a local vault MUST observe the same durable identity, epoch and supported schema version. Another vault receives distinct identities. Initialization and supported schema upgrades are atomic, preserve existing data on reopen and refuse an unknown or newer schema. Every real store connection MUST use and verify WAL, FULL synchronization, enabled foreign keys and a positive bounded busy timeout on linked SQLite containing the documented WAL-reset fix. A lock that outlasts the bound yields a distinguishable busy failure.

## Decisions

- roundtrip-monty-callback: Worker validation failures return `FixtureError::Worker` with the requested path. Guest execution failures return `FixtureError::Execution`.

- bound-monty-dispatch: `run_fixture` uses finite defaults, and `run_fixture_with_limits` accepts explicit host budgets. Source and bound argument limits count UTF-8 bytes, result size counts compact JSON bytes, and depth starts at zero at the result root.

- bound-monty-dispatch: Output counts all UTF-8 print bytes across the invocation, including line endings. The fixture call limit counts callback attempts and excludes module and stub imports.

- bound-monty-dispatch: `FixtureError::kind` exposes typed categories for worker selection, typing, callback validation, unknown callbacks, denied host access, budget failures, and other execution failures. An uncaught host callback type error has a distinct category from a guest-raised `TypeError`.

- interrupt-monty-session: `run_fixture_interruptible` starts a caller-supplied timeout when it acquires the checkout and accepts a future that resolves to request interruption. `FixtureErrorKind::Interrupted` distinguishes a caller request from a deadline and carries the observed exit confirmation.

- bound-worker-version-response: The version probe accepts at most 256 bytes of raw stdout, including whitespace.

- bind-fixture-operations: `run_fixture_with_operations` accepts a mutable `FixtureOperations` service for one invocation. Its methods receive validated string arguments and return `Result<serde_json::Value, String>`, with errors reported to the guest as `ValueError` for add and `KeyError` for read.

- bind-fixture-operations: The default result byte and depth budgets apply independently to each operation reply. The limits supplied by the caller continue to govern the guest's final value.

- initialize-local-vault: `VaultStore::initialize` creates a vault or reopens an existing one. `VaultStore::open` and `cv info` require an initialized vault, and both initialization and open apply pending supported migrations.

- initialize-local-vault: `VaultStore::info` returns typed identity, schema version, linked SQLite version, and the effective settings read from its connection. Both CLI commands report the same fields as a JSON object with settings under `connection`, and lock timeouts return `VaultErrorKind::Busy` in Rust or a nonzero exit with `error.code` set to `BUSY` in the CLI's JSON diagnostic on stderr. The per-connection busy timeout is positive and at most 5,000 ms.

- initialize-local-vault: The database is `vault.sqlite3`, marked with SQLite application ID `0x43564c54` (`CVLT`), and `user_version` records its schema version. Version 1 stores `vault_id` and `instance_epoch` in `vault_metadata` at singleton key `1`; current version 2 enforces the singleton constraint and preserves those values when upgrading.
