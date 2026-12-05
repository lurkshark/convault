use std::{
    collections::BTreeMap,
    fs,
    future::{Future, pending, poll_fn, ready},
    io,
    path::Path,
    process::Stdio,
    task::Poll,
    time::Duration,
};

use monty_pool::{
    Checkout, OnPrint, Pool, PoolConfig, PoolError, PrintFuture, ReplConfig, ResumeValue, TurnEvent,
};
use monty_types::{
    CallArgs, ExcType, IMPORT_CALL, IMPORT_STUBS_CALL, MONTY_VERSION, MontyException, MontyObject,
    MontyUuid, NamedValues, ResourceLimits,
};
use serde_json::{Value, json};
use tokio::{
    io::AsyncReadExt,
    process::Command,
    sync::Notify,
    task::yield_now,
    time::{Instant, sleep, timeout},
};

use crate::{
    FixtureError, FixtureErrorKind, FixtureInterruption, FixtureLimit, FixtureLimits,
    FixtureOperations,
    limits::{
        ExecutionError, HostWork, categorized_error, charge, check_input, limit_error,
        operation_reply, result_to_json,
    },
};

const MODULE: &str = "ctx";
const MODULE_STUB: &str = include_str!("../../../handoff/runtime/scripts/ctx_fixture.pyi");
const ADD_OBSERVATION: &str = "fixture.add_observation";
const READ_RECORD: &str = "fixture.read_record";
const RECORD_ID: &str = "obs_fixture";
const MAX_WORKER_VERSION_BYTES: usize = 256;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const INVOCATION_TIMEOUT: Duration = Duration::from_secs(10);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
const FIXTURE_MEMORY: usize = 32 * 1024 * 1024;

pub(super) async fn run_fixture(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    limits: FixtureLimits,
    invocation_timeout: Option<Duration>,
    interrupt: impl Future<Output = ()> + Send,
) -> Result<Value, FixtureError> {
    run_with_operations(
        worker,
        source,
        args,
        type_check,
        limits,
        &mut Fixture::default(),
        (invocation_timeout, interrupt),
    )
    .await
}

pub(super) async fn run_with_operations(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    limits: FixtureLimits,
    operations: &mut dyn FixtureOperations,
    (invocation_timeout, interrupt): (Option<Duration>, impl Future<Output = ()> + Send),
) -> Result<Value, FixtureError> {
    let worker_error = |source| FixtureError::Worker {
        path: worker.to_owned(),
        source,
    };
    validate_worker(worker).await.map_err(worker_error)?;
    check_input(source, args, limits).map_err(FixtureError::Execution)?;

    let mut config = PoolConfig::subprocess(worker);
    // Each invocation owns its pool and needs only the worker it checks out.
    config.min_processes = 0;
    config.max_processes = 1;
    config.request_timeout = Some(REQUEST_TIMEOUT);
    config.checkout_timeout = Some(REQUEST_TIMEOUT);
    config.max_decode_bytes = 8 * 1024 * 1024;
    let pool = Pool::new(config)
        .await
        .map_err(|error| worker_error(io::Error::other(error)))?;

    let repl = ReplConfig {
        script_name: "fixture.py".into(),
        type_check,
        type_check_stubs: Some("args: dict[str, str]\n".into()),
        limits: Some(ResourceLimits {
            max_memory: Some(FIXTURE_MEMORY),
            max_feed_duration: Some(Duration::from_secs(2)),
            max_turn_duration: Some(Duration::from_secs(1)),
            max_recursion_depth: 100,
            max_suspensions: 32,
            max_total_sleep: Some(Duration::ZERO),
            ..ResourceLimits::default()
        }),
        ..ReplConfig::default()
    };
    let result = match pool.checkout(&repl).await {
        Ok(checkout) => execute(
            checkout,
            source,
            args,
            limits,
            operations,
            invocation_timeout,
            interrupt,
        )
        .await
        .map_err(FixtureError::Execution),
        Err(error) => Err(worker_error(io::Error::other(error))),
    };
    let _ = timeout(CLEANUP_TIMEOUT, pool.close()).await;
    result
}

async fn validate_worker(worker: &Path) -> io::Result<()> {
    if !worker.is_absolute() || !fs::metadata(worker)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected an absolute path to a worker executable",
        ));
    }

    let mut child = Command::new(worker)
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    // Read one extra byte to detect overflow without waiting for EOF.
    let mut stdout = child
        .stdout
        .take()
        .expect("worker version stdout is piped")
        .take((MAX_WORKER_VERSION_BYTES + 1) as u64);
    let mut response = Vec::new();
    let status = timeout(REQUEST_TIMEOUT, async {
        stdout.read_to_end(&mut response).await?;
        if response.len() > MAX_WORKER_VERSION_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("worker --version stdout exceeds {MAX_WORKER_VERSION_BYTES} bytes"),
            ));
        }
        child.wait().await
    })
    .await
    .unwrap_or_else(|_| {
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "worker --version timed out",
        ))
    });
    drop(stdout);
    if status.is_err() {
        let _ = timeout(CLEANUP_TIMEOUT, child.kill()).await;
    }
    let status = status?;
    let expected = format!("monty-runtime {MONTY_VERSION}");
    let version = String::from_utf8_lossy(&response);
    if !status.success() || version.trim() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "expected {expected:?} from --version, got {:?} ({status})",
                version.trim()
            ),
        ));
    }
    Ok(())
}

async fn execute(
    mut checkout: Checkout,
    source: &str,
    args: &BTreeMap<String, String>,
    limits: FixtureLimits,
    operations: &mut dyn FixtureOperations,
    invocation_timeout: Option<Duration>,
    interrupt: impl Future<Output = ()> + Send,
) -> Result<Value, ExecutionError> {
    let deadline = sleep(invocation_timeout.unwrap_or(INVOCATION_TIMEOUT));
    let expires_at = deadline.deadline();
    tokio::pin!(deadline);
    let elapsed = poll_fn(|cx| {
        // The clock can pass the deadline before Tokio's timer driver runs.
        if Instant::now() >= expires_at {
            Poll::Ready(())
        } else {
            deadline.as_mut().poll(cx)
        }
    });

    let print_exceeded = Notify::new();
    let mut print_remaining = limits.max_print_bytes;
    let mut on_print = |_, text: &str| -> PrintFuture {
        if let Some(remaining) = print_remaining.checked_sub(text.len()) {
            print_remaining = remaining;
            Box::pin(ready(()))
        } else {
            print_exceeded.notify_one();
            // Stop reading this turn so the host can discard the checkout immediately.
            Box::pin(pending())
        }
    };
    let result = tokio::select! {
        biased;
        () = interrupt => {
            return Err(interrupt_checkout(checkout, FixtureInterruption::Requested).await);
        }
        () = elapsed => {
            if invocation_timeout.is_some() {
                return Err(interrupt_checkout(checkout, FixtureInterruption::Deadline).await);
            }
            Err(limit_error(FixtureLimit::GuestExecution))
        }
        () = print_exceeded.notified() => Err(limit_error(FixtureLimit::PrintBytes)),
        result = async {
            let result = async {
                let inputs = bind_inputs(args).await;
                yield_now().await;
                let value = drive(
                    &mut checkout, source, inputs, limits.max_fixture_calls, operations, &mut on_print,
                ).await?;
                result_to_json(value.as_ref(), limits).await
            }.await;
            // Check for cancellation after the last batch of host work, even if it returned an error.
            yield_now().await;
            result
        } => result,
    };

    match result {
        Ok(value) => {
            timeout(CLEANUP_TIMEOUT, checkout.finish())
                .await
                .map_err(|_| limit_error(FixtureLimit::GuestExecution))??;
            Ok(value)
        }
        Err(error) => {
            discard_checkout(checkout).await;
            Err(error)
        }
    }
}

async fn bind_inputs(args: &BTreeMap<String, String>) -> NamedValues {
    let mut work = HostWork::default();
    let mut pairs = Vec::new();
    for (key, value) in args {
        work.item().await;
        let key = MontyObject::string(work.copy_string(key).await);
        let value = MontyObject::string(work.copy_string(value).await);
        pairs.push((key, value));
    }
    let mut inputs = NamedValues::new();
    inputs.push("args", MontyObject::dict(pairs));
    inputs
}

async fn interrupt_checkout(checkout: Checkout, reason: FixtureInterruption) -> ExecutionError {
    let worker_exit_confirmed = discard_checkout(checkout).await;
    let message = match reason {
        FixtureInterruption::Requested => "fixture invocation interrupted by caller",
        FixtureInterruption::Deadline => "fixture invocation deadline elapsed",
    };
    categorized_error(
        FixtureErrorKind::Interrupted {
            reason,
            worker_exit_confirmed,
        },
        message,
    )
}

async fn discard_checkout(checkout: Checkout) -> bool {
    timeout(CLEANUP_TIMEOUT, checkout.terminate())
        .await
        .is_ok_and(|status| status.is_some())
}

async fn drive(
    checkout: &mut Checkout,
    source: &str,
    inputs: NamedValues,
    mut calls_remaining: usize,
    operations: &mut dyn FixtureOperations,
    on_print: OnPrint<'_>,
) -> Result<MontyObject, ExecutionError> {
    let mut event = checkout
        .feed(source, inputs, vec![], false, on_print)
        .await?;
    loop {
        // A worker reply may be ready in the same poll as the preceding request.
        yield_now().await;
        event = match event {
            TurnEvent::Complete(value) => return Ok(value),
            TurnEvent::FunctionCall {
                function_name,
                args,
                object_id,
                ..
            } => {
                charge(&mut calls_remaining, 1, FixtureLimit::FixtureCalls)?;
                let answer = if object_id.is_some() {
                    Err("host objects are not exposed")
                } else {
                    FixtureCall::parse(&function_name, &args)
                };
                match answer {
                    Ok(None) => checkout
                        .resume(ResumeValue::NotFound, on_print)
                        .await
                        .map_err(|error| {
                            categorize_rejection(error, FixtureErrorKind::UnknownCallback, |exc| {
                                exc.exc_type() == ExcType::NameError
                            })
                        })?,
                    Ok(Some(call)) => {
                        let reply = call.reply(operations).await?;
                        yield_now().await;
                        checkout.resume(reply, on_print).await?
                    }
                    Err(message) => checkout
                        .resume(exception(ExcType::TypeError, message), on_print)
                        .await
                        .map_err(|error| {
                            categorize_rejection(error, FixtureErrorKind::CallbackType, |exc| {
                                exc.exc_type() == ExcType::TypeError
                                    && exc.message() == Some(message)
                            })
                        })?,
                }
            }
            TurnEvent::OsCall {
                function_name,
                args,
                ..
            } => {
                let answer = os_call(&function_name, &args).await;
                let denied = matches!(answer, ResumeValue::NotHandled);
                checkout.resume(answer, on_print).await.map_err(|error| {
                    categorize_rejection(error, FixtureErrorKind::HostAccessDenied, |exc| {
                        denied
                            && match exc.exc_type() {
                                ExcType::PermissionError => exc.message().is_some_and(|message| {
                                    message.starts_with("Permission denied: ")
                                }),
                                ExcType::RuntimeError => {
                                    let expected = format!(
                                        "'{function_name}' is not supported in this environment"
                                    );
                                    exc.message() == Some(expected.as_str())
                                }
                                _ => false,
                            }
                    })
                })?
            }
            TurnEvent::NameLookup { .. } => checkout.resume_name_lookup(None, on_print).await?,
            TurnEvent::ResolveFutures {
                pending_call_ids, ..
            } => {
                let mut work = HostWork::default();
                let mut answers = Vec::with_capacity(pending_call_ids.len());
                for id in pending_call_ids {
                    work.item().await;
                    answers.push((
                        id,
                        exception(ExcType::RuntimeError, "async callbacks are not exposed"),
                    ));
                }
                checkout.resume_futures(answers, on_print).await?
            }
        };
    }
}

fn categorize_rejection(
    error: PoolError,
    kind: FixtureErrorKind,
    matches_rejection: impl FnOnce(&MontyException) -> bool,
) -> ExecutionError {
    // A guest can catch a rejection and explicitly raise its own exception during the
    // same resume. Monty marks the explicit raise in the innermost traceback frame.
    if let PoolError::Runtime(exception) = &error
        && exception
            .traceback()
            .last()
            .is_some_and(|frame| !frame.hide_caret)
        && matches_rejection(exception)
    {
        return categorized_error(kind, error);
    }
    error.into()
}

enum FixtureCall<'a> {
    AddObservation(&'a str),
    ReadRecord(&'a str),
}

impl<'a> FixtureCall<'a> {
    fn parse(name: &str, args: &'a CallArgs) -> Result<Option<Self>, &'static str> {
        if !matches!(name, ADD_OBSERVATION | READ_RECORD) {
            return Ok(None);
        }
        if args.args().len() != 1 || args.kwargs().len() != 0 {
            return Err("expected one positional argument");
        }
        let Some(value) = args.arg(0).and_then(|arg| arg.as_str()) else {
            return Err("expected a string argument");
        };
        Ok(Some(if name == ADD_OBSERVATION {
            Self::AddObservation(value)
        } else {
            Self::ReadRecord(value)
        }))
    }

    async fn reply(
        self,
        operations: &mut dyn FixtureOperations,
    ) -> Result<ResumeValue, ExecutionError> {
        let (result, error_kind) = match self {
            Self::AddObservation(body) if body.len() <= 4096 => {
                (operations.add_observation(body), ExcType::ValueError)
            }
            Self::AddObservation(_) => {
                return Ok(exception(
                    ExcType::ValueError,
                    "fixture body exceeds 4096 bytes",
                ));
            }
            Self::ReadRecord(record_id) => (operations.read_record(record_id), ExcType::KeyError),
        };
        operation_reply(result, error_kind).await
    }
}

#[derive(Default)]
struct Fixture {
    record: Option<Value>,
}

impl FixtureOperations for Fixture {
    fn add_observation(&mut self, body: &str) -> Result<Value, String> {
        let record = json!({
            "id": RECORD_ID,
            "kind": "observation",
            "body": body,
            "revision": 1,
            "created_at": "2000-01-01T00:00:00Z",
            "tags": ["smoke"],
            "provenance": {"source": {"id": "src_fixture", "revision": 1}},
        });
        self.record = Some(record.clone());
        Ok(record)
    }

    fn read_record(&mut self, record_id: &str) -> Result<Value, String> {
        if record_id != RECORD_ID {
            return Err("unknown fixture record".into());
        }
        self.record
            .clone()
            .ok_or_else(|| "fixture record has not been created".into())
    }
}

async fn os_call(name: &str, args: &CallArgs) -> ResumeValue {
    match name {
        IMPORT_CALL if args.arg(0).and_then(|arg| arg.as_str()) == Some(MODULE) => {
            ResumeValue::Return(MontyObject::module(
                MODULE,
                MontyUuid::from_u128(1),
                [
                    (
                        MontyObject::string("fixture_add_observation"),
                        MontyObject::function(ADD_OBSERVATION, None),
                    ),
                    (
                        MontyObject::string("fixture_read_record"),
                        MontyObject::function(READ_RECORD, None),
                    ),
                ],
            ))
        }
        IMPORT_CALL => ResumeValue::NotFound,
        IMPORT_STUBS_CALL => {
            let Some(names) = args.arg(0).and_then(|arg| arg.items()) else {
                return exception(ExcType::TypeError, "expected a module-name list");
            };
            let mut work = HostWork::default();
            let mut stubs = Vec::with_capacity(names.len());
            for name in names {
                work.item().await;
                let Some(name) = name.as_str() else {
                    return exception(ExcType::TypeError, "module name must be a string");
                };
                let stub = if name == MODULE {
                    MontyObject::string(MODULE_STUB)
                } else {
                    MontyObject::none()
                };
                stubs.push((MontyObject::string(work.copy_string(name).await), stub));
            }
            ResumeValue::Return(MontyObject::dict(stubs))
        }
        _ => ResumeValue::NotHandled,
    }
}

fn exception(kind: ExcType, message: &str) -> ResumeValue {
    ResumeValue::Error(MontyException::new(kind, Some(message.into())))
}
