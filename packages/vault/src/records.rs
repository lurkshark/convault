//! Planner record envelopes and kind-specific payloads.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Observation, RecordKind, RecordLink, SourceRef};

/// A caller's reference to an exact semantic revision.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BasisRef {
    pub item_id: String,
    pub revision: u64,
}

/// The shared envelope for planner records.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PlannerRecord<State, Payload> {
    pub id: String,
    pub kind: RecordKind,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub tags: Vec<String>,
    pub state: State,
    pub revision: u64,
    pub content_revision: u64,
    pub created_at: String,
    pub created_by: String,
    pub updated_at: String,
    pub updated_by: String,
    pub content_updated_at: String,
    pub content_updated_by: String,
    pub payload: Payload,
    pub links: Vec<RecordLink>,
}

macro_rules! record_states {
    ($name:ident { $($state:ident),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($state),+ }
    };
}

record_states!(TriggerState {
    Open,
    Deferred,
    Addressed,
    Dismissed
});
record_states!(AssessmentState {
    Active,
    Superseded,
    Retracted
});
record_states!(PolicyState {
    Active,
    Paused,
    Retired
});
record_states!(GoalState {
    Active,
    Paused,
    Achieved,
    Abandoned
});
record_states!(TaskState {
    Ready,
    Claimed,
    Blocked,
    Done,
    Cancelled
});

// States accepted by a cross-kind listing.
record_states!(ItemState {
    Open,
    Deferred,
    Addressed,
    Dismissed,
    Recorded,
    Archived,
    Active,
    Superseded,
    Retracted,
    Paused,
    Retired,
    Achieved,
    Abandoned,
    Ready,
    Claimed,
    Blocked,
    Done,
    Cancelled,
});

/// The two record kinds written through the dedicated policy operations.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyKind {
    Concern,
    Guardrail,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TriageDisposition {
    Linked,
    Deferred,
    Addressed,
    Dismissed,
    Reopen,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TriageDecision {
    pub disposition: TriageDisposition,
    pub rationale: String,
    pub reviewed_observation_ids: Vec<String>,
    pub goal_ids: Vec<String>,
    pub review_after: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TriggerPayload {
    pub source: SourceRef,
    pub episode_key: String,
    pub observation_ids: Vec<String>,
    pub triage: Option<TriageDecision>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AssessmentPayload {
    pub conclusion: String,
    pub scope: String,
    pub uncertainty: String,
    pub basis_note: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PolicyPayload {
    pub instruction: String,
    pub scope: Map<String, Value>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GoalPayload {
    pub dedupe_key: String,
    pub outcome: String,
    pub acceptance_criteria: Vec<String>,
    pub rationale: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GoalResolution {
    pub evaluation: String,
    pub external_refs: Vec<Map<String, Value>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TaskPayload {
    pub goal_id: String,
    pub dedupe_key: String,
    pub action: String,
    pub expected_result: String,
    pub depends_on: Vec<String>,
    pub required_capabilities: Vec<String>,
    pub priority: i64,
    pub not_before: Option<String>,
}

/// Execution metadata from a specific task revision.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct TaskExecution {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim_summary: Option<ClaimSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Map<String, Value>>,
}

/// Public lease metadata. The claim token is returned separately to its owner.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ClaimSummary {
    pub attempt_id: String,
    pub owner: String,
    pub expires_at: String,
}

pub type Trigger = PlannerRecord<TriggerState, TriggerPayload>;
pub type Assessment = PlannerRecord<AssessmentState, AssessmentPayload>;
pub type PolicyItem = PlannerRecord<PolicyState, PolicyPayload>;
pub type Goal = PlannerRecord<GoalState, GoalPayload>;
pub type Task = PlannerRecord<TaskState, TaskPayload>;

/// A heterogeneous record; serde exposes the plain record envelope.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Record {
    Observation(Observation),
    Trigger(Trigger),
    Assessment(Assessment),
    Policy(PolicyItem),
    Goal(Goal),
    Task(Task),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ItemSummary {
    pub id: String,
    pub kind: RecordKind,
    pub title: String,
    pub summary: String,
    pub tags: Vec<String>,
    pub state: ItemState,
    pub revision: u64,
    pub content_revision: u64,
    pub content_updated_at: String,
}
