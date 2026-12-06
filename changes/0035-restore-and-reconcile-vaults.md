---
module: context-vault
---

## Motivation

An operator recovering a pre-effect snapshot must be able to inspect and reconcile all unfinished work before any new claim. Chapter 4 also requires an independently readable backup before upgrading an existing schema.

## Interface

Provide cv backup --vault DIR --output FILE using a bounded SQLite online backup including committed WAL state and no replacement of existing artifacts. Before an existing supported vault upgrades, publish a readable snapshot of its prior schema under the vault directory. Serialize migration and its backup with competing opens, and leave a usable prior snapshot after migration failure. Provide cv restore --vault NEW_DIR --from FILE as quiesced out-of-place publication. Reject an existing destination and invalid or unsupported backup. Preserve vault ID, receipts and history. Rotate epoch, revoke outstanding claims and invalidate consumer checkpoints before publishing. Persist an exact new revision and event where appropriate for each unfinished Goal and Task, including paused/blocked work, with prior state, snapshot origin and reconciliation reason. Preserve terminal records. Old claim receipts may replay historically and must never pass live ownership checks.

Use set_state with reconcile=true, work grant, expected_revision and a nonempty note to clear a hold explicitly. A held Goal and its held Tasks require separate reconciliation. A caller can resume, explicitly clear while retaining the state, or cancel using existing terminal constraints. Ordinary edits, state changes without reconciliation, claim, and explicit finish cannot bypass recovery holds. Return inspectable public recovery metadata and retain attribution/history. Demonstrate a backup taken before a simulated external effect and rejection of old tokens and cursors.

## Added

### new:vault-backup
Backup MUST preserve committed WAL state in a new validated SQLite artifact. An existing supported vault MUST get an independently readable prior-schema backup before migration.

### new:restore-holds
Quiesced restore MUST publish a new instance epoch for the same vault identity, retain historical state and receipts, invalidate old ownership and feed cursors, and pause every unfinished Goal and block every unfinished Task with inspectable recovery metadata.

### new:reconcile-restored-work
Work-authorized reconciliation MUST separately clear a restored Goal or Task hold only with the current revision and a nonempty note. Ordinary edits and state changes cannot bypass holds. Resume and cancellation obey current dependency and terminal rules.

## Modified

## Removed

## Decisions
