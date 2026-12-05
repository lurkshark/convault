//! Typed worker operations on a selected vault session.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{BasisRef, EditResult, Goal, RecordLink, Task, VaultError, VaultSession, work_service};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PeekNextTask {
    pub capabilities: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimNextTask {
    pub capabilities: Option<Vec<String>>,
    #[serde(default = "default_lease_seconds")]
    pub lease_seconds: u64,
    pub request_id: String,
}

fn default_lease_seconds() -> u64 {
    600
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CompleteTask {
    pub task_id: String,
    pub claim_token: String,
    pub result: Map<String, Value>,
    pub observation_ids: Option<Vec<String>>,
    pub assessment_refs: Option<Vec<BasisRef>>,
    pub external_refs: Option<Vec<Map<String, Value>>>,
    pub request_id: String,
}

/// The two terminal decisions accepted by `finish_goal`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalDecision {
    Achieved,
    Abandoned,
}

/// States a planner can switch between before evaluating a goal.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenGoalState {
    Active,
    Paused,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SetGoalState {
    pub goal_id: String,
    pub expected_revision: u64,
    pub state: OpenGoalState,
    pub reason: String,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FinishGoal {
    pub goal_id: String,
    pub expected_revision: u64,
    pub state: GoalDecision,
    pub evaluation: String,
    pub observation_ids: Vec<String>,
    pub assessment_refs: Option<Vec<BasisRef>>,
    pub external_refs: Option<Vec<Map<String, Value>>>,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ClaimResult {
    pub task: Task,
    pub claim: Claim,
    pub previous_attempts: Vec<TaskAttempt>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Claim {
    pub attempt_id: String,
    pub attempt: u64,
    pub token: String,
    pub expires_at: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptOutcome {
    Succeeded,
    Expired,
}

/// A task attempt's public history, including any submitted evidence.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TaskAttempt {
    pub id: String,
    pub task_id: String,
    pub attempt: u64,
    pub actor: String,
    pub started_at: String,
    pub expires_at: String,
    pub finished_at: Option<String>,
    pub outcome: Option<AttemptOutcome>,
    pub result: Option<Map<String, Value>>,
    pub external_refs: Vec<Map<String, Value>>,
    pub links: Vec<RecordLink>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CompleteResult {
    pub task: Task,
    pub attempt_id: String,
    pub goal_paused: bool,
    pub needs_goal_reassessment: bool,
}

impl VaultSession<'_> {
    /// Pauses or resumes planning work under a nonterminal goal.
    pub fn set_goal_state(&self, args: SetGoalState) -> Result<EditResult<Goal>, VaultError> {
        crate::goal_state::set_goal_state(self, args)
    }

    /// Previews the next eligible task without acquiring it.
    pub fn peek_next_task(&self, args: PeekNextTask) -> Result<Option<Task>, VaultError> {
        self.peek_next_task_with_clock(args, &std::time::SystemTime::now)
    }

    /// Uses a host-supplied clock for task eligibility and lease deadlines.
    pub fn peek_next_task_with_clock(
        &self,
        args: PeekNextTask,
        clock: &dyn Fn() -> std::time::SystemTime,
    ) -> Result<Option<Task>, VaultError> {
        work_service::peek_next_task(self, args, clock)
    }

    /// Acquires the next eligible task or replays the original claim result.
    pub fn claim_next_task(&self, args: ClaimNextTask) -> Result<Option<ClaimResult>, VaultError> {
        self.claim_next_task_with_clock(args, &std::time::SystemTime::now)
    }

    /// Uses a host-supplied clock for task eligibility and lease deadlines.
    pub fn claim_next_task_with_clock(
        &self,
        args: ClaimNextTask,
        clock: &dyn Fn() -> std::time::SystemTime,
    ) -> Result<Option<ClaimResult>, VaultError> {
        work_service::claim_next_task(self, args, clock)
    }

    /// Finalizes a claimed task and its attempt in one mutation.
    pub fn complete_task(&self, args: CompleteTask) -> Result<CompleteResult, VaultError> {
        self.complete_task_with_clock(args, &std::time::SystemTime::now)
    }

    /// Uses a host-supplied clock for task eligibility and lease deadlines.
    pub fn complete_task_with_clock(
        &self,
        args: CompleteTask,
        clock: &dyn Fn() -> std::time::SystemTime,
    ) -> Result<CompleteResult, VaultError> {
        work_service::complete_task(self, args, clock)
    }

    /// Records an explicit evaluation and terminal goal decision.
    pub fn finish_goal(&self, args: FinishGoal) -> Result<EditResult<Goal>, VaultError> {
        work_service::finish_goal(self, args)
    }

    /// Reads public claim metadata and the result at the requested task revision.
    pub fn read_task_execution(
        &self,
        args: crate::ReadItem,
    ) -> Result<crate::TaskExecution, VaultError> {
        work_service::read_task_execution(self, args)
    }

    /// Reads a goal's explicit decision at its requested revision.
    pub fn read_goal_resolution(
        &self,
        args: crate::ReadItem,
    ) -> Result<Option<crate::GoalResolution>, VaultError> {
        work_service::read_goal_resolution(self, args)
    }

    /// Reads a local task's attempts in attempt-number order.
    pub fn list_task_attempts(&self, task_id: &str) -> Result<Vec<TaskAttempt>, VaultError> {
        work_service::list_task_attempts(self, task_id)
    }
}
