---
audit_rounds: 1
module: convault
phase: applied
run: 20261206T222718-a70b4e667aaa89fc2506753f
---

## Motivation

An agent asked to set up an installed Convault needs to identify the tool,
learn what belongs in the vault, and verify its first use from its own shell.
Today the executable only prints a usage error and the setup examples assume
access to a checkout. The CLI should expose onboarding and reference material
that travels with the executable.

## Interface

Run `cv --help`, `cv -h`, or `cv help` for a concise overview.
Use `help COMMAND`, `COMMAND --help`, or `COMMAND -h` for command usage.
The overview leads to `help setup` and `help ctx`. An unrecognized help
topic reports an error and points back to the overview.

The setup page describes how to choose a persistent vault path, a stable
actor and the grants for the intended role. It includes a copyable shell
example that checks the worker, initializes a scratch vault and reads its
guidance with only `read`. It points readers to the builtin roles and the
guest API. The `ctx` topic shows the shipped guest signatures and explains
how to interpret a callback reply. Ordinary operation output stays on its
existing interface.

## Added

### CV-051
The installed CLI MUST offer successful, offline help on stdout for its overview, every operational command, an agent setup guide and a guest API reference, without requiring or opening a vault or resolving a worker. The setup guide MUST provide runnable scratch-vault instructions that verify the worker and read guidance with the read grant.

## Modified

## Removed

## Decisions
## Audit

No findings; checked CV-051
## Provenance

- evals 2026-12-06T22:28:24.787117Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=225 failing=2 passing=223
- audit 2026-12-06T22:30:10.770375Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-06T22:31:18.905775Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=226 failing=2 passing=223
- audit 2026-12-06T22:31:48.661078Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T22:33:20.372876Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=226 failing=0 passing=225

