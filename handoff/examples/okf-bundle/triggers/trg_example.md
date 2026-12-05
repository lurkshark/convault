---
type: Trigger
title: Checkout issue reopened
description: An actionable episode linked to a goal.
status: stable
tags:
- synthetic
- checkout
generated:
  by: process:planner
  at: '2026-12-04T18:00:00Z'
x-context-vault:
  profile_version: '0.2'
  id: trg_example
  workflow_state: open
  revision: 1
  content_revision: 1
  payload:
    source:
      service: sentry
      namespace: example/payments
      object_type: issue
      object_id: '123'
    episode_key: reopen-2
    observation_ids:
    - obs_example
    triage:
      disposition: linked
      reviewed_observation_ids:
      - obs_example
      goal_ids:
      - gol_example
      rationale: Investigate under the standing Sentry concern.
  links:
  - relation: evidenced_by
    target: /observations/obs_example.md
    target_revision: 1
---

Evaluate the reopened checkout issue.
