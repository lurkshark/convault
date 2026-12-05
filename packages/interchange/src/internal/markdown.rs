//! The OKF v0.3 frontmatter and Context Vault profile v0.2 mappings.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use vault::{
    GoalResolution, Mode, PortableProcedure, PortableRecord, PortableTaskDetails,
    ProcedureRevision, ProcedureSummary, RecordKind, RecordLink, SnapshotIdentity,
    VersionProvenance,
};

use super::{InterchangeError, invalid};

pub(super) const OKF_VERSION: &str = "0.3";
pub(super) const PROFILE_VERSION: &str = "0.2";
pub(super) const INDEX: &str = "index.md";

const RECORD_KINDS: [RecordKind; 7] = [
    RecordKind::Observation,
    RecordKind::Assessment,
    RecordKind::Concern,
    RecordKind::Guardrail,
    RecordKind::Trigger,
    RecordKind::Goal,
    RecordKind::Task,
];

pub(super) fn kind_names(kind: RecordKind) -> (&'static str, &'static str) {
    match kind {
        RecordKind::Observation => ("Observation", "observations"),
        RecordKind::Assessment => ("Assessment", "assessments"),
        RecordKind::Concern => ("Concern", "concerns"),
        RecordKind::Guardrail => ("Guardrail", "guardrails"),
        RecordKind::Trigger => ("Trigger", "triggers"),
        RecordKind::Goal => ("Goal", "goals"),
        RecordKind::Task => ("Task", "tasks"),
    }
}

pub(super) fn kind_from_directory(directory: &str) -> Option<RecordKind> {
    RECORD_KINDS
        .into_iter()
        .find(|kind| kind_names(*kind).1 == directory)
}

#[derive(Deserialize, Serialize)]
pub(super) struct Index {
    pub(super) okf_version: String,
    title: String,
    #[serde(rename = "x-context-vault")]
    pub(super) profile: IndexProfile,
}

#[derive(Deserialize, Serialize)]
pub(super) struct IndexProfile {
    pub(super) profile_version: String,
    pub(super) origin_vault_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) origin_change_log_epoch: Option<String>,
}

impl Index {
    pub(super) fn from_origin(origin: &SnapshotIdentity) -> Self {
        Self {
            okf_version: OKF_VERSION.into(),
            title: "Context Vault snapshot".into(),
            profile: IndexProfile {
                profile_version: PROFILE_VERSION.into(),
                origin_vault_id: origin.vault_id.clone(),
                origin_change_log_epoch: Some(origin.change_log_epoch.clone()),
            },
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Header<P> {
    #[serde(rename = "type")]
    kind: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default = "stable")]
    status: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    generated: Generated,
    #[serde(rename = "x-context-vault")]
    profile: P,
    #[serde(flatten)]
    extensions: Map<String, Value>,
}

fn stable() -> String {
    "stable".into()
}

impl<P> Header<P> {
    fn validate(&self, path: &Path) -> Result<(), InterchangeError> {
        if matches!(self.status.as_str(), "draft" | "stable" | "deprecated") {
            Ok(())
        } else {
            Err(invalid(path, "unknown OKF lifecycle status"))
        }
    }

    fn retain_status(&mut self) {
        if self.status != "stable" {
            self.extensions
                .insert("status".into(), Value::String(self.status.clone()));
        }
    }
}

fn take_status(
    extensions: &mut Map<String, Value>,
    path: &Path,
) -> Result<String, InterchangeError> {
    let status = match extensions.remove("status") {
        Some(Value::String(status)) => status,
        Some(_) => return Err(invalid(path, "invalid OKF lifecycle status")),
        None => stable(),
    };
    if [
        "type",
        "title",
        "description",
        "tags",
        "generated",
        "x-context-vault",
    ]
    .iter()
    .any(|name| extensions.contains_key(*name))
    {
        return Err(invalid(path, "extension collides with OKF frontmatter"));
    }
    Ok(status)
}

#[derive(Deserialize, Serialize)]
struct Generated {
    by: String,
    at: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Attribution {
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
}

impl Attribution {
    fn generated(generated: &Generated) -> Self {
        Self {
            created_by: generated.by.clone(),
            created_at: generated.at.clone(),
            updated_by: generated.by.clone(),
            updated_at: generated.at.clone(),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RecordProfile {
    profile_version: String,
    id: String,
    workflow_state: String,
    revision: u64,
    content_revision: u64,
    payload: Map<String, Value>,
    #[serde(default)]
    links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attribution: Option<Attribution>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    provenance: Vec<VersionProvenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task: Option<PortableTaskDetails>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    goal_resolution: Option<GoalResolution>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    pub(super) relation: String,
    pub(super) target: String,
    pub(super) target_revision: u64,
}

#[derive(Deserialize, Serialize)]
pub(super) struct RecordData {
    pub(super) id: String,
    pub(super) kind: RecordKind,
    pub(super) title: String,
    summary: String,
    pub(super) body: String,
    tags: Vec<String>,
    state: String,
    pub(super) revision: u64,
    content_revision: u64,
    created_at: String,
    created_by: String,
    updated_at: String,
    updated_by: String,
    content_updated_at: String,
    content_updated_by: String,
    payload: Map<String, Value>,
    links: Vec<RecordLink>,
}

pub(super) struct RecordDocument {
    header: Header<RecordProfile>,
    body: String,
    pub(super) kind: RecordKind,
}

impl RecordDocument {
    pub(super) fn parse(path: &Path, bytes: &[u8]) -> Result<Self, InterchangeError> {
        let (header, body): (Header<RecordProfile>, _) = parse(path, bytes)?;
        header.validate(path)?;
        check_profile(path, &header.profile.profile_version)?;
        let kind = RECORD_KINDS
            .into_iter()
            .find(|kind| kind_names(*kind).0 == header.kind)
            .ok_or_else(|| invalid(path, "unknown record type"))?;
        // A record's Markdown framing includes one terminal line ending. Procedure
        // source uses only the separator at the beginning of the body.
        let ending = if bytes.starts_with(b"---\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let body = body.strip_suffix(ending).unwrap_or(body);
        Ok(Self {
            header,
            body: body.to_owned(),
            kind,
        })
    }

    pub(super) fn id(&self) -> &str {
        &self.header.profile.id
    }

    pub(super) fn revision(&self) -> u64 {
        self.header.profile.revision
    }

    pub(super) fn into_record(
        mut self,
        path: &Path,
        current: bool,
        decode_link: impl Fn(Link) -> Result<RecordLink, InterchangeError>,
    ) -> Result<PortableRecord, InterchangeError> {
        self.header.retain_status();
        let header = self.header;
        let profile = header.profile;
        let attribution = profile
            .attribution
            .unwrap_or_else(|| Attribution::generated(&header.generated));
        let data = RecordData {
            id: profile.id,
            kind: self.kind,
            title: header.title,
            summary: header.description,
            body: self.body,
            tags: header.tags,
            state: profile.workflow_state,
            revision: profile.revision,
            content_revision: profile.content_revision,
            created_at: attribution.created_at,
            created_by: attribution.created_by,
            updated_at: attribution.updated_at,
            updated_by: attribution.updated_by,
            content_updated_at: header.generated.at,
            content_updated_by: header.generated.by,
            payload: profile.payload,
            links: profile
                .links
                .into_iter()
                .map(decode_link)
                .collect::<Result<_, _>>()?,
        };
        Ok(PortableRecord {
            record: serde_json::to_value(data).map_err(|error| invalid(path, error))?,
            current,
            extensions: header.extensions,
            provenance: profile.provenance,
            state_reason: profile.state_reason,
            task: profile.task,
            goal_resolution: profile.goal_resolution,
        })
    }
}

pub(super) fn record(
    path: &Path,
    data: RecordData,
    paths: &BTreeMap<(String, u64), String>,
    mut entry: PortableRecord,
) -> Result<Vec<u8>, InterchangeError> {
    let links = data
        .links
        .into_iter()
        .map(|link| {
            let target = paths
                .get(&(link.target_id, link.target_revision))
                .ok_or_else(|| invalid(path, "snapshot omits a linked record version"))?;
            Ok(Link {
                relation: link.relation,
                target: format!("/{target}"),
                target_revision: link.target_revision,
            })
        })
        .collect::<Result<_, _>>()?;
    let header = Header {
        kind: kind_names(data.kind).0.into(),
        title: data.title,
        description: data.summary,
        status: take_status(&mut entry.extensions, path)?,
        tags: data.tags,
        generated: Generated {
            by: data.content_updated_by,
            at: data.content_updated_at,
        },
        profile: RecordProfile {
            profile_version: PROFILE_VERSION.into(),
            id: data.id,
            workflow_state: data.state,
            revision: data.revision,
            content_revision: data.content_revision,
            payload: data.payload,
            links,
            attribution: Some(Attribution {
                created_at: data.created_at,
                created_by: data.created_by,
                updated_at: data.updated_at,
                updated_by: data.updated_by,
            }),
            provenance: entry.provenance,
            state_reason: entry.state_reason,
            task: entry.task,
            goal_resolution: entry.goal_resolution,
        },
        extensions: entry.extensions,
    };
    header.validate(path)?;
    let mut bytes = render(path, &header, &data.body)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ProcedureProfile {
    profile_version: String,
    alias: String,
    revision: u64,
    mode: Mode,
    api_version: String,
    parameters: Value,
    source_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attribution: Option<Attribution>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    provenance: Vec<VersionProvenance>,
}

pub(super) fn read_procedure(
    path: &Path,
    bytes: &[u8],
) -> Result<PortableProcedure, InterchangeError> {
    let (mut header, code): (Header<ProcedureProfile>, _) = parse(path, bytes)?;
    header.validate(path)?;
    check_profile(path, &header.profile.profile_version)?;
    if header.kind != "Procedure" || header.title != header.profile.alias || !header.tags.is_empty()
    {
        return Err(invalid(path, "invalid procedure frontmatter"));
    }
    header.retain_status();
    let profile = header.profile;
    let attribution = profile
        .attribution
        .unwrap_or_else(|| Attribution::generated(&header.generated));
    if attribution.updated_at != header.generated.at
        || attribution.updated_by != header.generated.by
    {
        return Err(invalid(path, "inconsistent procedure attribution"));
    }
    Ok(PortableProcedure {
        definition: ProcedureRevision {
            summary: ProcedureSummary {
                alias: profile.alias,
                description: header.description,
                parameters: profile.parameters,
                mode: profile.mode,
                api_version: profile.api_version,
                revision: profile.revision,
                source_hash: profile.source_hash,
                created_by: attribution.created_by,
                created_at: attribution.created_at,
                updated_by: attribution.updated_by,
                updated_at: attribution.updated_at,
            },
            code: code.to_owned(),
        },
        extensions: header.extensions,
        provenance: profile.provenance,
    })
}

pub(super) fn procedure(
    path: &Path,
    mut entry: PortableProcedure,
) -> Result<Vec<u8>, InterchangeError> {
    let summary = entry.definition.summary;
    let header = Header {
        kind: "Procedure".into(),
        title: summary.alias.clone(),
        description: summary.description,
        status: take_status(&mut entry.extensions, path)?,
        tags: Vec::new(),
        generated: Generated {
            by: summary.updated_by.clone(),
            at: summary.updated_at.clone(),
        },
        profile: ProcedureProfile {
            profile_version: PROFILE_VERSION.into(),
            alias: summary.alias,
            revision: summary.revision,
            mode: summary.mode,
            api_version: summary.api_version,
            parameters: summary.parameters,
            source_hash: summary.source_hash,
            attribution: Some(Attribution {
                created_by: summary.created_by,
                created_at: summary.created_at,
                updated_by: summary.updated_by,
                updated_at: summary.updated_at,
            }),
            provenance: entry.provenance,
        },
        extensions: entry.extensions,
    };
    header.validate(path)?;
    render(path, &header, &entry.definition.code)
}

fn check_profile(path: &Path, version: &str) -> Result<(), InterchangeError> {
    if version == PROFILE_VERSION {
        Ok(())
    } else {
        Err(invalid(path, "unsupported Context Vault profile"))
    }
}

pub(super) fn parse<'a, T: DeserializeOwned>(
    path: &Path,
    bytes: &'a [u8],
) -> Result<(T, &'a str), InterchangeError> {
    let text = std::str::from_utf8(bytes).map_err(|error| invalid(path, error))?;
    let mut lines = text.split_inclusive('\n');
    let delimiter = |line: &str| matches!(line, "---\n" | "---\r\n");
    let opening = lines
        .next()
        .filter(|line| delimiter(line))
        .ok_or_else(|| invalid(path, "missing YAML frontmatter"))?;
    let mut end = opening.len();
    for line in lines {
        if delimiter(line) {
            // Parsing into YAML Value validates duplicate keys, including in flattened extensions.
            let yaml = serde_yaml_ng::from_str(&text[opening.len()..end])
                .map_err(|error| invalid(path, error))?;
            let header = serde_yaml_ng::from_value(yaml).map_err(|error| invalid(path, error))?;
            let body = &text[end + line.len()..];
            let body = body
                .strip_prefix("\r\n")
                .or_else(|| body.strip_prefix('\n'))
                .unwrap_or(body);
            return Ok((header, body));
        }
        end += line.len();
    }
    Err(invalid(path, "unterminated YAML frontmatter"))
}

pub(super) fn render(
    path: &Path,
    header: &impl Serialize,
    body: &str,
) -> Result<Vec<u8>, InterchangeError> {
    let yaml = serde_yaml_ng::to_string(header).map_err(|error| invalid(path, error))?;
    Ok(format!("---\n{yaml}---\n\n{body}").into_bytes())
}
