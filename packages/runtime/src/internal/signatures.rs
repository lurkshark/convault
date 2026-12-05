use std::collections::BTreeMap;
use std::sync::OnceLock;

use monty_types::CallArgs;

use super::context;
use crate::GuestStubs;

const HANDOFF: &str = include_str!("../../../../handoff/contracts/context_api.pyi");
const EXTENSIONS: &str = "
def was_replayed() -> bool | None: ...
def read_live_claim(task_id: str) -> dict[str, Any] | None: ...
def read_state_reason(item_id: str, revision: int | None = None) -> str | None: ...
def get_consumer_checkpoint(consumer_id: str) -> str | None: ...
def list_deferred_triggers(*, due_at: str | None = None, cursor: str | None = None, limit: int = 50) -> dict[str, Any]: ...
def list_inbox(*, cursor: str | None = None, limit: int = 50) -> dict[str, Any]: ...
def list_due_reviews(*, due_at: str | None = None, cursor: str | None = None, limit: int = 50) -> dict[str, Any]: ...
";
pub(super) const PRELUDE: &str = "from typing import Any\n\nargs: dict[str, Any]\n";

pub(crate) fn guest_stubs() -> GuestStubs {
    GuestStubs {
        context: format!("{HANDOFF}\n{EXTENSIONS}"),
        prelude: PRELUDE.into(),
    }
}

pub(super) struct Signature {
    pub declaration: String,
    parameters: Vec<Parameter>,
    positional: usize,
}

struct Parameter {
    name: String,
    required: bool,
}

pub(super) fn get(name: &str) -> Option<&'static Signature> {
    static SIGNATURES: OnceLock<BTreeMap<String, Signature>> = OnceLock::new();
    SIGNATURES.get_or_init(declarations).get(name)
}

fn declarations() -> BTreeMap<String, Signature> {
    let stubs = guest_stubs();
    let mut lines = stubs.context.lines();
    let mut signatures = BTreeMap::new();
    while let Some(line) = lines.next() {
        if !line.starts_with("def ") {
            continue;
        }
        let mut declaration = line.to_owned();
        while !declaration.ends_with(": ...") {
            declaration.push('\n');
            declaration.push_str(lines.next().expect("stub declaration has an ellipsis body"));
        }
        declaration.truncate(declaration.len() - ": ...".len());
        let (name, args) = declaration["def ".len()..]
            .split_once('(')
            .expect("stub name");
        let (args, _) = args.split_once(')').expect("stub parameters");
        let (parameters, positional) = parameters(args);
        let prior = signatures.insert(
            name.into(),
            Signature {
                declaration,
                parameters,
                positional,
            },
        );
        assert!(prior.is_none(), "duplicate guest signature");
    }
    assert!(context::operation_names().all(|name| signatures.contains_key(name)));
    assert_eq!(context::operation_names().count(), signatures.len());
    signatures
}

fn parameters(args: &str) -> (Vec<Parameter>, usize) {
    let mut depth = 0;
    let parts = args.split(|ch| match ch {
        '[' => {
            depth += 1;
            false
        }
        ']' => {
            depth -= 1;
            false
        }
        ',' => depth == 0,
        _ => false,
    });
    let mut keyword_only = false;
    let mut parameters = Vec::new();
    let mut positional = 0;
    for part in parts.map(str::trim).filter(|part| !part.is_empty()) {
        if part == "*" {
            keyword_only = true;
            continue;
        }
        let (name, annotation) = part.split_once(':').expect("annotated parameter");
        parameters.push(Parameter {
            name: name.into(),
            required: !annotation.contains('='),
        });
        positional += usize::from(!keyword_only);
    }
    (parameters, positional)
}

pub(super) fn check(operation: &str, args: &CallArgs) -> Result<(), context::CallError> {
    let signature = get(operation).expect("dispatched operation has a guest declaration");
    let supplied = args.args().len();
    if supplied > signature.positional {
        return Err(format!(
            "expected at most {} positional arguments",
            signature.positional
        )
        .into());
    }
    let mut seen = vec![false; signature.parameters.len()];
    seen[..supplied].fill(true);
    for (name, _) in args.kwargs() {
        let name = name.as_str().ok_or("argument names must be strings")?;
        let index = signature
            .parameters
            .iter()
            .position(|parameter| parameter.name == name)
            .ok_or_else(|| format!("unexpected argument '{name}'"))?;
        if std::mem::replace(&mut seen[index], true) {
            return Err(format!("duplicate argument '{name}'").into());
        }
    }
    for (parameter, supplied) in signature.parameters.iter().zip(seen) {
        if parameter.required && !supplied {
            return Err(format!("missing required argument '{}'", parameter.name).into());
        }
    }
    Ok(())
}
