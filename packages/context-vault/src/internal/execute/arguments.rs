use super::{Call, CallArgs, CallBudget, DomainError, Map, Mutation, Operation, Value, json};

pub(super) async fn parse(operation: Operation, args: &CallArgs) -> Result<Call, DomainError> {
    let (positional, keywords): (&[_], &[_]) = match operation {
        Operation::CreateItem => (
            &[],
            &[
                "kind",
                "title",
                "body",
                "fields",
                "request_id",
                "tags",
                "summary",
                "state",
                "work_key",
                "related_to",
            ],
        ),
        Operation::SetState => (
            &["item_id", "state"],
            &[
                "expected_revision",
                "request_id",
                "note",
                "replacement_ref",
                "revoke_claim",
                "reconcile",
            ],
        ),
        Operation::GetItem => (&["item_id"], &["revision"]),
        Operation::GetReceipt => (&["request_id"], &[]),
        Operation::Changes => (
            &["subscription"],
            &["filters", "cursor", "after_seq", "limit"],
        ),
    };
    if args.args().len() > positional.len()
        || args.kwargs().len() > positional.len() + keywords.len()
    {
        return Err(invalid("unexpected arguments"));
    }
    let mut budget = CallBudget::new();
    let mut values = Map::new();
    for (name, arg) in positional.iter().copied().zip(args.args()) {
        let value = budget
            .decode(arg)
            .await
            .map_err(|_| invalid("expected bounded plain arguments"))?;
        values.insert(name.into(), value);
    }
    for (name, arg) in args.kwargs() {
        let name = name
            .as_str()
            .ok_or_else(|| invalid("argument name must be a string"))?;
        if !(keywords.contains(&name) || positional.contains(&name)) || values.contains_key(name) {
            return Err(invalid("unexpected or duplicate argument"));
        }
        let value = budget
            .decode(arg)
            .await
            .map_err(|_| invalid("expected bounded plain arguments"))?;
        values.insert(name.into(), value);
    }

    let mut args = Arguments(values);
    match operation {
        Operation::CreateItem => create(args),
        Operation::SetState => archive(args),
        Operation::GetItem => Ok(Call::GetItem {
            id: args.required_string("item_id")?,
            revision: args
                .optional_integer("revision")?
                .map(positive_revision)
                .transpose()?,
        }),
        Operation::GetReceipt => Ok(Call::GetReceipt {
            request_id: args.required_string("request_id")?,
        }),
        Operation::Changes => changes(args),
    }
}

fn invalid(message: &'static str) -> DomainError {
    DomainError::validation(message)
}

struct Arguments(Map<String, Value>);

impl Arguments {
    fn take(&mut self, key: &str) -> Value {
        self.0.remove(key).unwrap_or(Value::Null)
    }

    fn required_string(&mut self, key: &str) -> Result<String, DomainError> {
        match self.take(key) {
            Value::String(string) if !string.is_empty() => Ok(string),
            _ => Err(invalid("expected a nonempty string")),
        }
    }

    fn optional_integer(&mut self, key: &str) -> Result<Option<i64>, DomainError> {
        match self.take(key) {
            Value::Null => Ok(None),
            value => value
                .as_i64()
                .map(Some)
                .ok_or_else(|| invalid("expected an integer")),
        }
    }

    fn integer_or_default(&mut self, key: &str, default: i64) -> Result<i64, DomainError> {
        match self.0.remove(key) {
            None => Ok(default),
            Some(value) => value.as_i64().ok_or_else(|| invalid("expected an integer")),
        }
    }
}

fn create(mut args: Arguments) -> Result<Call, DomainError> {
    let request_id = args.required_string("request_id")?;
    if args.take("kind") != "observation" {
        return Err(invalid("create_item requires kind observation"));
    }
    let state = args.take("state");
    if !state.is_null() && state != "active" {
        return Err(invalid("initial Observation state must be active"));
    }
    if !args.take("work_key").is_null() {
        return Err(invalid("work_key is unavailable for Observations"));
    }
    let title = args.required_string("title")?;
    let body = args.required_string("body")?;
    if title.chars().count() > 512 || body.len() > 256 * 1024 {
        return Err(invalid("Observation title or body exceeds its size limit"));
    }
    let tags = normalized_set(args.take("tags"), 32, |tag| {
        !tag.is_empty() && tag.chars().count() <= 64
    })?;
    let related_to = normalized_set(args.take("related_to"), 200, is_item_id)?;
    let fields = observation_fields(args.take("fields"))?;
    let mut intent = json!({
        "kind": "observation", "state": "active", "title": title, "body": body,
        "fields": fields, "tags": tags, "related_to": related_to
    });
    match args.take("summary") {
        Value::Null => {}
        Value::String(summary) if summary.chars().count() <= 2048 => {
            intent["summary"] = json!(summary)
        }
        _ => {
            return Err(invalid(
                "summary must be null or a string of at most 2048 characters",
            ));
        }
    }
    Ok(Call::Mutate {
        request_id,
        mutation: Mutation::CreateObservation(intent),
    })
}

fn normalized_set(
    value: Value,
    max_items: usize,
    valid: impl Fn(&str) -> bool,
) -> Result<Vec<String>, DomainError> {
    let items = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Array(items) => items,
        _ => return Err(invalid("expected a list of strings")),
    };
    let mut strings = Vec::with_capacity(items.len().min(max_items));
    for item in items {
        match item {
            Value::String(text) if valid(&text) => strings.push(text),
            _ => return Err(invalid("invalid member of tags or related_to")),
        }
    }
    strings.sort_unstable();
    strings.dedup();
    if strings.len() > max_items {
        return Err(invalid("too many distinct members in tags or related_to"));
    }
    Ok(strings)
}

fn observation_fields(value: Value) -> Result<Map<String, Value>, DomainError> {
    let Value::Object(mut fields) = value else {
        return Err(invalid("Observation fields must be an object"));
    };
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "origin" | "source_ref" | "observed_at" | "capture_key"
        )
    }) {
        return Err(invalid("unexpected Observation field"));
    }
    if fields.contains_key("origin") && fields.contains_key("capture_key") {
        return Err(invalid("origin and capture_key are mutually exclusive"));
    }
    if let Some(origin) = fields.get_mut("origin") {
        let Some(origin) = origin.as_object_mut() else {
            return Err(invalid("origin must be an external object reference"));
        };
        let required = ["service", "namespace", "object_type", "external_id"];
        if required.iter().any(|key| !origin.contains_key(*key))
            || origin.iter().any(|(key, value)| {
                !(required.contains(&key.as_str())
                    || matches!(key.as_str(), "provider_version" | "selector"))
                    || !nonempty_string(value)
            })
        {
            return Err(invalid("invalid external object reference"));
        }
        origin.entry("selector").or_insert_with(|| json!("whole"));
    }
    if let Some(source_ref) = fields.get("source_ref")
        && !source_ref.as_object().is_some_and(|reference| {
            reference.len() == 3
                && reference.get("vault_id").is_some_and(nonempty_string)
                && source_ref["id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("src_") && is_item_id(id))
                && source_ref["revision"]
                    .as_i64()
                    .is_some_and(|revision| revision > 0)
        })
    {
        return Err(invalid("source_ref must be an exact Source reference"));
    }
    if fields
        .get("capture_key")
        .is_some_and(|key| !nonempty_string(key))
    {
        return Err(invalid("capture_key must be a nonempty string"));
    }
    if fields
        .get("observed_at")
        .is_some_and(|value| !value.as_str().is_some_and(is_utc_timestamp))
    {
        return Err(invalid("observed_at must be an RFC 3339 UTC timestamp"));
    }
    Ok(fields)
}

fn nonempty_string(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.is_empty())
}

fn is_item_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() > 4
        && bytes[..3].iter().all(u8::is_ascii_lowercase)
        && bytes[3] == b'_'
        && bytes[4..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn is_utc_timestamp(value: &str) -> bool {
    let Some(timestamp) = value
        .strip_suffix(['Z', 'z'])
        .or_else(|| value.strip_suffix("+00:00"))
    else {
        return false;
    };
    let [
        y1,
        y2,
        y3,
        y4,
        b'-',
        m1,
        m2,
        b'-',
        d1,
        d2,
        b'T' | b't',
        h1,
        h2,
        b':',
        min1,
        min2,
        b':',
        s1,
        s2,
        fraction @ ..,
    ] = timestamp.as_bytes()
    else {
        return false;
    };
    let digits = [y1, y2, y3, y4, m1, m2, d1, d2, h1, h2, min1, min2, s1, s2];
    if !digits.into_iter().all(u8::is_ascii_digit) {
        return false;
    }
    let pair = |first: &u8, second: &u8| (first - b'0') * 10 + (second - b'0');
    let year = u16::from(pair(y1, y2)) * 100 + u16::from(pair(y3, y4));
    let days = match pair(m1, m2) {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&pair(d1, d2))
        && pair(h1, h2) < 24
        && pair(min1, min2) < 60
        && pair(s1, s2) <= 60
        && (fraction.is_empty()
            || (fraction.len() > 1
                && fraction[0] == b'.'
                && fraction[1..].iter().all(u8::is_ascii_digit)))
}

fn positive_revision(revision: i64) -> Result<i64, DomainError> {
    if revision > 0 {
        Ok(revision)
    } else {
        Err(invalid("revision must be positive"))
    }
}

fn archive(mut args: Arguments) -> Result<Call, DomainError> {
    let id = args.required_string("item_id")?;
    let request_id = args.required_string("request_id")?;
    let expected_revision = positive_revision(args.integer_or_default("expected_revision", 0)?)?;
    let note = args.0.remove("note").unwrap_or_else(|| json!(""));
    let revoke = args.0.remove("revoke_claim").unwrap_or(Value::Bool(false));
    let reconcile = args.0.remove("reconcile").unwrap_or(Value::Bool(false));
    if args.take("state") != "archived"
        || note != ""
        || !args.take("replacement_ref").is_null()
        || revoke != false
        || reconcile != false
    {
        return Err(invalid(
            "only the Observation archive transition is available",
        ));
    }
    Ok(Call::Mutate {
        request_id,
        mutation: Mutation::ArchiveObservation {
            id,
            expected_revision,
        },
    })
}

fn changes(mut args: Arguments) -> Result<Call, DomainError> {
    let subscription = args.required_string("subscription")?;
    let limit = args.integer_or_default("limit", 50)?;
    if args
        .take("filters")
        .as_object()
        .is_none_or(|filters| !filters.is_empty())
        || !args.take("cursor").is_null()
        || args.integer_or_default("after_seq", 0)? != 0
        || !(1..=200).contains(&limit)
    {
        return Err(invalid(
            "changes requires empty filters, after_seq=0, and a limit from 1 to 200",
        ));
    }
    Ok(Call::Changes {
        subscription,
        limit,
    })
}
