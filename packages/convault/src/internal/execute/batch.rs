use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use super::{
    Arguments, Call, DomainError, Mutation, Operation, PlainError, charge_plain_object,
    charge_plain_value, exact_ref, invalid, is_item_id, parse_mutation, validate_names,
};
use crate::{FixtureLimits, VaultGrant, dispatch::denied};

const MAX_BATCH_BYTES: usize = 512 * 1024;

pub(crate) fn validate_input(arguments: &Map<String, Value>) -> Result<(), DomainError> {
    let mut remaining = MAX_BATCH_BYTES;
    charge_plain_object(
        arguments,
        0,
        FixtureLimits::default().max_result_depth,
        &mut remaining,
    )
    .map_err(|error| match error {
        PlainError::Shape => invalid("expected bounded plain arguments"),
        PlainError::Bytes => input_budget_exceeded(),
    })
}

pub(crate) fn charge_result(value: &Value, remaining: &mut usize) -> Result<(), DomainError> {
    // The deepest wrapper is get_receipt.value.value.results[index].
    charge_plain_value(
        value,
        4,
        FixtureLimits::default().max_result_depth,
        remaining,
    )
    .map_err(|_| {
        DomainError::new(
            "BUDGET_EXCEEDED",
            "batch result exceeds the host callback limits",
        )
    })
}

pub(super) fn input_budget_exceeded() -> DomainError {
    DomainError::new("BUDGET_EXCEEDED", "batch arguments exceed 512 KiB")
}

pub(crate) struct Batch {
    pub commands: Vec<Command>,
}

pub(crate) struct Command {
    operation: Operation,
    pub alias: Option<String>,
    arguments: Value,
}

pub(super) fn parse(mut values: Map<String, Value>) -> Result<Call, DomainError> {
    let request_id = values
        .remove("request_id")
        .and_then(|id| match id {
            Value::String(id) if (1..=256).contains(&id.chars().count()) => Some(id),
            _ => None,
        })
        .ok_or_else(|| invalid("batch request_id must contain 1 to 256 characters"))?;
    let Some(Value::Array(operations)) = values.remove("operations") else {
        return Err(invalid("batch operations must be a list"));
    };
    if !(1..=50).contains(&operations.len()) {
        return Err(invalid("a batch must contain 1 to 50 commands"));
    }

    let commands = operations
        .into_iter()
        .map(Command::parse)
        .collect::<Result<Vec<_>, _>>()?;
    let mut aliases = HashSet::new();
    if commands
        .iter()
        .filter_map(|command| command.alias.as_deref())
        .any(|alias| !aliases.insert(alias))
    {
        return Err(invalid("batch aliases must be distinct"));
    }
    Ok(Call::ApplyBatch {
        request_id,
        batch: Batch { commands },
    })
}

impl Command {
    fn parse(value: Value) -> Result<Self, DomainError> {
        let Value::Object(mut command) = value else {
            return Err(invalid("batch commands must be objects"));
        };
        let alias = match command.remove("as") {
            None => None,
            Some(Value::String(alias)) if valid_alias(&alias) => Some(alias),
            _ => return Err(invalid("invalid batch alias")),
        };
        let operation = command
            .remove("op")
            .and_then(|op| Operation::from_name(op.as_str()?))
            .filter(|operation| operation.allowed_in_batch())
            .ok_or_else(|| invalid("operation is unavailable in a batch"))?;
        let Some(Value::Object(arguments)) = command.remove("args") else {
            return Err(invalid("batch command args must be an object"));
        };
        if !command.is_empty() || arguments.contains_key("request_id") {
            return Err(invalid(
                "unexpected field or child request ID in batch command",
            ));
        }
        validate_names(operation, &arguments)?;
        Ok(Self {
            operation,
            alias,
            arguments: Value::Object(arguments),
        })
    }

    pub(crate) fn mutation(
        &self,
        grants: &[VaultGrant],
        aliases: &HashMap<&str, usize>,
        results: &[Value],
        expansion_remaining: &mut usize,
    ) -> Result<(Mutation, VaultGrant), DomainError> {
        let mut arguments = self.arguments.clone();
        for &(path, slot) in marker_slots(self.operation) {
            if let Some(value) = arguments.pointer_mut(path) {
                match (slot, value) {
                    (Slot::One(slot), value) => {
                        substitute(value, slot, aliases, results, expansion_remaining)?;
                    }
                    (Slot::List(slot), Value::Array(entries)) => {
                        for entry in entries {
                            substitute(entry, slot, aliases, results, expansion_remaining)?;
                        }
                    }
                    _ => {}
                }
            }
        }
        let Value::Object(arguments) = arguments else {
            unreachable!("validated batch command arguments");
        };
        let grant = self.operation.grant(&arguments);
        if !grants.contains(&grant) {
            return Err(denied());
        }
        Ok((parse_mutation(self.operation, Arguments(arguments))?, grant))
    }
}

fn valid_alias(alias: &str) -> bool {
    let bytes = alias.as_bytes();
    matches!(bytes, [b'a'..=b'z', rest @ ..] if rest.len() < 64
        && rest.iter().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_')))
}

#[derive(Clone, Copy)]
enum MarkerType {
    ItemId,
    AttemptId,
    ReviewId,
    Ref,
    Revision,
}

#[derive(Clone, Copy)]
enum Slot {
    One(MarkerType),
    List(MarkerType),
}

// Match whole values at declared positions. In particular, a ref's members,
// free text, and opaque maps are never visited by the resolver.
fn marker_slots(operation: Operation) -> &'static [(&'static str, Slot)] {
    use MarkerType::*;
    use Slot::{List, One};

    match operation {
        Operation::CreateItem => &[
            ("/related_to", List(ItemId)),
            ("/fields/source_ref", One(Ref)),
            ("/fields/source_ids", List(ItemId)),
            ("/fields/basis", List(Ref)),
            ("/fields/concern_refs", List(Ref)),
            ("/fields/goal_id", One(ItemId)),
            ("/fields/dependencies", List(ItemId)),
        ],
        Operation::ReviseItem => &[
            ("/item_id", One(ItemId)),
            ("/expected_revision", One(Revision)),
            ("/changes/related_to", List(ItemId)),
            ("/changes/fields/source_ids", List(ItemId)),
            ("/changes/fields/basis", List(Ref)),
            ("/changes/fields/concern_refs", List(Ref)),
            ("/changes/fields/goal_id", One(ItemId)),
            ("/changes/fields/dependencies", List(ItemId)),
        ],
        Operation::SetState => &[
            ("/item_id", One(ItemId)),
            ("/expected_revision", One(Revision)),
            ("/replacement_ref", One(Ref)),
        ],
        Operation::CompleteTask => &[
            ("/task_id", One(ItemId)),
            ("/attempt_id", One(AttemptId)),
            ("/expected_revision", One(Revision)),
            ("/result_refs", List(Ref)),
        ],
        Operation::FinishGoal => &[
            ("/goal_id", One(ItemId)),
            ("/expected_revision", One(Revision)),
            ("/expected_guidance_revision", One(Revision)),
            ("/result_refs", List(Ref)),
        ],
        Operation::ReportAttemptEvidence => &[
            ("/task_id", One(ItemId)),
            ("/attempt_id", One(AttemptId)),
            ("/evidence_refs", List(Ref)),
        ],
        Operation::RecordScan => &[
            ("/report/source_ref", One(Ref)),
            ("/report/observation_refs", List(Ref)),
            ("/report/progress/expected_progress_revision", One(Revision)),
        ],
        Operation::RecordReview => &[
            ("/review/concern_ref", One(Ref)),
            ("/review/input_refs", List(Ref)),
            ("/review/goal_refs", List(Ref)),
            ("/review/supersedes_review_ids", List(ReviewId)),
        ],
        Operation::PutCheckpoint => &[
            ("/filters/goal_id", One(ItemId)),
            ("/filters/source_id", One(ItemId)),
            ("/filters/related_to", One(ItemId)),
            ("/expected_version", One(Revision)),
        ],
        _ => unreachable!("only batch operations have marker slots"),
    }
}

fn substitute(
    value: &mut Value,
    slot: MarkerType,
    aliases: &HashMap<&str, usize>,
    results: &[Value],
    expansion_remaining: &mut usize,
) -> Result<(), DomainError> {
    if value.get("$result").is_none() {
        return Ok(());
    }
    let replacement = result_at(value, aliases, results)
        .ok_or_else(|| invalid("invalid batch result marker or unresolved path"))?;
    let valid = match slot {
        MarkerType::ItemId => replacement.as_str().is_some_and(is_item_id),
        MarkerType::AttemptId => has_id_prefix(replacement, "att_"),
        MarkerType::ReviewId => has_id_prefix(replacement, "rev_"),
        MarkerType::Ref => exact_ref(replacement, None).is_ok(),
        MarkerType::Revision => replacement.is_i64(),
    };
    if !valid {
        return Err(invalid("batch result marker resolved to the wrong type"));
    }
    // A short marker may select a large legacy ID or exact ref many times.
    charge_plain_value(replacement, 0, 1, expansion_remaining).map_err(|_| {
        DomainError::new(
            "BUDGET_EXCEEDED",
            "batch result markers expand beyond the host conversion budget",
        )
    })?;
    *value = replacement.clone();
    Ok(())
}

fn has_id_prefix(value: &Value, prefix: &str) -> bool {
    value
        .as_str()
        .is_some_and(|id| id.starts_with(prefix) && is_item_id(id))
}

fn result_at<'a>(
    marker: &Value,
    aliases: &HashMap<&str, usize>,
    results: &'a [Value],
) -> Option<&'a Value> {
    let fields = marker.as_object()?;
    let alias = fields.get("$result")?.as_str()?;
    let path = fields.get("path")?.as_array()?;
    if fields.len() != 2 || path.len() > 8 {
        return None;
    }
    let result = results.get(*aliases.get(alias)?)?;
    path.iter().try_fold(result, |value, step| match step {
        Value::String(key) => value.as_object()?.get(key),
        Value::Number(index) => value
            .as_array()?
            .get(usize::try_from(index.as_u64()?).ok()?),
        _ => None,
    })
}
