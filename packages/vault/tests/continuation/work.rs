use super::*;

#[test]
fn test_vlt_015_renewal_preserves_pinned_execution_and_expiry_allows_late_evidence() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let other_vault = Vault::open(&root.0).unwrap();
    let worker = vault.session(WORKER, Mode::Work);
    let other = other_vault.session(OTHER, Mode::Work);
    let reader = other_vault.session(OTHER, Mode::Read);
    let (_, task) = task_fixture(&worker);
    let request = claim_args("initial", 60);
    let first = worker
        .claim_next_task_with_clock(request.clone(), &|| at(0))
        .unwrap()
        .unwrap();
    let pinned = reader
        .read_task_execution(exact(&task.id, first.task.revision))
        .unwrap();
    let before = feed(&reader);
    let renew = RenewClaim {
        task_id: task.id.clone(),
        claim_token: first.claim.token.clone(),
        lease_seconds: 60,
        request_id: "renew".into(),
    };
    for (session, args) in [
        (&other, renew.clone()),
        (
            &worker,
            RenewClaim {
                claim_token: "wrong-token".into(),
                ..renew.clone()
            },
        ),
    ] {
        let rejected = session.renew_claim_with_clock(args, &|| at(30));
        assert!(
            matches!(rejected, Err(VaultError::ClaimReplaced { task_id }) if task_id == task.id)
        );
        assert_no_receipt(session, "renew");
    }

    let renewed = worker
        .renew_claim_with_clock(renew.clone(), &|| at(30))
        .unwrap();
    assert_eq!(renewed.attempt_id, first.claim.attempt_id);
    assert_eq!(renewed.owner, WORKER);
    assert_ne!(renewed.expires_at, first.claim.expires_at);
    assert_eq!(feed(&reader), before);
    assert_eq!(current(&reader, &task.id), Record::Task(first.task.clone()));
    assert_eq!(
        reader
            .read_task_execution(exact(&task.id, first.task.revision))
            .unwrap(),
        pinned
    );
    assert_eq!(
        reader
            .read_live_claim_with_clock(&task.id, &|| at(89))
            .unwrap(),
        Some(renewed.clone())
    );
    assert_eq!(
        reader
            .read_live_claim_with_clock(&task.id, &|| at(90))
            .unwrap(),
        None
    );
    assert_eq!(
        worker
            .renew_claim_with_clock(renew.clone(), &|| at(90))
            .unwrap(),
        renewed
    );

    let expired = worker.renew_claim_with_clock(
        RenewClaim {
            request_id: "expired-renew".into(),
            ..renew
        },
        &|| at(90),
    );
    assert!(matches!(expired, Err(VaultError::LeaseExpired { task_id }) if task_id == task.id));
    assert_no_receipt(&worker, "expired-renew");
    let replacement = other
        .claim_next_task_with_clock(claim_args("replacement", 60), &|| at(90))
        .unwrap()
        .expect("replace at the exact renewed deadline");
    assert_eq!(replacement.task.id, task.id);
    assert_eq!(replacement.claim.attempt, first.claim.attempt + 1);
    assert_eq!(replacement.previous_attempts[0].id, first.claim.attempt_id);
    assert_eq!(
        replacement.previous_attempts[0].outcome,
        Some(AttemptOutcome::Expired)
    );
    assert_eq!(
        worker
            .claim_next_task_with_clock(request, &|| at(91))
            .unwrap(),
        Some(first.clone())
    );
    assert_eq!(
        reader
            .read_task_execution(exact(&task.id, first.task.revision))
            .unwrap(),
        pinned
    );
    let live = reader
        .read_live_claim_with_clock(&task.id, &|| at(91))
        .unwrap()
        .unwrap();
    assert_eq!(live.attempt_id, replacement.claim.attempt_id);
    assert_eq!(live.owner, OTHER);

    let report = ReportAttemptEvidence {
        task_id: task.id.clone(),
        attempt_id: first.claim.attempt_id.clone(),
        observation: fields(capture_fields("late-run")),
        request_id: "late-report".into(),
    };
    let before_report = feed(&reader);
    let attempts = reader.list_task_attempts(&task.id).unwrap();
    assert!(matches!(
        other.report_attempt_evidence_with_clock(report.clone(), &|| at(91)),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == task.id
    ));
    assert_no_receipt(&other, "late-report");
    let mut invalid_report = report.clone();
    invalid_report.observation["source"]["namespace"] = json!("");
    assert_field(
        worker.report_attempt_evidence_with_clock(invalid_report, &|| at(91)),
        "source.namespace",
    );
    assert_no_receipt(&worker, "late-report");
    assert!(matches!(
        worker.complete_task_with_clock(complete_args(&first, "stale-completion"), &|| at(91)),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == task.id
    ));
    assert_no_receipt(&worker, "stale-completion");
    assert_eq!(reader.list_task_attempts(&task.id).unwrap(), attempts);
    assert_eq!(feed(&reader), before_report);

    let evidence = worker
        .report_attempt_evidence_with_clock(report.clone(), &|| at(91))
        .unwrap();
    assert!(evidence.late);
    assert_eq!(evidence.observation.created_by, WORKER);
    assert_eq!(evidence.attempt.id, first.claim.attempt_id);
    assert_eq!(evidence.attempt.outcome, Some(AttemptOutcome::Expired));
    let pinned_link = RecordLink {
        relation: "late_evidence".into(),
        target_id: evidence.observation.id.clone(),
        target_revision: evidence.observation.revision,
    };
    assert!(evidence.attempt.links.contains(&pinned_link));
    assert_eq!(
        reader.list_task_attempts(&task.id).unwrap(),
        [evidence.attempt.clone(), attempts[1].clone()]
    );
    assert_eq!(
        reader
            .read_item(
                &evidence.observation.id,
                Some(evidence.observation.revision)
            )
            .unwrap(),
        evidence.observation
    );
    assert_eq!(
        current(&reader, &task.id),
        Record::Task(replacement.task.clone())
    );
    assert_eq!(
        reader
            .read_live_claim_with_clock(&task.id, &|| at(91))
            .unwrap(),
        Some(live)
    );
    let reported = reader
        .changes(Changes {
            after: Some(before_report.through),
            ..Changes::default()
        })
        .unwrap();
    assert_eq!(
        reported.changes,
        [Change {
            item_id: evidence.observation.id.clone(),
            kind: RecordKind::Observation,
            revision: evidence.observation.revision,
        }]
    );
    assert_receipt(
        &worker,
        "late-report",
        WORKER,
        "report_attempt_evidence",
        &evidence,
    );
    assert_eq!(
        worker
            .report_attempt_evidence_with_clock(report, &|| at(92))
            .unwrap(),
        evidence
    );
}

#[test]
fn test_vlt_015_release_requires_live_owner_and_lost_completion_replays() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let worker = vault.session(WORKER, Mode::Work);
    let other = vault.session(OTHER, Mode::Work);
    let (_, task) = task_fixture(&worker);
    let first = worker
        .claim_next_task_with_clock(claim_args("claim", 60), &|| at(0))
        .unwrap()
        .unwrap();
    let args = ReleaseClaim {
        task_id: task.id.clone(),
        claim_token: first.claim.token.clone(),
        next_state: ReleasedTaskState::Ready,
        reason: "Retry after the trace upload.".into(),
        not_before: Some("2025-01-01T00:00:45Z".into()),
        request_id: "release".into(),
    };
    assert!(matches!(
        other.release_claim_with_clock(args.clone(), &|| at(29)),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == task.id
    ));
    assert_no_receipt(&other, "release");
    let released = worker
        .release_claim_with_clock(args.clone(), &|| at(30))
        .unwrap();
    assert_eq!(released.item.state, TaskState::Ready);
    assert_eq!(released.item.payload.not_before, args.not_before);
    assert_eq!(
        worker
            .read_state_reason(exact(&task.id, released.item.revision))
            .unwrap()
            .as_deref(),
        Some(args.reason.as_str())
    );
    assert_eq!(
        worker
            .read_live_claim_with_clock(&task.id, &|| at(30))
            .unwrap(),
        None
    );
    let attempts = worker.list_task_attempts(&task.id).unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].id, first.claim.attempt_id);
    assert_eq!(attempts[0].outcome, Some(AttemptOutcome::Released));
    assert!(attempts[0].finished_at.is_some());
    assert!(
        other
            .claim_next_task_with_clock(claim_args("early", 60), &|| at(44))
            .unwrap()
            .is_none()
    );

    let next = other
        .claim_next_task_with_clock(claim_args("due", 60), &|| at(45))
        .unwrap()
        .unwrap();
    assert_eq!(next.previous_attempts, attempts);
    let stale = worker.release_claim_with_clock(
        ReleaseClaim {
            request_id: "stale-release".into(),
            ..args
        },
        &|| at(46),
    );
    assert!(matches!(stale, Err(VaultError::ClaimReplaced { task_id }) if task_id == task.id));
    assert_no_receipt(&worker, "stale-release");

    let completion = complete_args(&next, "completion");
    let finished = other
        .complete_task_with_clock(completion.clone(), &|| at(46))
        .unwrap();
    let reopened = Vault::open(&root.0).unwrap();
    let retrying = reopened.session(OTHER, Mode::Work);
    let after_completion = feed(&retrying);
    assert_eq!(
        retrying
            .complete_task_with_clock(completion.clone(), &|| at(106))
            .unwrap(),
        finished
    );
    let changed = CompleteTask {
        result: fields(json!({"summary": "Changed reply"})),
        ..completion
    };
    assert!(matches!(
        retrying.complete_task_with_clock(changed, &|| at(106)),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == "completion"
    ));
    assert_receipt(&retrying, "completion", OTHER, "complete_task", &finished);
    assert_eq!(feed(&retrying), after_completion);
}

#[test]
fn test_vlt_016_planner_transitions_require_revision_reason_and_explicit_revocation() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let planner = vault.session(PLANNER, Mode::Work);
    let worker = vault.session(WORKER, Mode::Work);
    let reader = vault.session(PLANNER, Mode::Read);
    let (goal, prior) = task_fixture(&planner);
    let successor = planner
        .ensure_task(EnsureTask {
            depends_on: Some(vec![prior.id.clone()]),
            ..task_args(&goal, "verify")
        })
        .unwrap()
        .item;
    let unrelated = planner
        .ensure_goal(goal_args("foreign-owner"))
        .unwrap()
        .item;
    let unrelated_task = planner
        .ensure_task(task_args(&unrelated, "separate"))
        .unwrap()
        .item;
    let initial = feed(&reader);

    let edit = |target: &str, key: &str| UpdateItem {
        item_id: prior.id.clone(),
        expected_revision: prior.revision,
        patch: fields(json!({"depends_on": [target]})),
        request_id: key.into(),
    };
    assert_field(
        planner.update_item(edit(&successor.id, "cycle")),
        "depends_on",
    );
    assert_field(
        planner.update_item(edit(&unrelated_task.id, "cross-goal")),
        "depends_on",
    );
    assert_field(
        planner.ensure_task(EnsureTask {
            depends_on: Some(vec![unrelated_task.id]),
            ..task_args(&goal, "cross-goal-task")
        }),
        "depends_on",
    );

    let block = SetTaskState {
        task_id: prior.id.clone(),
        expected_revision: prior.revision,
        state: OpenTaskState::Blocked,
        reason: "Await the trace.".into(),
        revoke_claim: false,
        request_id: "block".into(),
    };
    assert!(matches!(
        reader.set_task_state(block.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "set_task_state"
        })
    ));
    assert_field(
        planner.set_task_state(SetTaskState {
            reason: " \t".into(),
            ..block.clone()
        }),
        "reason",
    );
    assert_eq!(feed(&reader), initial);
    for key in ["block", "cycle", "cross-goal", "cross-goal-task"] {
        assert_no_receipt(&planner, key);
    }
    let blocked = planner.set_task_state(block.clone()).unwrap();
    assert_eq!(blocked.item.state, TaskState::Blocked);
    let unblock = SetTaskState {
        state: OpenTaskState::Ready,
        request_id: "unblock".into(),
        reason: "Trace uploaded.".into(),
        ..block
    };
    assert_revision_conflict(
        planner.set_task_state(unblock.clone()),
        &prior.id,
        prior.revision,
        blocked.item.revision,
    );
    let ready = planner
        .set_task_state(SetTaskState {
            expected_revision: blocked.item.revision,
            ..unblock
        })
        .unwrap()
        .item;
    assert_eq!(ready.state, TaskState::Ready);

    let claim = worker
        .claim_next_task(claim_args("start", 3600))
        .unwrap()
        .unwrap();
    assert_eq!(claim.task.id, prior.id);
    let cancel = SetTaskState {
        task_id: prior.id.clone(),
        expected_revision: claim.task.revision,
        state: OpenTaskState::Cancelled,
        reason: "The trace belongs to a different run.".into(),
        revoke_claim: false,
        request_id: "cancel".into(),
    };
    let before_revocation = feed(&reader);
    assert!(planner.set_task_state(cancel.clone()).is_err());
    assert!(
        planner
            .update_item(UpdateItem {
                expected_revision: claim.task.revision,
                patch: fields(json!({"action": "Inspect a different trace"})),
                ..edit(&successor.id, "claimed-edit")
            })
            .is_err()
    );
    assert_no_receipt(&planner, "cancel");
    assert_no_receipt(&planner, "claimed-edit");
    assert_eq!(feed(&reader), before_revocation);
    let cancelled = planner
        .set_task_state(SetTaskState {
            revoke_claim: true,
            ..cancel.clone()
        })
        .unwrap()
        .item;
    assert_eq!(cancelled.state, TaskState::Cancelled);
    let attempts = reader.list_task_attempts(&prior.id).unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].id, claim.claim.attempt_id);
    assert_eq!(attempts[0].outcome, Some(AttemptOutcome::Revoked));
    assert!(attempts[0].finished_at.is_some());
    assert_eq!(reader.read_live_claim(&prior.id).unwrap(), None);
    assert_eq!(
        reader
            .read_state_reason(exact(&prior.id, cancelled.revision))
            .unwrap(),
        Some(cancel.reason.clone())
    );
    assert!(matches!(
        worker.complete_task(complete_args(&claim, "revoked-complete")),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == prior.id
    ));
    assert!(
        planner
            .set_task_state(SetTaskState {
                expected_revision: cancelled.revision,
                state: OpenTaskState::Ready,
                request_id: "reopen-cancelled".into(),
                ..cancel.clone()
            })
            .is_err()
    );

    // The unrelated task is still eligible, but the cancelled predecessor never unlocks verify.
    assert_eq!(
        worker
            .claim_next_task(claim_args("other-work", 3600))
            .unwrap()
            .unwrap()
            .task
            .payload
            .goal_id,
        unrelated.id
    );
    assert!(
        worker
            .peek_next_task(PeekNextTask::default())
            .unwrap()
            .is_none()
    );
    let finish = FinishGoal {
        goal_id: goal.id.clone(),
        expected_revision: goal.revision,
        state: GoalDecision::Abandoned,
        evaluation: "The unavailable trace prevents verification.".into(),
        observation_ids: vec![],
        assessment_refs: None,
        external_refs: None,
        request_id: "evaluate".into(),
    };
    assert!(matches!(
        planner.finish_goal(finish.clone()),
        Err(VaultError::GoalHasOpenTasks { goal_id }) if goal_id == goal.id
    ));
    planner
        .set_task_state(SetTaskState {
            task_id: successor.id,
            expected_revision: successor.revision,
            revoke_claim: false,
            request_id: "cancel-dependent".into(),
            ..cancel
        })
        .unwrap();
    assert_eq!(current(&reader, &goal.id), Record::Goal(goal.clone()));
    assert_eq!(
        planner.finish_goal(finish).unwrap().item.state,
        GoalState::Abandoned
    );
    assert_field(planner.ensure_task(task_args(&goal, "too-late")), "goal_id");
    assert_no_receipt(&planner, "too-late");
}

#[test]
fn test_vlt_016_pause_allows_owned_completion_and_blocked_work_pages_by_goal() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let planner = vault.session(PLANNER, Mode::Work);
    let worker = vault.session(WORKER, Mode::Work);
    let (goal, active) = task_fixture(&planner);
    let acquired = worker
        .claim_next_task(claim_args("in-progress", 3600))
        .unwrap()
        .unwrap();
    let retry = planner
        .ensure_task(task_args(&goal, "follow-up"))
        .unwrap()
        .item;
    let later = planner.ensure_task(task_args(&goal, "rerun")).unwrap().item;
    let blocked_attempt = worker
        .claim_next_task(claim_args("block-in-worker", 3600))
        .unwrap()
        .unwrap();
    assert_eq!(blocked_attempt.task.id, retry.id);
    let released = worker
        .release_claim(ReleaseClaim {
            task_id: retry.id.clone(),
            claim_token: blocked_attempt.claim.token,
            next_state: ReleasedTaskState::Blocked,
            reason: "Await provider logs.".into(),
            not_before: None,
            request_id: "release-blocked".into(),
        })
        .unwrap()
        .item;
    assert_eq!(released.state, TaskState::Blocked);
    assert_eq!(
        worker
            .read_state_reason(exact(&released.id, released.revision))
            .unwrap()
            .as_deref(),
        Some("Await provider logs.")
    );
    assert_eq!(
        worker.list_task_attempts(&released.id).unwrap()[0].outcome,
        Some(AttemptOutcome::Released)
    );

    let paused = planner
        .set_goal_state(SetGoalState {
            goal_id: goal.id.clone(),
            expected_revision: goal.revision,
            state: OpenGoalState::Paused,
            reason: "Stop dispatching new work.".into(),
            request_id: "pause".into(),
        })
        .unwrap()
        .item;
    assert!(
        worker
            .claim_next_task(claim_args("paused-poll", 60))
            .unwrap()
            .is_none()
    );
    let completion = worker
        .complete_task(complete_args(&acquired, "paused-completion"))
        .unwrap();
    assert_eq!(completion.task.id, active.id);
    assert_eq!(completion.task.state, TaskState::Done);
    assert!(completion.goal_paused);
    assert_eq!(current(&planner, &goal.id), Record::Goal(paused));
    let foreign = planner
        .ensure_goal(goal_args("different-goal"))
        .unwrap()
        .item;
    let foreign_task = planner
        .ensure_task(task_args(&foreign, "unrelated"))
        .unwrap()
        .item;
    for task in [&later, &foreign_task] {
        planner
            .set_task_state(SetTaskState {
                task_id: task.id.clone(),
                expected_revision: task.revision,
                state: OpenTaskState::Blocked,
                reason: "Missing required trace".into(),
                revoke_claim: false,
                request_id: format!("block-{}", task.id),
            })
            .unwrap();
    }
    let filter = ListItems {
        kind: Some(RecordKind::Task),
        state: Some(ItemState::Blocked),
        goal_id: Some(goal.id),
        limit: 1,
        ..ListItems::default()
    };
    let first = planner.list_items(filter.clone()).unwrap();
    assert!(first.has_more);
    assert_eq!(first.items.len(), 1);
    let rest = planner
        .list_items(ListItems {
            cursor: Some(first.next_cursor.unwrap()),
            ..filter
        })
        .unwrap();
    assert!(!rest.has_more);
    assert_eq!(rest.items.len(), 1);
    let mut actual = [first.items[0].id.clone(), rest.items[0].id.clone()];
    let mut expected = [retry.id, later.id];
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
}

#[test]
fn test_vlt_016_deferred_trigger_pages_use_inclusive_supplied_host_time() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let planner = vault.session(PLANNER, Mode::Work);
    let reader = vault.session(OTHER, Mode::Read);
    let mut due = Vec::new();
    for (key, review_after, disposition) in [
        (
            "earlier",
            "2025-01-01T00:00:29.999Z",
            TriageDisposition::Deferred,
        ),
        (
            "equal",
            "2025-01-01T00:00:30+00:00",
            TriageDisposition::Deferred,
        ),
        (
            "later",
            "2025-01-01T00:00:30.000000001Z",
            TriageDisposition::Deferred,
        ),
        (
            "dismissed",
            "2025-01-01T00:00:10Z",
            TriageDisposition::Dismissed,
        ),
    ] {
        let mut args = capture_fields(key);
        args["episode_key"] = json!(key);
        args["request_id"] = json!(key);
        let ingest = planner.ingest_trigger(decode(args)).unwrap();
        let triaged = planner
            .record_triage(RecordTriage {
                trigger_id: ingest.trigger.id,
                expected_revision: ingest.trigger.revision,
                disposition,
                reviewed_observation_ids: vec![ingest.observation.id],
                rationale: "Revisit after the next trace upload.".into(),
                goal_ids: None,
                review_after: Some(review_after.into()),
                request_id: format!("triage-{key}"),
            })
            .unwrap()
            .item;
        if key == "earlier" || key == "equal" {
            due.push(triaged.id);
        }
    }
    let before = feed(&reader);
    let query = ListDeferredTriggers {
        due_at: at(30),
        cursor: None,
        limit: 1,
    };
    assert_field(
        reader.list_deferred_triggers(ListDeferredTriggers {
            limit: 201,
            ..query.clone()
        }),
        "limit",
    );
    let first = reader.list_deferred_triggers(query.clone()).unwrap();
    assert!(first.has_more);
    assert_eq!(first.items.len(), 1);
    let second = reader
        .list_deferred_triggers(ListDeferredTriggers {
            cursor: Some(first.next_cursor.unwrap()),
            ..query
        })
        .unwrap();
    assert!(!second.has_more);
    assert_eq!(second.items.len(), 1);
    let mut actual = Vec::new();
    for item in first.items.into_iter().chain(second.items) {
        assert_eq!(item.kind, RecordKind::Trigger);
        assert_eq!(item.state, ItemState::Deferred);
        actual.push(item.id);
    }
    actual.sort();
    due.sort();
    assert_eq!(actual, due);
    assert_eq!(feed(&reader), before);
}
