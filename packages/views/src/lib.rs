//! Public API for views.

use std::error::Error;
use std::fmt;

use serde_json::Value;
use vault::{VaultError, VaultSession};

#[path = "internal/brief_delivery.rs"]
mod brief_delivery;
mod internal;
#[path = "internal/markdown.rs"]
mod markdown;

/// Maximum UTF-8 bytes returned by a single Markdown read.
pub const MAX_MARKDOWN_BYTES: usize = 64 * 1024;

/// A failed vault view lookup or a response that cannot fit its limit.
#[derive(Debug)]
#[non_exhaustive]
pub enum ViewError {
    Vault(VaultError),
    BudgetExceeded {
        item_id: String,
        max_bytes: usize,
        minimum_required_bytes: usize,
    },
    TextLimitExceeded {
        path: String,
        max_bytes: usize,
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
            Self::TextLimitExceeded { path, max_bytes } => {
                write!(
                    formatter,
                    "Markdown read for {path} exceeds {max_bytes} bytes"
                )
            }
        }
    }
}

impl Error for ViewError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Vault(error) => Some(error),
            Self::BudgetExceeded { .. } | Self::TextLimitExceeded { .. } => None,
        }
    }
}

impl From<VaultError> for ViewError {
    fn from(error: VaultError) -> Self {
        Self::Vault(error)
    }
}

/// Read-only views bound to the selected vault and a host-supplied invocation ID.
pub struct InvocationView<'session, 'vault> {
    session: &'session VaultSession<'vault>,
    invocation_id: &'session str,
}

impl<'session, 'vault> InvocationView<'session, 'vault> {
    pub fn new(session: &'session VaultSession<'vault>, invocation_id: &'session str) -> Self {
        Self {
            session,
            invocation_id,
        }
    }

    /// Reads Markdown at `/`, `/<kind>/index.md`, `/<kind>/<id>.md`, or
    /// `/history/<id>/<revision>.md`. Kind names are plural. Index pages link
    /// to their continuation using an opaque `cursor` query parameter.
    ///
    /// Line numbers are inclusive and one-based. `None` reads through the end
    /// of the document. An excerpt over [`MAX_MARKDOWN_BYTES`] fails as a whole.
    pub fn read_text(
        &self,
        path: &str,
        start_line: usize,
        end_line: Option<usize>,
    ) -> Result<String, ViewError> {
        markdown::read_text(self.session, self.invocation_id, path, start_line, end_line)
    }

    /// Reads a whole UTF-8 file for the virtual OS using the same vault view.
    pub fn read_virtual_text(&self, path: &str) -> Result<String, ViewError> {
        self.read_text(path, 1, None)
    }

    /// Reads a task brief and records the content delivered to this invocation.
    pub fn get_task_context(&self, task_id: &str, max_bytes: usize) -> Result<Value, ViewError> {
        brief_delivery::deliver(
            self.session,
            self.invocation_id,
            "get_task_context",
            get_task_context(self.session, task_id, max_bytes)?,
        )
    }

    /// Reads a goal brief and records the content delivered to this invocation.
    pub fn get_goal_context(&self, goal_id: &str, max_bytes: usize) -> Result<Value, ViewError> {
        brief_delivery::deliver(
            self.session,
            self.invocation_id,
            "get_goal_context",
            get_goal_context(self.session, goal_id, max_bytes)?,
        )
    }

    /// Reads an Assessment brief and records the content delivered to this invocation.
    pub fn get_assessment_context(
        &self,
        assessment_id: &str,
        max_bytes: usize,
    ) -> Result<Value, ViewError> {
        brief_delivery::deliver(
            self.session,
            self.invocation_id,
            "get_assessment_context",
            get_assessment_context(self.session, assessment_id, max_bytes)?,
        )
    }
}

/// Reads a task brief from the selected vault session.
///
/// The object includes `task`, `goal`, `concerns`, `guardrails`, `evidence`,
/// `assessments`, `attempts`, and `dependencies` with current predecessor
/// `item_id`, `revision`, `state`, and `result`. Record members use vault
/// envelope field names.
/// `max_bytes` bounds the compact JSON encoding of the entire brief.
/// All brief variants include `encoded_bytes`, `included` references with
/// `item_id` and `revision`, and `omitted` references with those fields and
/// the omitted `field`.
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
