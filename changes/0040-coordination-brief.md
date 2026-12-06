---
audit_rounds: 1
module: context-vault
phase: audit
run: 20261206T102922-dcb5084926ac84465f8f4f15
---

## Motivation

Section 6 of the scheduled coordination addendum requires a bounded read-only candidate view that a scheduled agent can use before inspecting individual records.

## Interface

Reserve and publish coordinator.brief at application revision 1 through the saved-script catalog and normal cv run pipeline, with a read-only maximum. Require valid bounded section, limit, stream, profile, due cutoff and continuation arguments. Return complete guidance and its revision or an explicit capacity or authorization failure. Compose the existing reads directly. Source streams retain distinct scan and complete coverage. Goal selection uses an active Goal page, exact context totals or explicit unknowns, and neutral planning signals. Work shows compact advisory peek results per actual profile and Goal and bounded waiting, blocked and missing-capability candidates. No union of profiles and no ownership tokens. Concern selection uses active Concern pages and bounded linked Goal refs, and due review pages reuse the existing cutoff and supersession filters. Return check times and independent continuations, and identify unexamined or omitted scope, including sections and profiles left for later. The composed result makes no global snapshot guarantee. Accept section selection and smaller limits when combined output exceeds execution capacity.

## Added

### CV-045
The saved coordinator.brief MUST report bounded, independently resumable guidance, Source, Goal, Concern and per-profile work facts via existing vault reads. The brief cannot claim, mutate or acknowledge and MUST surface omissions, capacity failure and the check time of its constituent reads.

## Modified

## Removed

## Decisions
## Audit

- CV-045: "The brief cannot claim, mutate or acknowledge and MUST surface omissions, capacity failure and the check time of its constituent reads." — No assertion checks the time of either Source stream read, the individual Goal context reads, or the profile peeks that return no candidate. The brief could omit those times and still satisfy every timestamp assertion.
## Provenance

- evals 2026-12-06T10:30:21.690693Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=218 failing=4 passing=214
- audit 2026-12-06T10:31:11.703913Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-06T10:31:43.904208Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=218 failing=4 passing=214

