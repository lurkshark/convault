mod support;

use std::time::Duration;

use runtime::{Limits, Runtime};
use serde_json::{Map, json};
use support::{TestDirectory, object};
use vault::Mode;

#[test]
fn test_run_002_limits_guest_memory() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let read = vault.session("limits", Mode::Read);
    let mut runtime = Runtime::new().expect("open Monty 1.7.0 pool");
    let source = "text = 'x' * args['length']\nlen(text)";
    let args = object(json!({"length": 4_000_000}));
    let limits = Limits {
        max_memory_bytes: 2 * 1024 * 1024,
        ..Limits::default()
    };
    let error = runtime
        .execute(&read, source, args.clone(), limits)
        .expect_err("guest memory budget");
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert_eq!(error.details["resource"], "memory");
    let allowed = runtime
        .execute(&read, source, args, Limits::default())
        .expect("same computation fits the default memory budget");
    assert_eq!(allowed.value, 4_000_000);
}

#[test]
fn test_run_002_limits_guest_host_calls_before_dispatch() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session("limits", Mode::Work);
    let mut runtime = Runtime::new().expect("open Monty 1.7.0 pool");
    let source = r#"
import context
for index in range(6):
    context.get_receipt('unused-' + str(index))
context.add_observation(
    title='Sentry event after receipt lookups', body='Job timed out',
    source={'service': 'sentry', 'namespace': 'acme/checkout',
            'object_type': 'event', 'object_id': 'CHECKOUT-42'},
    request_id='after-lookups',
)
"#;
    let limits = Limits {
        max_host_calls: 6,
        ..Limits::default()
    };
    let error = runtime
        .execute(&work, source, Map::new(), limits)
        .expect_err("guest host-call budget");
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert_eq!(error.details["resource"], "host_calls");
    assert!(work.get_receipt("after-lookups").unwrap().is_none());
    let allowed = runtime
        .execute(&work, source, Map::new(), Limits::default())
        .expect("same calls fit the default host-call budget");
    assert_eq!(allowed.value["created"], true);
    assert!(work.get_receipt("after-lookups").unwrap().is_some());
}

#[test]
fn test_run_002_limits_guest_execution_time() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let read = vault.session("limits", Mode::Read);
    let mut runtime = Runtime::new().expect("open Monty 1.7.0 pool");
    let source = "total = 0\nfor i in range(10_000_000):\n    total += i\ntotal";
    let limits = Limits {
        max_guest_time: Duration::from_millis(10),
        ..Limits::default()
    };
    let error = runtime
        .execute(&read, source, Map::new(), limits)
        .expect_err("guest execution-time budget");
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert_eq!(error.details["resource"], "time");
    let allowed = runtime
        .execute(&read, source, Map::new(), Limits::default())
        .expect("same computation fits the default time budget after a timeout");
    assert_eq!(allowed.value, 49_999_995_000_000_i64);
}
