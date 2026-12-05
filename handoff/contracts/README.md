# Contract artifacts

These are proposed production interface artifacts, not implementations of the full tool.

- `context_api.pyi`: guest module names and signatures. `args: dict[str, Any]` is injected and separately declared for procedure type checking. A worker label/capabilities/vault binding comes from the host invocation.
- `record.schema.json`: representative current/historical read record envelope, with kind-specific payloads. It is not a mutation authorization schema. JSON Schema's `readOnly` is descriptive; services must actually reject protected-field writes.
- `batch.schema.json`: bounded batch envelope. Services must validate each operation's actual arguments and state transition after references resolve.

Mutation results use these common shapes:

| Operation | Result |
| --- | --- |
| `add_observation`, `create_assessment`, `create_policy_item` | `{"item": <record>, "created": <bool>}` |
| `ensure_goal`, `ensure_task` | `{"item": <record>, "created": <bool>, "definition_matches": <bool>}` |
| `ingest_trigger` | `{"trigger": <record>, "observation": <record>, "created": {"trigger": <bool>, "observation": <bool>}}` |
| Item edit/state/triage/link | `{"item": <current record>}` |
| Claim | `{"task": <record>, "claim": {"attempt_id": <str>, "attempt": <int>, "token": <str>, "expires_at": <str>}, "previous_attempts": <list>}` or null |
| `set_assessment_state` | `{"item": <updated assessment>, "replacement": <updated successor or null>}` |
| Completion | `{"task": <record>, "attempt_id": <str>, "goal_paused": <bool>, "needs_goal_reassessment": <bool>}` |
| Batch | `{"results": <ordered command result list>, "aliases": <alias to result mapping>}` |

Receipts wrap the original result with its operation, actor, request ID, payload hash, and commit metadata. A replay preserves that original result; return replay/current-ownership information outside the hashed historical result. The execution envelope lists compact receipt references and preserves them when later code fails.

## Batch references

A command has `op`, optional unique `as`, and `args`. A reference is an object containing exactly one key: `{"$ref": "alias.field.subfield"}`. Resolve it only against an earlier command's result. Field segments are identifiers, not code, paths, array indexes, or expressions. Recursively resolve references inside lists/mappings, rejecting a `$ref` mixed with other keys. Forward references, duplicate aliases, cycles, child `request_id` values, unsupported operations, and over-limit payloads are errors.

The batch's outer request ID is its only idempotency boundary. All commands run through normal domain/capability validation inside one short transaction. Failed validation or a stale claim rolls back all commands, events, and the outer receipt. An ordinary operation outside the batch is unaffected.

## Historical records

`read_item(id, revision=N)` returns a stored semantic version. Current access telemetry and live lease tokens are excluded. Attempt history is retrieved through task context. Provenance links preserve the target revision they originally referenced; the same ID can separately retrieve the current record.

## Illustrative examples

`examples/*.py` use these proposed result shapes. Draft 0.2 adds create_assessment, Assessment context/lifecycle operations, and optional assessment_refs (exact item IDs and revisions) on goal/task-result operations; it names inline goal fields rationale and evaluation. They type-check under the real Monty 1.7.0 API when supplied this stub, an `args` declaration, and a synthetic matching host module; they are not run against the intentionally smaller SQLite spike. The target production signatures and the spike signatures must not be conflated.

`examples/records.json` contains one schema-validated synthetic record of each of the seven kinds. An Assessment stores its canonical basis as based_on links; its payload does not duplicate those references. A based_on link includes the exact target revision. An empty basis requires an explicit basis_note, and empty uncertainty never implies certainty. `examples/okf-bundle/` contains a corresponding portable Markdown snapshot with a hash manifest. The JSON batch fixture deliberately contains task/token placeholders; substitute a real current claim only in the eventual application.
