# Project status

The Fireweed Rust workspace is the current milestone. It uses the `rust-cargo`
recipe with the default `app` module. Codex GPT-6.2 Sol is the default worker and
GPT-6.2 Astra is the auditor. Both use high reasoning effort. The Rust host takes
the place of the handoff’s recommended Python host. Python remains the guest
language for Monty.

## Checks

- `fireweed check` validated the initial specs and configuration.
- `fireweed doctor --no-agent` passed the Rust recipe canaries and recovery checks.
- `fireweed ci HEAD..HEAD --no-doctor` passed the workspace checks. The
  bootstrap range starts at `HEAD` because earlier commits predate `fireweed.yaml`.

## Next step

Draft the first Fireweed change for the work loop in the
[implementation plan](handoff/docs/05-implementation-and-validation.md#1-one-reliable-work-loop).
