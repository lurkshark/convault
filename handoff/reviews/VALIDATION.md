# Validation record

> Historical scope: this report records draft 0.1. See [ASSESSMENT_ADDENDUM.md](ASSESSMENT_ADDENDUM.md) for the draft 0.2 Assessment extension and its checks.

Date: 2026-12-04. These checks were actually run while preparing the handoff. They validate bounded experiments and contract fixtures, not a completed application.

## Results

| Area | Executed check | Result |
| --- | --- | --- |
| Real Monty boundary | `prototype/monty_smoke.py` on Monty/client/runtime 1.7.0 | 9 grouped smoke checks passed |
| SQLite semantics | `python3 prototype/test_vault_core.py` on SQLite 3.53.1 | 10 unit/concurrency tests passed |
| Proposed guest examples | `prototype/check_examples.py` with real Monty 1.7.0 and packaged stubs | 3 distinct examples, 4 fresh invocations passed |
| Record contract | JSON Schema meta-validation and instance validation with date-time format checks | All 6 synthetic kinds passed |
| Atomic batch fixture | Batch schema meta-validation and instance validation | Passed |
| Python artifacts | Syntax parsing of supplied Python and type-stub sources | Passed |
| Interchange fixture | YAML frontmatter, required profile fields, all manifest hashes, and internal targets | Passed; this is not a comprehensive external OKF conformance certification |
| Independent review | Review of actual docs/contracts/examples/prototypes | See INDEPENDENT_REVIEW.md |

The parent agent reran the real Monty smoke checks, SQLite tests, and updated example compatibility harness. All exited with code 0. Example checking uses synthetic host callbacks, explicitly separate from the SQLite semantic spike.

## Reproduction

The SQLite suite needs only Python's standard library:

```bash
python3 prototype/test_vault_core.py
```

Install the pinned Monty package in an isolated environment, then use that environment's Python:

```bash
python3 -m venv /tmp/context-vault-checks
/tmp/context-vault-checks/bin/python -m pip install pydantic-monty==1.7.0
/tmp/context-vault-checks/bin/python prototype/monty_smoke.py
/tmp/context-vault-checks/bin/python prototype/check_examples.py
```

See prototype/MONTY_SPIKE.md for the exact recorded host/worker versions and how a pip `--target` installation must supply its worker path. Temporary downloaded dependencies are not included in the package.

## Properties established by these experiments

- Host functions can expose plain records, control metadata, and capture printed results through real Monty.
- Saved source executes in fresh sessions with declared input stubs.
- Virtual `pathlib` and `open` reads can be served without exposing a real filesystem; the fixture rejects write/delete/fallback access.
- A configured Monty memory limit rejects a large allocation.
- Short SQLite transactions coordinate a real two-process claim race.
- Stale/expired tokens cannot complete the current task; late evidence can still be retained.
- A successful operation can be replayed without another mutation, while conflicting request reuse is rejected.
- Retrievals and lease renewal do not change semantic revisions or the ordinary change feed in the aligned spike.
- Distinct capture selectors permit multiple excerpts from one source revision.
- The planner example reuses a stable ingest snapshot and an existing triage receipt on retry; it does not rebuild a successful request using a different expected revision.

## Deliberate spike differences from the production contract

| Area | Spike simplification | Production requirement |
| --- | --- | --- |
| API | Small independent Python methods and synthetic Monty callbacks | One documented guest API backed by the complete domain service |
| Request scope | SQLite spike keys requests within a vault without actor namespaces | Scope by vault, actor, and request ID |
| Goal business-key mismatch | Spike raises DedupeConflict | ensure operations return the existing item and definition_matches=false |
| Lifecycle | Incomplete transition validation and limited kinds | All six kinds, terminal-state rules, task creation constraints, and explicit assessment |
| Attempts | Current claim fields co-located on task; limited history | Separate durable attempt records and historical receipts |
| Retrieval count | Literal read calls in SQLite fixture | Deduplicate aggregates by item/revision/invocation |
| Read representation | Raw spike records expose lease tokens | Tokens only in authorized claim/receipt responses; stable reads omit them |
| Source/link model | One observation association per spike record | Source selectors plus reusable typed relations across records |
| Change feed | Simple sequence paging and vault identity | Fixed high-water scans, filters, consumer checkpoints, and epoch validation |
| Deployment | Experiments invoked as scripts | Packaged CLI, migrations, backups, import/export, and supported-platform checks |

Do not copy a spike shortcut into production without implementing the corresponding contract behavior. The package's acceptance checklist remains necessary work.

## Not established

No complete end-to-end CLI, combined Monty/SQLite service, real external source integration, external-action enforcement, crash/power-loss fault campaign, exhaustive sandbox audit, full procedure catalog, complete lifecycle/dependency system, migration/restore implementation, or production release was built or validated. No live external messages or PRs were created.
