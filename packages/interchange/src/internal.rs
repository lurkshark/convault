//! Filesystem snapshots and verified import through the vault.

use sha2::{Digest, Sha256};
use vault::{ImportConflict, ImportConflictCode, ImportSubject};

use super::*;

mod bundle;
mod files;
mod markdown;

const PLAN_VERSION: u32 = 1;

pub(super) fn export(
    session: &VaultSession<'_>,
    directory: &Path,
    limits: SnapshotLimits,
) -> Result<(), InterchangeError> {
    let snapshot = session
        .export_snapshot(limits)
        .map_err(InterchangeError::Vault)?;
    bundle::write(directory, snapshot)
}

pub(super) fn plan_import(
    session: &VaultSession<'_>,
    directory: &Path,
    adopt_policy: bool,
) -> Result<OkfImportPlan, InterchangeError> {
    let input = bundle::Input::read(directory, None)?;
    let batch = input.batch(directory, adopt_policy)?;
    let vault_plan = session
        .plan_import(&batch)
        .map_err(InterchangeError::Vault)?;
    let mut plan = OkfImportPlan {
        version: PLAN_VERSION,
        input_hashes: input.hashes,
        base_revisions: input.manifest.base_revisions,
        adopt_policy,
        vault_plan,
    };
    let vault_hash = &plan.vault_plan.batch_hash;
    plan.vault_plan.batch_hash = format!("{vault_hash}:{}", input_binding(&plan, vault_hash));
    Ok(plan)
}

pub(super) fn apply_import(
    session: &VaultSession<'_>,
    directory: &Path,
    plan: &OkfImportPlan,
    request_id: &str,
) -> Result<ImportResult, InterchangeError> {
    use ImportConflictCode::{BatchChanged, InvalidVersionMapping};

    if plan.version != PLAN_VERSION {
        return Err(InterchangeError::UnsupportedPlanVersion {
            version: plan.version,
        });
    }
    let input = bundle::Input::read(directory, Some(&plan.input_hashes))?;
    let batch = input.batch(directory, plan.adopt_policy)?;
    if input.manifest.base_revisions != plan.base_revisions {
        return Err(reject(ImportSubject::Batch, InvalidVersionMapping));
    }
    // The vault checks its batch digest and the reviewed destination, revisions,
    // actions and mappings in the same transaction that applies the batch.
    let (vault_hash, binding) = plan
        .vault_plan
        .batch_hash
        .split_once(':')
        .ok_or_else(|| reject(ImportSubject::Batch, BatchChanged))?;
    if input_binding(plan, vault_hash) != binding {
        return Err(reject(ImportSubject::Batch, BatchChanged));
    }
    let mut vault_plan = plan.vault_plan.clone();
    vault_plan.batch_hash = vault_hash.to_owned();
    session
        .apply_import(&batch, &vault_plan, request_id)
        .map_err(InterchangeError::Vault)
}

fn input_binding(plan: &OkfImportPlan, vault_hash: &str) -> String {
    let binding = (
        plan.version,
        vault_hash,
        &plan.input_hashes,
        &plan.base_revisions,
        plan.adopt_policy,
    );
    digest(&serde_json::to_vec(&binding).expect("serialize plan input binding"))
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn reject(subject: ImportSubject, code: ImportConflictCode) -> InterchangeError {
    InterchangeError::Vault(VaultError::ImportRejected {
        conflicts: vec![ImportConflict { subject, code }],
    })
}

fn invalid(path: &Path, reason: impl ToString) -> InterchangeError {
    InterchangeError::InvalidInput {
        path: path.to_owned(),
        reason: reason.to_string(),
    }
}

fn unsafe_path(path: &Path) -> InterchangeError {
    InterchangeError::UnsafePath {
        path: path.to_owned(),
    }
}

fn too_large() -> InterchangeError {
    InterchangeError::Vault(VaultError::ValidationError { field: "batch" })
}
