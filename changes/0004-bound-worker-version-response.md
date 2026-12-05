---
bases:
    CV-002: 6e3bd892
module: context-vault
---

## Motivation

Selecting the wrong executable for cv probe can make its entire help banner appear in a worker error. Startup needs the same bounded handling of subprocess responses as execution.

## Interface

Limit version stdout while reading it and keep stderr out of the host buffer. Preserve the exact successful version check for the supported executable, the startup timeout, the worker path in diagnostics, and subprocess cleanup on rejection. A long response must fail even if trimming would yield the expected version.

## Added

## Modified

### CV-002
The host MUST require an existing absolute worker executable whose successful version response matches monty-runtime 1.7.0. Missing, relative and incompatible worker paths fail before guest execution. An oversized version reply MUST fail with a bounded diagnostic, before starting a session.

## Removed

## Decisions
