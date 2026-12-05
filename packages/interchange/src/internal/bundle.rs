//! Manifest inventory, batch decoding, and snapshot export.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize, de};
use vault::{
    ImportBatch, ImportConflictCode, ImportSubject, RecordKind, RecordLink, SnapshotIdentity,
    SnapshotLimits, VaultSnapshot,
};

use super::files::{Directory, check_path, component};
use super::markdown::{
    self, INDEX, Index, Link, OKF_VERSION, PROFILE_VERSION, RecordData, RecordDocument, kind_names,
};
use super::{InterchangeError, digest, invalid, reject, too_large, unsafe_path};

const MANIFEST: &str = "manifest.json";
const PROCEDURES: &str = "procedures/";
const HISTORY: &str = "history/";
// Allow for YAML indentation, link paths, and the manifest in addition to the vault's JSON budget.
const FILE_BYTES_MULTIPLIER: usize = 4;

#[derive(Deserialize, Serialize)]
pub(super) struct Manifest {
    profile_version: String,
    origin_vault_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin_change_log_epoch: Option<String>,
    exported_at: String,
    #[serde(deserialize_with = "unique_keys")]
    pub(super) base_revisions: BTreeMap<String, u64>,
    #[serde(deserialize_with = "unique_keys")]
    files: BTreeMap<String, String>,
}

fn unique_keys<'de, D: Deserializer<'de>, V: Deserialize<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, V>, D::Error> {
    struct Visitor<V>(std::marker::PhantomData<V>);

    impl<'de, V: Deserialize<'de>> de::Visitor<'de> for Visitor<V> {
        type Value = BTreeMap<String, V>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a map with unique keys")
        }

        fn visit_map<A: de::MapAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, value)) = input.next_entry::<String, V>()? {
                if result.insert(key.clone(), value).is_some() {
                    return Err(de::Error::custom(format!("duplicate key {key:?}")));
                }
            }
            Ok(result)
        }
    }

    deserializer.deserialize_map(Visitor(std::marker::PhantomData))
}

pub(super) struct Input {
    pub(super) manifest: Manifest,
    pub(super) hashes: BTreeMap<String, String>,
    files: BTreeMap<String, Vec<u8>>,
}

impl Input {
    pub(super) fn read(
        directory: &Path,
        expected: Option<&BTreeMap<String, String>>,
    ) -> Result<Self, InterchangeError> {
        let root = Directory::open(directory, false)?;
        let limits = SnapshotLimits::default();
        let mut available = limits.max_bytes * FILE_BYTES_MULTIPLIER;
        let mut hashes = BTreeMap::new();
        let mut read = |path: &str, history_hash: Option<&str>| {
            let changed = || InterchangeError::InputChanged {
                path: directory.join(path),
            };
            let bytes = root
                .read(path, &mut available)
                .map_err(|error| match error {
                    InterchangeError::Io { ref source, .. }
                        if expected.is_some() && source.kind() == io::ErrorKind::NotFound =>
                    {
                        changed()
                    }
                    error => error,
                })?;
            let hash = digest(&bytes);
            if expected.is_some_and(|expected| expected.get(path) != Some(&hash))
                || history_hash.is_some_and(|original| !original.eq_ignore_ascii_case(&hash))
            {
                return Err(changed());
            }
            hashes.insert(path.to_owned(), hash);
            Ok(bytes)
        };

        let manifest_path = directory.join(MANIFEST);
        let manifest: Manifest = serde_json::from_slice(&read(MANIFEST, None)?)
            .map_err(|error| invalid(&manifest_path, error))?;
        if manifest.files.len() > limits.max_versions + limits.max_procedures + 1
            || manifest.base_revisions.len() > limits.max_versions
        {
            return Err(too_large());
        }
        if manifest.profile_version != PROFILE_VERSION
            || manifest.origin_vault_id.trim().is_empty()
            || manifest
                .origin_change_log_epoch
                .as_ref()
                .is_some_and(|epoch| epoch.trim().is_empty())
            || !manifest.files.contains_key(INDEX)
            || manifest.files.contains_key(MANIFEST)
        {
            return Err(invalid(&manifest_path, "invalid OKF manifest"));
        }
        for (path, hash) in &manifest.files {
            check_path(path)?;
            if !path.ends_with(".md")
                || hash.len() != 64
                || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(invalid(
                    &manifest_path,
                    format!("invalid file entry {path:?}"),
                ));
            }
        }
        let mut files = BTreeMap::new();
        for (path, original) in &manifest.files {
            let history_hash = path.starts_with(HISTORY).then_some(original.as_str());
            files.insert(path.clone(), read(path, history_hash)?);
        }
        if let Some(path) =
            expected.and_then(|expected| expected.keys().find(|path| !hashes.contains_key(*path)))
        {
            check_path(path)?;
            return Err(InterchangeError::InputChanged {
                path: directory.join(path),
            });
        }
        Ok(Self {
            manifest,
            hashes,
            files,
        })
    }

    pub(super) fn batch(
        &self,
        directory: &Path,
        adopt_policy: bool,
    ) -> Result<ImportBatch, InterchangeError> {
        let index_path = directory.join(INDEX);
        let (index, _): (Index, _) = markdown::parse(&index_path, &self.files[INDEX])?;
        if index.okf_version != OKF_VERSION
            || index.profile.profile_version != PROFILE_VERSION
            || index.profile.origin_vault_id != self.manifest.origin_vault_id
            || index.profile.origin_change_log_epoch != self.manifest.origin_change_log_epoch
        {
            return Err(invalid(
                &index_path,
                "index profile or origin differs from the manifest",
            ));
        }

        let mut records = Vec::new();
        let mut procedures = Vec::new();
        let mut heads = BTreeMap::new();
        let mut versions = BTreeSet::new();
        let mut aliases = BTreeSet::new();
        let mut kinds = BTreeMap::new();
        let limits = SnapshotLimits::default();
        for (relative, bytes) in &self.files {
            if relative == INDEX {
                continue;
            }
            let path = directory.join(relative);
            if relative.starts_with(PROCEDURES) {
                if procedures.len() == limits.max_procedures {
                    return Err(too_large());
                }
                let procedure = markdown::read_procedure(&path, bytes)?;
                let alias = &procedure.definition.summary.alias;
                if !aliases.insert(alias.clone()) {
                    return Err(reject(
                        ImportSubject::Procedure(alias.clone()),
                        ImportConflictCode::DuplicateIdentity,
                    ));
                }
                procedures.push((relative, procedure));
            } else {
                if records.len() == limits.max_versions {
                    return Err(too_large());
                }
                let document = RecordDocument::parse(&path, bytes)?;
                let id = document.id().to_owned();
                let revision = document.revision();
                let current = !relative.starts_with(HISTORY);
                if !versions.insert((id.clone(), revision))
                    || (current && heads.insert(id.clone(), revision).is_some())
                {
                    return Err(record_conflict(&id, ImportConflictCode::DuplicateIdentity));
                }
                if kinds
                    .insert(id.clone(), document.kind)
                    .is_some_and(|kind| kind != document.kind)
                {
                    return Err(record_conflict(
                        &id,
                        ImportConflictCode::InvalidVersionMapping,
                    ));
                }
                records.push((relative, document, current));
            }
        }
        for id in heads.keys().chain(self.manifest.base_revisions.keys()) {
            if heads.get(id) != self.manifest.base_revisions.get(id) {
                return Err(record_conflict(
                    id,
                    ImportConflictCode::InvalidVersionMapping,
                ));
            }
        }

        let mut decoded_records = Vec::with_capacity(records.len());
        for (relative, document, current) in records {
            let path = directory.join(relative);
            let id = document.id().to_owned();
            let revision = document.revision();
            let base = heads.get(&id).copied();
            if !valid_revision(revision) || (!current && base.is_none_or(|base| revision >= base)) {
                return Err(record_conflict(
                    &id,
                    ImportConflictCode::InvalidVersionMapping,
                ));
            }
            let canonical = record_path(&path, &id, document.kind, revision, current)?;
            if relative != &canonical {
                return Err(record_conflict(
                    &id,
                    ImportConflictCode::InvalidVersionMapping,
                ));
            }
            decoded_records.push(document.into_record(&path, current, |link| {
                decode_link(&id, link, &kinds, &heads)
            })?);
        }
        let mut decoded_procedures = Vec::with_capacity(procedures.len());
        for (relative, procedure) in procedures {
            let alias = &procedure.definition.summary.alias;
            if relative != &procedure_path(&directory.join(relative), alias)? {
                return Err(reject(
                    ImportSubject::Procedure(alias.clone()),
                    ImportConflictCode::InvalidVersionMapping,
                ));
            }
            decoded_procedures.push(procedure);
        }

        Ok(ImportBatch {
            snapshot: VaultSnapshot {
                origin: SnapshotIdentity {
                    vault_id: self.manifest.origin_vault_id.clone(),
                    // The handoff fixture predates epoch metadata. Give it a stable origin
                    // namespace while keeping it distinct from real change-log epochs.
                    change_log_epoch: self
                        .manifest
                        .origin_change_log_epoch
                        .clone()
                        .unwrap_or_else(|| "okf-profile-0.2".into()),
                },
                records: decoded_records,
                procedures: decoded_procedures,
            },
            adopt_policy,
        })
    }
}

fn valid_revision(revision: u64) -> bool {
    revision > 0 && revision < i64::MAX as u64
}

fn record_conflict(id: &str, code: ImportConflictCode) -> InterchangeError {
    reject(ImportSubject::Record(id.into()), code)
}

fn decode_link(
    source_id: &str,
    link: Link,
    kinds: &BTreeMap<String, RecordKind>,
    heads: &BTreeMap<String, u64>,
) -> Result<RecordLink, InterchangeError> {
    use ImportConflictCode::{InvalidVersionMapping, UnresolvedReference, WrongKind};

    let relative = link.target.strip_prefix('/').unwrap_or(&link.target);
    check_path(relative)?;
    let unresolved = || record_conflict(source_id, UnresolvedReference);
    let invalid_revision = || record_conflict(source_id, InvalidVersionMapping);
    if !valid_revision(link.target_revision) {
        return Err(invalid_revision());
    }

    let (directory, name) = relative.split_once('/').ok_or_else(unresolved)?;
    let id = if directory == "history" {
        let (id, filename) = name.split_once('/').ok_or_else(unresolved)?;
        let revision = filename.strip_suffix(".md").ok_or_else(unresolved)?;
        if revision != link.target_revision.to_string()
            || heads
                .get(id)
                .is_some_and(|base| link.target_revision >= *base)
        {
            return Err(invalid_revision());
        }
        id
    } else {
        let kind = markdown::kind_from_directory(directory).ok_or_else(unresolved)?;
        let id = name.strip_suffix(".md").ok_or_else(unresolved)?;
        if kinds.get(id).is_some_and(|actual| *actual != kind) {
            return Err(record_conflict(source_id, WrongKind));
        }
        id
    };
    if !component(id) {
        return Err(unsafe_path(Path::new(&link.target)));
    }
    Ok(RecordLink {
        relation: link.relation,
        target_id: id.into(),
        target_revision: link.target_revision,
    })
}

fn record_path(
    path: &Path,
    id: &str,
    kind: RecordKind,
    revision: u64,
    current: bool,
) -> Result<String, InterchangeError> {
    if !component(id) {
        return Err(unsafe_path(path));
    }
    if current {
        Ok(format!("{}/{id}.md", kind_names(kind).1))
    } else {
        Ok(format!("{HISTORY}{id}/{revision}.md"))
    }
}

fn procedure_path(path: &Path, alias: &str) -> Result<String, InterchangeError> {
    if !component(alias) {
        return Err(unsafe_path(path));
    }
    Ok(format!("{PROCEDURES}{alias}.md"))
}

pub(super) fn write(directory: &Path, snapshot: VaultSnapshot) -> Result<(), InterchangeError> {
    let mut records = Vec::with_capacity(snapshot.records.len());
    let mut paths = BTreeMap::new();
    let mut base_revisions = BTreeMap::new();
    for entry in snapshot.records {
        let data: RecordData =
            RecordData::deserialize(&entry.record).map_err(|error| invalid(directory, error))?;
        let path = record_path(directory, &data.id, data.kind, data.revision, entry.current)?;
        paths.insert((data.id.clone(), data.revision), path.clone());
        if entry.current {
            base_revisions.insert(data.id.clone(), data.revision);
        }
        records.push((path, data, entry));
    }

    let mut index_body = String::from("# Context Vault snapshot\n");
    let mut files = BTreeMap::new();
    for (relative, data, entry) in records {
        if entry.current {
            index_link(&mut index_body, &data.title, &relative);
        }
        let path = directory.join(&relative);
        let bytes = markdown::record(&path, data, &paths, entry)?;
        files.insert(relative, bytes);
    }
    for entry in snapshot.procedures {
        let alias = &entry.definition.summary.alias;
        let relative = procedure_path(directory, alias)?;
        index_link(&mut index_body, alias, &relative);
        let bytes = markdown::procedure(&directory.join(&relative), entry)?;
        files.insert(relative, bytes);
    }
    let index = Index::from_origin(&snapshot.origin);
    let bytes = markdown::render(&directory.join(INDEX), &index, &index_body)?;
    files.insert(INDEX.into(), bytes);

    let manifest_path = directory.join(MANIFEST);
    let manifest = Manifest {
        profile_version: PROFILE_VERSION.into(),
        origin_vault_id: snapshot.origin.vault_id,
        origin_change_log_epoch: Some(snapshot.origin.change_log_epoch),
        exported_at: export_time(&manifest_path)?,
        base_revisions,
        files: files
            .iter()
            .map(|(path, bytes)| (path.clone(), digest(bytes)))
            .collect(),
    };
    let mut manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|error| invalid(&manifest_path, error))?;
    manifest_bytes.push(b'\n');
    if files.values().map(Vec::len).sum::<usize>() + manifest_bytes.len()
        > SnapshotLimits::default().max_bytes * FILE_BYTES_MULTIPLIER
    {
        return Err(InterchangeError::Vault(
            vault::VaultError::ValidationError { field: "max_bytes" },
        ));
    }
    let root = Directory::open(directory, true)?;
    root.check_output_paths(files.keys().map(String::as_str).chain([MANIFEST]))?;
    for (relative, bytes) in files {
        root.write(&relative, &bytes)?;
    }
    root.write(MANIFEST, &manifest_bytes)
}

fn index_link(index: &mut String, label: &str, path: &str) {
    use std::fmt::Write as _;
    let label = label
        .replace('\\', "\\\\")
        .replace(['\r', '\n'], " ")
        .replace('[', "\\[")
        .replace(']', "\\]");
    let path = path
        .replace('%', "%25")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace(' ', "%20")
        .replace('#', "%23")
        .replace('?', "%3F");
    writeln!(index, "- [{label}](<{path}>)").expect("write Markdown to a string");
}

fn export_time(path: &Path) -> Result<String, InterchangeError> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| invalid(path, error))?
        .as_secs();
    let mut days = seconds / 86_400;
    let mut year = 1970_u64;
    let leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    while year <= 9999 {
        let days_in_year = if leap(year) { 366 } else { 365 };
        if days < days_in_year {
            break;
        }
        days -= days_in_year;
        year += 1;
    }
    if year > 9999 {
        return Err(invalid(
            path,
            "export time is outside the supported UTC range",
        ));
    }
    let february = if leap(year) { 29 } else { 28 };
    let mut month = 1;
    for days_in_month in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < days_in_month {
            break;
        }
        days -= days_in_month;
        month += 1;
    }
    let day = days + 1;
    let hour = seconds / 3600 % 24;
    let minute = seconds / 60 % 60;
    let second = seconds % 60;
    Ok(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
    ))
}
