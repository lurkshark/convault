use std::collections::BTreeSet;

use serde_json::Value;

const SECTIONS: [&str; 4] = ["sources", "goals", "concerns", "due_reviews"];

pub(super) fn validate(args: &Value) -> Result<(), &'static str> {
    let fields = args
        .as_object()
        .ok_or("coordinator.brief expects object arguments")?;
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "sections"
                | "streams"
                | "profiles"
                | "due_before"
                | "source_offset"
                | "source_limit"
                | "profile_offset"
                | "profile_limit"
                | "goal_cursor"
                | "goal_limit"
                | "concern_cursor"
                | "concern_limit"
                | "due_cursor"
                | "due_limit"
        )
    }) {
        return Err("unknown coordinator.brief argument");
    }
    let mut want_due = true;
    if let Some(value) = fields.get("sections") {
        let sections = value.as_array().ok_or("sections must be a list")?;
        let mut seen = BTreeSet::new();
        for section in sections {
            let name = section
                .as_str()
                .filter(|name| SECTIONS.contains(name))
                .ok_or("unknown coordination brief section")?;
            if !seen.insert(name) {
                return Err("duplicate coordination brief section");
            }
        }
        want_due = seen.contains("due_reviews");
    }
    if (want_due || fields.contains_key("due_before")) && !nonempty_string(&args["due_before"]) {
        return Err("due_before must be an RFC 3339 UTC instant for due_reviews");
    }
    for name in ["goal_cursor", "concern_cursor", "due_cursor"] {
        if let Some(value) = fields.get(name)
            && !value.is_null()
            && !bounded_string(value, 1, 768)
        {
            return Err("invalid section cursor");
        }
    }
    for (name, max) in [
        ("source_limit", 2),
        ("goal_limit", 2),
        ("concern_limit", 2),
        ("due_limit", 2),
        ("profile_limit", 3),
    ] {
        if let Some(value) = fields.get(name)
            && !value
                .as_u64()
                .is_some_and(|limit| (1..=max).contains(&limit))
        {
            return Err("section limit is outside the supported range");
        }
    }

    let streams = list(args.get("streams"))?;
    for scope in streams {
        if !scope.as_object().is_some_and(|object| {
            object.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "source_id" | "stream" | "parameters" | "purpose"
                )
            }) && object
                .get("purpose")
                .is_none_or(|purpose| purpose == "routine")
        }) || !scope["source_id"]
            .as_str()
            .is_some_and(|id| id.starts_with("src_") && id.len() > 4)
            || !nonempty_string(&scope["stream"])
            || !scope["parameters"].is_object()
        {
            return Err("each stream must provide a Source ID, stream key and parameters object");
        }
    }
    let profiles = list(args.get("profiles"))?;
    let mut names = BTreeSet::new();
    for profile in profiles {
        if !profile.as_object().is_some_and(|object| object.len() == 2)
            || !bounded_string(&profile["name"], 1, 256)
            || !names.insert(profile["name"].as_str().expect("validated profile name"))
            || !profile["capabilities"]
                .as_array()
                .is_some_and(|capabilities| {
                    capabilities.len() <= 64
                        && capabilities
                            .iter()
                            .all(|value| bounded_string(value, 1, 256))
                })
        {
            return Err("each profile needs a unique name and a bounded capabilities list");
        }
    }
    for (name, length) in [
        ("source_offset", streams.len()),
        ("profile_offset", profiles.len()),
    ] {
        if let Some(value) = fields.get(name)
            && !value.as_u64().is_some_and(|offset| offset <= length as u64)
        {
            return Err("section offset is outside its supplied list");
        }
    }
    Ok(())
}

fn list(value: Option<&Value>) -> Result<&[Value], &'static str> {
    match value {
        None => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => Err("streams and profiles must be lists"),
    }
}

fn bounded_string(value: &Value, min: usize, max: usize) -> bool {
    value
        .as_str()
        .is_some_and(|text| (min..=max).contains(&text.len()))
}

fn nonempty_string(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.is_empty())
}
