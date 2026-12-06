use std::{collections::BTreeMap, error::Error, fmt, fmt::Write, future::pending, mem, path::Path};

use monty_pool::{PoolError, ResumeValue};
use monty_types::{ExcType, MontyException, MontyObject, ObjectRef};
use serde_json::{Number, Value};
use tokio::task::yield_now;

use crate::{FixtureError, FixtureErrorKind, FixtureLimit, FixtureLimits, internal};

// Keep the host's expansion bounds even when the caller raises its JSON limits.
pub(super) const MAX_CONVERSION_BYTES: usize = 32 * 1024 * 1024;
const MAX_CONVERSION_DEPTH: usize = 127;
const HOST_WORK_BATCH: usize = 16 * 1024;
pub(super) const MAX_CALLBACK_REPLY_BYTES: usize = 1024 * 1024;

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
    mode: ValueMode,
) -> Result<Value, ExecutionError> {
    JsonBudget::new(limits, mode).decode_json(value, 0).await
}

pub(super) async fn json_input(
    value: &Value,
    max_bytes: usize,
) -> Result<MontyObject, ExecutionError> {
    JsonBudget::new(
        FixtureLimits {
            max_result_bytes: max_bytes,
            ..FixtureLimits::default()
        },
        ValueMode::Plain,
    )
    .encode_json(value, 0)
    .await
    .map_err(|error| {
        if execution_error_kind(error.as_ref())
            == FixtureErrorKind::Limit(FixtureLimit::ResultBytes)
        {
            limit_error(FixtureLimit::ArgsBytes)
        } else {
            error
        }
    })
}

pub(super) struct CallBudget(JsonBudget);

impl CallBudget {
    pub(super) fn new() -> Self {
        Self(JsonBudget::new(FixtureLimits::default(), ValueMode::Plain))
    }

    pub(super) async fn decode(&mut self, value: ObjectRef<'_>) -> Result<Value, ExecutionError> {
        self.0.decode_json(value, 0).await
    }
}

pub(super) fn callback_reply_fits(value: &Value) -> bool {
    serde_json::to_vec(value)
        .expect("a JSON value serializes to compact JSON")
        .len()
        <= MAX_CALLBACK_REPLY_BYTES
}

pub(super) async fn operation_reply(
    result: Result<Value, String>,
    error_kind: ExcType,
) -> Result<ResumeValue, ExecutionError> {
    let mut budget = JsonBudget::new(
        FixtureLimits {
            max_result_bytes: MAX_CALLBACK_REPLY_BYTES,
            ..FixtureLimits::default()
        },
        ValueMode::FixtureCompatible,
    );
    match result {
        Ok(value) => {
            let reply = OwnedReply(value);
            Ok(ResumeValue::Return(budget.encode_json(&reply.0, 0).await?))
        }
        Err(message) => {
            budget.check_value(0).await?;
            budget.check_string(&message).await?;
            Ok(ResumeValue::Error(MontyException::new(
                error_kind,
                Some(message),
            )))
        }
    }
}

struct OwnedReply(Value);

impl Drop for OwnedReply {
    fn drop(&mut self) {
        // A rejected or cancelled reply can still contain arbitrarily deep subtrees.
        let mut pending = vec![mem::take(&mut self.0)];
        while let Some(value) = pending.pop() {
            match value {
                Value::Array(items) => pending.extend(items),
                Value::Object(items) => pending.extend(items.into_values()),
                _ => {}
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ValueMode {
    Plain,
    FixtureCompatible,
}

struct JsonBudget {
    bytes: usize,
    storage: usize,
    max_depth: usize,
    work: HostWork,
    mode: ValueMode,
}

impl JsonBudget {
    fn new(limits: FixtureLimits, mode: ValueMode) -> Self {
        Self {
            bytes: limits.max_result_bytes,
            storage: MAX_CONVERSION_BYTES,
            max_depth: limits.max_result_depth.min(MAX_CONVERSION_DEPTH),
            work: HostWork::default(),
            mode,
        }
    }

    async fn decode_json(
        &mut self,
        value: ObjectRef<'_>,
        depth: usize,
    ) -> Result<Value, ExecutionError> {
        self.check_value(depth).await?;
        let kind = value.type_name();
        let fixture_compatible = self.mode == ValueMode::FixtureCompatible;
        match kind {
            "NoneType" if value == MontyObject::none() => {
                self.charge_bytes(4)?;
                Ok(Value::Null)
            }
            "bool" if let Some(boolean) = value.as_bool() => {
                self.charge_bytes(bool_bytes(boolean))?;
                Ok(Value::Bool(boolean))
            }
            "str" if let Some(string) = value.as_str() => {
                Ok(Value::String(self.copy_string(string).await?))
            }
            "int" => {
                let number = if fixture_compatible {
                    guest_integer(value)?
                } else {
                    Number::from(
                        value
                            .as_int()
                            .ok_or("guest integer is outside the signed 64-bit range")?,
                    )
                };
                self.charge_number(&number)?;
                Ok(Value::Number(number))
            }
            "float" if fixture_compatible && let Some(float) = value.as_float() => {
                let number =
                    Number::from_f64(float).ok_or("guest result contains a non-finite float")?;
                self.charge_number(&number)?;
                Ok(Value::Number(number))
            }
            "list" | "tuple"
                if (kind == "list" || fixture_compatible)
                    && let Some(items) = value.items() =>
            {
                self.charge_container(items.len())?;
                let mut array = Vec::new();
                for item in items {
                    array.push(Box::pin(self.decode_json(item, depth + 1)).await?);
                }
                Ok(Value::Array(array))
            }
            "dict" if let Some(pairs) = value.pairs() => {
                if !dict_repr(value) {
                    return Err(self.unsupported_value(kind));
                }
                self.charge_container(pairs.len())?;
                let mut object = serde_json::Map::new();
                for (key, item) in pairs {
                    let key = key
                        .as_str()
                        .ok_or("guest JSON object keys must be strings")?;
                    self.charge_key()?;
                    let key = self.copy_string(key).await?;
                    let item = Box::pin(self.decode_json(item, depth + 1)).await?;
                    object.insert(key, item);
                }
                Ok(Value::Object(object))
            }
            _ => Err(self.unsupported_value(kind)),
        }
    }

    async fn encode_json(
        &mut self,
        value: &Value,
        depth: usize,
    ) -> Result<MontyObject, ExecutionError> {
        self.check_value(depth).await?;
        let converted = match value {
            Value::Null => {
                self.charge_bytes(4)?;
                MontyObject::none()
            }
            Value::Bool(boolean) => {
                self.charge_bytes(bool_bytes(*boolean))?;
                MontyObject::bool(*boolean)
            }
            Value::Number(number) => {
                self.charge_number(number)?;
                host_number(number, self.mode)?
            }
            Value::String(string) => MontyObject::string(self.copy_string(string).await?),
            Value::Array(items) => {
                self.charge_container(items.len())?;
                let mut array = Vec::new();
                for item in items {
                    array.push(Box::pin(self.encode_json(item, depth + 1)).await?);
                }
                MontyObject::list(array)
            }
            Value::Object(entries) => {
                self.charge_container(entries.len())?;
                let mut pairs = Vec::new();
                for (key, item) in entries {
                    self.charge_key()?;
                    let key = self.copy_string(key).await?;
                    let item = Box::pin(self.encode_json(item, depth + 1)).await?;
                    pairs.push((MontyObject::string(key), item));
                }
                MontyObject::dict(pairs)
            }
        };
        Ok(converted)
    }

    async fn check_value(&mut self, depth: usize) -> Result<(), ExecutionError> {
        self.work.item().await;
        if depth > self.max_depth {
            return Err(limit_error(FixtureLimit::ResultDepth));
        }
        // Charge every copy before expanding a shared Monty node into the JSON tree.
        charge(
            &mut self.storage,
            size_of::<Value>(),
            FixtureLimit::ResultBytes,
        )
    }

    fn charge_container(&mut self, len: usize) -> Result<(), ExecutionError> {
        self.charge_bytes(2 + len.saturating_sub(1))
    }

    fn charge_key(&mut self) -> Result<(), ExecutionError> {
        self.charge_bytes(1)?; // colon
        charge(
            &mut self.storage,
            size_of::<String>(),
            FixtureLimit::ResultBytes,
        )
    }

    fn charge_number(&mut self, number: &Number) -> Result<(), ExecutionError> {
        self.charge_bytes(number.to_string().len())
    }

    async fn copy_string(&mut self, string: &str) -> Result<String, ExecutionError> {
        self.check_string(string).await?;
        Ok(self.work.copy_string(string).await)
    }

    async fn check_string(&mut self, string: &str) -> Result<(), ExecutionError> {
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
        Ok(())
    }

    fn charge_bytes(&mut self, bytes: usize) -> Result<(), ExecutionError> {
        charge(&mut self.bytes, bytes, FixtureLimit::ResultBytes)
    }

    fn unsupported_value(&self, kind: &str) -> ExecutionError {
        match self.mode {
            ValueMode::Plain => {
                format!("guest value of type {kind} is outside the plain-value contract")
            }
            ValueMode::FixtureCompatible => {
                format!("guest result contains a value of type {kind} that cannot be represented as JSON")
            }
        }
        .into()
    }
}

fn bool_bytes(boolean: bool) -> usize {
    if boolean { 4 } else { 5 }
}

fn guest_integer(value: ObjectRef<'_>) -> Result<Number, ExecutionError> {
    if let Some(integer) = value.as_int() {
        return Ok(Number::from(integer));
    }
    // Use the magnitude to bound decimal formatting, then parse the exact digits.
    if value
        .as_float()
        .is_some_and(|approx| (0.0..=u64::MAX as f64).contains(&approx))
        && let Ok(integer) = value.py_repr().parse::<u64>()
    {
        return Ok(Number::from(integer));
    }
    Err("guest integer is outside the JSON number range".into())
}

fn host_number(number: &Number, mode: ValueMode) -> Result<MontyObject, ExecutionError> {
    if let Some(integer) = number.as_i64() {
        Ok(MontyObject::int(integer))
    } else if mode == ValueMode::Plain {
        Err("bound args numbers must be signed 64-bit integers".into())
    } else if let Some(integer) = number.as_u64() {
        Ok(MontyObject::bigint(integer.into()))
    } else if number.is_f64()
        && let Some(float) = number.as_f64().filter(|value| value.is_finite())
    {
        Ok(MontyObject::float(float))
    } else {
        Err("operation reply contains an unsupported JSON number".into())
    }
}

fn dict_repr(value: ObjectRef<'_>) -> bool {
    // A guest class named "dict" also has pairs. Read only the repr prefix,
    // since rendering its children could expand a shared graph without bounds.
    #[derive(Default)]
    struct FirstChunk(bool);

    impl fmt::Write for FirstChunk {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            self.0 = text.starts_with('{');
            Err(fmt::Error)
        }
    }

    let mut first = FirstChunk::default();
    let _ = write!(first, "{value}");
    first.0
}
