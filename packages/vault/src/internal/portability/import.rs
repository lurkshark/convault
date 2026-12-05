use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::internal::{record_store, requests::Write, requests::sha256, storage_error, work_store};
use crate::planner::{compound_key, metadata};
use crate::*;

use super::{VersionKey, store, validate};
use ImportAction::*;
use ImportConflictCode::*;

const RECONCILE_CLAIM: &str = "Imported work requires reconciliation";

struct Incoming<'a> {
    entry: &'a PortableRecord,
    record: Record,
}

type Records<'a> = BTreeMap<String, BTreeMap<u64, Incoming<'a>>>;

struct RecordWrite {
    entry: PortableRecord,
    kind: RecordKind,
    revision: u64,
    key: Option<String>,
    action: ImportAction,
    source: Option<(u64, String)>,
    reconcile: bool,
}

struct ProcedureWrite {
    procedure: PortableProcedure,
    prior: Option<ProcedureSummary>,
    source: Option<(u64, String)>,
}

pub(super) struct Prepared {
    pub(super) plan: ImportPlan,
    records: Vec<RecordWrite>,
    procedures: Vec<ProcedureWrite>,
}

pub(super) fn prepare(
    database: &Connection,
    mode: Mode,
    batch: &ImportBatch,
    batch_hash: String,
) -> Result<Prepared, VaultError> {
    let destination = store::identity(database)?;
    let origin = &batch.snapshot.origin;
    let mut prepared = Prepared {
        plan: ImportPlan {
            destination,
            batch_hash,
            entries: Vec::new(),
            versions: Vec::new(),
            conflicts: Vec::new(),
        },
        records: Vec::new(),
        procedures: Vec::new(),
    };
    let same_origin = *origin == prepared.plan.destination;
    if !validate::identity(origin)
        || (!same_origin && origin.vault_id == prepared.plan.destination.vault_id)
    {
        prepared.conflict(ImportSubject::Batch, DestinationMismatch);
        return Ok(prepared);
    }

    let records = prepared.decode_records(&batch.snapshot);
    let mut review = Review {
        database,
        origin,
        same_origin,
        mode,
        adopt_policy: batch.adopt_policy,
        mappings: HashMap::new(),
        current: HashMap::new(),
        keys: HashMap::new(),
    };
    for (id, versions) in &records {
        review.plan_record(&mut prepared, id, versions)?;
    }
    review.check_references(&mut prepared, &records)?;
    if prepared.plan.conflicts.is_empty() {
        review.rewrite_pins(&mut prepared.records)?;
    }
    review.check_work(&mut prepared)?;
    for procedure in &batch.snapshot.procedures {
        review.plan_procedure(&mut prepared, procedure)?;
    }
    Ok(prepared)
}

impl Prepared {
    fn conflict(&mut self, subject: ImportSubject, code: ImportConflictCode) {
        let conflict = ImportConflict { subject, code };
        if !self.plan.conflicts.contains(&conflict) {
            self.plan.conflicts.push(conflict);
        }
    }

    fn entry(
        &mut self,
        subject: ImportSubject,
        action: ImportAction,
        expected_revision: Option<u64>,
    ) {
        self.plan.entries.push(ImportEntry {
            subject,
            action,
            expected_revision,
        });
    }

    fn decode_records<'a>(&mut self, snapshot: &'a VaultSnapshot) -> Records<'a> {
        let mut records = Records::new();
        for entry in &snapshot.records {
            let record = match validate::record(entry) {
                Ok(record) => record,
                Err(code) => {
                    let subject = entry.record["id"]
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .map(|id| ImportSubject::Record(id.into()))
                        .unwrap_or(ImportSubject::Batch);
                    self.conflict(subject, code);
                    continue;
                }
            };
            let (id, _, revision) = metadata(&record);
            let versions = records.entry(id.to_owned()).or_default();
            if let std::collections::btree_map::Entry::Vacant(slot) = versions.entry(revision) {
                slot.insert(Incoming { entry, record });
            } else {
                self.conflict(ImportSubject::Record(id.into()), DuplicateIdentity);
            }
        }
        records
    }
}

struct Review<'a> {
    database: &'a Connection,
    origin: &'a SnapshotIdentity,
    same_origin: bool,
    mode: Mode,
    adopt_policy: bool,
    mappings: HashMap<VersionKey, u64>,
    current: HashMap<String, Record>,
    keys: HashMap<(&'static str, String), String>,
}

impl Review<'_> {
    fn plan_record(
        &mut self,
        prepared: &mut Prepared,
        id: &str,
        versions: &BTreeMap<u64, Incoming<'_>>,
    ) -> Result<(), VaultError> {
        let subject = ImportSubject::Record(id.into());
        let (&highest, latest) = versions.last_key_value().expect("nonempty record history");
        let kind = metadata(&latest.record).1;
        let heads = versions.values().filter(|item| item.entry.current).count();
        if heads > 1 {
            prepared.conflict(subject, DuplicateIdentity);
            return Ok(());
        }
        if (heads == 1 && !latest.entry.current)
            || versions
                .values()
                .any(|item| !same_identity(&item.record, &latest.record))
        {
            prepared.conflict(subject, InvalidVersionMapping);
            return Ok(());
        }
        let current = store::optional(record_store::read(self.database, id, None))?;
        let expected = current.as_ref().map(|record| metadata(record).2);
        if let Some(current) = &current
            && metadata(current).1 != kind
        {
            prepared.conflict(subject, DuplicateIdentity);
            return Ok(());
        }

        let policy = matches!(kind, RecordKind::Concern | RecordKind::Guardrail);
        if policy && !self.same_origin && !self.adopt_policy {
            prepared.entry(subject, Staged, expected);
            return Ok(());
        }
        if policy && !self.same_origin && self.mode != Mode::Policy {
            prepared.conflict(subject.clone(), CapabilityDenied);
        }

        let mut action = Unchanged;
        if self.same_origin {
            for (&revision, incoming) in versions {
                self.plan_local_record(
                    prepared,
                    incoming,
                    current.as_ref(),
                    &subject,
                    revision,
                    &mut action,
                )?;
            }
        } else {
            let previous = store::source_version(self.database, id, false, self.origin, None)?;
            if versions
                .range(..highest)
                .any(|(_, item)| validate::sealed(&item.record))
            {
                prepared.conflict(subject.clone(), DomainInvariant);
            }
            if let Some(current) = &current {
                if previous.is_none() {
                    prepared.conflict(subject, DuplicateIdentity);
                    return Ok(());
                }
                if !same_identity(current, &latest.record) {
                    prepared.conflict(subject, BusinessKeyConflict);
                    return Ok(());
                }
            } else if heads == 0 {
                prepared.conflict(subject, InvalidVersionMapping);
                return Ok(());
            }
            if let (Some(previous), Some(current)) = (previous.as_ref(), current.as_ref())
                && Some(previous.head()) == expected
                && validate::sealed(current)
                && highest > previous.source
            {
                prepared.conflict(subject.clone(), DomainInvariant);
            }
            for (&revision, incoming) in versions {
                if previous
                    .as_ref()
                    .is_some_and(|previous| revision < previous.source)
                    && validate::sealed(&incoming.record)
                {
                    prepared.conflict(subject.clone(), DomainInvariant);
                }
                let digest = record_digest(incoming.entry)?;
                let represented =
                    store::source_version(self.database, id, false, self.origin, Some(revision))?;
                if let Some(represented) = represented {
                    if digest != represented.digest {
                        prepared.conflict(subject.clone(), InvalidVersionMapping);
                    }
                    if incoming.entry.current && Some(represented.head()) != expected {
                        prepared.conflict(subject.clone(), StaleRevision);
                    }
                    self.map_version(prepared, id, revision, represented.local);
                    continue;
                }
                if let Some(previous) = previous.as_ref() {
                    if incoming.entry.current
                        && (Some(previous.head()) != expected || revision <= previous.source)
                    {
                        prepared.conflict(subject.clone(), StaleRevision);
                        continue;
                    }
                    if !incoming.entry.current && heads == 0 && revision >= previous.source {
                        prepared.conflict(subject.clone(), InvalidVersionMapping);
                        continue;
                    }
                }
                // Leave gaps for unrepresented history. A reconciliation consumes
                // one local revision after its exact claimed version.
                let offset =
                    store::previous_source_version(self.database, id, self.origin, revision)?
                        .map_or(0, |previous| previous.head() - previous.source);
                let local = revision + offset;
                let reconcile = incoming.entry.current
                    && matches!(&incoming.record, Record::Task(task) if task.state == TaskState::Claimed);
                if !validate::revision(local + u64::from(reconcile))
                    || store::optional(record_store::read(self.database, id, Some(local)))?
                        .is_some()
                {
                    prepared.conflict(subject.clone(), InvalidVersionMapping);
                    continue;
                }
                self.map_version(prepared, id, revision, local);
                let entry_action = if incoming.entry.current {
                    if current.is_some() { Update } else { Create }
                } else {
                    Unchanged
                };
                let key = business_key(&incoming.record)?;
                if incoming.entry.current {
                    self.check_key(prepared, id, &incoming.record, key.as_deref())?;
                }
                prepared.records.push(RecordWrite {
                    entry: canonical(incoming)?,
                    kind,
                    revision: local,
                    key,
                    action: entry_action,
                    source: Some((revision, digest)),
                    reconcile,
                });
                if incoming.entry.current || action == Unchanged {
                    action = if current.is_none() { Create } else { Update };
                }
            }
        }

        if heads == 1 && (action != Unchanged || current.is_none()) {
            self.current.insert(id.into(), latest.record.clone());
        }
        if heads == 1 || action != Unchanged {
            prepared.entry(subject, action, expected);
        }
        Ok(())
    }

    fn plan_local_record(
        &mut self,
        prepared: &mut Prepared,
        incoming: &Incoming<'_>,
        current: Option<&Record>,
        subject: &ImportSubject,
        revision: u64,
        action: &mut ImportAction,
    ) -> Result<(), VaultError> {
        let (id, kind, _) = metadata(&incoming.record);
        let expected = current.map(|record| metadata(record).2);
        if incoming.entry.current && expected != Some(revision) {
            prepared.conflict(subject.clone(), StaleRevision);
            return Ok(());
        }
        let Some(prior) = store::optional(record_store::read(self.database, id, Some(revision)))?
        else {
            prepared.conflict(subject.clone(), InvalidVersionMapping);
            return Ok(());
        };
        let prior = store::portable_record(self.database, &prior, incoming.entry.current)?;
        let mut entry = canonical(incoming)?;
        self.map_version(prepared, id, revision, revision);
        if !entry.current {
            if prior != entry {
                prepared.conflict(subject.clone(), ProtectedField);
            }
            return Ok(());
        }
        match validate::edit(&prior, &entry, &incoming.record) {
            Err(code) => prepared.conflict(subject.clone(), code),
            Ok(false) => (),
            Ok(true)
                if matches!(kind, RecordKind::Concern | RecordKind::Guardrail)
                    && self.mode != Mode::Policy =>
            {
                prepared.conflict(subject.clone(), CapabilityDenied)
            }
            Ok(true) => {
                *action = Update;
                entry.state_reason = prior.state_reason;
                entry.task = prior.task;
                entry.goal_resolution = prior.goal_resolution;
                entry.provenance = prior.provenance;
                let mut extensions = prior.extensions;
                extensions.append(&mut entry.extensions);
                entry.extensions = extensions;
                prepared.records.push(RecordWrite {
                    entry,
                    kind,
                    revision: revision + 1,
                    key: None,
                    action: Update,
                    source: None,
                    reconcile: false,
                });
            }
        }
        Ok(())
    }

    fn map_version(&mut self, prepared: &mut Prepared, id: &str, from: u64, to: u64) {
        self.mappings.insert((id.into(), from), to);
        prepared.plan.versions.push(VersionMapping {
            source: BasisRef {
                item_id: id.into(),
                revision: from,
            },
            destination: BasisRef {
                item_id: id.into(),
                revision: to,
            },
        });
    }

    fn check_key(
        &mut self,
        prepared: &mut Prepared,
        id: &str,
        record: &Record,
        key: Option<&str>,
    ) -> Result<(), VaultError> {
        let kind = metadata(record).1;
        let (key, existing) = match record {
            Record::Observation(item) => {
                let p = &item.payload;
                let s = &p.source;
                let existing = self.database.query_row(
                    "SELECT id FROM observations WHERE service = ?1 AND namespace = ?2 AND object_type = ?3
                     AND object_id = ?4 AND source_version = ?5 AND capture_selector = ?6",
                    params![s.service, s.namespace, s.object_type, s.object_id, p.source_version, p.capture_selector],
                    |row| row.get::<_, String>(0),
                ).optional().map_err(storage_error)?;
                (
                    compound_key(&(&p.source, &p.source_version, &p.capture_selector))?,
                    existing,
                )
            }
            _ => {
                let Some(key) = key else {
                    return Ok(());
                };
                let existing = record_store::by_key(self.database, kind, key)?
                    .map(|record| metadata(&record).0.to_owned());
                (key.into(), existing)
            }
        };
        let conflicting = self
            .keys
            .entry((record_store::kind_name(kind), key))
            .or_insert_with(|| id.into());
        if conflicting != id {
            prepared.conflict(
                ImportSubject::Record(conflicting.clone()),
                BusinessKeyConflict,
            );
        }
        if conflicting != id || existing.is_some_and(|owner| owner != id) {
            prepared.conflict(ImportSubject::Record(id.into()), BusinessKeyConflict);
        }
        Ok(())
    }

    fn check_references(
        &self,
        prepared: &mut Prepared,
        records: &Records<'_>,
    ) -> Result<(), VaultError> {
        let mut cached = HashMap::new();
        for (id, versions) in records {
            let subject = ImportSubject::Record(id.clone());
            for (&revision, source) in versions {
                if !self.mappings.contains_key(&(id.clone(), revision)) {
                    continue;
                }
                for link in validate::links(&source.record) {
                    let key = (link.target_id.clone(), link.target_revision);
                    let target = if self.mappings.contains_key(&key) {
                        records
                            .get(&link.target_id)
                            .and_then(|items| items.get(&link.target_revision))
                            .map(|target| &target.record)
                    } else {
                        if !cached.contains_key(&key) {
                            let target =
                                self.resolve_exact(&link.target_id, link.target_revision)?;
                            cached.insert(key.clone(), target);
                        }
                        cached.get(&key).and_then(Option::as_ref)
                    };
                    let result = target
                        .ok_or(UnresolvedReference)
                        .and_then(|target| validate::linked_records(&source.record, link, target));
                    if let Err(code) = result {
                        prepared.conflict(subject.clone(), code);
                    }
                }
                if let Record::Trigger(trigger) = &source.record
                    && let Some(triage) = &trigger.payload.triage
                {
                    for id in &triage.goal_ids {
                        match self.resolve_current(id)? {
                            None => prepared.conflict(subject.clone(), UnresolvedReference),
                            Some(Record::Goal(_)) => (),
                            Some(_) => prepared.conflict(subject.clone(), WrongKind),
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn resolve_exact(&self, id: &str, revision: u64) -> Result<Option<Record>, VaultError> {
        match self.destination_revision(id, revision)? {
            Some(mapped) => store::optional(record_store::read(self.database, id, Some(mapped))),
            None => Ok(None),
        }
    }

    fn destination_revision(&self, id: &str, source: u64) -> Result<Option<u64>, VaultError> {
        if self.same_origin {
            return Ok(Some(source));
        }
        if let Some(&mapped) = self.mappings.get(&(id.to_owned(), source)) {
            return Ok(Some(mapped));
        }
        Ok(
            store::source_version(self.database, id, false, self.origin, Some(source))?
                .map(|version| version.local),
        )
    }

    fn rewrite_pins(&self, records: &mut [RecordWrite]) -> Result<(), VaultError> {
        for record in records.iter_mut().filter(|record| record.source.is_some()) {
            for link in record.entry.record["links"]
                .as_array_mut()
                .expect("validated links")
            {
                let id = link["target_id"].as_str().expect("validated target ID");
                let source = link["target_revision"]
                    .as_u64()
                    .expect("validated target revision");
                let destination = self
                    .destination_revision(id, source)?
                    .expect("resolved target");
                link["target_revision"] = json!(destination);
            }
        }
        Ok(())
    }

    fn resolve_current(&self, id: &str) -> Result<Option<Record>, VaultError> {
        if let Some(record) = self.current.get(id) {
            return Ok(Some(record.clone()));
        }
        if self.same_origin
            || store::source_version(self.database, id, false, self.origin, None)?.is_some()
        {
            return store::optional(record_store::read(self.database, id, None));
        }
        Ok(None)
    }

    fn check_work(&self, prepared: &mut Prepared) -> Result<(), VaultError> {
        let closed: Vec<_> = self
            .current
            .values()
            .filter_map(|record| match record {
                Record::Task(task) if !validate::open(task) => Some(&task.id),
                _ => None,
            })
            .collect();
        let closed_json = serde_json::to_string(&closed).map_err(storage_error)?;
        let mut cache = HashMap::new();
        // Record order is stable so planning and write-time diagnostics agree.
        let mut current: Vec<_> = self.current.iter().collect();
        current.sort_unstable_by_key(|(id, _)| *id);
        for (id, record) in current {
            let valid = match record {
                Record::Task(task) => self.valid_work(task, &mut cache)?,
                Record::Goal(goal) if validate::terminal(goal) => {
                    !self.database.query_row(
                        "SELECT EXISTS (
                            SELECT 1 FROM record_heads h JOIN record_versions v USING (item_id, revision)
                            WHERE h.kind = 'task' AND json_extract(v.record_json, '$.payload.goal_id') = ?1
                              AND json_extract(v.record_json, '$.state') NOT IN ('done', 'cancelled')
                              AND h.item_id NOT IN (SELECT value FROM json_each(?2))
                         )",
                        params![id, closed_json], |row| row.get::<_, bool>(0),
                    ).map_err(storage_error)?
                }
                _ => true,
            };
            if !valid {
                prepared.conflict(ImportSubject::Record(id.clone()), DomainInvariant);
            }
        }
        Ok(())
    }

    fn valid_work(
        &self,
        task: &Task,
        cache: &mut HashMap<String, Option<Record>>,
    ) -> Result<bool, VaultError> {
        let Some(Record::Goal(goal)) = self.resolve_current(&task.payload.goal_id)? else {
            // The pinned part_of link identifies missing and wrong-kind owners.
            return Ok(false);
        };
        if validate::open(task) && validate::terminal(&goal) {
            return Ok(false);
        }
        let mut pending = task.payload.depends_on.clone();
        let mut visited = HashSet::new();
        while let Some(id) = pending.pop() {
            if id == task.id {
                return Ok(false);
            }
            if !visited.insert(id.clone()) {
                continue;
            }
            if !cache.contains_key(&id) {
                cache.insert(id.clone(), self.resolve_current(&id)?);
            }
            let Some(Record::Task(prior)) = &cache[&id] else {
                return Ok(false);
            };
            if prior.payload.goal_id != task.payload.goal_id {
                return Ok(false);
            }
            if matches!(task.state, TaskState::Claimed | TaskState::Done)
                && prior.state != TaskState::Done
            {
                return Ok(false);
            }
            pending.extend(prior.payload.depends_on.iter().cloned());
        }
        Ok(true)
    }

    fn plan_procedure(
        &self,
        prepared: &mut Prepared,
        entry: &PortableProcedure,
    ) -> Result<(), VaultError> {
        let proposed = &entry.definition;
        let summary = &proposed.summary;
        let alias = &summary.alias;
        let subject = ImportSubject::Procedure(alias.clone());
        if prepared
            .plan
            .entries
            .iter()
            .any(|entry| entry.subject == subject)
        {
            prepared.conflict(subject, DuplicateIdentity);
            return Ok(());
        }
        let prior = store::optional(procedures::read_revision(self.database, alias, None))?;
        let expected = prior.as_ref().map(|prior| prior.summary.revision);
        let hash = sha256(proposed.code.as_bytes());
        if !validate::procedure(entry) || (!self.same_origin && summary.source_hash != hash) {
            prepared.conflict(subject, InvalidProcedure);
            return Ok(());
        }

        let policy = summary.mode == Mode::Policy
            || prior
                .as_ref()
                .is_some_and(|prior| prior.summary.mode == Mode::Policy);
        if policy && !self.same_origin && !self.adopt_policy {
            prepared.entry(subject, Staged, expected);
            return Ok(());
        }
        let mut procedure = entry.clone();
        let source = if self.same_origin {
            let Some(prior) = &prior else {
                prepared.conflict(subject, StaleRevision);
                return Ok(());
            };
            if expected != Some(summary.revision) {
                prepared.conflict(subject, StaleRevision);
                return Ok(());
            }
            let attrs = store::version_metadata(self.database, alias, true, summary.revision)?;
            if summary.created_by != prior.summary.created_by
                || summary.created_at != prior.summary.created_at
                || summary.updated_by != prior.summary.updated_by
                || summary.updated_at != prior.summary.updated_at
                || (summary.source_hash != hash && summary.source_hash != prior.summary.source_hash)
                || (!entry.provenance.is_empty() && attrs.provenance != entry.provenance)
            {
                prepared.conflict(subject, ProtectedField);
                return Ok(());
            }
            procedure.definition.summary.source_hash = hash;
            if &procedure.definition == prior
                && !entry
                    .extensions
                    .iter()
                    .any(|(key, value)| attrs.extensions.get(key) != Some(value))
            {
                prepared.entry(subject, Unchanged, expected);
                return Ok(());
            }
            let mut extensions = attrs.extensions;
            extensions.append(&mut procedure.extensions);
            procedure.extensions = extensions;
            procedure.provenance = attrs.provenance;
            None
        } else {
            let digest = sha256(&serde_json::to_vec(entry).map_err(storage_error)?);
            let previous = store::source_version(self.database, alias, true, self.origin, None)?;
            match (expected, previous) {
                (Some(current), Some(previous)) if current == previous.local => {
                    if summary.revision == previous.source {
                        if digest == previous.digest {
                            prepared.entry(subject, Unchanged, expected);
                        } else {
                            prepared.conflict(subject, InvalidVersionMapping);
                        }
                        return Ok(());
                    }
                    if summary.revision < previous.source {
                        prepared.conflict(subject, StaleRevision);
                        return Ok(());
                    }
                }
                (Some(_), Some(_)) => {
                    prepared.conflict(subject, StaleRevision);
                    return Ok(());
                }
                (Some(_), None) => {
                    prepared.conflict(subject, DuplicateIdentity);
                    return Ok(());
                }
                (None, _) => (),
            }
            Some((summary.revision, digest))
        };
        if policy && self.mode != Mode::Policy {
            prepared.conflict(subject.clone(), CapabilityDenied);
        }
        prepared.entry(
            subject,
            if prior.is_some() { Update } else { Create },
            expected,
        );
        prepared.procedures.push(ProcedureWrite {
            procedure,
            prior: prior.map(|prior| prior.summary),
            source,
        });
        Ok(())
    }
}

fn canonical(incoming: &Incoming<'_>) -> Result<PortableRecord, VaultError> {
    let mut entry = incoming.entry.clone();
    entry.record = serde_json::to_value(&incoming.record).map_err(storage_error)?;
    Ok(entry)
}

fn record_digest(record: &PortableRecord) -> Result<String, VaultError> {
    let values = (
        &record.record,
        &record.extensions,
        &record.provenance,
        &record.state_reason,
        &record.task,
        &record.goal_resolution,
    );
    Ok(sha256(&serde_json::to_vec(&values).map_err(storage_error)?))
}

fn same_identity(a: &Record, b: &Record) -> bool {
    match (a, b) {
        (Record::Observation(a), Record::Observation(b)) => {
            a.payload == b.payload
                && a.title == b.title
                && a.body == b.body
                && a.summary == b.summary
                && a.tags == b.tags
        }
        (Record::Trigger(a), Record::Trigger(b)) => {
            a.payload.source == b.payload.source && a.payload.episode_key == b.payload.episode_key
        }
        (Record::Goal(a), Record::Goal(b)) => a.payload.dedupe_key == b.payload.dedupe_key,
        (Record::Task(a), Record::Task(b)) => {
            a.payload.goal_id == b.payload.goal_id && a.payload.dedupe_key == b.payload.dedupe_key
        }
        _ => metadata(a).1 == metadata(b).1,
    }
}

fn business_key(record: &Record) -> Result<Option<String>, VaultError> {
    match record {
        Record::Trigger(item) => {
            compound_key(&(&item.payload.source, &item.payload.episode_key)).map(Some)
        }
        Record::Goal(item) => Ok(Some(item.payload.dedupe_key.clone())),
        Record::Task(item) => {
            compound_key(&(&item.payload.goal_id, &item.payload.dedupe_key)).map(Some)
        }
        _ => Ok(None),
    }
}

impl Prepared {
    pub(super) fn apply(
        self,
        write: &Write<'_, '_>,
        origin: &SnapshotIdentity,
    ) -> Result<ImportResult, VaultError> {
        for record in self.records {
            record.save(write, origin)?;
        }
        for procedure in self.procedures {
            procedure.save(write, origin)?;
        }
        Ok(ImportResult {
            entries: self.plan.entries,
            versions: self.plan.versions,
        })
    }
}

impl RecordWrite {
    fn save(mut self, write: &Write<'_, '_>, origin: &SnapshotIdentity) -> Result<(), VaultError> {
        let id = self.entry.record["id"]
            .as_str()
            .expect("validated ID")
            .to_owned();
        let database = write.database;
        if self.source.is_some() {
            add_provenance(
                &mut self.entry.provenance,
                record_provenance(origin, &self.entry.record),
            );
            let existing = store::optional(record_store::read(database, &id, None))?
                .map(serde_json::to_value)
                .transpose()
                .map_err(storage_error)?;
            let value = &mut self.entry.record;
            if let Some(prior) = &existing {
                value["created_by"] = prior["created_by"].clone();
                value["created_at"] = prior["created_at"].clone();
            } else {
                value["created_by"] = json!(write.actor);
                value["created_at"] = json!(write.timestamp);
            }
            let prior_head = existing.as_ref().filter(|_| self.entry.current);
            let updated = match prior_head {
                Some(prior) => record_store::revision_timestamp(
                    write,
                    prior["updated_at"].as_str().expect("stored timestamp"),
                )?,
                None => write.timestamp.to_owned(),
            };
            value["updated_by"] = json!(write.actor);
            value["updated_at"] = json!(updated);
            if let Some(prior) =
                prior_head.filter(|prior| prior["content_revision"] == value["content_revision"])
            {
                value["content_updated_by"] = prior["content_updated_by"].clone();
                value["content_updated_at"] = prior["content_updated_at"].clone();
            } else {
                value["content_updated_by"] = json!(write.actor);
                value["content_updated_at"] = json!(updated);
            }
        } else {
            let value = &mut self.entry.record;
            let previous = value["updated_at"].as_str().expect("validated timestamp");
            let timestamp = record_store::revision_timestamp(write, previous)?;
            let content = value["content_revision"]
                .as_u64()
                .expect("validated revision");
            value["content_revision"] = json!(content + 1);
            value["updated_by"] = json!(write.actor);
            value["updated_at"] = json!(timestamp);
            value["content_updated_by"] = json!(write.actor);
            value["content_updated_at"] = json!(timestamp);
        }
        self.entry.record["revision"] = json!(self.revision);
        let revision = i64::try_from(self.revision).map_err(storage_error)?;
        record_store::append(database, &id, self.kind, revision, &self.entry.record)?;

        let mut head_revision = revision;
        if self.reconcile {
            head_revision += 1;
            let claimed_at = self.entry.record["updated_at"]
                .as_str()
                .expect("host timestamp");
            let blocked_at = record_store::revision_timestamp(write, claimed_at)?;
            self.entry.record["state"] = json!("blocked");
            self.entry.record["revision"] = json!(head_revision);
            self.entry.record["updated_at"] = json!(blocked_at);
            record_store::append(database, &id, self.kind, head_revision, &self.entry.record)?;
            record_store::save_state_reason(database, &id, self.revision + 1, RECONCILE_CLAIM)?;
        }

        if self.action == Create {
            record_store::insert_head(
                database,
                &id,
                self.kind,
                self.key.as_deref(),
                head_revision,
            )?;
            if self.kind == RecordKind::Observation {
                let original_json: String = database.query_row(
                    "SELECT record_json FROM record_versions WHERE item_id = ?1 ORDER BY revision LIMIT 1",
                    [&id], |row| row.get(0),
                ).map_err(storage_error)?;
                let original = serde_json::from_str(&original_json).map_err(storage_error)?;
                observation::insert_capture_key(database, &original)?;
            }
        } else if self.action == Update {
            record_store::advance_head(database, &id, head_revision)?;
        }
        if let Some(details) = &self.entry.goal_resolution {
            work_store::save_details(database, &id, self.revision, details)?;
        }
        if self.kind == RecordKind::Task && self.source.is_some() {
            let details = self.entry.task.unwrap_or_default();
            work_store::save_details(database, &id, self.revision, &details)?;
        }
        if let Some(reason) = &self.entry.state_reason {
            record_store::save_state_reason(database, &id, self.revision, reason)?;
        }
        let version_metadata = store::VersionMetadata {
            extensions: self.entry.extensions,
            provenance: self.entry.provenance,
        };
        if self.reconcile {
            store::save_metadata(
                database,
                &id,
                false,
                self.revision + 1,
                version_metadata.clone(),
                None,
            )?;
        }
        store::save_metadata(
            database,
            &id,
            false,
            self.revision,
            version_metadata,
            self.source
                .as_ref()
                .map(|(revision, digest)| (origin, *revision, digest.as_str(), self.reconcile)),
        )
    }
}

impl ProcedureWrite {
    fn save(mut self, write: &Write<'_, '_>, origin: &SnapshotIdentity) -> Result<(), VaultError> {
        let summary = &mut self.procedure.definition.summary;
        if self.source.is_some() {
            add_provenance(
                &mut self.procedure.provenance,
                VersionProvenance {
                    vault: origin.clone(),
                    revision: summary.revision,
                    content_revision: None,
                    created_by: summary.created_by.clone(),
                    created_at: summary.created_at.clone(),
                    updated_by: summary.updated_by.clone(),
                    updated_at: summary.updated_at.clone(),
                    content_updated_by: None,
                    content_updated_at: None,
                },
            );
        }
        if let Some(prior) = self.prior {
            summary.revision = prior.revision + 1;
            summary.created_by = prior.created_by;
            summary.created_at = prior.created_at;
        } else {
            summary.revision = 1;
            summary.created_by = write.actor.into();
            summary.created_at = write.timestamp.into();
        }
        summary.updated_by = write.actor.into();
        summary.updated_at = write.timestamp.into();
        procedures::store_revision(write.database, &self.procedure.definition)?;
        let summary = &self.procedure.definition.summary;
        store::save_metadata(
            write.database,
            &summary.alias,
            true,
            summary.revision,
            store::VersionMetadata {
                extensions: self.procedure.extensions,
                provenance: self.procedure.provenance,
            },
            self.source
                .as_ref()
                .map(|(revision, digest)| (origin, *revision, digest.as_str(), false)),
        )
    }
}

fn record_provenance(origin: &SnapshotIdentity, record: &Value) -> VersionProvenance {
    let text = |key| record[key].as_str().expect("validated metadata").to_owned();
    VersionProvenance {
        vault: origin.clone(),
        revision: record["revision"].as_u64().expect("validated revision"),
        content_revision: record["content_revision"].as_u64(),
        created_by: text("created_by"),
        created_at: text("created_at"),
        updated_by: text("updated_by"),
        updated_at: text("updated_at"),
        content_updated_by: Some(text("content_updated_by")),
        content_updated_at: Some(text("content_updated_at")),
    }
}

fn add_provenance(entries: &mut Vec<VersionProvenance>, immediate: VersionProvenance) {
    entries.retain(|entry| entry.vault != immediate.vault || entry.revision != immediate.revision);
    entries.push(immediate);
}
