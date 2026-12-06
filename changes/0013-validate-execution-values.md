---
module: context-vault
---

## Motivation

The product contract supports null, booleans, signed 64-bit integers, strings, lists and string-keyed objects at the guest boundary. The checked CLI currently accepts a float or 9223372036854775808 in bound JSON, and reports a tuple as a successfully returned list. A caller can also receive an oversized integer that another vault call cannot use.

## Interface

Use the chapter 3 plain-value contract consistently in VaultStore::execute and cv exec for JSON input binding and the final guest value. Validate bound args recursively before Python runs and before any mutation can dispatch. A bad final value is an execution failure, with earlier receipts and bounded prints retained. Keep the fixture runners' existing M0-compatible conversions and the established byte/depth limits and interruption handling.

## Added

### new:product-plain-values
Product executions MUST reject floats and integers outside the signed 64-bit range in bound args before any guest effects. Final values MUST contain only null, booleans, signed 64-bit integers, strings, lists and string-keyed objects at every level. Reject an unsupported result with a failed execution report that preserves earlier committed receipts. Valid nested values and both integer endpoints round-trip exactly.

## Modified

## Removed

## Decisions
