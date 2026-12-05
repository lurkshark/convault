# Implementation status

The 0.4 handoff, Fireweed configuration and empty Cargo package are in place.
The first implementation change is ready to author. The handoff records its own
[fixture validation](handoff/reviews/VALIDATION.md). Product acceptance evidence
starts with the Rust host running the matching Monty worker.

| Milestone | Status | Next dependency or first action |
| --- | --- | --- |
| M0. Rust and Monty | Ready to start | Author `roundtrip-monty-callback` in `context-vault` |
| M1. Durable vault core | Pending | Verified host dispatch and matching worker |
| M2. Safe worker coordination | Pending | Exact history, request receipts and atomic writes |
| M3. Recurring intake and planning | Pending | Work keys, claim ownership and explicit Goal completion |
| M4. Files, scripts, and recovery | Pending | Stable operations, bounded batches and feed checkpoints |

Use the [milestone prompts and acceptance assignments](ROADMAP.md). For each
completed gate, record its chapter 7 row or scenario, Fireweed spec ID, eval,
reproducible command, environment, observed result, and any remaining limit.
