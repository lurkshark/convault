---
bases:
    CV-047: 5e4acb79
module: context-vault
phase: applied
run: 20261206T161732-e00c2240ec72e7a780f50f19
---

## Motivation

Sections 4 and 8 of the coordination addendum require the next invocation
to resume unfinished review without overstating feed coverage. The M6
demonstration reports completion of feed scope when it finishes a recovered
page, even if the reopened feed has advanced beyond that page.

## Interface

Run the fixture ticks and the overlap contender in independent coordinator
processes. Later ticks use the scratch vault and private runner journal.
The demonstration admits a new Source association after the first page is
opened. Recovering and acknowledging the original page leaves a visible
feed continuation. A subsequent tick reviews and acknowledges the new
association. The final tick still exercises time-based review and Task
eligibility at an unchanged semantic watermark.

## Added

## Modified

### CV-047
The external coordination recipe MUST demonstrate bounded intake, planning, dispatch and evidence-based follow-up in one cycle, then resume unfinished scope and unknown mutations in a fresh coordinator process from runner state with the original request identity. Its report MUST distinguish observed outcomes, omissions, current waits and unresolved recovery, including newer feed scope beyond a recovered page's acknowledgement.

## Removed

## Decisions
## Audit

No findings; checked CV-047
## Provenance

- evals 2026-12-06T16:19:05.937139Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=221 failing=1 passing=220
- audit 2026-12-06T16:19:20.649529Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T16:22:40.441614Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=221 failing=0 passing=221

