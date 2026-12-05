use std::collections::BTreeSet;

use vault::{IngestTrigger, LineRange};
use views::{InvocationView, MAX_MARKDOWN_BYTES};

use super::*;

fn link_targets(markdown: &str) -> impl Iterator<Item = &str> {
    markdown
        .split("](")
        .skip(1)
        .filter_map(|link| link.split_once(')').map(|(target, _)| target))
}

#[test]
fn test_vw_004_root_and_kind_pages_find_every_kind_without_delivering_bodies() {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let author = vault.session("planner", Mode::Policy);
    let observation = capture(&author, "check-in");
    let trigger = author
        .ingest_trigger(IngestTrigger {
            source: observation.payload.source.clone(),
            episode_key: "checkout-requests".into(),
            title: "Checkout errors reported".into(),
            body: "The synthetic checkout test reported errors.".into(),
            source_version: None,
            capture_selector: "full".into(),
            captured_at: None,
            source_occurred_at: None,
            source_url: None,
            is_partial: false,
            request_id: "ingest-checkout".into(),
        })
        .unwrap()
        .trigger;
    let assessment = assess(&author, "Observed checkout errors", vec![]);
    let concern = policy(&author, PolicyKind::Concern, "Retries", "Check retries.");
    let guardrail = policy(&author, PolicyKind::Guardrail, "Changes", "Use a dry run.");
    let goal = goal(&author, vec![], vec![], vec![]);
    let task = task(&author, &goal);
    let records = [
        ("triggers", &trigger.id, &trigger.title),
        ("observations", &observation.id, &observation.title),
        ("assessments", &assessment.id, &assessment.title),
        ("concerns", &concern.id, &concern.title),
        ("guardrails", &guardrail.id, &guardrail.title),
        ("goals", &goal.id, &goal.title),
        ("tasks", &task.id, &task.title),
    ];

    let opened = Vault::open(&directory.0).unwrap();
    let reader = opened.session("reader", Mode::Read);
    let view = InvocationView::new(&reader, "discovery");
    let root = view.read_text("/", 1, None).unwrap();
    assert_eq!(view.read_virtual_text("/").unwrap(), root);
    for (kind, id, title) in records {
        let index_path = format!("/{kind}/index.md");
        assert!(link_targets(&root).any(|target| target == index_path));
        let index = view.read_text(&index_path, 1, None).unwrap();
        let record_path = format!("/{kind}/{id}.md");
        assert!(link_targets(&index).any(|target| target == record_path));
        assert!(index.contains(title), "index lacks the title for {id}");
        assert_eq!(view.read_virtual_text(&index_path).unwrap(), index);
        let record = InvocationView::new(&reader, "inspect")
            .read_virtual_text(&record_path)
            .unwrap();
        assert!(record.contains(id) && record.contains(title));
    }
    assert!(
        reader
            .materializations("discovery")
            .unwrap()
            .events
            .is_empty()
    );
    assert_eq!(
        reader
            .materializations("inspect")
            .unwrap()
            .distinct_revisions,
        7
    );
}

#[test]
fn test_vw_004_kind_index_continuations_are_bounded_and_followable() {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let writer = vault.session("writer", Mode::Work);
    let index_path = "/observations/index.md";
    let expected = (0..51)
        .map(|i| {
            let record = capture(&writer, &format!("trace-{i}"));
            format!("/observations/{}.md", record.id)
        })
        .collect::<BTreeSet<_>>();
    assess(&writer, "Separate kind", vec![]);

    let reader = vault.session("reader", Mode::Read);
    let view = InvocationView::new(&reader, "pages");
    let mut next = Some(index_path.to_string());
    let mut visited_pages = BTreeSet::new();
    let mut delivered_records = BTreeSet::new();
    while let Some(path) = next {
        assert!(
            visited_pages.insert(path.clone()),
            "cursor revisited {path}"
        );
        let page = view.read_text(&path, 1, None).unwrap();
        let records: BTreeSet<_> = link_targets(&page)
            .filter(|target| expected.contains(*target))
            .collect();
        assert!(!records.is_empty() && records.len() < expected.len());
        for target in records {
            assert!(
                delivered_records.insert(target.to_string()),
                "duplicate {target}"
            );
        }
        assert!(!page.contains("Separate kind"));
        let continuations: Vec<_> = link_targets(&page)
            .filter(|target| target.starts_with("/observations/index.md?cursor="))
            .collect();
        assert!(continuations.len() <= 1);
        next = continuations.first().map(|path| (*path).to_owned());
    }
    assert!(visited_pages.len() > 1);
    assert_eq!(delivered_records, expected);
    assert!(reader.materializations("pages").unwrap().events.is_empty());
}

#[test]
fn test_vw_004_pinned_links_ranges_and_both_read_paths_share_accounting() {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let writer = vault.session("writer", Mode::Work);
    let original = assess(&writer, "Gateway retries", vec![]);
    let subject = assess(
        &writer,
        "Evidence review",
        vec![basis(&original.id, original.revision)],
    );
    let current = revise_assessment(&writer, &original, "Later runs point to the parser.");
    let path = format!("/assessments/{}.md", original.id);
    let subject_path = format!("/assessments/{}.md", subject.id);
    let pinned_path = format!("/history/{}/{}.md", original.id, original.revision);
    let observation = capture_text(&writer, "multiline", "Départ\n  café 🧪\nFin\n".into());
    let observation_path = format!("/observations/{}.md", observation.id);
    let reader = vault.session("reader", Mode::Read);
    let checkpoint = reader.changes(Changes::default()).unwrap().through;
    let view = InvocationView::new(&reader, "follow-evidence");

    let subject_text = view.read_text(&subject_path, 1, None).unwrap();
    let followed = link_targets(&subject_text)
        .find(|target| *target == pinned_path)
        .expect("assessment must link to its historical basis");
    let pinned = view.read_virtual_text(followed).unwrap();
    assert!(pinned.contains(&original.id));
    assert!(pinned.contains(&original.payload.conclusion));
    assert!(!pinned.contains(&current.payload.conclusion));
    let latest = view.read_text(&path, 1, None).unwrap();
    assert!(latest.contains(&current.payload.conclusion));

    let full = view.read_virtual_text(&observation_path).unwrap();
    assert!(full.contains("Départ\n  café 🧪\nFin"));
    assert_eq!(view.read_text(&observation_path, 1, None).unwrap(), full);
    let lines: Vec<_> = full.split_inclusive('\n').collect();
    let start = lines.iter().position(|line| *line == "Départ\n").unwrap() + 1;
    let end = start + 1;
    let excerpt = view.read_text(&observation_path, start, Some(end)).unwrap();
    assert_eq!(excerpt, "Départ\n  café 🧪\n");

    let report = reader.materializations("follow-evidence").unwrap();
    assert_eq!(report.distinct_revisions, 4);
    for (id, revision, rendered) in [
        (&subject.id, subject.revision, subject_text),
        (&original.id, original.revision, pinned),
        (&original.id, current.revision, latest),
    ] {
        assert!(report.events.iter().any(|event| {
            event.content.item_id == *id
                && event.content.revision == revision
                && event.content.bytes == rendered.len()
        }));
    }
    let observation_events: Vec<_> = report
        .events
        .iter()
        .filter(|event| event.content.item_id == observation.id)
        .collect();
    assert_eq!(observation_events.len(), 3);
    for event in &observation_events {
        assert_eq!(event.actor, "reader");
        assert_eq!(event.invocation_id, "follow-evidence");
        assert_eq!(event.content.revision, observation.revision);
    }
    assert_eq!(
        observation_events
            .iter()
            .filter(|event| event.content.bytes == full.len())
            .count(),
        2
    );
    assert!(observation_events.iter().any(|event| {
        event.content.bytes == excerpt.len()
            && event.content.line_range
                == Some(LineRange {
                    start_line: start,
                    end_line: end,
                })
    }));
    assert!(
        reader
            .materializations("other-invocation")
            .unwrap()
            .events
            .is_empty()
    );
    assert!(
        reader
            .changes(Changes {
                after: Some(checkpoint),
                ..Changes::default()
            })
            .unwrap()
            .changes
            .is_empty()
    );
}

#[test]
fn test_vw_004_invalid_paths_and_ranges_never_materialize_content() {
    let directory = TestDirectory::new();
    let selected = Vault::initialize(&directory.create_subdirectory("selected")).unwrap();
    let competing = Vault::initialize(&directory.create_subdirectory("competing")).unwrap();
    let ours = capture(&selected.session("writer", Mode::Work), "selected-trace");
    let theirs = capture(&competing.session("writer", Mode::Work), "competing-trace");
    let reader = selected.session("reader", Mode::Read);
    let view = InvocationView::new(&reader, "rejected");
    let path = format!("/observations/{}.md", ours.id);

    for invalid in [
        format!("/tasks/{}.md", ours.id),
        format!("/observations/../observations/{}.md", ours.id),
        format!("/observations/./{}.md", ours.id),
        format!("/observations//{}.md", ours.id),
        format!("observations/{}.md", ours.id),
        format!("/history/{}/x.md", ours.id),
    ] {
        assert!(
            matches!(
                view.read_text(&invalid, 1, None),
                Err(ViewError::Vault(VaultError::ValidationError {
                    field: "path"
                }))
            ),
            "accepted or misclassified {invalid}"
        );
        assert!(view.read_virtual_text(&invalid).is_err());
    }
    let foreign = format!("/observations/{}.md", theirs.id);
    assert!(
        matches!(view.read_virtual_text(&foreign), Err(ViewError::Vault(VaultError::MissingItem { item_id })) if item_id == theirs.id)
    );
    let missing_revision = ours.revision + 1;
    assert!(
        matches!(view.read_text(&format!("/history/{}/{missing_revision}.md", ours.id), 1, None), Err(ViewError::Vault(VaultError::MissingRevision { item_id, revision })) if item_id == ours.id && revision == missing_revision)
    );
    for (start, end) in [(0, None), (3, Some(2))] {
        assert!(matches!(
            view.read_text(&path, start, end),
            Err(ViewError::Vault(VaultError::ValidationError {
                field: "line_range"
            }))
        ));
    }
    assert!(
        reader
            .materializations("rejected")
            .unwrap()
            .events
            .is_empty()
    );
}

#[test]
fn test_vw_004_limit_counts_utf8_bytes_and_leaves_small_excerpts_readable() {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let writer = vault.session("writer", Mode::Work);
    let long_line = "🧪".repeat(MAX_MARKDOWN_BYTES / 4 + 1);
    let record = capture_text(&writer, "large", format!("{long_line}\nTail of trace.\n"));
    let path = format!("/observations/{}.md", record.id);
    let reader = vault.session("reader", Mode::Read);
    let view = InvocationView::new(&reader, "limited");
    for outcome in [
        view.read_text(&path, 1, None),
        view.read_virtual_text(&path),
    ] {
        assert!(
            matches!(outcome, Err(ViewError::TextLimitExceeded { path: rejected, max_bytes }) if rejected == path && max_bytes == MAX_MARKDOWN_BYTES)
        );
    }
    assert!(
        reader
            .materializations("limited")
            .unwrap()
            .events
            .is_empty()
    );

    let first = view.read_text(&path, 1, Some(1)).unwrap();
    assert!(!first.is_empty() && first.len() <= MAX_MARKDOWN_BYTES);
}
