use std::{collections::BTreeMap, error::Error, fs, io, path::Path, time::Duration};

use monty_pool::{
    Checkout, Pool, PoolConfig, PoolError, ReplConfig, ResumeValue, TurnEvent, on_print_sync,
};
use monty_types::{
    CallArgs, ExcType, IMPORT_CALL, IMPORT_STUBS_CALL, MONTY_VERSION, MontyException, MontyObject,
    MontyUuid, NamedValues, ObjectRef, ResourceLimits,
    unstable::{MontyNode, child, node},
};
use serde_json::{Number, Value};
use tokio::{process::Command, time::timeout};

use crate::FixtureError;

const MODULE: &str = "ctx";
const MODULE_STUB: &str = include_str!("../../../handoff/runtime/scripts/ctx_fixture.pyi");
const ADD_OBSERVATION: &str = "fixture.add_observation";
const READ_RECORD: &str = "fixture.read_record";
const RECORD_ID: &str = "obs_fixture";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const FIXTURE_MEMORY: usize = 32 * 1024 * 1024;

pub(super) async fn run_fixture(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
) -> Result<Value, FixtureError> {
    let worker_error = |source| FixtureError::Worker {
        path: worker.to_owned(),
        source,
    };
    validate_worker(worker).await.map_err(worker_error)?;

    let mut config = PoolConfig::subprocess(worker);
    config.max_processes = 1;
    config.request_timeout = Some(REQUEST_TIMEOUT);
    config.checkout_timeout = Some(REQUEST_TIMEOUT);
    config.max_decode_bytes = 8 * 1024 * 1024;
    let pool = Pool::new(config)
        .await
        .map_err(|error| worker_error(io::Error::other(error)))?;

    let result = execute(&pool, source, args, type_check).await;
    pool.close().await;
    result.map_err(FixtureError::Execution)
}

async fn validate_worker(worker: &Path) -> io::Result<()> {
    if !worker.is_absolute() || !fs::metadata(worker)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected an absolute path to a worker executable",
        ));
    }

    let output = timeout(
        REQUEST_TIMEOUT,
        Command::new(worker)
            .arg("--version")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "worker --version timed out"))??;
    let expected = format!("monty-runtime {MONTY_VERSION}");
    let version = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || version.trim() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "expected {expected:?} from --version, got {:?} ({})",
                version.trim(),
                output.status
            ),
        ));
    }
    Ok(())
}

async fn execute(
    pool: &Pool,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
) -> Result<Value, Box<dyn Error + Send + Sync>> {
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
    let mut inputs = NamedValues::new();
    inputs.push(
        "args",
        MontyObject::dict(args.iter().map(|(key, value)| {
            (
                MontyObject::string(key.as_str()),
                MontyObject::string(value.as_str()),
            )
        })),
    );

    let mut checkout = pool.checkout(&repl).await?;
    match timeout(
        Duration::from_secs(10),
        drive(&mut checkout, source, inputs),
    )
    .await
    {
        Ok(Ok(value)) => {
            checkout.finish().await?;
            let mut remaining = FIXTURE_MEMORY;
            Ok(to_json(value.as_ref(), 0, &mut remaining)?)
        }
        Ok(Err(error)) => {
            checkout.terminate().await;
            Err(error.into())
        }
        Err(_) => {
            checkout.terminate().await;
            Err(io::Error::new(io::ErrorKind::TimedOut, "fixture invocation timed out").into())
        }
    }
}

async fn drive(
    checkout: &mut Checkout,
    source: &str,
    inputs: NamedValues,
) -> Result<MontyObject, PoolError> {
    let mut fixture = Fixture::default();
    let mut on_print = on_print_sync(|_, _| {});
    let mut event = checkout
        .feed(source, inputs, vec![], false, &mut on_print)
        .await?;
    loop {
        event = match event {
            TurnEvent::Complete(value) => return Ok(value),
            TurnEvent::FunctionCall {
                function_name,
                args,
                object_id,
                ..
            } => {
                let answer = if object_id.is_some() {
                    exception(ExcType::TypeError, "host objects are not exposed")
                } else {
                    fixture.call(&function_name, &args)
                };
                checkout.resume(answer, &mut on_print).await?
            }
            TurnEvent::OsCall {
                function_name,
                args,
                ..
            } => {
                checkout
                    .resume(os_call(&function_name, &args), &mut on_print)
                    .await?
            }
            TurnEvent::NameLookup { .. } => {
                checkout.resume_name_lookup(None, &mut on_print).await?
            }
            TurnEvent::ResolveFutures {
                pending_call_ids, ..
            } => {
                let answers = pending_call_ids
                    .into_iter()
                    .map(|id| {
                        (
                            id,
                            exception(ExcType::RuntimeError, "async callbacks are not exposed"),
                        )
                    })
                    .collect();
                checkout.resume_futures(answers, &mut on_print).await?
            }
        };
    }
}

#[derive(Default)]
struct Fixture {
    record: Option<MontyObject>,
}

impl Fixture {
    fn call(&mut self, name: &str, args: &CallArgs) -> ResumeValue {
        if args.args().len() != 1 || args.kwargs().len() != 0 {
            return exception(ExcType::TypeError, "expected one positional argument");
        }
        let Some(value) = args.arg(0).and_then(|arg| arg.as_str()) else {
            return exception(ExcType::TypeError, "expected a string argument");
        };
        match name {
            ADD_OBSERVATION if value.len() <= 4096 => {
                let record = dict([
                    ("id", MontyObject::string(RECORD_ID)),
                    ("kind", MontyObject::string("observation")),
                    ("body", MontyObject::string(value)),
                    ("revision", MontyObject::int(1)),
                    ("created_at", MontyObject::string("2000-01-01T00:00:00Z")),
                    ("tags", MontyObject::list([MontyObject::string("smoke")])),
                    (
                        "provenance",
                        dict([(
                            "source",
                            dict([
                                ("id", MontyObject::string("src_fixture")),
                                ("revision", MontyObject::int(1)),
                            ]),
                        )]),
                    ),
                ]);
                self.record = Some(record.clone());
                ResumeValue::Return(record)
            }
            ADD_OBSERVATION => exception(ExcType::ValueError, "fixture body exceeds 4096 bytes"),
            READ_RECORD if value == RECORD_ID => match &self.record {
                Some(record) => ResumeValue::Return(record.clone()),
                None => exception(ExcType::KeyError, "fixture record has not been created"),
            },
            READ_RECORD => exception(ExcType::KeyError, "unknown fixture record"),
            _ => ResumeValue::NotFound,
        }
    }
}

fn os_call(name: &str, args: &CallArgs) -> ResumeValue {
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
            let mut stubs = Vec::with_capacity(names.len());
            for name in names {
                let Some(name) = name.as_str() else {
                    return exception(ExcType::TypeError, "module name must be a string");
                };
                let stub = if name == MODULE {
                    MontyObject::string(MODULE_STUB)
                } else {
                    MontyObject::none()
                };
                stubs.push((MontyObject::string(name), stub));
            }
            ResumeValue::Return(MontyObject::dict(stubs))
        }
        _ => ResumeValue::NotHandled,
    }
}

fn dict(pairs: impl IntoIterator<Item = (&'static str, MontyObject)>) -> MontyObject {
    MontyObject::dict(
        pairs
            .into_iter()
            .map(|(key, value)| (MontyObject::string(key), value)),
    )
}

fn exception(kind: ExcType, message: &str) -> ResumeValue {
    ResumeValue::Error(MontyException::new(kind, Some(message.into())))
}

fn to_json(value: ObjectRef<'_>, depth: usize, remaining: &mut usize) -> io::Result<Value> {
    if depth >= 128 {
        return Err(io::Error::other(
            "guest result is too deeply nested for JSON",
        ));
    }
    // Monty can share nodes. Charge each copy when expanding the graph into a JSON tree.
    charge_json(remaining, size_of::<Value>())?;
    match node(value) {
        MontyNode::None => Ok(Value::Null),
        MontyNode::Bool(boolean) => Ok(Value::Bool(*boolean)),
        MontyNode::String(string) => {
            charge_json(remaining, string.len())?;
            Ok(Value::String(string.clone()))
        }
        MontyNode::Int(integer) => Ok(Value::from(*integer)),
        MontyNode::BigInt(integer) => i64::try_from(integer)
            .map(Value::from)
            .or_else(|_| u64::try_from(integer).map(Value::from))
            .map_err(|_| io::Error::other("guest integer is outside the JSON number range")),
        MontyNode::Float(float) => Number::from_f64(*float)
            .map(Value::Number)
            .ok_or_else(|| io::Error::other("guest result contains a non-finite float")),
        MontyNode::List(items) | MontyNode::Tuple(items) => items
            .iter()
            .map(|id| to_json(child(value, *id), depth + 1, remaining))
            .collect::<io::Result<_>>()
            .map(Value::Array),
        MontyNode::Dict(pairs) => pairs
            .iter()
            .map(|(key, id)| {
                let key = child(value, *key)
                    .as_str()
                    .ok_or_else(|| io::Error::other("guest JSON object keys must be strings"))?;
                charge_json(remaining, size_of::<String>() + key.len())?;
                Ok((
                    key.to_owned(),
                    to_json(child(value, *id), depth + 1, remaining)?,
                ))
            })
            .collect::<io::Result<_>>()
            .map(Value::Object),
        _ => Err(io::Error::other(format!(
            "guest result contains a value of type {} that cannot be represented as JSON",
            value.type_name()
        ))),
    }
}

fn charge_json(remaining: &mut usize, bytes: usize) -> io::Result<()> {
    *remaining = remaining
        .checked_sub(bytes)
        .ok_or_else(|| io::Error::other("guest result exceeds the JSON conversion budget"))?;
    Ok(())
}
