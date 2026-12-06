---
module: context-vault
phase: applied
run: 20261205T235037-80ef594c1ab26cf92c638deb
---

## Motivation

The storage chapter requires a retained operation name and hash of validated semantic arguments for every successful request. A long-lived vault currently keeps another full serialization of each mutation's arguments in the receipt table, including large Markdown bodies. Receipt recovery must keep returning the historical result across this storage change.

## Interface

Store a SHA-256 fingerprint of the canonical operation name and semantic arguments in each successful receipt. Document the digest input and framing. Apply the contracts/README.md normalization rules including sorted object keys, explicit defaults, declared sets and ordered ordinary arrays. Preserve exact old bytes when hashing captures. Use the same comparison at direct Rust and checked guest entry points. Migrate the replay metadata transactionally for existing receipts, including the v3 encoding. Retain the committed result and separate original work identity. Use fresh processes to verify reopen and recovery.

## Added

### CV-014
Each successful mutation MUST persist its operation name and a fixed-size SHA-256 digest of the canonical operation and arguments as its replay identity. Upgrading existing receipts preserves their original results and actor namespaces. Matching retries after an edit return the original result. A changed semantic argument or operation under the same key returns IDEMPOTENCY_CONFLICT.

## Modified

## Removed

## Decisions

- Hash the compact UTF-8 JSON array `[operation, arguments]` with the canonical
  operation name first, the normalized semantic arguments object second,
  lexicographic UTF-8 object key order, and `serde_json` string escaping.
  Persist the 32 raw SHA-256 bytes as a SQLite BLOB.
- Represent omitted create `summary`, unused `work_key`, absent Task
  `not_before`, and absent state-change `replacement_ref` as JSON null in
  the digest input. Include the default empty note and false state-change flags,
  and include only supplied fields within revision patches.

## Notes

- The Fireweed Cargo eval hook ran 84 tests against schema 5 with Monty 1.7.0.
  All 80 existing tests passed. Three CV-014 evals reached their storage
  assertions and found serialized arguments in fresh, v3, and v5 receipt
  rows. The transaction eval reopened the v5 fixture with malformed receipt
  arguments and got a successful read because there was no pending migration.
  The Cargo boundary check passed.
- `src/internal/store/capture.rs` is implementation-writable for digest
  construction, receipt comparison, storage, and legacy conversion.
  `src/internal/store.rs` is implementation-writable for the numbered
  transaction. `src/internal/execute/arguments.rs` contains the shared validated
  input normalization. Original work intent remains in the separate records
  storage maintained by `src/internal/store/records.rs`.
- The initial digest fixture sorted one capability-hint set incorrectly. Independently hashing its two candidate JSON frames reproduced the incorrect expected digest and the correctly sorted stored digest. The corrected fixture orders set entries by their compact JSON encodings, as required by the contract. The implementation from the first attempt is available at refs/fireweed/attempts/fingerprint-request-receipts/1, in src/internal/store.rs, src/internal/store/capture.rs and src/internal/execute/arguments.rs. Restore these disposable files during implementation and verify against the corrected fixture.

## Provenance

- evals 2026-12-05T23:55:39.245809Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=84 failing=4 passing=80
- audit 2026-12-05T23:55:57.148324Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-06T00:04:03.098593Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=84 failing=4 passing=80
- audit 2026-12-06T00:04:28.160791Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T00:05:57.607332Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=84 failing=0 passing=84

## Audit

No findings; checked CV-014
