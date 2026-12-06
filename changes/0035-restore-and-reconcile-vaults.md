---
audit_rounds: 1
module: context-vault
phase: audit
run: 20261206T073702-5e0a397d6695be82a620dd53
---

## Motivation

An operator recovering a pre-effect snapshot must be able to inspect and reconcile all unfinished work before any new claim. Chapter 4 also requires an independently readable backup before upgrading an existing schema.

## Interface

Provide cv backup --vault DIR --output FILE using a bounded SQLite online backup including committed WAL state and no replacement of existing artifacts. Before an existing supported vault upgrades, publish a readable snapshot of its prior schema under the vault directory. Serialize migration and its backup with competing opens, and leave a usable prior snapshot after migration failure. Provide cv restore --vault NEW_DIR --from FILE as quiesced out-of-place publication. Reject an existing destination and invalid or unsupported backup. Preserve vault ID, receipts and history. Rotate epoch, revoke outstanding claims and invalidate consumer checkpoints before publishing. Persist an exact new revision and event where appropriate for each unfinished Goal and Task, including paused/blocked work, with prior state, snapshot origin and reconciliation reason. Preserve terminal records. Old claim receipts may replay historically and must never pass live ownership checks.

Use set_state with reconcile=true, work grant, expected_revision and a nonempty note to clear a hold explicitly. A held Goal and its held Tasks require separate reconciliation. A caller can resume, explicitly clear while retaining the state, or cancel using existing terminal constraints. Ordinary edits, state changes without reconciliation, claim, and explicit finish cannot bypass recovery holds. Return inspectable public recovery metadata and retain attribution/history. Demonstrate a backup taken before a simulated external effect and rejection of old tokens and cursors.

## Added

### CV-038
Backup MUST preserve committed WAL state in a new validated SQLite artifact. An existing supported vault MUST get an independently readable prior-schema backup before migration.

### CV-039
Quiesced restore MUST publish a new instance epoch for the same vault identity, retain historical state and receipts, invalidate old ownership and feed cursors, and pause every unfinished Goal and block every unfinished Task with inspectable recovery metadata.

### CV-040
Work-authorized reconciliation MUST separately clear a restored Goal or Task hold only with the current revision and a nonempty note. Ordinary edits and state changes cannot bypass holds. Resume and cancellation obey current dependency and terminal rules.

## Modified

## Removed

## Decisions

- Reserve new output paths without replacing existing artifacts. A migration snapshot is named `vault.pre-migration-v<schema>.sqlite3` with a numeric suffix when preserving earlier artifacts.
- Publish each restored Goal and Task's new state with a host-owned `recovery` object containing its prior state and snapshot origin. It carries `required: true` until explicit reconciliation. A successful reconciliation retains the reason, note, actor and time, and sets `required: false` in a new revision.
- An ordinary state change on held work that would change its state returns `RECOVERY_REQUIRED`. A reconciled Task remains blocked until its chosen disposition permits eligibility. The old claim receipt can replay with its original token while live renewal fails and the attempt is reported revoked.

## Notes

- These evals use the CLI for backup, migration and restore and public Rust dispatch for the exact work and feed behavior. The retained Rust backup and restore entry points delegate to the temporary disposable `recovery_api.rs` stubs. The implementation can wire these to the store, revisions, and ordinary state changes without editing the retained interface.
## Provenance

- evals 2026-12-06T07:40:51.956021Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=206 failing=3 passing=203
- audit 2026-12-06T07:42:04.707963Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-06T07:43:35.759656Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=206 failing=3 passing=203

## Audit

- CV-038: "Backup MUST preserve committed WAL state in a new validated SQLite artifact." — The backup test reads the committed Goal from the output. Only the migration-failure test asserts database integrity, leaving the integrity of the ordinary backup unchecked.
- CV-039: "pause every unfinished Goal and block every unfinished Task with inspectable recovery metadata." — No assertion checks that a Goal already paused or a Task already blocked in the snapshot acquires a recovery hold with its prior state recorded.
- CV-040: "only with the current revision and a nonempty note." — Every reconciliation supplies the current revision. No assertion checks that a stale revision is rejected and leaves the hold in place.
- CV-040: "Resume and cancellation obey current dependency and terminal rules." — The resumed Task has no prerequisites, and the only reconciled cancellation is permitted. No assertion checks eligibility with an unfinished prerequisite or rejection of a cancellation that violates a terminal rule.
