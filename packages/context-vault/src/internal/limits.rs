use std::{collections::BTreeMap, error::Error, fmt, future::pending, path::Path};

use monty_pool::PoolError;
use monty_types::{
    ExcType, MontyException, ObjectRef,
    unstable::{MontyNode, child, node},
};
use serde_json::{Number, Value};
use tokio::task::yield_now;

use crate::{FixtureError, FixtureErrorKind, FixtureLimit, FixtureLimits, internal};

// Keep the host's expansion bounds even when the caller raises its JSON limits.
const MAX_CONVERSION_BYTES: usize = 32 * 1024 * 1024;
const MAX_CONVERSION_DEPTH: usize = 127;
const HOST_WORK_BATCH: usize = 16 * 1024;

pub(super) type ExecutionError = Box<dyn Error + Send + Sync>;

pub(super) async fn run_fixture(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    limits: FixtureLimits,
) -> Result<Value, FixtureError> {
    internal::run_fixture(worker, source, args, type_check, limits, None, pending()).await
}

pub(super) fn check_input(
    source: &str,
    args: &BTreeMap<String, String>,
    limits: FixtureLimits,
) -> Result<(), ExecutionError> {
    if source.len() > limits.max_source_bytes {
        return Err(limit_error(FixtureLimit::SourceBytes));
    }
    let mut remaining = limits.max_args_bytes;
    for (key, value) in args {
        charge(&mut remaining, key.len(), FixtureLimit::ArgsBytes)?;
        charge(&mut remaining, value.len(), FixtureLimit::ArgsBytes)?;
    }
    Ok(())
}

#[derive(Debug)]
struct CategorizedError {
    kind: FixtureErrorKind,
    source: ExecutionError,
}

impl fmt::Display for CategorizedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.source.fmt(f)
    }
}

impl Error for CategorizedError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.source.as_ref())
    }
}

pub(super) fn categorized_error(
    kind: FixtureErrorKind,
    source: impl Into<ExecutionError>,
) -> ExecutionError {
    Box::new(CategorizedError {
        kind,
        source: source.into(),
    })
}

pub(super) fn limit_error(limit: FixtureLimit) -> ExecutionError {
    let message = match limit {
        FixtureLimit::SourceBytes => "fixture source exceeds its byte budget",
        FixtureLimit::ArgsBytes => "bound fixture args exceed their byte budget",
        FixtureLimit::ResultBytes => "fixture result exceeds its byte budget",
        FixtureLimit::ResultDepth => "fixture result exceeds its nesting budget",
        FixtureLimit::PrintBytes => "fixture print output exceeds its byte budget",
        FixtureLimit::FixtureCalls => "fixture callback count exceeds its budget",
        FixtureLimit::GuestExecution => "fixture invocation timed out",
    };
    categorized_error(FixtureErrorKind::Limit(limit), message)
}

pub(super) fn execution_error_kind(
    error: &(dyn Error + Send + Sync + 'static),
) -> FixtureErrorKind {
    const EXECUTION_LIMIT: FixtureErrorKind = FixtureErrorKind::Limit(FixtureLimit::GuestExecution);

    if let Some(error) = error.downcast_ref::<CategorizedError>() {
        return error.kind;
    }
    match error.downcast_ref::<PoolError>() {
        Some(PoolError::Typing(_)) => FixtureErrorKind::Typing,
        Some(PoolError::Timeout { .. } | PoolError::CpuLimit { .. }) => EXECUTION_LIMIT,
        Some(PoolError::Runtime(exception)) if resource_error(exception) => EXECUTION_LIMIT,
        Some(PoolError::Protocol(message))
            if message.contains("frame exceeds decode memory budget") =>
        {
            EXECUTION_LIMIT
        }
        _ => FixtureErrorKind::Execution,
    }
}

fn resource_error(exception: &MontyException) -> bool {
    let message = exception.message().unwrap_or_default();
    // Monty can attach a guest frame to a resource error at the operation that hit the limit.
    exception
        .traceback()
        .last()
        .is_none_or(|frame| !frame.hide_caret)
        && match exception.exc_type() {
            ExcType::TimeoutError => {
                message.starts_with("feed time limit exceeded:")
                    || message.starts_with("turn time limit exceeded:")
                    || message.starts_with("sleep limit exceeded:")
            }
            ExcType::MemoryError => {
                message.starts_with("memory limit exceeded:")
                    || message == "the worker exceeded its memory limit and was terminated"
            }
            ExcType::RuntimeError => {
                message.starts_with("suspension limit ") && message.ends_with(" exceeded")
            }
            ExcType::RecursionError => message == "maximum recursion depth exceeded",
            _ => false,
        }
}

pub(super) fn charge(
    remaining: &mut usize,
    amount: usize,
    limit: FixtureLimit,
) -> Result<(), ExecutionError> {
    *remaining = remaining
        .checked_sub(amount)
        .ok_or_else(|| limit_error(limit))?;
    Ok(())
}

/// Share the executor between batches of host work so the invocation can be polled again.
#[derive(Default)]
pub(super) struct HostWork {
    processed: usize,
}

impl HostWork {
    pub(super) async fn item(&mut self) {
        // Charge per item even when it has little or no string data.
        self.account(128).await;
    }

    async fn account(&mut self, bytes: usize) {
        self.processed += bytes;
        if self.processed >= HOST_WORK_BATCH {
            self.processed = 0;
            yield_now().await;
        }
    }

    pub(super) async fn copy_string(&mut self, mut string: &str) -> String {
        let mut copy = String::with_capacity(string.len());
        while !string.is_empty() {
            let end = string.floor_char_boundary(string.len().min(HOST_WORK_BATCH));
            let (chunk, rest) = string.split_at(end);
            self.account(chunk.len()).await;
            copy.push_str(chunk);
            string = rest;
        }
        copy
    }
}

pub(super) async fn result_to_json(
    value: ObjectRef<'_>,
    limits: FixtureLimits,
) -> Result<Value, ExecutionError> {
    JsonBudget {
        bytes: limits.max_result_bytes,
        storage: MAX_CONVERSION_BYTES,
        max_depth: limits.max_result_depth.min(MAX_CONVERSION_DEPTH),
        work: HostWork::default(),
    }
    .convert(value, 0)
    .await
}

struct JsonBudget {
    bytes: usize,
    storage: usize,
    max_depth: usize,
    work: HostWork,
}

impl JsonBudget {
    async fn convert(
        &mut self,
        value: ObjectRef<'_>,
        depth: usize,
    ) -> Result<Value, ExecutionError> {
        self.work.item().await;
        if depth > self.max_depth {
            return Err(limit_error(FixtureLimit::ResultDepth));
        }
        // Charge every copy before expanding a shared Monty node into the JSON tree.
        charge(
            &mut self.storage,
            size_of::<Value>(),
            FixtureLimit::ResultBytes,
        )?;
        match node(value) {
            MontyNode::None => {
                self.charge_bytes(4)?;
                Ok(Value::Null)
            }
            MontyNode::Bool(boolean) => {
                self.charge_bytes(if *boolean { 4 } else { 5 })?;
                Ok(Value::Bool(*boolean))
            }
            MontyNode::String(string) => Ok(Value::String(self.copy_string(string).await?)),
            MontyNode::Int(integer) => self.number(Number::from(*integer)),
            MontyNode::BigInt(integer) => {
                let number = i64::try_from(integer)
                    .map(Number::from)
                    .or_else(|_| u64::try_from(integer).map(Number::from))
                    .map_err(|_| "guest integer is outside the JSON number range")?;
                self.number(number)
            }
            MontyNode::Float(float) => {
                let number =
                    Number::from_f64(*float).ok_or("guest result contains a non-finite float")?;
                self.number(number)
            }
            MontyNode::List(items) | MontyNode::Tuple(items) => {
                self.charge_bytes(2 + items.len().saturating_sub(1))?;
                let mut array = Vec::new();
                for id in items {
                    array.push(Box::pin(self.convert(child(value, *id), depth + 1)).await?);
                }
                Ok(Value::Array(array))
            }
            MontyNode::Dict(pairs) => {
                self.charge_bytes(2 + pairs.len().saturating_sub(1))?;
                let mut object = serde_json::Map::new();
                for (key, id) in pairs {
                    let key = child(value, *key)
                        .as_str()
                        .ok_or("guest JSON object keys must be strings")?;
                    let key = self.copy_string(key).await?;
                    self.charge_bytes(1)?; // colon
                    charge(
                        &mut self.storage,
                        size_of::<String>(),
                        FixtureLimit::ResultBytes,
                    )?;
                    let item = Box::pin(self.convert(child(value, *id), depth + 1)).await?;
                    object.insert(key, item);
                }
                Ok(Value::Object(object))
            }
            _ => Err(format!(
                "guest result contains a value of type {} that cannot be represented as JSON",
                value.type_name()
            )
            .into()),
        }
    }

    fn number(&mut self, number: Number) -> Result<Value, ExecutionError> {
        self.charge_bytes(number.to_string().len())?;
        Ok(Value::Number(number))
    }

    async fn copy_string(&mut self, string: &str) -> Result<String, ExecutionError> {
        self.charge_bytes(2)?; // quotation marks
        self.charge_bytes(string.len())?;
        charge(&mut self.storage, string.len(), FixtureLimit::ResultBytes)?;
        // Compact JSON preserves UTF-8 and escapes quotes, backslashes and control bytes.
        for chunk in string.as_bytes().chunks(HOST_WORK_BATCH) {
            self.work.account(chunk.len()).await;
            for byte in chunk {
                match *byte {
                    b'"' | b'\\' | 8 | b'\t' | b'\n' | 12 | b'\r' => self.charge_bytes(1)?,
                    0..=31 => self.charge_bytes(5)?,
                    _ => {}
                }
            }
        }
        Ok(self.work.copy_string(string).await)
    }

    fn charge_bytes(&mut self, bytes: usize) -> Result<(), ExecutionError> {
        charge(&mut self.bytes, bytes, FixtureLimit::ResultBytes)
    }
}
