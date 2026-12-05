---
module: context-vault
---

## Motivation

Independent agents may capture one object through different acquisition recipes or try to create the same intended work. Request IDs alone cannot resolve either case.

## Interface

Use the canonical business identities in handoff/docs/03-api-and-execution.md, independent of actor/request replay. Work creation, lookup_work, typed Source association discovery, and conflict results use the same live transaction and ordinary grant checks. Expose discovery of the unique source_observation semantic event through bounded typed reads or a narrow event read without requiring the M3 feed protocol. Demonstrate contention with synchronized independent processes.

Apply identity rules to records already written through earlier M1 operations, including work that has since been edited. Keep all historical references and receipts recoverable. Verify the durable source_observation event through a typed read, including its Source and Observation.

## Added

### new:capture-identity
Creating an Observation MUST deduplicate by external service, namespace, object type, external ID, selector (default whole), and provider version or unversioned body hash. Conflicting bytes under a fully versioned identity or local capture_key fail with CAPTURE_CONFLICT and existing_ref. A changed selector or provider version is a distinct capture. Without origin or capture_key only request replay deduplicates. Multiple validated Sources can acquire the same capture while preserving its original bytes, revision and attribution. Each previously absent Source–Observation association emits exactly one discoverable semantic event; repeated acquisition adds none.

### new:work-identity
Concurrent planners MUST converge on one Goal per vault work key and one Task per owning Goal and work key. Reuse compares normalized original creation intent including authored fields, sets, defaults, relationships, state and scope. A match returns current work without overwriting later edits. Different intent returns WORK_KEY_CONFLICT with the existing exact ref. Terminal work retains its key, freezes its definition and cannot reopen. A terminal Goal rejects new Tasks. Existing work is discoverable through lookup_work.

## Modified

## Removed

## Decisions
