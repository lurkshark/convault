use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};

use super::{
    Store,
    capture::{DomainError, json_column},
    clock::UtcInstant,
    discovery::{LIST_ITEMS_BYTE_BUDGET, Page, QueryResult, collect_page, timed_page},
    read_identity,
    records::Staged,
};
use crate::VaultError;

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "CREATE TABLE concern_reviews (
            review_id TEXT PRIMARY KEY NOT NULL,
            concern_id TEXT NOT NULL,
            concern_revision INTEGER NOT NULL,
            review TEXT NOT NULL,
            review_after_key TEXT,
            recorded_by TEXT NOT NULL,
            recorded_at TEXT NOT NULL,
            FOREIGN KEY (concern_id, concern_revision) REFERENCES item_history (id, revision)
        );
        CREATE INDEX concern_reviews_by_concern ON concern_reviews (concern_id);
        CREATE TABLE review_supersessions (
            predecessor_id TEXT NOT NULL REFERENCES concern_reviews (review_id),
            successor_id TEXT NOT NULL REFERENCES concern_reviews (review_id),
            PRIMARY KEY (predecessor_id, successor_id)
        );",
    )?;
    Ok(())
}

pub(super) fn record(tx: &Transaction<'_>, actor: &str, review: Value) -> Staged {
    let (vault_id, _) = read_identity(tx)?;
    let concern_ref = &review["concern_ref"];
    let concern_id = concern_ref["id"].as_str().expect("validated Concern ID");
    let refs = std::iter::once(concern_ref)
        .chain(review_list(&review["input_refs"]))
        .chain(review_list(&review["goal_refs"]));
    let mut exact =
        tx.prepare("SELECT EXISTS (SELECT 1 FROM item_history WHERE id = ?1 AND revision = ?2)")?;
    for reference in refs {
        if reference["vault_id"] != vault_id {
            return Ok(Err(DomainError::validation(
                "review reference belongs to a different vault",
            )));
        }
        let exists: bool = exact.query_row(
            params![reference["id"].as_str(), reference["revision"].as_i64()],
            |row| row.get(0),
        )?;
        if !exists {
            return Ok(Err(DomainError::not_found()));
        }
    }

    let predecessors = review_list(&review["supersedes_review_ids"]);
    let mut prior = tx.prepare("SELECT concern_id FROM concern_reviews WHERE review_id = ?1")?;
    for predecessor in predecessors {
        let prior_concern = prior
            .query_row([predecessor.as_str()], |row| row.get::<_, String>(0))
            .optional()?;
        match prior_concern.as_deref() {
            None => return Ok(Err(DomainError::not_found())),
            Some(id) if id != concern_id => {
                return Ok(Err(DomainError::validation(
                    "superseded review must belong to the same Concern",
                )));
            }
            Some(_) => {}
        }
    }

    let due = review["review_after"].as_str().and_then(UtcInstant::parse);
    let recorded_at = UtcInstant::now(tx)?.timestamp();
    let review_id: String = tx.query_row(
        "INSERT INTO concern_reviews
            (review_id, concern_id, concern_revision, review, review_after_key, recorded_by, recorded_at)
         VALUES ('rev_' || lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5, ?6)
         RETURNING review_id",
        params![
            concern_id,
            concern_ref["revision"].as_i64(),
            review.to_string(),
            due.as_ref().map(UtcInstant::sort_key),
            actor,
            recorded_at,
        ],
        |row| row.get(0),
    )?;
    let mut supersede = tx.prepare(
        "INSERT INTO review_supersessions (predecessor_id, successor_id) VALUES (?1, ?2)",
    )?;
    for predecessor in predecessors {
        supersede.execute(params![predecessor.as_str(), review_id])?;
    }
    let value = review_value(&review_id, review, actor, &recorded_at);
    if value.to_string().len() >= LIST_ITEMS_BYTE_BUDGET {
        return Ok(Err(DomainError::new(
            "BUDGET_EXCEEDED",
            "review exceeds the list reply budget",
        )));
    }
    Ok(Ok((value, None)))
}

impl Store {
    pub(crate) fn list_reviews(
        &self,
        concern_id: Option<&str>,
        input_id: Option<&str>,
        due_before: Option<&str>,
        limit: usize,
        cursor: Option<&str>,
        with_check_time: bool,
    ) -> QueryResult {
        let tx = self.0.unchecked_transaction()?;
        let (_, epoch) = read_identity(&tx)?;
        let due = due_before.map(|cutoff| UtcInstant::parse(cutoff).expect("validated due cutoff"));
        let due_key = due.as_ref().map(UtcInstant::sort_key);
        let filters = json!(["list_reviews", concern_id, input_id, due_key]);
        let mut page = match Page::new(&epoch, &filters, limit, cursor) {
            Ok(page) => page,
            Err(error) => return Ok(Err(error)),
        };
        let result = {
            let mut query = tx.prepare(
                "SELECT review_id, review, recorded_by, recorded_at
                 FROM concern_reviews AS fact
                 WHERE (?1 IS NULL OR fact.concern_id = ?1)
                   AND (?2 IS NULL OR EXISTS (
                       SELECT 1 FROM json_each(fact.review, '$.input_refs') AS input
                       WHERE input.value ->> '$.id' = ?2
                   ))
                   AND (?3 IS NULL OR (
                       fact.review_after_key <= ?3 AND NOT EXISTS (
                           SELECT 1 FROM review_supersessions
                           WHERE predecessor_id = fact.review_id
                       )
                   ))
                 ORDER BY fact.rowid LIMIT ?4 OFFSET ?5",
            )?;
            let rows = query.query_map(
                params![concern_id, input_id, due_key, limit as i64 + 1, page.offset],
                |row| {
                    Ok(review_value(
                        row.get_ref(0)?.as_str()?,
                        json_column(row, 1)?,
                        row.get_ref(2)?.as_str()?,
                        row.get_ref(3)?.as_str()?,
                    ))
                },
            )?;
            collect_page(&mut page, rows)?
        };
        let value = result.map(|()| page.into_value());
        let value = timed_page(&tx, value, with_check_time)?;
        tx.commit()?;
        Ok(value)
    }
}

fn review_list(value: &Value) -> &[Value] {
    value.as_array().expect("validated review list")
}

fn review_value(review_id: &str, review: Value, actor: &str, recorded_at: &str) -> Value {
    json!({
        "review_id": review_id, "review": review, "recorded_by": actor, "recorded_at": recorded_at,
    })
}
