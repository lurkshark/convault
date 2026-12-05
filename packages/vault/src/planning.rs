//! Typed planner operations on a selected vault session.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    Assessment, BasisRef, Goal, ItemState, ItemSummary, Observation, ObservationState, PolicyItem,
    PolicyKind, Record, RecordKind, SourceRef, Task, TriageDisposition, Trigger, VaultError,
    VaultSession, continuation, full_capture, planner,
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

/// A full-text search over current records in the selected vault.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SearchText {
    pub query: String,
    pub kind: Option<RecordKind>,
    pub goal_id: Option<String>,
    pub cursor: Option<String>,
    #[serde(default = "default_page_limit")]
    pub limit: usize,
}

/// Inclusive, one-based line numbers in the returned text view.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LineRange {
    pub start_line: usize,
    pub end_line: usize,
}

/// Host metadata for content delivered to a caller.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Materialization {
    pub item_id: String,
    pub revision: u64,
    pub operation: String,
    pub bytes: usize,
    pub line_range: Option<LineRange>,
}

/// A delivery attributed to the session's actor and the host's invocation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MaterializationEvent {
    pub actor: String,
    pub invocation_id: String,
    pub returned_at: String,
    pub content: Materialization,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MaterializationReport {
    pub events: Vec<MaterializationEvent>,
    /// Number of distinct (item ID, semantic revision) pairs delivered.
    pub distinct_revisions: usize,
}

/// Caller-supplied v0.2 arguments for reporting a recheck.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordCheck {
    pub item_id: String,
    pub expected_content_revision: u64,
    pub outcome: CheckOutcome,
    pub method: String,
    pub scope: String,
    pub evidence_ids: Vec<String>,
    pub note: String,
    pub request_id: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckOutcome {
    Confirmed,
    Contradicted,
    Inconclusive,
}

/// An attributed report about one authored content revision.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CheckReport {
    pub item_id: String,
    pub content_revision: u64,
    pub outcome: CheckOutcome,
    pub method: String,
    pub scope: String,
    pub evidence_ids: Vec<String>,
    pub note: String,
    pub actor: String,
    pub reported_at: String,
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

    /// Returns a bounded page of summaries and a continuation for the same search.
    pub fn search_text(&self, args: SearchText) -> Result<ItemPage, VaultError> {
        crate::evidence::search_text(self, args)
    }

    /// Registers returned content using the host's invocation ID and the session actor.
    pub fn register_materialization(
        &self,
        invocation_id: &str,
        content: Materialization,
    ) -> Result<(), VaultError> {
        crate::evidence::register_materialization(self, invocation_id, content)
    }

    /// Recovers deliveries and their distinct revision count for this actor and invocation.
    pub fn materializations(
        &self,
        invocation_id: &str,
    ) -> Result<MaterializationReport, VaultError> {
        crate::evidence::materializations(self, invocation_id)
    }

    /// Stores an explicit check, or replays its original result for the same request.
    pub fn record_check(&self, args: RecordCheck) -> Result<CheckReport, VaultError> {
        crate::evidence::record_check(self, args)
    }

    /// Recovers reports attributed to the exact content revision in the selected vault.
    ///
    /// A missing revision is reported in content revision units.
    pub fn list_check_reports(
        &self,
        item_id: &str,
        content_revision: u64,
    ) -> Result<Vec<CheckReport>, VaultError> {
        crate::evidence::list_check_reports(self, item_id, content_revision)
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

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SetObservationState {
    pub item_id: String,
    pub expected_revision: u64,
    pub state: ObservationState,
    pub request_id: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssessmentDecision {
    Superseded,
    Retracted,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SetAssessmentState {
    pub assessment_id: String,
    pub expected_revision: u64,
    pub state: AssessmentDecision,
    pub reason: String,
    pub replacement_id: Option<String>,
    pub expected_replacement_revision: Option<u64>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AssessmentStateResult {
    pub item: Assessment,
    pub replacement: Option<Assessment>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LinkItems {
    pub source_id: String,
    pub relation: String,
    pub target_id: String,
    pub expected_revision: u64,
    pub target_revision: Option<u64>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ListRevisions {
    pub item_id: String,
    pub cursor: Option<String>,
    #[serde(default = "default_page_limit")]
    pub limit: usize,
}

#[derive(Clone, Debug)]
pub struct ListDeferredTriggers {
    pub due_at: SystemTime,
    pub cursor: Option<String>,
    pub limit: usize,
}

fn default_page_limit() -> usize {
    ListItems::default().limit
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointConsumer {
    pub consumer_id: String,
    pub cursor: String,
    pub expected_cursor: Option<String>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CheckpointResult {
    pub cursor: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BatchResult {
    pub results: Vec<Value>,
    pub aliases: Map<String, Value>,
}

impl VaultSession<'_> {
    /// Lists revision summaries for a single item. Use exact reads for full records.
    pub fn list_revisions(&self, args: ListRevisions) -> Result<ItemPage, VaultError> {
        continuation::list_revisions(self, args)
    }

    /// Lists deferred triggers whose review time is due at the supplied host time.
    pub fn list_deferred_triggers(
        &self,
        args: ListDeferredTriggers,
    ) -> Result<ItemPage, VaultError> {
        continuation::list_deferred_triggers(self, args)
    }

    pub fn set_observation_state(
        &self,
        args: SetObservationState,
    ) -> Result<EditResult<Observation>, VaultError> {
        continuation::set_observation_state(self, args)
    }

    pub fn set_assessment_state(
        &self,
        args: SetAssessmentState,
    ) -> Result<AssessmentStateResult, VaultError> {
        continuation::set_assessment_state(self, args)
    }

    pub fn link_items(&self, args: LinkItems) -> Result<EditResult<Record>, VaultError> {
        continuation::link_items(self, args)
    }

    /// Reads the reason recorded by a lifecycle transition at the selected revision.
    pub fn read_state_reason(&self, args: ReadItem) -> Result<Option<String>, VaultError> {
        continuation::read_state_reason(self, args)
    }

    /// Reads a consumer's last explicit checkpoint in this vault.
    pub fn get_consumer_checkpoint(&self, consumer_id: &str) -> Result<Option<String>, VaultError> {
        continuation::get_consumer_checkpoint(self, consumer_id)
    }

    /// Advances a consumer's durable cursor using compare-and-set.
    pub fn checkpoint_consumer(
        &self,
        args: CheckpointConsumer,
    ) -> Result<CheckpointResult, VaultError> {
        continuation::checkpoint_consumer(self, args)
    }

    /// Executes a v0.2 batch envelope with one outer request ID.
    ///
    /// Supported commands are add_observation, set_observation_state, ensure_goal,
    /// ensure_task, record_triage, record_check, update_item, link_items, set_task_state,
    /// set_goal_state, finish_goal, complete_task, checkpoint_consumer,
    /// create_assessment and set_assessment_state. Each command has an operation,
    /// arguments and optional alias. References use `{"$ref": "alias.field"}`
    /// to select from an earlier command result.
    ///
    /// The compact UTF-8 JSON envelope can contain 1 to 100 commands and at most
    /// 2 MiB. Aliases are unique lowercase identifiers. Only the outer envelope
    /// carries a request ID.
    pub fn apply_batch(&self, envelope: Value) -> Result<BatchResult, VaultError> {
        self.apply_batch_with_clock(envelope, &SystemTime::now)
    }

    pub fn apply_batch_with_clock(
        &self,
        envelope: Value,
        clock: &dyn Fn() -> SystemTime,
    ) -> Result<BatchResult, VaultError> {
        continuation::apply_batch(self, envelope, clock)
    }
}
