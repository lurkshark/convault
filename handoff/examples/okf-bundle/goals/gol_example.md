---
type: Goal
title: Diagnose and fix checkout timeout
description: Diagnosis and a tested draft PR.
status: stable
tags:
- synthetic
- checkout
generated:
  by: process:planner
  at: '2026-12-04T18:00:00Z'
x-context-vault:
  profile_version: '0.2'
  id: gol_example
  workflow_state: active
  revision: 1
  content_revision: 1
  payload:
    dedupe_key: con_example:checkout-issue-123:reopen-2
    outcome: A supported diagnosis and a tested fix available as a draft PR.
    acceptance_criteria:
    - Diagnosis cites source and code evidence.
    - Regression coverage demonstrates the intended behavior.
    - A draft PR and verification results are recorded.
    rationale: Investigate the reopened checkout issue under the standing Sentry concern;
      the linked Assessment identifies a hypothesis to test.
  links:
  - relation: triggered_by
    target: /triggers/trg_example.md
    target_revision: 1
  - relation: motivated_by
    target: /concerns/con_example.md
    target_revision: 1
  - relation: evidenced_by
    target: /observations/obs_example.md
    target_revision: 1
  - relation: informed_by
    target: /assessments/asm_example.md
    target_revision: 1
---

Produce a supported diagnosis and a tested fix as a draft PR.
