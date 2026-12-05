use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use interchange::{InterchangeError, OkfImportPlan, apply_import, export, plan_import};
use serde_json::json;
use vault::{
    Changes, ImportAction, ImportConflict, ImportConflictCode, ImportSubject, Mode, Record,
    SnapshotLimits, Vault, VaultError, VaultSession,
};

use super::support::*;

fn conflict(
    result: Result<OkfImportPlan, InterchangeError>,
    code: ImportConflictCode,
    subject: ImportSubject,
) {
    match result {
        Ok(plan) => assert_conflict(&plan.vault_plan.conflicts, code, subject),
        Err(error) => rejected(error, code, subject),
    }
}

fn assert_conflict(conflicts: &[ImportConflict], code: ImportConflictCode, subject: ImportSubject) {
    let expected = ImportConflict { subject, code };
    assert!(
        conflicts.contains(&expected),
        "expected {expected:?}, got {conflicts:?}"
    );
}

fn rejected(error: InterchangeError, code: ImportConflictCode, subject: ImportSubject) {
    let InterchangeError::Vault(VaultError::ImportRejected { conflicts }) = error else {
        panic!("expected {code:?} for {subject:?}, got {error:?}");
    };
    assert_conflict(&conflicts, code, subject);
}

fn assert_clean(session: &VaultSession<'_>, before: &vault::ChangePage, request: &str) {
    assert_eq!(&session.changes(Changes::default()).unwrap(), before);
    assert!(session.get_request_receipt(request).unwrap().is_none());
}

#[test]
fn test_okf_002_rejects_duplicate_identities_bad_base_revisions_and_unresolved_links() {
    let root = TestDirectory::new();
    let vault = root.vault("target");
    let session = vault.session(ACTOR, Mode::Policy);
    let before = session.changes(Changes::default()).unwrap();
    let bundle = root.fixture("bundle");
    let valid = plan_import(&session, &bundle, true).unwrap();
    reviewed(&valid);

    for (case, change, code, subject) in [
        (
            "duplicate",
            duplicate_observation as fn(&Path),
            ImportConflictCode::DuplicateIdentity,
            ImportSubject::Record("obs_example".into()),
        ),
        (
            "invalid-base",
            invalid_base,
            ImportConflictCode::InvalidVersionMapping,
            ImportSubject::Record("asm_example".into()),
        ),
        (
            "missing-version",
            missing_version,
            ImportConflictCode::UnresolvedReference,
            ImportSubject::Record("asm_example".into()),
        ),
    ] {
        let input = root.fixture(case);
        change(&input);
        conflict(plan_import(&session, &input, true), code, subject.clone());
        // Even with matching file hashes in a supplied plan, apply must validate the bundle.
        let mut altered = valid.clone();
        altered.input_hashes = actual_hashes(&input);
        altered.base_revisions =
            serde_json::from_value(manifest(&input)["base_revisions"].clone()).unwrap();
        let error =
            apply_import(&session, &input, &altered, case).expect_err("reject invalid inputs");
        match error {
            // The old vault batch binding can reject a changed decoded batch before its conflicts
            // are returned. Rejecting a reviewed conflict is also checked below when a plan exists.
            InterchangeError::Vault(VaultError::ImportRejected { ref conflicts })
                if conflicts.contains(&ImportConflict {
                    code: ImportConflictCode::BatchChanged,
                    subject: ImportSubject::Batch,
                }) =>
            {
                ()
            }
            error => rejected(error, code, subject.clone()),
        }
        if let Ok(blocked) = plan_import(&session, &input, true) {
            rejected(
                apply_import(&session, &input, &blocked, case).unwrap_err(),
                code,
                subject,
            );
        }
        assert_clean(&session, &before, case);
    }
}

fn duplicate_observation(directory: &Path) {
    let copy = "observations/obs_copy.md";
    fs::copy(directory.join(OBSERVATION), directory.join(copy)).unwrap();
    let mut manifest = manifest(directory);
    manifest["files"][copy] = json!(sha256(&directory.join(copy)));
    write_manifest(directory, &manifest);
}

fn invalid_base(directory: &Path) {
    let mut manifest = manifest(directory);
    manifest["base_revisions"]["asm_example"] = json!(4);
    write_manifest(directory, &manifest);
}

fn missing_version(directory: &Path) {
    replace(
        directory,
        ASSESSMENT,
        "target_revision: 1",
        "target_revision: 93",
    );
    let mut manifest = manifest(directory);
    manifest["files"][ASSESSMENT] = json!(sha256(&directory.join(ASSESSMENT)));
    write_manifest(directory, &manifest);
}

#[test]
fn test_okf_002_rejects_escaping_manifest_paths_and_typed_link_inputs() {
    let root = TestDirectory::new();
    let vault = root.vault("target");
    let session = vault.session(ACTOR, Mode::Policy);
    let before = session.changes(Changes::default()).unwrap();
    let bundle = root.fixture("bundle");
    let plan = plan_import(&session, &bundle, true).unwrap();
    reviewed(&plan);
    let outside = root.fixture("outside");
    let relative = "../outside/observations/obs_example.md";

    for path in [
        relative.to_owned(),
        outside.join(OBSERVATION).to_string_lossy().into_owned(),
    ] {
        let escaping = root.fixture(if path == relative {
            "relative"
        } else {
            "absolute"
        });
        let mut manifest = manifest(&escaping);
        manifest["files"][&path] = json!(sha256(&outside.join(OBSERVATION)));
        write_manifest(&escaping, &manifest);
        assert_unsafe(plan_import(&session, &escaping, true).unwrap_err());
        let mut supplied = plan.clone();
        supplied.input_hashes = actual_hashes(&escaping);
        assert_unsafe(apply_import(&session, &escaping, &supplied, "escape").unwrap_err());
        assert_clean(&session, &before, "escape");
    }

    replace(
        &bundle,
        ASSESSMENT,
        "target: /observations/obs_example.md",
        &format!("target: /{relative}"),
    );
    let mut supplied = plan;
    supplied.input_hashes = actual_hashes(&bundle);
    assert_unsafe(plan_import(&session, &bundle, true).unwrap_err());
    assert_unsafe(apply_import(&session, &bundle, &supplied, "escaping-link").unwrap_err());
    assert_clean(&session, &before, "escaping-link");
}

#[cfg(unix)]
#[test]
fn test_okf_002_rejects_symlink_inputs_even_when_the_target_bytes_match() {
    use std::os::unix::fs::symlink;

    let root = TestDirectory::new();
    let vault = root.vault("target");
    let session = vault.session(ACTOR, Mode::Policy);
    let before = session.changes(Changes::default()).unwrap();
    let outside = root.fixture("outside");
    for (name, path) in [
        ("file", OBSERVATION),
        ("directory", "observations"),
        ("manifest", MANIFEST),
    ] {
        let input = root.fixture(name);
        let plan = plan_import(&session, &input, true).unwrap();
        reviewed(&plan);
        let replaced = input.join(path);
        if replaced.is_dir() {
            fs::remove_dir_all(&replaced).unwrap();
        } else {
            fs::remove_file(&replaced).unwrap();
        }
        symlink(outside.join(path), &replaced).unwrap();
        assert_eq!(
            actual_hashes(&input),
            plan.input_hashes,
            "only the filesystem identity changed"
        );
        assert_unsafe(plan_import(&session, &input, true).unwrap_err());
        assert_unsafe(apply_import(&session, &input, &plan, name).unwrap_err());
        assert_clean(&session, &before, name);
    }
}

fn assert_unsafe(error: InterchangeError) {
    assert!(
        matches!(error, InterchangeError::UnsafePath { .. }),
        "{error:?}"
    );
}

#[test]
fn test_okf_002_binds_actual_markdown_and_manifest_bytes_until_replanned() {
    let root = TestDirectory::new();
    let vault = root.vault("target");
    let session = vault.session(ACTOR, Mode::Policy);
    let before = session.changes(Changes::default()).unwrap();
    let directory = root.fixture("editable");
    let initial = plan_import(&session, &directory, true).unwrap();
    reviewed(&initial);
    let original_manifest = fs::read(directory.join(MANIFEST)).unwrap();
    let new_body = "Reproduction at the café isolated a delayed reply.\n\nReview a second sample.";
    let (_, old_body) = frontmatter(&directory, ASSESSMENT);
    replace(&directory, ASSESSMENT, old_body.trim(), new_body);
    assert_changed(
        apply_import(&session, &directory, &initial, "changed-markdown").unwrap_err(),
        ASSESSMENT,
    );
    assert_clean(&session, &before, "changed-markdown");

    let after_edit = plan_import(&session, &directory, true).unwrap();
    reviewed(&after_edit);
    assert_eq!(after_edit.input_hashes, actual_hashes(&directory));
    assert_eq!(
        after_edit.input_hashes[MANIFEST],
        initial.input_hashes[MANIFEST]
    );
    assert_ne!(
        after_edit.input_hashes[ASSESSMENT],
        initial.input_hashes[ASSESSMENT]
    );
    assert_ne!(
        after_edit.input_hashes[ASSESSMENT],
        files(&manifest(&directory))[ASSESSMENT]
    );

    // Change only the JSON representation. A canonicalized manifest hash would miss this.
    let mut formatted = original_manifest;
    formatted.extend_from_slice(b"\n  \n");
    fs::write(directory.join(MANIFEST), formatted).unwrap();
    assert_changed(
        apply_import(&session, &directory, &after_edit, "changed-manifest").unwrap_err(),
        MANIFEST,
    );
    assert_clean(&session, &before, "changed-manifest");

    let accepted = plan_import(&session, &directory, true).unwrap();
    reviewed(&accepted);
    assert_eq!(accepted.input_hashes, actual_hashes(&directory));
    assert_ne!(
        accepted.input_hashes[MANIFEST],
        after_edit.input_hashes[MANIFEST]
    );
    let serialized = serde_json::to_vec(&accepted).unwrap();
    let accepted: OkfImportPlan = serde_json::from_slice(&serialized).unwrap();
    let commits = Mutex::new(Vec::new());
    let record_commit = |receipt| commits.lock().unwrap().push(receipt);
    let invocation =
        session.with_invocation(Instant::now() + Duration::from_secs(20), &record_commit);
    let result = apply_import(&invocation, &directory, &accepted, "verified").unwrap();
    assert_eq!(result.entries, accepted.vault_plan.entries);
    assert_eq!(result.versions, accepted.vault_plan.versions);
    let commits = commits.into_inner().unwrap();
    let [receipt] = commits.as_slice() else {
        panic!("expected one bounded vault commit")
    };
    assert_eq!(receipt.request_id, "verified");
    assert!(!receipt.replayed);
    let Record::Assessment(imported) = read(&session, "asm_example", None) else {
        panic!("expected Assessment")
    };
    assert_eq!(imported.body, new_body);
    assert_eq!(
        session.changes(Changes::default()).unwrap().changes.len(),
        7
    );
}

fn assert_changed(error: InterchangeError, expected: &str) {
    assert!(
        matches!(&error, InterchangeError::InputChanged { path } if path.ends_with(expected)),
        "{error:?}"
    );
}

#[test]
fn test_okf_002_checks_plan_version_destination_epoch_and_reviewed_version_mapping() {
    let root = TestDirectory::new();
    let vault = root.vault("target");
    let other = root.vault("different-vault");
    let session = vault.session(ACTOR, Mode::Policy);
    let other_session = other.session(ACTOR, Mode::Policy);
    let before = session.changes(Changes::default()).unwrap();
    let other_before = other_session.changes(Changes::default()).unwrap();
    let directory = root.fixture("bundle");
    let plan = plan_import(&session, &directory, true).unwrap();
    reviewed(&plan);
    assert_eq!(plan.vault_plan.destination, identity(&vault));
    rejected(
        apply_import(&other_session, &directory, &plan, "wrong-vault").unwrap_err(),
        ImportConflictCode::DestinationMismatch,
        ImportSubject::Batch,
    );
    assert_clean(&other_session, &other_before, "wrong-vault");

    let mut changed = plan.clone();
    changed.version ^= 0x8000_0000;
    assert!(
        matches!(apply_import(&session, &directory, &changed, "wrong-plan-version"),
        Err(InterchangeError::UnsupportedPlanVersion { version }) if version == changed.version)
    );
    assert_clean(&session, &before, "wrong-plan-version");

    let mut wrong_epoch = plan.clone();
    wrong_epoch.vault_plan.destination.change_log_epoch = identity(&other).change_log_epoch;
    assert_ne!(
        wrong_epoch.vault_plan.destination,
        plan.vault_plan.destination
    );
    rejected(
        apply_import(&session, &directory, &wrong_epoch, "wrong-epoch").unwrap_err(),
        ImportConflictCode::DestinationMismatch,
        ImportSubject::Batch,
    );
    assert_clean(&session, &before, "wrong-epoch");

    let mut wrong_mapping = plan;
    wrong_mapping
        .vault_plan
        .versions
        .iter_mut()
        .find(|entry| entry.source.item_id == "obs_example")
        .unwrap()
        .destination
        .revision += 1;
    rejected(
        apply_import(&session, &directory, &wrong_mapping, "wrong-mapping").unwrap_err(),
        ImportConflictCode::InvalidVersionMapping,
        ImportSubject::Batch,
    );
    assert_clean(&session, &before, "wrong-mapping");
}

#[test]
fn test_okf_002_rejects_stale_revisions_atomically_and_applies_a_rebased_plan() {
    let root = TestDirectory::new();
    let path = root.directory("target");
    let target = Vault::initialize(&path).unwrap();
    let author = target.session(ACTOR, Mode::Work);
    let first = assessment(&author, "first", "First original body.", vec![]);
    let second = assessment(&author, "second", "Second original body.", vec![]);
    let first_path = format!("assessments/{}.md", first.id);
    let second_path = format!("assessments/{}.md", second.id);
    let draft = root.directory("draft");
    export(&author, &draft, SnapshotLimits::default()).unwrap();
    replace(&draft, &first_path, &first.body, "First reviewed change.");
    replace(
        &draft,
        &second_path,
        &second.body,
        "Second reviewed change.",
    );
    let plan = plan_import(&author, &draft, false).unwrap();
    reviewed(&plan);
    for value in [&first, &second] {
        assert_eq!(action(&plan, &value.id).action, ImportAction::Update);
        assert_eq!(
            action(&plan, &value.id).expected_revision,
            Some(value.revision)
        );
        assert_eq!(plan.base_revisions.get(&value.id), Some(&value.revision));
    }

    let independent = Vault::open(&path).unwrap();
    let competing = independent.session("independent-editor", Mode::Work);
    let fresh = edit(
        &competing,
        &second,
        json!({"body":"Concurrent evidence."}),
        "concurrent",
    );
    let before = competing.changes(Changes::default()).unwrap();
    let subject = ImportSubject::Record(second.id.clone());
    rejected(
        apply_import(&author, &draft, &plan, "stale").unwrap_err(),
        ImportConflictCode::StaleRevision,
        subject.clone(),
    );
    conflict(
        plan_import(&author, &draft, false),
        ImportConflictCode::StaleRevision,
        subject,
    );
    assert_clean(&author, &before, "stale");
    assert_eq!(
        read(&author, &first.id, None),
        Record::Assessment(first.clone())
    );
    assert_eq!(
        read(&author, &second.id, None),
        Record::Assessment(fresh.clone())
    );

    let revised = root.directory("rebased");
    export(&author, &revised, SnapshotLimits::default()).unwrap();
    replace(&revised, &first_path, &first.body, "First reviewed change.");
    replace(
        &revised,
        &second_path,
        &fresh.body,
        "Second reviewed change with concurrent evidence.",
    );
    let plan = plan_import(&author, &revised, false).unwrap();
    reviewed(&plan);
    assert_eq!(
        action(&plan, &second.id).expected_revision,
        Some(fresh.revision)
    );
    let mut wrong_revision = plan.clone();
    wrong_revision
        .vault_plan
        .entries
        .iter_mut()
        .find(|entry| entry.subject == ImportSubject::Record(first.id.clone()))
        .unwrap()
        .expected_revision = Some(first.revision + 1);
    rejected(
        apply_import(&author, &revised, &wrong_revision, "forged-revision").unwrap_err(),
        ImportConflictCode::StaleRevision,
        ImportSubject::Record(first.id.clone()),
    );
    assert_clean(&author, &before, "forged-revision");

    apply_import(&author, &revised, &plan, "rebased").unwrap();
    let Record::Assessment(committed_first) = read(&competing, &first.id, None) else {
        panic!("expected first Assessment")
    };
    let Record::Assessment(committed_second) = read(&competing, &second.id, None) else {
        panic!("expected second Assessment")
    };
    assert_eq!(committed_first.body, "First reviewed change.");
    assert_eq!(committed_first.revision, first.revision + 1);
    assert_eq!(
        committed_second.body,
        "Second reviewed change with concurrent evidence."
    );
    assert_eq!(committed_second.revision, fresh.revision + 1);
}

#[test]
fn test_okf_003_requires_manifest_bytes_for_history_and_allows_current_edits() {
    let root = TestDirectory::new();
    let source = root.vault("source");
    let writer = source.session(ACTOR, Mode::Policy);
    let fixture = root.fixture("fixture");
    let seed = plan_import(&writer, &fixture, true).unwrap();
    apply_import(&writer, &fixture, &seed, "seed").unwrap();
    let Record::Assessment(prior) = read(&writer, "asm_example", None) else {
        panic!("expected fixture Assessment")
    };
    // The fixture goal still pins this earlier Assessment revision.
    edit(
        &writer,
        &prior,
        json!({"body": "Current analysis."}),
        "revise",
    );
    let bundle = root.directory("export");
    export(&writer, &bundle, SnapshotLimits::default()).unwrap();

    let destination = root.vault("destination");
    let receiver = destination.session(ACTOR, Mode::Policy);
    let before = receiver.changes(Changes::default()).unwrap();
    let intact = plan_import(&receiver, &bundle, true).unwrap();
    reviewed(&intact);
    let history = format!("history/{}/{}.md", prior.id, prior.revision);
    let historical_bytes = fs::read(bundle.join(&history)).unwrap();
    replace(&bundle, &history, &prior.body, "A transcription error.");
    assert_changed(
        apply_import(&receiver, &bundle, &intact, "accept").unwrap_err(),
        &history,
    );
    assert_changed(plan_import(&receiver, &bundle, true).unwrap_err(), &history);
    assert_clean(&receiver, &before, "accept");

    fs::write(bundle.join(&history), historical_bytes).unwrap();
    replace(
        &bundle,
        "assessments/asm_example.md",
        "Current analysis.",
        "Edited analysis.",
    );
    let edited = plan_import(&receiver, &bundle, true).unwrap();
    reviewed(&edited);
    apply_import(&receiver, &bundle, &edited, "accept").unwrap();
    let Record::Assessment(head) = read(&receiver, &prior.id, None) else {
        panic!("expected imported Assessment")
    };
    assert_eq!(head.body, "Edited analysis.");
}
