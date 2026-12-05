use std::collections::HashMap;
use std::env;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use monty_pool::{
    Pool, PoolConfig, PoolError, PrintFuture, ReplConfig, ResumeValue, TurnEvent, on_print_sync,
};
use monty_types::{
    DEFAULT_MAX_SUSPENSIONS, ExcType, IMPORT_CALL, MONTY_VERSION, NameLookupResult, OsPolicy,
    PrintStream, ResourceLimits, SleepMode,
};
use serde_json::{Map, Value, json};
use vault::VaultSession;

use crate::{Execution, ExecutionError, Limits};

mod context;
mod values;

const POOL_TIMEOUT: Duration = Duration::from_secs(5);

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
        config.max_processes = 1;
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
        let executor = self.executor.as_ref().expect("runtime has an executor");
        let mut output = CapturedOutput {
            stdout: String::new(),
            remaining: limits.max_memory_bytes,
            exhausted: false,
        };
        match block_on(
            executor,
            run(&self.pool, session, source, args, limits, &mut output),
        ) {
            Ok(value) => Ok(Execution {
                stdout: output.stdout,
                value,
            }),
            Err(mut error) => {
                error.stdout = output.stdout;
                Err(error)
            }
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

async fn run(
    pool: &Pool,
    session: &VaultSession<'_>,
    source: &str,
    args: Map<String, Value>,
    limits: Limits,
    output: &mut CapturedOutput,
) -> Result<Value, ExecutionError> {
    // Python imports and unresolved names also suspend. Keep a separate
    // backstop for those round trips so they do not spend a vault call.
    let max_suspensions = limits
        .max_host_calls
        .saturating_add(DEFAULT_MAX_SUSPENSIONS);
    let config = ReplConfig {
        limits: Some(
            ResourceLimits::default()
                .max_memory(limits.max_memory_bytes)
                .max_feed_duration(limits.max_guest_time)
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
    let mut host_calls = 0;
    let mut diagnostics = HashMap::new();
    let mut event = checkout
        .feed(source, inputs, vec![], false, &mut output.sink())
        .await;
    loop {
        if output.exhausted {
            return Err(limit_error(
                "memory",
                "captured stdout exceeded its memory budget",
            ));
        }
        event =
            match event.map_err(|error| guest_error(error, &mut diagnostics, max_suspensions))? {
                TurnEvent::Complete(value) => {
                    let value = values::to_json(value.as_ref(), output.remaining)?;
                    tokio::time::timeout(POOL_TIMEOUT, checkout.finish())
                        .await
                        .map_err(|_| failure("WORKER_ERROR", "Monty worker reset timed out"))?
                        .map_err(worker_error)?;
                    return Ok(value);
                }
                TurnEvent::FunctionCall {
                    function_name,
                    args,
                    object_id: None,
                    ..
                } => {
                    if host_calls == limits.max_host_calls {
                        return Err(limit_error("host_calls", "host call limit exceeded"));
                    }
                    host_calls += 1;
                    let response = context::call(
                        session,
                        &function_name,
                        &args,
                        &mut diagnostics,
                        &mut output.remaining,
                    )?;
                    checkout.resume(response, &mut output.sink()).await
                }
                TurnEvent::OsCall {
                    function_name,
                    args,
                    ..
                } => {
                    let response = if function_name == IMPORT_CALL
                        && args.arg(0).and_then(|name| name.as_str()) == Some("context")
                    {
                        ResumeValue::Return(context::module())
                    } else {
                        ResumeValue::NotHandled
                    };
                    checkout.resume(response, &mut output.sink()).await
                }
                TurnEvent::NameLookup { .. } => {
                    checkout
                        .resume_name_lookup(NameLookupResult::Undefined, &mut output.sink())
                        .await
                }
                _ => return Err(failure("GUEST_ERROR", "unsupported Monty suspension")),
            };
    }
}

struct CapturedOutput {
    stdout: String,
    remaining: usize,
    exhausted: bool,
}

impl CapturedOutput {
    fn sink(&mut self) -> impl FnMut(PrintStream, &str) -> PrintFuture + Send + '_ {
        on_print_sync(|stream, chunk| {
            if stream != PrintStream::Stdout || self.exhausted {
                return;
            }
            let end = chunk.floor_char_boundary(self.remaining);
            self.stdout.push_str(&chunk[..end]);
            self.remaining -= end;
            self.exhausted = end != chunk.len();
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

fn limit_error(resource: &'static str, message: impl Into<String>) -> ExecutionError {
    let mut error = failure("LIMIT_EXCEEDED", message);
    error.details.insert("resource".into(), json!(resource));
    error
}
