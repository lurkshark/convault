---
module: views
---

## Motivation

A planner needs to see why a conclusion warrants review while recovering the exact evidence used.

## Interface

Extend get_assessment_context through the existing bounded vault reads.

## Added

### new:flag-direct-basis
Alongside each pinned direct basis record, an Assessment brief MUST identify material content revision differences and relevant lifecycle changes, including retraction and archive. Preserve the original conclusion, historical references, and task eligibility. Reads and unrelated metadata changes do not create review signals.

## Modified

## Removed

## Decisions
