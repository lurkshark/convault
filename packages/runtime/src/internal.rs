use std::collections::HashMap;
use std::env;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use monty_pool::{
    Pool, PoolConfig, PoolError, PrintFuture, ReplConfig, ResumeValue, TurnEvent, on_print_sync,
};
use monty_types::{
    DEFAULT_MAX_SUSPENSIONS, ExcType, IMPORT_CALL, IMPORT_STUBS_CALL, MONTY_VERSION,
    NameLookupResult, OsPolicy, PrintStream, ResourceLimits, SleepMode,
};
use serde_json::{Map, Value, json};
use vault::VaultSession;

use crate::execution_report::{CommitLog, report};
use crate::{
    Execution, ExecutionError, ExecutionReport, InvocationMetadata, InvocationReport, Limits,
};

mod builtins;
mod context;
mod procedures;
pub(super) mod signatures;
mod values;

const POOL_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_STDOUT_BYTES: usize = 256 * 1024;

pub(super) struct Runtime {
    pool: Pool,
    executor: Option<tokio::runtime::Runtime>,
}

impl Runtime {
    pub(super) fn new() -> Result<Self, ExecutionError> {
        let binary = worker_binary()?;
        let executor = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| failure("WORKER_ERROR", error.to_string()))?;
        let mut config = PoolConfig::subprocess(binary);
        // A top-level session may suspend while one fresh procedure session runs.
        config.max_processes = 2;
        config.checkout_timeout = Some(POOL_TIMEOUT);
        let pool = block_on(&executor, Pool::new(config)).map_err(|error| {
            let code = match error {
                PoolError::Spawn(_) => "WORKER_MISSING",
                _ => "WORKER_ERROR",
            };
            failure(code, error.to_string())
        });
        match pool {
            Ok(pool) => Ok(Self {
                pool,
                executor: Some(executor),
            }),
            Err(error) => {
                executor.shutdown_background();
                Err(error)
            }
        }
    }

    pub(super) fn execute(
        &mut self,
        session: &VaultSession<'_>,
        source: &str,
        args: Map<String, Value>,
        limits: Limits,
    ) -> Result<Execution, ExecutionError> {
        self.execute_with_receipts(session, source, args, limits)
            .result
    }

    pub(super) fn execute_with_receipts(
        &mut self,
        session: &VaultSession<'_>,
        source: &str,
        args: Map<String, Value>,
        limits: Limits,
    ) -> ExecutionReport {
        self.invoke(session, Program::Source(source), args, limits)
            .execution
    }

    pub(super) fn invoke(
        &mut self,
        session: &VaultSession<'_>,
        program: Program<'_>,
        args: Map<String, Value>,
        limits: Limits,
    ) -> InvocationReport {
        let start = Instant::now();
        let invocation = Invocation {
            deadline: start
                .checked_add(limits.max_guest_time)
                .unwrap_or_else(|| start + Duration::from_secs(u32::MAX.into())),
            commits: CommitLog::default(),
            limits,
            id: invocation_id(),
        };
        let executor = self.executor.as_ref().expect("runtime has an executor");
        let mut state = ExecutionState {
            output: CapturedOutput {
                stdout: String::new(),
                remaining: limits.max_memory_bytes,
                exhausted: None,
            },
            host_calls: 0,
            returned_bytes: 0,
            procedures: Vec::new(),
        };
        let on_commit = |receipt| invocation.commits.record(receipt);
        let session = session.with_invocation(invocation.deadline, &on_commit);
        let result = block_on(executor, async {
            tokio::time::timeout_at(invocation.deadline.into(), async {
                check_deadline(invocation.deadline)?;
                match program {
                    Program::Source(source) => {
                        run(
                            &self.pool,
                            &session,
                            source,
                            args,
                            &invocation,
                            &mut state,
                            false,
                        )
                        .await
                    }
                    Program::Saved {
                        alias,
                        expected_revision,
                    } => {
                        run_procedure(
                            &self.pool,
                            &session,
                            alias,
                            args,
                            expected_revision,
                            &invocation,
                            &mut state,
                        )
                        .await
                    }
                }
            })
            .await
            .unwrap_or_else(|_| Err(time_error()))
        });
        let result = state.output.check_limit().and(result);
        let mut result_bytes = 0;
        let result = match result {
            Ok((value, bytes)) => {
                result_bytes = bytes;
                Ok(Execution {
                    stdout: state.output.stdout,
                    value,
                })
            }
            Err(mut error) => {
                error.stdout = state.output.stdout;
                Err(error)
            }
        };
        InvocationReport {
            execution: report(result, invocation.commits.into_receipts()),
            metadata: InvocationMetadata {
                invocation_id: invocation.id,
                procedures: state.procedures,
                host_calls: state.host_calls,
                returned_bytes: state.returned_bytes,
                result_bytes,
            },
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // Tokio's ordinary drop can block and panic inside an async caller.
        if let Some(executor) = self.executor.take() {
            executor.shutdown_background();
        }
    }
}

fn block_on<F>(executor: &tokio::runtime::Runtime, future: F) -> F::Output
where
    F: Future + Send,
    F::Output: Send,
{
    if tokio::runtime::Handle::try_current().is_ok() {
        return std::thread::scope(|scope| {
            scope
                .spawn(|| executor.block_on(future))
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        });
    }
    executor.block_on(future)
}

fn worker_binary() -> Result<PathBuf, ExecutionError> {
    let binary = if let Some(configured) = env::var_os("MONTY_BINARY") {
        let path = PathBuf::from(configured);
        executable_path(&path).ok_or_else(|| {
            failure(
                "WORKER_MISSING",
                format!("MONTY_BINARY is unavailable: {}", path.display()),
            )
        })?
    } else {
        let worker = format!("monty{}", env::consts::EXE_SUFFIX);
        env::var_os("PATH")
            .and_then(|path| {
                env::split_paths(&path)
                    .find_map(|directory| executable_path(&directory.join(&worker)))
            })
            .ok_or_else(|| failure("WORKER_MISSING", "Monty worker was not found on PATH"))?
    };
    let version = Command::new(&binary)
        .arg("--version")
        .output()
        .map_err(|error| {
            failure(
                "WORKER_MISSING",
                format!("cannot run {}: {error}", binary.display()),
            )
        })?;
    let expected = format!("monty-runtime {MONTY_VERSION}");
    let reported = String::from_utf8_lossy(&version.stdout);
    if !version.status.success() || reported.trim() != expected {
        return Err(failure(
            "WORKER_VERSION_MISMATCH",
            format!(
                "{} must report {expected}, got {:?} ({})",
                binary.display(),
                reported.trim(),
                version.status
            ),
        ));
    }
    Ok(binary)
}

fn executable_path(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    let metadata = path.metadata().ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    metadata.is_file().then_some(path)
}

pub(super) enum Program<'a> {
    Source(&'a str),
    Saved {
        alias: &'a str,
        expected_revision: Option<u64>,
    },
}

fn invocation_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{:x}-{timestamp:x}-{sequence:x}", std::process::id())
}

async fn run_procedure(
    pool: &Pool,
    session: &VaultSession<'_>,
    alias: &str,
    args: Map<String, Value>,
    expected_revision: Option<u64>,
    invocation: &Invocation,
    state: &mut ExecutionState,
) -> Result<(Value, usize), ExecutionError> {
    let procedure = procedures::resolve(session, alias, expected_revision)?;
    let summary = procedure.summary;
    state.procedures.push(crate::ResolvedProcedure {
        alias: summary.alias,
        revision: summary.revision,
        source_hash: summary.source_hash,
    });
    let args = Value::Object(args);
    vault::validate_procedure_args(&summary.parameters, &args).map_err(context::vault_error)?;
    let Value::Object(args) = args else {
        unreachable!()
    };
    let session = session.with_procedure_mode(summary.mode);
    run(
        pool,
        &session,
        &procedure.code,
        args,
        invocation,
        state,
        true,
    )
    .await
}

async fn run(
    pool: &Pool,
    session: &VaultSession<'_>,
    source: &str,
    args: Map<String, Value>,
    invocation: &Invocation,
    state: &mut ExecutionState,
    in_procedure: bool,
) -> Result<(Value, usize), ExecutionError> {
    let deadline = invocation.deadline;
    check_deadline(deadline)?;
    // Imports and unresolved names suspend without spending a host call.
    let max_suspensions = invocation
        .limits
        .max_host_calls
        .saturating_add(DEFAULT_MAX_SUSPENSIONS);
    let config = ReplConfig {
        limits: Some(
            ResourceLimits::default()
                .max_memory(
                    invocation
                        .limits
                        .max_memory_bytes
                        .min(state.output.remaining),
                )
                .max_feed_duration(deadline.saturating_duration_since(Instant::now()))
                .max_suspensions(max_suspensions),
        ),
        print_flush_interval: Some(Duration::ZERO),
        os_policy: OsPolicy {
            sleep: SleepMode::CallHost,
            ..OsPolicy::default()
        },
        ..ReplConfig::default()
    };
    let inputs = vec![("args".to_owned(), values::from_json(Value::Object(args)))];
    let mut checkout = pool.checkout(&config).await.map_err(worker_error)?;
    check_deadline(deadline)?;
    let mut diagnostics = HashMap::new();
    let host = context::Host {
        id: &invocation.id,
        commits: &invocation.commits,
    };
    let mut event = checkout
        .feed(source, inputs, vec![], false, &mut state.output.sink())
        .await;
    loop {
        state.output.check_limit()?;
        check_deadline(deadline)?;
        let response = match event
            .map_err(|error| guest_error(error, &mut diagnostics, max_suspensions))?
        {
            TurnEvent::Complete(value) => {
                let value = values::to_json(value.as_ref(), state.output.remaining)?;
                check_deadline(deadline)?;
                tokio::time::timeout(POOL_TIMEOUT, checkout.finish())
                    .await
                    .map_err(|_| failure("WORKER_ERROR", "Monty worker reset timed out"))?
                    .map_err(worker_error)?;
                check_deadline(deadline)?;
                return Ok(value);
            }
            TurnEvent::FunctionCall {
                function_name,
                args,
                object_id: None,
                ..
            } => {
                state.before_call(invocation.limits)?;
                if function_name == context::RUN_PROCEDURE {
                    let result = if in_procedure {
                        Err(vault::VaultError::CapabilityDenied {
                            operation: "run_procedure",
                        }
                        .into())
                    } else {
                        match context::procedure_call(&args, state.output.remaining) {
                            Ok((alias, args, expected_revision)) => Box::pin(run_procedure(
                                pool,
                                session,
                                &alias,
                                args,
                                expected_revision,
                                invocation,
                                state,
                            ))
                            .await
                            .map(|(value, _)| value)
                            .map_err(Into::into),
                            Err(error) => Err(error),
                        }
                    };
                    context::response(
                        &function_name,
                        result,
                        &mut diagnostics,
                        &mut state.output.remaining,
                    )?
                } else {
                    context::call(
                        session,
                        &host,
                        &function_name,
                        &args,
                        &mut diagnostics,
                        &mut state.output.remaining,
                    )?
                }
            }
            TurnEvent::OsCall {
                function_name,
                args,
                ..
            } => match function_name.as_str() {
                IMPORT_CALL if args.arg(0).and_then(|name| name.as_str()) == Some("context") => {
                    (ResumeValue::Return(context::module()), 0)
                }
                IMPORT_CALL | IMPORT_STUBS_CALL => (ResumeValue::NotHandled, 0),
                _ => {
                    state.before_call(invocation.limits)?;
                    context::os_call(
                        session,
                        &host,
                        &function_name,
                        &args,
                        &mut diagnostics,
                        &mut state.output.remaining,
                    )?
                }
            },
            TurnEvent::NameLookup { .. } => {
                event = checkout
                    .resume_name_lookup(NameLookupResult::Undefined, &mut state.output.sink())
                    .await;
                continue;
            }
            _ => return Err(failure("GUEST_ERROR", "unsupported Monty suspension")),
        };
        check_deadline(deadline)?;
        let (response, bytes) = response;
        state.returned_bytes = state.returned_bytes.saturating_add(bytes);
        event = checkout.resume(response, &mut state.output.sink()).await;
    }
}

struct Invocation {
    deadline: Instant,
    id: String,
    commits: CommitLog,
    limits: Limits,
}

struct ExecutionState {
    output: CapturedOutput,
    host_calls: usize,
    returned_bytes: usize,
    procedures: Vec<crate::ResolvedProcedure>,
}

impl ExecutionState {
    fn before_call(&mut self, limits: Limits) -> Result<(), ExecutionError> {
        if self.host_calls == limits.max_host_calls {
            return Err(limit_error("host_calls", "host call limit exceeded"));
        }
        self.host_calls += 1;
        Ok(())
    }
}

struct CapturedOutput {
    stdout: String,
    remaining: usize,
    exhausted: Option<&'static str>,
}

impl CapturedOutput {
    fn check_limit(&self) -> Result<(), ExecutionError> {
        match self.exhausted {
            Some(resource) => Err(limit_error(
                resource,
                "captured stdout exceeded its byte limit",
            )),
            None => Ok(()),
        }
    }

    fn sink(&mut self) -> impl FnMut(PrintStream, &str) -> PrintFuture + Send + '_ {
        on_print_sync(|stream, chunk| {
            if stream != PrintStream::Stdout || self.exhausted.is_some() {
                return;
            }
            let remaining_stdout = MAX_STDOUT_BYTES - self.stdout.len();
            let exhausted_resource = if remaining_stdout <= self.remaining {
                "stdout"
            } else {
                "memory"
            };
            let end = chunk.floor_char_boundary(remaining_stdout.min(self.remaining));
            self.stdout.push_str(&chunk[..end]);
            self.remaining -= end;
            if end != chunk.len() {
                self.exhausted = Some(exhausted_resource);
            }
        })
    }
}

fn guest_error(
    error: PoolError,
    diagnostics: &mut HashMap<String, ExecutionError>,
    max_suspensions: usize,
) -> ExecutionError {
    match error {
        PoolError::Timeout { .. } | PoolError::CpuLimit { .. } => {
            limit_error("time", error.to_string())
        }
        PoolError::Runtime(exception) => {
            let message = exception.message().unwrap_or_default();
            match exception.exc_type() {
                ExcType::MemoryError
                    if message.starts_with("memory limit exceeded:")
                        || message == "the worker exceeded its memory limit and was terminated" =>
                {
                    limit_error("memory", message)
                }
                ExcType::TimeoutError if message.starts_with("feed time limit exceeded:") => {
                    limit_error("time", message)
                }
                ExcType::RuntimeError => {
                    if let Some(error) = diagnostics.remove(message) {
                        error
                    } else if message == format!("suspension limit {max_suspensions} exceeded") {
                        limit_error("host_calls", message)
                    } else {
                        failure("GUEST_ERROR", exception.to_string())
                    }
                }
                _ => failure("GUEST_ERROR", exception.to_string()),
            }
        }
        PoolError::Typing(message) => failure("GUEST_ERROR", message),
        _ => worker_error(error),
    }
}

fn worker_error(error: PoolError) -> ExecutionError {
    failure("WORKER_ERROR", error.to_string())
}

fn failure(code: &'static str, message: impl Into<String>) -> ExecutionError {
    ExecutionError {
        code,
        message: message.into(),
        details: Map::new(),
        stdout: String::new(),
    }
}

pub(super) fn limit_error(resource: &'static str, message: impl Into<String>) -> ExecutionError {
    let mut error = failure("LIMIT_EXCEEDED", message);
    error.details.insert("resource".into(), json!(resource));
    error
}

fn time_error() -> ExecutionError {
    limit_error("time", "invocation wall time exceeded its limit")
}

fn check_deadline(deadline: Instant) -> Result<(), ExecutionError> {
    if Instant::now() >= deadline {
        return Err(time_error());
    }
    Ok(())
}
