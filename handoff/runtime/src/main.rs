//! Source-reviewed compile target, NOT compiled or executed in this handoff.
//! Its fixture functions are deliberately separate from the product API.
//! See README.md for the exact verification boundary and next commands.

use std::{error::Error, io, path::PathBuf, process::Command, time::Duration};

use monty_pool::{Checkout, Pool, PoolConfig, PoolError, ReplConfig, ResumeValue, TurnEvent, on_print_sync};
use monty_types::{
    CallArgs, ExcType, IMPORT_CALL, IMPORT_STUBS_CALL, MONTY_VERSION, MontyException,
    MontyObject, MontyUuid, NamedValues, ResourceLimits,
};

type AnyError = Box<dyn Error + Send + Sync>;
const MODULE: &str = "ctx";
const MODULE_STUB: &str = include_str!("../scripts/ctx_fixture.pyi");

fn text(value: &str) -> MontyObject {
    MontyObject::string(value)
}

fn dict<const N: usize>(pairs: [(&str, MontyObject); N]) -> MontyObject {
    MontyObject::dict(pairs.into_iter().map(|(key, value)| (text(key), value)))
}

fn exception(kind: ExcType, message: &str) -> ResumeValue {
    ResumeValue::Error(MontyException::new(kind, Some(message.to_owned())))
}

#[derive(Default)]
struct HostFixture {
    record: Option<MontyObject>,
    reads: usize,
    calls: usize,
    stub_requests: usize,
}

impl HostFixture {
    fn module(&self) -> MontyObject {
        // A fixed UUID is sufficient for this isolated, single-module fixture.
        // Product module identities belong to the host invocation, not the guest.
        MontyObject::module(
            MODULE,
            MontyUuid::from_u128(1),
            [
                (text("fixture_add_observation"), MontyObject::function("fixture.add_observation", None)),
                (text("fixture_read_record"), MontyObject::function("fixture.read_record", None)),
            ],
        )
    }

    fn call(&mut self, name: &str, args: &CallArgs) -> ResumeValue {
        self.calls += 1;
        if args.args().len() != 1 || args.kwargs().len() != 0 {
            return exception(ExcType::TypeError, "expected one positional argument");
        }
        let Some(value) = args.arg(0).and_then(|arg| arg.as_str()) else {
            return exception(ExcType::TypeError, "expected a string argument");
        };
        match name {
            "fixture.add_observation" if value.len() <= 4096 => {
                // Synthetic stamp, ID and provenance: no SQLite service is implemented here.
                // The caller cannot supply these host-owned fields.
                let record = dict([
                    ("id", text("obs_fixture")),
                    ("kind", text("observation")),
                    ("body", text(value)),
                    ("revision", MontyObject::int(1)),
                    ("created_at", text("2000-01-01T00:00:00Z")),
                    ("tags", MontyObject::list([text("smoke")])),
                    ("provenance", dict([
                        ("source", dict([
                            ("id", text("src_fixture")),
                            ("revision", MontyObject::int(1)),
                        ])),
                    ])),
                ]);
                self.record = Some(record.clone());
                ResumeValue::Return(record)
            }
            "fixture.add_observation" => exception(ExcType::ValueError, "fixture body exceeds 4096 bytes"),
            "fixture.read_record" if value == "obs_fixture" => match &self.record {
                Some(record) => {
                    self.reads += 1;
                    ResumeValue::Return(record.clone())
                }
                None => exception(ExcType::KeyError, "fixture record has not been created"),
            },
            "fixture.read_record" => exception(ExcType::KeyError, "unknown fixture record"),
            _ => ResumeValue::NotFound,
        }
    }

    fn os_call(&mut self, name: &str, args: &CallArgs) -> ResumeValue {
        match name {
            IMPORT_CALL => {
                if args.arg(0).and_then(|arg| arg.as_str()) == Some(MODULE) {
                    ResumeValue::Return(self.module())
                } else {
                    ResumeValue::NotFound
                }
            }
            IMPORT_STUBS_CALL => {
                self.stub_requests += 1;
                let Some(names) = args.arg(0).and_then(|arg| arg.items()) else {
                    return exception(ExcType::TypeError, "expected a module-name list");
                };
                let mut pairs = Vec::with_capacity(names.len());
                for name in names {
                    let Some(name) = name.as_str() else {
                        return exception(ExcType::TypeError, "module name must be a string");
                    };
                    pairs.push((text(name), if name == MODULE { text(MODULE_STUB) } else { MontyObject::none() }));
                }
                ResumeValue::Return(MontyObject::dict(pairs))
            }
            // No filesystem mount, network bridge, environment access or generic OS fallback.
            // Filesystem calls receive Monty's normal PermissionError for an unhandled call.
            _ => ResumeValue::NotHandled,
        }
    }
}

async fn drive(
    checkout: &mut Checkout,
    code: &str,
    inputs: NamedValues,
    fixture: &mut HostFixture,
) -> Result<MontyObject, PoolError> {
    // Discard guest printing in this small probe instead of retaining unbounded output.
    let mut on_print = on_print_sync(|_stream, _chunk| {});
    let mut event = checkout.feed(code, inputs, vec![], false, &mut on_print).await?;
    loop {
        event = match event {
            TurnEvent::Complete(value) => return Ok(value),
            TurnEvent::FunctionCall { function_name, args, object_id, .. } => {
                let answer = if object_id.is_some() {
                    exception(ExcType::TypeError, "host objects are not exposed")
                } else {
                    fixture.call(&function_name, &args)
                };
                checkout.resume(answer, &mut on_print).await?
            }
            TurnEvent::OsCall { function_name, args, .. } => {
                checkout.resume(fixture.os_call(&function_name, &args), &mut on_print).await?
            }
            TurnEvent::NameLookup { .. } => {
                checkout.resume_name_lookup(None::<MontyObject>, &mut on_print).await?
            }
            TurnEvent::ResolveFutures { pending_call_ids, .. } => {
                let answers = pending_call_ids.into_iter().map(|id| {
                    (id, exception(ExcType::RuntimeError, "async callbacks are not exposed"))
                }).collect();
                checkout.resume_futures(answers, &mut on_print).await?
            }
        };
    }
}

async fn run_once(
    pool: &Pool,
    script_name: &str,
    code: &str,
    type_check: bool,
    fixture: &mut HostFixture,
) -> Result<MontyObject, AnyError> {
    let repl = ReplConfig {
        script_name: script_name.to_owned(),
        type_check,
        // Inputs are real bound values, with matching declarations for the checker.
        type_check_stubs: Some("args: dict[str, str]\n".to_owned()),
        limits: Some(ResourceLimits {
            max_memory: Some(32 * 1024 * 1024),
            max_feed_duration: Some(Duration::from_secs(2)),
            max_turn_duration: Some(Duration::from_secs(1)),
            max_recursion_depth: 100,
            max_suspensions: 32,
            max_total_sleep: Some(Duration::ZERO),
            ..ResourceLimits::default()
        }),
        ..ReplConfig::default()
    };
    let mut inputs = NamedValues::new();
    inputs.push("args", dict([("body", text("## Evidence\nA synthetic observation.\n"))]));
    let mut checkout = pool.checkout(&repl).await?;
    let result = tokio::time::timeout(
        Duration::from_secs(10),
        drive(&mut checkout, code, inputs, fixture),
    ).await;
    match result {
        Ok(Ok(value)) => {
            checkout.finish().await?;
            Ok(value)
        }
        Ok(Err(error)) => {
            let _exit_status = checkout.terminate().await;
            Err(error.into())
        }
        Err(_) => {
            let exit_status = checkout.terminate().await;
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("invocation deadline exceeded; worker exit confirmed: {}", exit_status.is_some()),
            ).into())
        }
    }
}

fn is_runtime_error(error: &AnyError, kind: ExcType) -> bool {
    matches!(error.downcast_ref::<PoolError>(), Some(PoolError::Runtime(error)) if error.exc_type() == kind)
}

#[tokio::main]
async fn main() -> Result<(), AnyError> {
    let worker = PathBuf::from(std::env::args_os().nth(1).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "usage: context-vault-monty-boundary-spike /absolute/path/to/monty")
    })?);
    if !worker.is_absolute() || !worker.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "worker must be an existing absolute file path").into());
    }
    let version = Command::new(&worker).arg("--version").output()?;
    if !version.status.success()
        || String::from_utf8_lossy(&version.stdout).trim() != format!("monty-runtime {MONTY_VERSION}")
    {
        return Err(io::Error::other("worker version does not match pinned Rust boundary crates").into());
    }

    let mut config = PoolConfig::subprocess(worker);
    config.min_processes = 1;
    config.max_processes = 1;
    config.request_timeout = Some(Duration::from_secs(5));
    config.checkout_timeout = Some(Duration::from_secs(5));
    config.max_decode_bytes = 8 * 1024 * 1024;
    config.max_checkouts_per_worker = Some(1);
    let pool = Pool::new(config).await?;

    let mut fixture = HostFixture::default();
    let result = run_once(&pool, "roundtrip.py", include_str!("../scripts/roundtrip.py"), true, &mut fixture).await?;
    assert_eq!(result.as_ref().as_str(), Some("roundtrip-ok"));
    assert_eq!(fixture.calls, 2);
    assert_eq!(fixture.reads, 1);
    assert!(fixture.stub_requests > 0);
    println!("PASS host module, stubs, declared input and plain nested values");

    let mut fixture = HostFixture::default();
    run_once(&pool, "fresh_a.py", "session_secret = 42\n42", false, &mut fixture).await?;
    let error = run_once(&pool, "fresh_b.py", "session_secret", false, &mut fixture).await.unwrap_err();
    assert!(is_runtime_error(&error, ExcType::NameError));
    println!("PASS new invocation does not inherit Python globals");

    let mut fixture = HostFixture::default();
    let code = "import ctx\nctx.fixture_add_observation(17)";
    let error = run_once(&pool, "bad_type.py", code, true, &mut fixture).await.unwrap_err();
    assert!(matches!(error.downcast_ref::<PoolError>(), Some(PoolError::Typing(_))));
    assert_eq!(fixture.calls, 0);
    println!("PASS stub type error rejected before the host mutation callback");

    let error = run_once(&pool, "host_validation.py", code, false, &mut fixture).await.unwrap_err();
    assert!(is_runtime_error(&error, ExcType::TypeError));
    assert!(fixture.record.is_none());
    println!("PASS host validates even when type checking is disabled");

    let error = run_once(
        &pool, "denied_fs.py", "open('/__vault_smoke_host_access_denied__', 'r').read()", false, &mut fixture,
    ).await.unwrap_err();
    assert!(is_runtime_error(&error, ExcType::PermissionError));
    println!("PASS filesystem request has no host fallback");

    pool.close().await;
    Ok(())
}
