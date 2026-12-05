# Handoff validation — December 5, 2026

## Result and scope

The consolidated handoff's schemas, fixtures, declared guest signatures, and runtime artifact metadata passed the checks below. All five current guest example sources also executed successfully in **actual Monty 1.7.0**, with type checking enabled, using **synthetic host callbacks**.

This is validation of the handoff and guest/API shape. It is **not** a working Rust context-vault implementation, an execution of the Rust scaffold, a SQLite transaction test, or proof of safe production task coordination. The package's implementation acceptance gates remain to be implemented and run.

The Python utility in validation/validate_package.py is a handoff validation tool. It is not a change to the decision that the application host will be Rust.

## Executed static checks

| Check | Observed result |
| --- | --- |
| JSON parsing | All JSON files present at the time of validation parsed. |
| JSON Schema | Both schemas passed Draft 2020-12 schema checks. |
| Returned-record fixtures | 12 records passed their schema, covering all six kinds. |
| Historical references | 22 exact reference occurrences in JSON examples resolved to the included fixture revisions. |
| Capture bytes | All 3 Observation body hashes matched their UTF-8 body bytes. |
| Negative schema probes | A Trigger kind, a second content_revision field, and a Goal lacking work_key were rejected. |
| Batch fixture | The two-operation envelope passed its schema; child argument names matched the declared signatures and used no child request ID. |
| Guest source syntax | All 5 example files parsed. |
| Guest call compatibility | 10 direct host call sites and 3 inline batch child calls bound to the corresponding declarations in the 34-function stub. |
| Runtime artifacts | Cargo TOML and pin JSON parsed; exact Monty dependency pins matched; 2 Rust include paths resolved. |
| Verification honesty | Runtime pin metadata explicitly says uncompiled/unexecuted. |

Static checks validate data shape and cross-file consistency. They do not implement cross-record database constraints, authorization, transaction boundaries, cursor behavior, or mutation idempotency.

## Executed guest-language checks

The actual Monty Python client and worker were both version 1.7.0. The test ran **13 fresh, type-checked sessions** over **5 distinct source files**. The host callbacks returned controlled fixture responses.

Six worker-next branches passed:

1. Current ownership returns executable context.
2. Replaying an old claim and then seeing replacement returns recovery_required, preserves the historical claim, and does not present it as executable.
3. An empty claim returns an empty queue without pretending to own work.
4. Context-budget failure after a successful claim preserves that claim and reports recovery_required.
5. Claim-status failure reports recovery_required.
6. Claim acquisition failure is not presented as executable work.

The remaining sessions exercised capture, assessment, planner-inbox, and plan-goal examples. The checks confirmed exact Assessment basis values, the planner's continued cursor and prior-review retrieval, and the declared batch alias markers. Four synthetic mutation replay cases preserved their supplied request keys and returned their fixture receipt.

The synthetic callback harness does not implement SQLite, atomic batch commit, genuine concurrent claims, provider retrieval, clock/lease validation, capture deduplication, or a production receipt store. A replay assertion here verifies the example's handling of a replay-shaped response; it does not prove the Rust application's future retry guarantees.

## Environment and commands

Observed validator environment:

- Python 3.12.16
- jsonschema 4.26.0
- pydantic-monty 1.7.0
- pydantic-monty-client 1.7.0
- pydantic-monty-runtime 1.7.0
- No cargo or rustc on PATH

From the package root, the portable static command is:

    python validation/validate_package.py

With compatible Monty packages installed normally, the optional guest command is:

    python validation/validate_package.py --guest

This session used an existing separate target installation and its actual worker:

    python context-vault-rust-handoff/validation/validate_package.py \
      --guest \
      --monty-deps /workspace/scratch/86dfb8678d66/ooda-monty-deps \
      --binary-path /workspace/scratch/86dfb8678d66/ooda-monty-deps/bin/monty

That dependency directory is not part of this handoff. The utility accepts those paths to make this session reproducible; a clean environment should install its own compatible dependencies. Its JSON stdout reports the checks run and the explicit Rust compilation status.

## Not executed

- Cargo dependency resolution, Rust compilation, or Rust scaffold execution.
- Rust/Monty host-module dispatch or worker lifecycle from Rust.
- The proposed Rust CLI or SQLite domain service, which do not yet exist in this package.
- Multi-process claim races, power-loss durability, production retry/failure handling, backup/restore, imports, or packaging on supported platforms.
- Any live Sentry, Slack, Linear, GitHub, or other external action.

Rust verification is unavailable in this environment, not a failed Rust build. The source-reviewed target is Monty v1.7.0 at commit 46a2daa8a6273216bd3969d23576bfcfa998b460, recorded in runtime/SOURCE_PINS.json; its declared minimum Rust version is 1.98. The linked SQLite implementation still needs to be selected and built.

The runtime directory separately records source/API inspection and an observed worker version command. Those facts are not substituted for the first real Rust build. Run milestone M0 and the later acceptance gates in docs/07-implementation-and-acceptance.md before claiming implementation readiness.
