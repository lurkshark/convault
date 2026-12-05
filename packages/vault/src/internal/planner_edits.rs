use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::*;

pub(crate) fn update_item(
    session: &VaultSession<'_>,
    args: UpdateItem,
) -> Result<EditResult<Record>, VaultError> {
    mutate(session, "update_item", &args.request_id, &args, |write| {
        apply_update_item(write, &args)
    })
}

pub(crate) fn apply_update_item(
    write: &Write<'_, '_>,
    args: &UpdateItem,
) -> Result<EditResult<Record>, VaultError> {
    let mut item = current_for_edit(write.database, &args.item_id, args.expected_revision)?;
    let mut patch = Patch::new(args.patch.clone())?;
    match &mut item {
        Record::Assessment(item) => edit_assessment(write, item, &mut patch)?,
        Record::Goal(item) => edit_goal(write, item, &mut patch)?,
        Record::Task(item) => edit_task(write, item, &mut patch)?,
        Record::Trigger(item) => {
            patch.edit_record(item)?;
            patch.finish()?;
            revise(write, item, true)?;
        }
        Record::Observation(_) | Record::Policy(_) => {
            return Err(VaultError::ValidationError { field: "item_id" });
        }
    }
    Ok(EditResult { item })
}

pub(crate) fn update_policy_item(
    session: &VaultSession<'_>,
    args: UpdatePolicyItem,
) -> Result<EditResult<PolicyItem>, VaultError> {
    mutate_policy(
        session,
        "update_policy_item",
        &args.request_id,
        &args,
        |write| {
            let record = current_for_edit(write.database, &args.item_id, args.expected_revision)?;
            let Record::Policy(mut item) = record else {
                return Err(VaultError::ValidationError { field: "item_id" });
            };
            let mut patch = Patch::new(args.patch.clone())?;
            if let Some(state) = patch.take("state")? {
                if state == PolicyState::Paused && item.kind == RecordKind::Guardrail {
                    return Err(VaultError::ValidationError { field: "state" });
                }
                item.state = state;
            }
            let authored = !patch.0.is_empty();
            patch.edit_record(&mut item)?;
            patch.required_text("instruction", &mut item.payload.instruction)?;
            patch.replace("scope", &mut item.payload.scope)?;
            patch.finish()?;
            revise(write, &mut item, authored)?;
            Ok(EditResult { item })
        },
    )
}

fn edit_assessment(
    write: &Write<'_, '_>,
    item: &mut Assessment,
    patch: &mut Patch,
) -> Result<(), VaultError> {
    if item.state != AssessmentState::Active {
        return Err(VaultError::ValidationError { field: "item_id" });
    }
    patch.edit_record(item)?;
    patch.required_text("conclusion", &mut item.payload.conclusion)?;
    patch.replace("scope", &mut item.payload.scope)?;
    patch.replace("uncertainty", &mut item.payload.uncertainty)?;
    patch.replace("basis_note", &mut item.payload.basis_note)?;
    if let Some(basis) = patch.take::<Vec<BasisRef>>("basis")? {
        let links = assessment_basis(write.database, &basis, &item.payload.basis_note)?;
        item.links.retain(|link| link.relation != "based_on");
        item.links.extend(links);
    }
    if !item.links.iter().any(|link| link.relation == "based_on") {
        required("basis_note", &item.payload.basis_note)?;
    }
    required("body", &item.body)?;
    patch.finish()?;
    revise(write, item, true)
}

fn edit_goal(write: &Write<'_, '_>, item: &mut Goal, patch: &mut Patch) -> Result<(), VaultError> {
    if matches!(item.state, GoalState::Achieved | GoalState::Abandoned) {
        return Err(VaultError::ValidationError { field: "item_id" });
    }
    patch.edit_record(item)?;
    patch.required_text("outcome", &mut item.payload.outcome)?;
    patch.replace("acceptance_criteria", &mut item.payload.acceptance_criteria)?;
    validate_criteria(&item.payload.acceptance_criteria)?;
    patch.replace("rationale", &mut item.payload.rationale)?;
    patch.finish()?;
    revise(write, item, true)
}

fn edit_task(write: &Write<'_, '_>, item: &mut Task, patch: &mut Patch) -> Result<(), VaultError> {
    if !matches!(item.state, TaskState::Ready | TaskState::Blocked) {
        return Err(VaultError::ValidationError { field: "item_id" });
    }
    patch.edit_record(item)?;
    patch.required_text("action", &mut item.payload.action)?;
    patch.required_text("expected_result", &mut item.payload.expected_result)?;
    patch.replace("priority", &mut item.payload.priority)?;
    patch.replace("not_before", &mut item.payload.not_before)?;
    validate_date("not_before", item.payload.not_before.as_deref())?;
    if let Some(dependencies) = patch.take("depends_on")? {
        let dependencies = normalized_strings("depends_on", dependencies)?;
        validate_dependency_edit(write.database, item, &dependencies)?;
        let mut links = dependency_links(write.database, &item.payload.goal_id, &dependencies)?;
        for link in &mut links {
            if let Some(original) = item.links.iter().find(|previous| {
                previous.relation == "depends_on" && previous.target_id == link.target_id
            }) {
                link.target_revision = original.target_revision;
            }
        }
        item.links.retain(|link| link.relation != "depends_on");
        item.links.extend(links);
        item.payload.depends_on = dependencies;
    }
    if let Some(capabilities) = patch.take("required_capabilities")? {
        item.payload.required_capabilities =
            normalized_strings("required_capabilities", capabilities)?;
    }
    patch.finish()?;
    revise(write, item, true)
}

struct Patch(Map<String, Value>);

impl Patch {
    fn new(fields: Map<String, Value>) -> Result<Self, VaultError> {
        if fields.is_empty() {
            return Err(VaultError::ValidationError { field: "patch" });
        }
        Ok(Self(fields))
    }

    fn take<T: DeserializeOwned>(&mut self, field: &'static str) -> Result<Option<T>, VaultError> {
        self.0
            .remove(field)
            .map(|value| {
                serde_json::from_value(value).map_err(|_| VaultError::ValidationError { field })
            })
            .transpose()
    }

    fn replace<T: DeserializeOwned>(
        &mut self,
        field: &'static str,
        current: &mut T,
    ) -> Result<(), VaultError> {
        if let Some(value) = self.take(field)? {
            *current = value;
        }
        Ok(())
    }

    fn required_text(
        &mut self,
        field: &'static str,
        current: &mut String,
    ) -> Result<(), VaultError> {
        self.replace(field, current)?;
        required(field, current)
    }

    fn edit_record<S, P>(&mut self, item: &mut PlannerRecord<S, P>) -> Result<(), VaultError> {
        self.required_text("title", &mut item.title)?;
        self.replace("summary", &mut item.summary)?;
        self.replace("body", &mut item.body)?;
        if let Some(tags) = self.take("tags")? {
            item.tags = normalized_strings("tags", tags)?;
        }
        Ok(())
    }

    fn finish(&self) -> Result<(), VaultError> {
        if !self.0.is_empty() {
            return Err(VaultError::ValidationError { field: "patch" });
        }
        Ok(())
    }
}
