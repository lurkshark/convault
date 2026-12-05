//! Typed planner operations on a selected vault session.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    Assessment, BasisRef, Goal, ItemState, ItemSummary, Observation, PolicyItem, PolicyKind,
    Record, RecordKind, SourceRef, Task, TriageDisposition, Trigger, VaultError, VaultSession,
    full_capture, planner,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IngestTrigger {
    pub source: SourceRef,
    pub episode_key: String,
    pub title: String,
    pub body: String,
    pub source_version: Option<String>,
    #[serde(default = "full_capture")]
    pub capture_selector: String,
    pub captured_at: Option<String>,
    pub source_occurred_at: Option<String>,
    pub source_url: Option<String>,
    #[serde(default)]
    pub is_partial: bool,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreateAssessment {
    pub title: String,
    pub conclusion: String,
    pub body: String,
    pub basis: Vec<BasisRef>,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub uncertainty: String,
    #[serde(default)]
    pub basis_note: String,
    pub tags: Option<Vec<String>>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreatePolicyItem {
    pub kind: PolicyKind,
    pub title: String,
    pub instruction: String,
    pub scope: Option<Map<String, Value>>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UpdatePolicyItem {
    pub item_id: String,
    pub expected_revision: u64,
    pub patch: Map<String, Value>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EnsureGoal {
    pub dedupe_key: String,
    pub title: String,
    pub outcome: String,
    pub acceptance_criteria: Vec<String>,
    #[serde(default)]
    pub rationale: String,
    pub trigger_ids: Option<Vec<String>>,
    pub concern_ids: Option<Vec<String>>,
    pub observation_ids: Option<Vec<String>>,
    pub assessment_refs: Option<Vec<BasisRef>>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EnsureTask {
    pub goal_id: String,
    pub dedupe_key: String,
    pub title: String,
    pub action: String,
    pub expected_result: String,
    pub depends_on: Option<Vec<String>>,
    pub required_capabilities: Option<Vec<String>>,
    #[serde(default)]
    pub priority: i64,
    pub not_before: Option<String>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordTriage {
    pub trigger_id: String,
    pub expected_revision: u64,
    pub disposition: TriageDisposition,
    pub reviewed_observation_ids: Vec<String>,
    pub rationale: String,
    pub goal_ids: Option<Vec<String>>,
    pub review_after: Option<String>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateItem {
    pub item_id: String,
    pub expected_revision: u64,
    pub patch: Map<String, Value>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReadItem {
    pub item_id: String,
    pub revision: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ListItems {
    pub kind: Option<RecordKind>,
    pub state: Option<ItemState>,
    pub tags: Option<Vec<String>>,
    pub goal_id: Option<String>,
    pub cursor: Option<String>,
    pub limit: usize,
}

impl Default for ListItems {
    fn default() -> Self {
        Self {
            kind: None,
            state: None,
            tags: None,
            goal_id: None,
            cursor: None,
            limit: 50,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Changes {
    pub after: Option<String>,
    pub through: Option<String>,
    pub kinds: Option<Vec<RecordKind>>,
    pub limit: usize,
}

impl Default for Changes {
    fn default() -> Self {
        Self {
            after: None,
            through: None,
            kinds: None,
            limit: 100,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct IngestResult {
    pub trigger: Trigger,
    pub observation: Observation,
    pub created: IngestCreated,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct IngestCreated {
    pub trigger: bool,
    pub observation: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CreateResult<T> {
    pub item: T,
    pub created: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EnsureResult<T> {
    pub item: T,
    pub created: bool,
    pub definition_matches: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EditResult<T> {
    pub item: T,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ItemPage {
    pub items: Vec<ItemSummary>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Change {
    pub item_id: String,
    pub kind: RecordKind,
    pub revision: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ChangePage {
    pub changes: Vec<Change>,
    pub next_cursor: String,
    pub through: String,
    pub has_more: bool,
}

/// Historical receipt whose result can have any supported mutation shape.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RequestReceipt {
    pub request_id: String,
    pub actor: String,
    pub operation: String,
    pub payload_hash: String,
    pub committed_at: String,
    pub result: Value,
}

impl VaultSession<'_> {
    pub fn ingest_trigger(&self, args: IngestTrigger) -> Result<IngestResult, VaultError> {
        planner::ingest_trigger(self, args)
    }

    pub fn create_assessment(
        &self,
        args: CreateAssessment,
    ) -> Result<CreateResult<Assessment>, VaultError> {
        planner::create_assessment(self, args)
    }

    pub fn create_policy_item(
        &self,
        args: CreatePolicyItem,
    ) -> Result<CreateResult<PolicyItem>, VaultError> {
        planner::create_policy_item(self, args)
    }

    pub fn update_policy_item(
        &self,
        args: UpdatePolicyItem,
    ) -> Result<EditResult<PolicyItem>, VaultError> {
        planner::update_policy_item(self, args)
    }

    pub fn ensure_goal(&self, args: EnsureGoal) -> Result<EnsureResult<Goal>, VaultError> {
        planner::ensure_goal(self, args)
    }

    pub fn ensure_task(&self, args: EnsureTask) -> Result<EnsureResult<Task>, VaultError> {
        planner::ensure_task(self, args)
    }

    pub fn record_triage(&self, args: RecordTriage) -> Result<EditResult<Trigger>, VaultError> {
        planner::record_triage(self, args)
    }

    pub fn update_item(&self, args: UpdateItem) -> Result<EditResult<Record>, VaultError> {
        planner::update_item(self, args)
    }

    /// Implements the cross-kind v0.2 read_item operation.
    pub fn read_record(&self, args: ReadItem) -> Result<Record, VaultError> {
        planner::read_item(self, args)
    }

    pub fn list_items(&self, args: ListItems) -> Result<ItemPage, VaultError> {
        planner::list_items(self, args)
    }

    /// Reads the semantic changes committed in this vault.
    pub fn changes(&self, args: Changes) -> Result<ChangePage, VaultError> {
        planner::changes(self, args)
    }

    /// Looks up the original result of any mutation by this actor.
    pub fn get_request_receipt(
        &self,
        request_id: &str,
    ) -> Result<Option<RequestReceipt>, VaultError> {
        planner::get_receipt(self, request_id)
    }
}
