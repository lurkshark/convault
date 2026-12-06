---
module: context-vault
---

## Motivation

A transfer request must identify one selection or one content mapping. The delivery contract rejects conflicting entries and symlinks escaping the selected root. A caller needs a validation error before a transfer changes the vault or publishes a pack.

## Interface

Export and ingestion reject duplicate object members throughout their JSON argument files, including nested objects, with `VALIDATION_ERROR`. Export leaves no pack and ingestion writes no receipt or item for an ambiguous request. Ingestion reads a regular file through the selected directory even if directory entries change while it opens the file. Stable links to regular files inside the selected root continue to work, and external targets and nonregular files fail before the operation is dispatched.

## Added

### new:unambiguous-transfer-input
Transfer commands MUST reject duplicate JSON argument members without publishing a pack or changing local records. Ingestion MUST open and read a regular file confined to the selected root.

## Modified

## Removed

## Decisions
