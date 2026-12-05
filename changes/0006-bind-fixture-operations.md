---
module: context-vault
---

## Motivation

The roadmap calls for the runtime to dispatch through operations supplied for one invocation. The existing turn loop constructs its fixture internally. A Rust caller cannot select the service behind a checked callback or observe which arguments reached it. Chapter 6 also requires the adapter to use Monty's public value accessors.

## Interface

Expose a narrow Rust entry point for running the existing fixture program with caller-supplied add-observation and read-record operations. Keep their names, input validation and type stubs under the runtime's control. Use plain Rust data at this interface. Keep the default fixture and existing entry points working through the same dispatch. Limit this change to the two existing operations.

Use the stable 1.7.0 MontyObject constructors and ObjectRef accessors for conversions in both directions. Remove direct use of monty_types::unstable. Preserve the existing JSON result types and exact supported integers (including u64::MAX), finite-float, string-key, size and depth rules. Host results travel through the same bounded plain-value boundary. Preserve interruption during conversion.

## Added

### new:invocation-operations
A Rust caller MUST be able to supply the two fixture operations for one invocation. A checked program receives their plain nested results. Invalid arguments and unregistered operations MUST fail before calling either supplied operation. The probe and default runners continue to use a fresh in-memory fixture.

## Modified

## Removed

## Decisions
