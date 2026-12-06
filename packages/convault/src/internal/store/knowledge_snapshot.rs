use std::collections::{BTreeMap, VecDeque};

use rusqlite::Connection;
use serde_json::Value;

use crate::{
    ExecutionFailure,
    knowledge::{
        ExactRef, Selection, Snapshot, SnapshotItem, ensure_remaining, failure, snapshot_budget,
        store_error,
    },
};

use super::{
    Store,
    capture::{read_item, timestamp},
    read_identity,
    records::{read_guidance, relationships},
    scripts,
};

impl Store {
    pub(crate) fn capture_knowledge(
        &self,
        selection: &Selection,
    ) -> Result<Snapshot, ExecutionFailure> {
        let tx = self.0.unchecked_transaction().map_err(db_error)?;
        let (vault_id, instance_epoch) = read_identity(&tx).map_err(store_error)?;
        let watermark = tx
            .query_row(
                "SELECT coalesce(max(seq), 0) FROM vault_events",
                [],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        let exported_at = timestamp(&tx).map_err(store_error)?;

        let mut material = Material::new(&tx, &vault_id);
        for item in &selection.items {
            if !material.include(item.clone())? {
                return Err(missing());
            }
        }
        material.expand(selection.history_budget)?;
        let guidance = selection
            .guidance_revision
            .map(|revision| {
                let record = read_guidance(&tx, Some(revision))
                    .map_err(store_error)?
                    .ok_or_else(missing)?;
                material.charge(&record)?;
                Ok(record)
            })
            .transpose()?;
        let scripts = selection
            .scripts
            .iter()
            .map(|(alias, revision)| {
                let record = scripts::read(&tx, alias, Some(*revision))
                    .map_err(store_error)?
                    .ok_or_else(missing)?;
                material.charge(&record)?;
                Ok(record)
            })
            .collect::<Result<Vec<_>, ExecutionFailure>>()?;
        let items = material.items;
        tx.commit().map_err(db_error)?;

        Ok(Snapshot {
            vault_id,
            instance_epoch,
            watermark,
            exported_at,
            items,
            guidance,
            scripts,
        })
    }
}

struct Material<'a> {
    db: &'a Connection,
    vault_id: &'a str,
    items: BTreeMap<ExactRef, SnapshotItem>,
    pending: VecDeque<ExactRef>,
    remaining: usize,
}

impl<'a> Material<'a> {
    fn new(db: &'a Connection, vault_id: &'a str) -> Self {
        Self {
            db,
            vault_id,
            items: BTreeMap::new(),
            pending: VecDeque::new(),
            remaining: snapshot_budget(),
        }
    }

    fn charge(&mut self, record: &Value) -> Result<(), ExecutionFailure> {
        ensure_remaining(&mut self.remaining, record.to_string().len())
    }

    fn include(&mut self, reference: ExactRef) -> Result<bool, ExecutionFailure> {
        if reference.vault_id != self.vault_id {
            return Err(failure(
                "VALIDATION_ERROR",
                "selected item reference belongs to another vault",
            ));
        }
        let Some(record) =
            read_item(self.db, &reference.id, Some(reference.revision)).map_err(store_error)?
        else {
            return Ok(false);
        };
        self.charge(&record)?;
        let refs: Vec<_> = relationships(&record)
            .iter()
            .filter_map(|edge| ExactRef::parse(edge.target()).map(|target| (edge.name, target)))
            .collect();
        self.pending
            .extend(refs.iter().map(|(_, target)| target.clone()));
        self.items.insert(reference, SnapshotItem { record, refs });
        Ok(true)
    }

    fn expand(&mut self, mut budget: usize) -> Result<(), ExecutionFailure> {
        while budget > 0 {
            let Some(target) = self.pending.pop_front() else {
                break;
            };
            if target.vault_id == self.vault_id
                && !self.items.contains_key(&target)
                && self.include(target)?
            {
                budget -= 1;
            }
        }
        Ok(())
    }
}

fn missing() -> ExecutionFailure {
    failure("NOT_FOUND", "selected knowledge revision was not found")
}

fn db_error(error: rusqlite::Error) -> ExecutionFailure {
    store_error(error.into())
}
