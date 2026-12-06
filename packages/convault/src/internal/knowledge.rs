use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    ExecutionFailure, ExecutionFailureStatus, VaultError, VaultErrorKind, VaultGrant,
    dispatch::{self, arguments::is_item_id},
    store::{StagingDirectory, Store, files::markdown_document, scripts::valid_alias},
};

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ITEMS: usize = 64;
const MAX_HISTORY: u64 = 128;
const MAX_SCRIPTS: usize = 16;

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct ExactRef {
    pub vault_id: String,
    pub id: String,
    pub revision: i64,
}

impl ExactRef {
    pub(crate) fn parse(value: &Value) -> Option<Self> {
        let fields = value.as_object()?;
        if fields.len() != 3 {
            return None;
        }
        let vault_id = fields.get("vault_id")?.as_str()?;
        let id = fields.get("id")?.as_str()?;
        let revision = fields.get("revision")?.as_i64()?;
        if !is_item_id(id)
            || vault_id.len() != 32
            || !vault_id.bytes().all(|byte| byte.is_ascii_hexdigit())
            || revision < 1
        {
            return None;
        }
        Some(Self {
            vault_id: vault_id.into(),
            id: id.into(),
            revision,
        })
    }

    fn value(&self) -> Value {
        json!({"vault_id": self.vault_id, "id": self.id, "revision": self.revision})
    }

    fn path(&self) -> String {
        format!("history/{}/{}.md", self.id, self.revision)
    }
}

pub(crate) struct Selection {
    pub items: BTreeSet<ExactRef>,
    pub scripts: BTreeSet<(String, i64)>,
    pub guidance_revision: Option<i64>,
    pub history_budget: usize,
}

impl Selection {
    fn parse(value: &Value) -> Result<Self, ExecutionFailure> {
        let invalid = || failure("VALIDATION_ERROR", "invalid knowledge selection");
        let fields = value.as_object().ok_or_else(invalid)?;
        if fields.keys().any(|key| {
            !matches!(
                key.as_str(),
                "items" | "scripts" | "guidance_revision" | "history_budget"
            )
        }) {
            return Err(invalid());
        }
        let empty = Vec::new();
        let items = fields
            .get("items")
            .map_or(Some(&empty), Value::as_array)
            .ok_or_else(invalid)?;
        let scripts = fields
            .get("scripts")
            .map_or(Some(&empty), Value::as_array)
            .ok_or_else(invalid)?;
        let history = fields
            .get("history_budget")
            .map_or(Some(16), Value::as_u64)
            .ok_or_else(invalid)?;
        if items.len() > MAX_ITEMS || scripts.len() > MAX_SCRIPTS || history > MAX_HISTORY {
            return Err(failure(
                "BUDGET_EXCEEDED",
                "knowledge selection exceeds its record budget",
            ));
        }
        let items = items
            .iter()
            .map(ExactRef::parse)
            .collect::<Option<BTreeSet<_>>>()
            .ok_or_else(invalid)?;
        let scripts = scripts
            .iter()
            .map(parse_script)
            .collect::<Option<BTreeSet<_>>>()
            .ok_or_else(invalid)?;
        let guidance_revision = fields
            .get("guidance_revision")
            .map(|revision| {
                revision
                    .as_i64()
                    .filter(|revision| *revision > 0)
                    .ok_or_else(invalid)
            })
            .transpose()?;
        if items.is_empty() && scripts.is_empty() && guidance_revision.is_none() {
            return Err(invalid());
        }
        Ok(Self {
            items,
            scripts,
            guidance_revision,
            history_budget: history as usize,
        })
    }
}

fn parse_script(value: &Value) -> Option<(String, i64)> {
    if value.as_object()?.len() != 2 {
        return None;
    }
    let alias = value["alias"].as_str().filter(|alias| valid_alias(alias))?;
    let revision = value["revision"]
        .as_i64()
        .filter(|revision| *revision > 0)?;
    Some((alias.into(), revision))
}

pub(crate) struct SnapshotItem {
    pub record: Value,
    pub refs: Vec<(&'static str, ExactRef)>,
}

pub(crate) struct Snapshot {
    pub vault_id: String,
    pub instance_epoch: String,
    pub watermark: i64,
    pub exported_at: String,
    pub items: BTreeMap<ExactRef, SnapshotItem>,
    pub guidance: Option<Value>,
    pub scripts: Vec<Value>,
}

pub(super) fn export(
    store: &Store,
    selection: &Value,
    output: &Path,
    actor: &str,
    grants: &[VaultGrant],
) -> Result<Value, ExecutionFailure> {
    dispatch::validate_actor(actor)?;
    if !grants.contains(&VaultGrant::Read) {
        return Err(failure(
            "CAPABILITY_DENIED",
            "knowledge export requires read",
        ));
    }
    let selection = Selection::parse(selection)?;
    let snapshot = store.capture_knowledge(&selection)?;
    render(snapshot, selection, output)
}

fn render(
    snapshot: Snapshot,
    selection: Selection,
    output: &Path,
) -> Result<Value, ExecutionFailure> {
    let output = std::path::absolute(output).map_err(io_error)?;
    let parent = output
        .parent()
        .ok_or_else(|| failure("VALIDATION_ERROR", "expected a new output directory"))?;
    let stage = StagingDirectory::new(parent).map_err(io_error)?;
    let included: BTreeSet<_> = snapshot.items.keys().cloned().collect();
    let mut writer = PackWriter {
        root: stage.path(),
        entries: Vec::new(),
        remaining: MAX_BYTES,
    };
    for (reference, mut item) in snapshot.items {
        let mut coverage: Vec<_> = item.refs.iter().map(|(relation, target)| {
            if included.contains(target) {
                json!({"relation":relation, "ref":target.value(), "status":"included", "path":target.path()})
            } else {
                json!({"relation":relation, "ref":target.value(), "status":"omitted"})
            }
        }).collect();
        if let Some(revision) = item.record["fields"]["guidance_revision"].as_i64() {
            let included = selection.guidance_revision == Some(revision);
            let mut entry = json!({"relation":"guidance_revision", "revision":revision,
                "status":if included { "included" } else { "omitted" }});
            if included {
                entry["path"] = json!("guidance.md");
            }
            coverage.push(entry);
        }
        item.record["knowledge_reference_resolution"] = json!(coverage);
        let path = reference.path();
        writer.write(
            &path,
            markdown_document(item.record).as_bytes(),
            json!({
                "ref": reference.value(), "selected": selection.items.contains(&reference),
                "references": coverage,
            }),
        )?;
    }
    if let Some(guidance) = snapshot.guidance {
        let revision = guidance["revision"].clone();
        writer.write(
            "guidance.md",
            markdown_document(guidance).as_bytes(),
            json!({"guidance_revision": revision}),
        )?;
    }
    for mut script in snapshot.scripts {
        let code = script.as_object_mut().unwrap().remove("code").unwrap();
        let path = format!(
            "scripts/{}/{}.py",
            script["alias"].as_str().unwrap(),
            script["revision"]
        );
        writer.write(
            &path,
            code.as_str().unwrap().as_bytes(),
            json!({"script":script}),
        )?;
    }
    let manifest = json!({
        "format":"context-vault-markdown", "version":1,
        "origin_vault":snapshot.vault_id, "origin_epoch":snapshot.instance_epoch,
        "exported_at":snapshot.exported_at, "watermark":snapshot.watermark,
        "selected":selection.items.iter().map(ExactRef::value).collect::<Vec<_>>(),
        "files":writer.entries,
    });
    let manifest_bytes = manifest.to_string();
    ensure_remaining(&mut writer.remaining, manifest_bytes.len())?;
    write_file(
        &stage.path().join("manifest.json"),
        manifest_bytes.as_bytes(),
    )
    .map_err(io_error)?;
    stage.publish_directory(&output).map_err(io_error)?;
    Ok(manifest)
}

struct PackWriter<'a> {
    root: &'a Path,
    entries: Vec<Value>,
    remaining: usize,
}

impl PackWriter<'_> {
    fn write(
        &mut self,
        path: &str,
        bytes: &[u8],
        mut entry: Value,
    ) -> Result<(), ExecutionFailure> {
        ensure_remaining(&mut self.remaining, bytes.len())?;
        let destination = self.root.join(path);
        fs::create_dir_all(destination.parent().expect("pack file has a parent"))
            .map_err(io_error)?;
        write_file(&destination, bytes).map_err(io_error)?;
        entry["path"] = json!(path);
        entry["sha256"] = json!(format!("{:x}", Sha256::digest(bytes)));
        self.entries.push(entry);
        Ok(())
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

pub(crate) fn ensure_remaining(
    remaining: &mut usize,
    bytes: usize,
) -> Result<(), ExecutionFailure> {
    *remaining = remaining
        .checked_sub(bytes)
        .ok_or_else(|| failure("BUDGET_EXCEEDED", "knowledge pack exceeds its byte budget"))?;
    Ok(())
}

pub(crate) fn snapshot_budget() -> usize {
    MAX_BYTES
}

pub(crate) fn failure(code: &str, message: impl Into<String>) -> ExecutionFailure {
    ExecutionFailure {
        status: ExecutionFailureStatus::Failed,
        code: code.into(),
        message: message.into(),
    }
}

pub(crate) fn store_error(error: VaultError) -> ExecutionFailure {
    let code = if error.kind() == VaultErrorKind::Busy {
        "BUSY"
    } else {
        "OTHER"
    };
    failure(code, error.to_string())
}

fn io_error(error: io::Error) -> ExecutionFailure {
    let code = if error.kind() == io::ErrorKind::AlreadyExists {
        "ALREADY_EXISTS"
    } else {
        "IO_ERROR"
    };
    failure(code, error.to_string())
}
