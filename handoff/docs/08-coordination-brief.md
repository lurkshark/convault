# Coordination brief

Run the reserved `coordinator.brief` saved script with the normal CLI and
read grant. The runner chooses the scope and cadence and supplies its actual
worker profiles. `due_before` is an RFC 3339 UTC cutoff supplied by the
runner.

```sh
cv run --vault "$vault" --actor coordinator --allow read \
  coordinator.brief --args brief.json
```

See [example arguments](../examples/coordination_brief.json). Substitute the
local Source ID and current worker profiles.

## Arguments and continuations

| Argument | Meaning |
| --- | --- |
| `sections` | Select any of `sources`, `goals`, `concerns`, and `due_reviews`. Omission selects all four. Selecting Goals also includes work. An empty list reads only guidance. |
| `streams` | Ordered Source streams, each with `source_id`, `stream`, and `parameters`. An optional `purpose` must be `routine`. |
| `profiles` | Ordered workers or worker profiles with unique `name` values and `capabilities` lists. Empty lists are allowed. |
| `due_before` | Required when due reviews are selected. Use the same cutoff when resuming a due-review page. |
| `source_limit`, `goal_limit`, `concern_limit`, `due_limit` | Each accepts 1 or 2 and defaults to 2. |
| `profile_limit` | Accepts 1 to 3 and defaults to 3 per Goal. |
| `source_offset`, `profile_offset` | Resume at the corresponding `next_offset` or `next_profile_offset`, retaining the supplied list and its order. Offsets default to zero. |
| `goal_cursor`, `concern_cursor`, `due_cursor` | Resume the corresponding page at its `next_cursor`. Omit the cursor or pass null to start a sweep. |

Use the same Goal cursor to examine another slice of profiles for a Goal
page. Use `work.next_goal_cursor` and reset the profile offset when moving to
the next Goal page. Rotate through ordinary list cursors over a stable set,
and keep them distinct from change-feed checkpoints.

## Response

A successful brief includes the complete `guidance` document with its
revision and check time. Response sections carry check times and continuations
where applicable. `omitted_sections` identifies scope left out by the request.
The section's `unexamined` and `detail_omitted` flags, its per-item errors,
and each context pack's `omissions` identify work left to inspect.

- **Sources** preserve normalized stream scope and the existing checkpoint
  fields. `current_source_ref` and `source_state` describe the current
  definition. `latest_scan` can report partial or unavailable coverage
  while `latest_complete` preserves earlier known complete coverage. A
  summary's `definition_compatible` flag requires the current active
  exact Source revision. A null summary means no matching stored scan.
  Each stream uses one `get_source_progress(include_scans=True)` read. The
  section check time is null if the page has no successful stream reads.
- **Goals** contain exact listed and checked refs, the Goal context snapshot
  watermark and check time, and all-Task state and claim totals. A failed
  context read returns null totals and an error alongside the listed ref.
  Neutral signals describe an empty unfinished set or one entirely blocked.
  See `get_context(goal_id)` for the full bounded Goal pack. For omitted
  Tasks, page `list_items` with `kind: "task"` and the same `goal_id`, then
  call `get_context(task_id)` for a Task's attempt history and blocking
  evidence. A blocked Task carries the current interval's transition or
  attempt close note when available. A labeled body excerpt leaves the
  explanation for the agent to assess. The excerpt's Task ref identifies
  its source revision.
- **Work** reports each profile's advisory `peek_next_task(summary=True)`
  candidate and exact Goal ref at its own check time. Overlapping workers can
  see the same Task. The bounded Goal Task sample supplies waiting Task refs
  and per-profile missing capability candidates. Inspect the Goal's Task
  details for time delays, unmet dependencies, holds, claims and blocker
  text. Dispatch and capacity remain runner decisions.
- **Concerns** use `get_context(concern_id, summary=True)` for exact
  current refs, check times and compact linked Goal refs and states. Link
  selection uses a separate byte budget for metadata and reports omitted
  links explicitly. Use the full Concern context, authored links and review
  history for deeper inspection. **Due reviews** uses the bounded `list_reviews`
  page and its existing cutoff and supersession rules. Its review facts
  retain the exact historical Concern refs on which the decisions were made.

The brief composes independent reads. Its check times and exact refs can
reflect different commits. Revalidate live state before changing records,
claiming work or taking consequential external action. The `read` maximum
excludes work and policy authority, even when `--allow` includes them.

Execution that exceeds the shared capacity reports `BUDGET_EXCEEDED`.
Select fewer sections or lower the limits and repeat the same page. A
mandatory guidance read error appears under `value.error` with
`value.ok=false`. Individual read errors appear in their selected sections.
