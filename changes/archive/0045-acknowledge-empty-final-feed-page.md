---
module: context-vault
phase: applied
run: 20261206T190846-671ec7f1ee43e2bc55a7ce92
---

## Motivation

Chapter 04 defines feed progress by scanned sequence. The scheduled recipe
skips acknowledgement when a final filtered page has no matching events,
even when the page scanned new sequences. Subsequent ticks repeat that scan.

## Interface

The scheduled coordinator uses the checkpoint cursor for every fully handled
page that advanced the scanned position. It leaves the checkpoint version
alone when a later pass sees the same position. Its CLI demonstration and
report include both a final empty page that advances and a fully caught-up
poll at the same semantic high water.

## Added

### CV-050
The scheduled coordination recipe MUST acknowledge newly scanned feed positions after durable disposition even when a completed filtered page has no matches. A poll with no additional scanned positions leaves the checkpoint version unchanged.

## Modified

## Removed

## Decisions
## Audit

No findings; checked CV-050
## Provenance

- evals 2026-12-06T19:09:51.029582Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=223 failing=1 passing=222
- audit 2026-12-06T19:10:03.942385Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T19:11:28.746059Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=223 failing=0 passing=223

