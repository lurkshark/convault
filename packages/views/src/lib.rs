//! Public API for views.

use std::error::Error;
use std::fmt;

use serde_json::Value;
use vault::{VaultError, VaultSession};

mod internal;

/// A failed brief lookup or a budget that cannot fit the required fields.
#[derive(Debug)]
#[non_exhaustive]
pub enum ViewError {
    Vault(VaultError),
    BudgetExceeded {
        item_id: String,
        max_bytes: usize,
        minimum_required_bytes: usize,
    },
}

impl fmt::Display for ViewError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vault(error) => error.fmt(formatter),
            Self::BudgetExceeded {
                item_id,
                max_bytes,
                minimum_required_bytes,
            } => write!(
                formatter,
                "brief for {item_id} needs at least {minimum_required_bytes} bytes (budget {max_bytes})"
            ),
        }
    }
}

impl Error for ViewError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Vault(error) => Some(error),
            Self::BudgetExceeded { .. } => None,
        }
    }
}

impl From<VaultError> for ViewError {
    fn from(error: VaultError) -> Self {
        Self::Vault(error)
    }
}

/// Reads a task brief from the selected vault session.
///
/// The object includes `task`, `goal`, `concerns`, `guardrails`, `evidence`,
/// `assessments`, and `attempts`. Record members use vault envelope field names.
/// `max_bytes` bounds the compact JSON encoding of the entire brief.
pub fn get_task_context(
    session: &VaultSession<'_>,
    task_id: &str,
    max_bytes: usize,
) -> Result<Value, ViewError> {
    internal::get_task_context(session, task_id, max_bytes)
}

/// Reads a goal brief from the selected vault session.
///
/// The object includes `goal`, `resolution` (null until an explicit evaluation),
/// `assessments` cited by the goal, and `tasks` with `task`, `result`, `evidence`,
/// and `assessments` for each task. Record members use vault envelope field names.
/// `max_bytes` bounds the compact JSON encoding of the entire brief.
pub fn get_goal_context(
    session: &VaultSession<'_>,
    goal_id: &str,
    max_bytes: usize,
) -> Result<Value, ViewError> {
    internal::get_goal_context(session, goal_id, max_bytes)
}

/// Reads an Assessment and resolves its direct `based_on` links.
///
/// The object includes `assessment` and `basis` entries with the original `link`
/// and the resolved `record`. Record members use vault envelope field names.
/// `max_bytes` bounds the compact JSON encoding of the entire brief.
pub fn get_assessment_context(
    session: &VaultSession<'_>,
    assessment_id: &str,
    max_bytes: usize,
) -> Result<Value, ViewError> {
    internal::get_assessment_context(session, assessment_id, max_bytes)
}
