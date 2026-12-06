---
module: context-vault
---

## Motivation

Section 6 of the scheduled coordination addendum requires a bounded read-only candidate view that a scheduled agent can use before inspecting individual records.

## Interface

Reserve and publish coordinator.brief at application revision 1 through the saved-script catalog and normal cv run pipeline, with a read-only maximum. Require valid bounded section, limit, stream, profile, due cutoff and continuation arguments. Return complete guidance and its revision or an explicit capacity or authorization failure. Compose the existing reads directly. Source streams retain distinct scan and complete coverage. Goal selection uses an active Goal page, exact context totals or explicit unknowns, and neutral planning signals. Work shows compact advisory peek results per actual profile and Goal and bounded waiting, blocked and missing-capability candidates. No union of profiles and no ownership tokens. Concern selection uses active Concern pages and bounded linked Goal refs, and due review pages reuse the existing cutoff and supersession filters. Return check times and independent continuations, and identify unexamined or omitted scope, including sections and profiles left for later. The composed result makes no global snapshot guarantee. Accept section selection and smaller limits when combined output exceeds execution capacity.

## Added

### new:coordination-brief
The saved coordinator.brief MUST report bounded, independently resumable guidance, Source, Goal, Concern and per-profile work facts via existing vault reads. The brief cannot claim, mutate or acknowledge and MUST surface omissions, capacity failure and the check time of its constituent reads.

## Modified

## Removed

## Decisions
