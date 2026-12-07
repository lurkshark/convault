# Contract map

These files describe the Context Vault guest API and its data shapes. See the [implementation status](../../STATUS.md) for verification against the Rust host.

- context_api.pyi: functions in the guest ctx module. Host validation remains authoritative; returning dict values is deliberate to keep the Monty boundary simple.
- record.schema.json: returned item envelopes for the six kinds. The authored fields accepted by create_item are the subset in chapter 03. Host-owned fields cannot be injected through creation, updates, imports, or batch markers.
- batch.schema.json: bounded batch envelope and alias-marker syntax. It does not replace per-operation argument validation.
- relationships.md: relationship direction, reference semantics, and query requirements.

Schema checks do not prove race safety, exact historical resolution, state-transition validity, or permissions. These are Rust service invariants tested against SQLite.

## Canonical argument and body rules

Use UTF-8 text without Unicode normalization or silent Markdown rewriting. Normalize CRLF to LF only when the caller explicitly requests ingestion normalization; record that normalization before hashing. Otherwise hash exact captured UTF-8 body bytes.

Canonical mutation arguments use sorted object keys, explicit normalized defaults, signed 64-bit integers, exact strings, and ordered arrays except these declared sets: tags, related_to, source_ids, dependencies, capability hints/requirements, exact basis/concern/result/evidence ref lists, and script max_capabilities. Sort and deduplicate those sets by canonical serialized value before hashing. Operation name is included. Never sort an arbitrary Source scope/args array, an operation list, or a result-marker path.

The request namespace is vault + actor + request ID. Canonical creation intent uses the same normalization and excludes only request/host-assigned data. Provider identity strings are case-sensitive unless a particular service normalization is explicitly documented by the caller's Source definition. Reject unsupported value types before hashing.

## Saved script argument schemas

An omitted or null `args_schema` accepts the same plain bound values as
inline execution. A supplied schema must be a JSON object with root
`type: "object"`. It may occupy up to 8 KiB in compact UTF-8 JSON and have
up to eight nested schema levels below the root.

Every schema node declares one `type`. The supported types are `null`,
`boolean`, `integer` (signed 64-bit), `string`, `array`, and `object`.

- Object nodes may declare `properties` as named child schemas, `required` as
  a list of distinct declared property names, and `additionalProperties` as
  a boolean that defaults to `true`.
- Array nodes use `items` with one child schema.

`save_script` returns `VALIDATION_ERROR` for any other schema keyword or
shape. `cv run` returns `VALIDATION_ERROR` before executing the guest if the
bound arguments fail the saved schema.

## Returned values

All calls use the envelope in chapter 03. Item-returning get/create/revise/set-state/complete/finish responses contain both item and a host-produced ref. That ref is exactly {vault_id, id, revision} for the returned item. Creation adds created and matched_by. Batch alias paths refer to the child value, not its outer envelope, so ["ref"] can select a newly created exact reference.

Read pages use {items, next_cursor, truncated}; a null next_cursor means the scan is exhausted under that endpoint's pagination semantics. changes additionally supplies high_water, scanned_through, complete, subscription, and an always-present checkpoint_cursor. Its next_cursor continues an unfinished fixed window; checkpoint_cursor is the resumable last-scanned position accepted by put_checkpoint and by a new changes poll. Context packs supply subject_ref, items, guidance, snapshot_seq, included_refs, omissions, next_due, and budget_bytes.

Claim values use {task, task_ref, goal_ref, attempt_id, token, expires_at, guidance_revision}; an empty queue yields null. get_claim_status uses {status, owned_by_caller, expires_at, checked_at, goal_state}. Only a current status with owned_by_caller=true is executable. Claim tokens never enter normal item/history/search/export results.

For a scoped poll, supply the exact pre-claim Task ref as `task_ref` in `claim_next_task` or `worker.next` revision 2. The returned `task_ref` identifies the post-claim revision.

Guidance uses {body, revision, updated_at, updated_by}. Script reads return alias, revision, description, code, args_schema, max_capabilities, and host metadata. Script writes return the same definition plus receipt.

`get_receipt` looks up the request ID in the current actor's namespace and requires `read` and the grant of the original operation. Its read envelope wraps the original mutation value and receipt as `{value, receipt}`. An absent key in the actor's namespace returns `NOT_FOUND`.

For record_scan/record_review and checkpoint shapes, use the field definitions in chapter 03 and examples/intake_report.json / examples/review.json. Operational report IDs are not domain item IDs. get_source_progress and get_checkpoint return revision/version 0 with an unbound cursor for a new stream. record_scan returns scan_id and optional progress; record_review returns review_id. Ordinary callers cannot override host attribution/timestamps.

For the M5 read projections and saved builtin, see [Coordination brief](../docs/08-coordination-brief.md).
