---
type: Observation
title: Captured checkout event
description: Original evidence excerpt.
status: stable
tags:
- synthetic
- checkout
generated:
  by: process:planner
  at: '2026-12-04T18:00:00Z'
x-context-vault:
  profile_version: '0.2'
  id: obs_example
  workflow_state: recorded
  revision: 1
  content_revision: 1
  payload:
    source:
      service: sentry
      namespace: example/payments
      object_type: issue
      object_id: '123'
    source_version: event-456
    capture_selector: event-summary
    content_hash: e6e51f762f4ed30a9d91a02acce7cbe42a130e7906bea6e1ce02b01efefbaf38
    captured_at: '2026-12-04T18:00:00Z'
    is_partial: true
  links: []
---

Synthetic captured Sentry event: checkout retries an empty response.
