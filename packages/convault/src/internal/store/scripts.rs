use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Value, json};

use super::{
    Store,
    capture::{DomainError, json_column, timestamp},
    discovery::{LIST_ITEMS_BYTE_BUDGET, Page, QueryResult, collect_page},
    read_identity,
    records::{Staged, next_revision},
};
use crate::{VaultError, VaultGrant};

struct Builtin {
    alias: &'static str,
    description: &'static str,
    sources: &'static [&'static str],
    max_capabilities: &'static [&'static str],
}

const BUILTINS: [Builtin; 3] = [
    Builtin {
        alias: "coordinator.brief",
        description: "Read bounded intake coverage, Goal work, and Concern review candidates.",
        sources: &[include_str!("../execute/coordinator_brief.py")],
        max_capabilities: &["read"],
    },
    Builtin {
        alias: "planner.inbox",
        description: "Read the planner inbox and its current context.",
        sources: &[include_str!("../execute/planner_inbox.py")],
        max_capabilities: &["read"],
    },
    Builtin {
        alias: "worker.next",
        description: "Claim eligible work and retrieve its context.",
        sources: &[
            include_str!("../execute/worker_next_v1.py"),
            include_str!("../execute/worker_next.py"),
        ],
        max_capabilities: &["read", "work"],
    },
];

impl Builtin {
    fn definition(&self, revision: Option<i64>) -> Option<Value> {
        let revision = revision.unwrap_or(self.sources.len() as i64);
        let index = usize::try_from(revision.checked_sub(1)?).ok()?;
        let code = self.sources.get(index)?;
        Some(json!({
            "alias": self.alias, "revision": revision, "description": self.description,
            "code": code, "max_capabilities": self.max_capabilities,
            "args_schema": null, "builtin": true,
        }))
    }
}

fn builtin(alias: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|entry| entry.alias == alias)
}

pub(super) fn builtin_aliases() -> String {
    json!(BUILTINS.each_ref().map(|entry| entry.alias)).to_string()
}

pub(crate) fn is_reserved(alias: &str) -> bool {
    builtin(alias).is_some()
}

pub(crate) fn valid_alias(alias: &str) -> bool {
    matches!(alias.as_bytes(), [b'a'..=b'z', rest @ ..] if rest.len() < 64
        && rest.iter().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_')))
}

pub(crate) fn grant_named(name: &str) -> Option<VaultGrant> {
    match name {
        "read" => Some(VaultGrant::Read),
        "work" => Some(VaultGrant::Work),
        "policy" => Some(VaultGrant::Policy),
        _ => None,
    }
}

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "CREATE TABLE script_history (
            alias TEXT NOT NULL,
            revision INTEGER NOT NULL CHECK (revision > 0),
            definition TEXT NOT NULL,
            PRIMARY KEY (alias, revision)
        );
        CREATE TABLE current_scripts (
            alias TEXT PRIMARY KEY NOT NULL,
            revision INTEGER NOT NULL,
            FOREIGN KEY (alias, revision) REFERENCES script_history (alias, revision)
        );",
    )?;
    Ok(())
}

pub(super) fn save(
    tx: &Transaction<'_>,
    actor: &str,
    expected_revision: i64,
    mut definition: Value,
) -> Staged {
    let alias = definition["alias"]
        .as_str()
        .expect("validated alias")
        .to_owned();
    // The receipt transaction holds the writer lock across the check and insert.
    let current = tx
        .query_row(
            "SELECT revision FROM current_scripts WHERE alias = ?1",
            [&alias],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0);
    if current != expected_revision {
        return Ok(Err(DomainError::revision_conflict(
            json!({"current_revision": current}),
        )));
    }

    let revision = next_revision(current)?;
    definition["revision"] = json!(revision);
    definition["updated_at"] = json!(timestamp(tx)?);
    definition["updated_by"] = json!(actor);
    definition["builtin"] = json!(false);
    let encoded = definition.to_string();
    if encoded.len() >= LIST_ITEMS_BYTE_BUDGET {
        return Ok(Err(DomainError::new(
            "BUDGET_EXCEEDED",
            "script definition exceeds the catalog reply budget",
        )));
    }
    tx.execute(
        "INSERT INTO script_history VALUES (?1, ?2, ?3)",
        params![alias, revision, encoded],
    )?;
    tx.execute(
        "INSERT INTO current_scripts VALUES (?1, ?2)
         ON CONFLICT (alias) DO UPDATE SET revision = excluded.revision",
        params![alias, revision],
    )?;
    Ok(Ok((definition, None)))
}

pub(super) fn read(
    db: &Connection,
    alias: &str,
    revision: Option<i64>,
) -> Result<Option<Value>, VaultError> {
    if let Some(entry) = builtin(alias) {
        return Ok(entry.definition(revision));
    }
    Ok(db
        .query_row(
            "SELECT definition FROM script_history WHERE alias = ?1 AND revision = coalesce(
                ?2, (SELECT revision FROM current_scripts WHERE alias = ?1))",
            params![alias, revision],
            |row| json_column(row, 0),
        )
        .optional()?)
}

impl Store {
    pub(crate) fn read_script(
        &self,
        alias: &str,
        revision: Option<i64>,
    ) -> Result<Option<Value>, VaultError> {
        read(&self.0, alias, revision)
    }

    pub(crate) fn list_scripts(&self, limit: usize, cursor: Option<&str>) -> QueryResult {
        let tx = self.0.unchecked_transaction()?;
        let (_, epoch) = read_identity(&tx)?;
        let mut page = match Page::new(&epoch, &json!(["list_scripts"]), limit, cursor) {
            Ok(page) => page,
            Err(error) => return Ok(Err(error)),
        };
        let result = {
            let mut query = tx.prepare(
                "WITH aliases(alias, revision) AS (
                     SELECT alias, revision FROM current_scripts
                     UNION ALL SELECT value, NULL FROM json_each(?1)
                     ORDER BY alias LIMIT ?2 OFFSET ?3
                 )
                 SELECT aliases.alias, history.definition FROM aliases
                 LEFT JOIN script_history AS history USING (alias, revision)
                 ORDER BY aliases.alias",
            )?;
            let rows = query.query_map(
                params![builtin_aliases(), limit as i64 + 1, page.offset],
                |row| {
                    let alias = row.get_ref(0)?.as_str()?;
                    if let Some(entry) = builtin(alias) {
                        Ok(entry
                            .definition(None)
                            .expect("builtin has a current revision"))
                    } else {
                        json_column(row, 1)
                    }
                },
            )?;
            collect_page(&mut page, rows)?
        };
        tx.commit()?;
        Ok(result.map(|()| page.into_value()))
    }
}
