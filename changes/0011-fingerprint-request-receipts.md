---
module: context-vault
---

## Motivation

The storage chapter requires a retained operation name and hash of validated semantic arguments for every successful request. A long-lived vault currently keeps another full serialization of each mutation's arguments in the receipt table, including large Markdown bodies. Receipt recovery must keep returning the historical result across this storage change.

## Interface

Store a SHA-256 fingerprint of the canonical operation name and semantic arguments in each successful receipt. Document the digest input and framing. Apply the contracts/README.md normalization rules including sorted object keys, explicit defaults, declared sets and ordered ordinary arrays. Preserve exact old bytes when hashing captures. Use the same comparison at direct Rust and checked guest entry points. Migrate the replay metadata transactionally for existing receipts, including the v3 encoding. Retain the committed result and separate original work identity. Use fresh processes to verify reopen and recovery.

## Added

### new:receipt-fingerprint
Each successful mutation MUST persist its operation name and a fixed-size SHA-256 digest of the canonical operation and arguments as its replay identity. Upgrading existing receipts preserves their original results and actor namespaces. Matching retries after an edit return the original result. A changed semantic argument or operation under the same key returns IDEMPOTENCY_CONFLICT.

## Modified

## Removed

## Decisions
