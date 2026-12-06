---
audit_rounds: 1
module: context-vault
phase: applied
run: 20261206T080718-fceea2547994e694f27f3b10
---

## Motivation

A transfer request must identify one selection or one content mapping. The delivery contract rejects conflicting entries and symlinks escaping the selected root. A caller needs a validation error before a transfer changes the vault or publishes a pack.

## Interface

Export and ingestion reject duplicate object members throughout their JSON argument files, including nested objects, with `VALIDATION_ERROR`. Export leaves no pack and ingestion writes no receipt or item for an ambiguous request. Ingestion reads a regular file through the selected directory even if directory entries change while it opens the file. Stable links to regular files inside the selected root continue to work, and external targets and nonregular files fail before the operation is dispatched.

## Added

### CV-042
Transfer commands MUST reject duplicate JSON argument members without publishing a pack or changing local records. Ingestion MUST open and read a regular file confined to the selected root.

## Modified

## Removed

## Decisions
## Provenance

- evals 2026-12-06T08:09:18.526866Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=211 failing=2 passing=209
- audit 2026-12-06T08:10:19.328847Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-06T08:12:13.02767Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=212 failing=2 passing=210
- audit 2026-12-06T08:13:10.243688Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T08:15:17.112892Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=212 failing=0 passing=212

## Audit

No findings; checked CV-042
