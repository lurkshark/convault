# Project status

Milestone 1 is ready to start. The `app` and `vault` Cargo packages contain
Fireweed scaffolds. The first queued change, `bind-local-vault`, specifies
durable identity and explicit selection. Its implementation and evals are pending.

The repository selects a Rust host and Monty Python guests. Keep SQLite and
semantic mutations together in `vault`, and wire the CLI in `app`. The
[roadmap](ROADMAP.md#module-boundaries) assigns the remaining modules as their
first consumers land.

## Verification

| Scope | Evidence | Status |
| --- | --- | --- |
| Rust scaffold | Bootstrap ran `fireweed doctor --no-agent` and `fireweed ci HEAD..HEAD --no-doctor`. | Passed on the bootstrap workspace |
| First change | `fireweed check` and `fireweed show vault --projected` | Queue validated and both proposed behaviors appear in the projection |
| Handoff experiments | [Original validation](handoff/reviews/VALIDATION.md) and [v0.2 addendum](handoff/reviews/ASSESSMENT_ADDENDUM.md) | Previously executed against the handoff prototypes and fixtures |
| Production acceptance | [Checks 1–24 by milestone](ROADMAP.md#acceptance-coverage) | All planned. Record spec IDs, evals and command results here as milestones land. |

## Next step

Use the [milestone 1 prompt](ROADMAP.md#1-one-reliable-work-loop) to apply the
vault change and drive the Sentry workflow through the CLI in separate processes.
