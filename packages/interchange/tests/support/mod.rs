use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use interchange::OkfImportPlan;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use vault::{
    Assessment, BasisRef, CreateAssessment, ImportEntry, ImportSubject, ReadItem, Record,
    SnapshotIdentity, UpdateItem, Vault, VaultSession,
};

pub const ACTOR: &str = "okf-operator";
pub const MANIFEST: &str = "manifest.json";
pub const OBSERVATION: &str = "observations/obs_example.md";
pub const ASSESSMENT: &str = "assessments/asm_example.md";

pub struct TestDirectory(PathBuf);

impl TestDirectory {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("okf-eval-{}-{number}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create test directory {path:?}: {error}"),
            }
        }
    }

    pub fn directory(&self, name: &str) -> PathBuf {
        let directory = self.0.join(name);
        fs::create_dir(&directory).unwrap();
        directory
    }

    pub fn vault(&self, name: &str) -> Vault {
        Vault::initialize(&self.directory(name)).unwrap()
    }

    pub fn fixture(&self, name: &str) -> PathBuf {
        let directory = self.directory(name);
        let source = fixture_path();
        let manifest = manifest(&source);
        for path in files(&manifest)
            .keys()
            .map(String::as_str)
            .chain([MANIFEST])
        {
            let destination = directory.join(path);
            fs::create_dir_all(destination.parent().unwrap()).unwrap();
            fs::copy(source.join(path), destination).unwrap();
        }
        directory
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../handoff/examples/okf-bundle")
}

pub fn manifest(directory: &Path) -> Value {
    serde_json::from_slice(&fs::read(directory.join(MANIFEST)).unwrap()).unwrap()
}

pub fn write_manifest(directory: &Path, manifest: &Value) {
    fs::write(
        directory.join(MANIFEST),
        serde_json::to_vec_pretty(manifest).unwrap(),
    )
    .unwrap();
}

pub fn files(manifest: &Value) -> BTreeMap<String, String> {
    serde_json::from_value(manifest["files"].clone()).unwrap()
}

pub fn sha256(path: &Path) -> String {
    format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
}

pub fn actual_hashes(directory: &Path) -> BTreeMap<String, String> {
    files(&manifest(directory))
        .into_keys()
        .chain([MANIFEST.to_owned()])
        .map(|path| {
            let hash = sha256(&directory.join(&path));
            (path, hash)
        })
        .collect()
}

pub fn replace(directory: &Path, path: &str, original: &str, replacement: &str) {
    let path = directory.join(path);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(original), "missing {original:?} in {path:?}");
    fs::write(path, text.replacen(original, replacement, 1)).unwrap();
}

pub fn frontmatter(directory: &Path, path: &str) -> (Value, String) {
    let text = fs::read_to_string(directory.join(path)).unwrap();
    let text = text.strip_prefix("---\n").expect("YAML frontmatter");
    let (yaml, body) = text.split_once("\n---\n").expect("end of YAML frontmatter");
    (serde_yaml_ng::from_str(yaml).unwrap(), body.into())
}

pub fn identity(vault: &Vault) -> SnapshotIdentity {
    SnapshotIdentity {
        vault_id: vault.id().as_str().into(),
        change_log_epoch: vault.change_log_epoch().as_str().into(),
    }
}

pub fn reviewed(plan: &OkfImportPlan) {
    assert!(
        plan.vault_plan.conflicts.is_empty(),
        "{:?}",
        plan.vault_plan.conflicts
    );
}

pub fn action<'a>(plan: &'a OkfImportPlan, id: &str) -> &'a ImportEntry {
    let subject = ImportSubject::Record(id.into());
    let mut entries = plan
        .vault_plan
        .entries
        .iter()
        .filter(|entry| entry.subject == subject);
    let entry = entries
        .next()
        .unwrap_or_else(|| panic!("no action for {id}"));
    assert!(entries.next().is_none(), "multiple actions for {id}");
    entry
}

pub fn read(session: &VaultSession<'_>, id: &str, revision: Option<u64>) -> Record {
    session
        .read_record(ReadItem {
            item_id: id.into(),
            revision,
        })
        .unwrap()
}

pub fn assessment(
    session: &VaultSession<'_>,
    name: &str,
    body: &str,
    basis: Vec<BasisRef>,
) -> Assessment {
    session
        .create_assessment(CreateAssessment {
            title: name.into(),
            conclusion: format!("Conclusion for {name}"),
            body: body.into(),
            basis,
            scope: "Synthetic run".into(),
            uncertainty: "One run".into(),
            basis_note: "Review after collecting more samples.".into(),
            tags: Some(vec!["portable".into()]),
            request_id: format!("create-{name}"),
        })
        .unwrap()
        .item
}

pub fn edit(
    session: &VaultSession<'_>,
    assessment: &Assessment,
    patch: Value,
    request_id: &str,
) -> Assessment {
    let result = session
        .update_item(UpdateItem {
            item_id: assessment.id.clone(),
            expected_revision: assessment.revision,
            patch: patch.as_object().unwrap().clone(),
            request_id: request_id.into(),
        })
        .unwrap();
    let Record::Assessment(assessment) = result.item else {
        panic!("expected an Assessment")
    };
    assessment
}

pub fn basis(id: &str, revision: u64) -> BasisRef {
    BasisRef {
        item_id: id.into(),
        revision,
    }
}

pub fn revision_patch(body: &str, target: &BasisRef) -> Value {
    json!({"body":body, "basis":[target]})
}
