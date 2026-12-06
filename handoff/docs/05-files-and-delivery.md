# 05 — File views, portable content, and delivery boundaries

The first release should make the vault comfortable for agents that work with files while keeping SQLite responsible for coordination. Markdown is the canonical authored body of each item, the readable view, and the content-transfer format. Ordinary host filesystem edits are not a second authority over a live queue.

## 1. Virtual file interface

Provide stable paths using item IDs:

| Path | Contents |
| --- | --- |
| `/sources/<id>.md` | Retrieval recipe, scope, and structured configuration |
| `/observations/<id>.md` | Captured material, capture metadata, and external provenance |
| `/concerns/<id>.md` | Standing intent and lifecycle |
| `/assessments/<id>.md` | Interpretation and exact basis references |
| `/goals/<id>.md` | Desired outcome, acceptance criteria, and work metadata |
| `/tasks/<id>.md` | Action, expected result, owning Goal, and coordination state |
| `/guidance.md` | The current versioned vault guidance document |
| `/index.md` and directory indexes | Bounded discovery with continuation information |

Title edits do not rename paths. Start with direct `read_text`, `list_paths`, and bounded text-search helpers. Optional Monty file/OS callbacks may expose the same read-only view later, using exactly the same validators and authority checks. A denied or unknown virtual path must never fall through to the real filesystem.

The rendered document contains generated metadata/frontmatter followed by the canonical body, displayed once. A Task's action and expected-result headings are body conventions, not mirrors of JSON prose fields. Similarly, guidance is one Markdown document, not a separate structured instruction string plus independently editable body. An optional authored summary is useful for discovery but never substitutes for the operative body.

Historical reads accept an explicit `ItemRef`; their rendering visibly names the revision. Current coordination state and historical provenance remain distinct. The current state of a prerequisite controls eligibility even when an old reference explains how the Task was planned. A historic text snapshot must not reveal a claim token or imply its past owner can still act.

Edits go through semantic host operations with expected revisions. There is no first-release `write_text` that silently rewrites arbitrary frontmatter, changes workflow state, mutates immutable captures, or modifies guidance without configuration authority. A future parser can provide familiar write syntax only if it delegates to those same operations.

Do not expose the database file, host paths, environment, backups, unrestricted SQL, or real directory traversal to Monty. The host chooses the vault before execution. Cross-vault copying is an explicit caller action; guest path syntax cannot escape into another vault.

## 2. Saved scripts stay small

A named script is an alias, description, Monty-compatible Python source, immutable revision, and optional parameter contract. An explicit maximum capability set restricts it further; a read-only script uses only read. Invoke it with parameters supplied as data in `args`, never interpolated into source. Resolve the alias to one revision at invocation start and report that revision in the execution envelope.

Each invocation uses the ordinary execution path in a fresh runtime, with the caller's vault and capabilities. A script cannot acquire permissions from its author or metadata. Read-only means host mutation calls fail, apart from separately defined retrieval telemetry. No nested saved-script invocation, scheduler, hidden persistent Python globals, or external-tool connector runtime is needed initially.

The builtin planner.inbox reads bounded changes with current Concern, guidance and review context. The builtin worker.next calls the atomic claim primitive and verifies ownership before returning context. The read-only [coordinator.brief](08-coordination-brief.md) gathers bounded Source coverage, per-profile work and current planning candidates. Queue preview uses the separately named, read-only peek_next_task operation. Reserve the builtin namespace; users may copy source to another alias. Invoking a saved Python script is explicit. Saving, exporting, or reading it never executes it.

Source documents and saved scripts serve different purposes. A Source instructs the calling agent how to use its available external tools. A saved Monty script composes operations over already available vault data. Keeping this boundary avoids storing credentials or introducing a connector execution framework.

## 3. Knowledge export

Support a readable Markdown knowledge pack for selected items, with a manifest and optional script/configuration source. It is suitable for inspection, review, sharing selected context, or deliberate content reuse. It is not an operational backup or a promise that reimport reconstructs the same workflow.

The manifest records format/profile version, origin vault, export time, read watermark, selected exact item revisions, guidance/script revisions when included, content hashes, and reference-resolution status. Preserve origin metadata visibly without presenting it as authority in another vault.

Materialize each bounded pack from one consistent database read snapshot, release the transaction, then render/write files. Set explicit limits on total items, bytes, and historical expansion. If the selection exceeds them, fail with a clear limit error or require explicitly partitioned/partial output. Never quietly combine multiple database snapshots into a pack labeled coherent.

When a selected item points to an exact historical version, include that version if selected or within the configured expansion budget. Otherwise preserve the exact origin reference and mark it unresolved/omitted in the manifest and rendered view. Never substitute the latest version. `/history/<id>/<revision>.md` is a useful representation for included historical snapshots. A partial export is useful for inspection as long as it says what is absent; it does not need a general graph-remapping importer.

An export can include terminal results and nonterminal work as readable knowledge. State labels are historical descriptions at the watermark, not transferable execution authority. Exclude secret tokens, active ownership capabilities, request receipts, internal database paths, and detailed retrieval logs. Attempt summaries may be included if they omit tokens and clearly retain their attribution. Omitted details remain omitted, not silently treated as nonexistent.

Keep the initial format an application-owned Markdown/frontmatter profile with documented fields. An Open Knowledge Format-compatible profile can be added once its exact version and conformance are validated. File-like ergonomics and a canonical body do not require adopting a third-party schema before the first working release. Avoid claiming standards compliance from resemblance alone.

## 4. Deliberate ingestion of new content

First-release ingestion is a convenience around the ordinary API for creating new content or explicitly adopting configuration. It is not an edited-export merge engine. The caller supplies the intended operation and maps useful text/metadata; the importer's filename or frontmatter does not choose authority.

Create new local IDs, revision history, timestamps, and actor attribution. Preserve relevant origin IDs, times, and authors only as attributed provenance. Never accept imported revisions, workflow states, retrieval counts, claim tokens, actor roles, request receipts, or cursors as current local facts. Import does not mutate an existing item simply because its frontmatter names that ID.

The initial mapping is intentionally narrow:

| Incoming material | Permitted deliberate use |
| --- | --- |
| Raw logs, messages, code excerpts, or an exported document | New Observation with explicit capture/origin provenance |
| Authored analysis | New Assessment, using exact existing local basis references supplied by the caller; unsupported assumptions stay visible |
| Source or Concern instructions | Explicit normal configuration creation/adoption with the required policy capability |
| Vault guidance text | Explicit expected-revision guidance update with policy capability; not a side effect of content ingestion |
| Saved Python source | Explicit script save under the caller's permitted mode; never automatic execution |
| Exported Goal/Task | Preserve as historical content/Observation, or manually plan new work through ordinary Goal/Task operations |

Foreign exact references may be kept as origin citations, but cannot masquerade as resolvable local `ItemRef`s. If the caller wants an Assessment with local supporting evidence, it first ingests or selects that evidence, then supplies the resulting local references. A generic import does not invent missing evidence, rewrite history, or automatically map an entire exported graph.

Observation deduplication still applies when validated external capture identity/version/selector matches. If an allegedly identical capture has inconsistent bytes or provenance, report the conflict; do not rewrite an immutable existing Observation. Successful reuse is explicit and does not reset its capture time. A newly retrieved external receipt can itself be a new Observation.

Imported configuration stays ordinary content until an authorized invocation explicitly adopts it. The file's claimed author or origin does not grant policy authority. Imported text and scripts have the same untrusted-input boundary as material obtained from external tools. Reading source instructions does not change the host's capability ceiling, and the tool never starts executing imported work or Python merely because the text was ingested.

Bound input sizes, nesting, document counts, and parser work. Reject path traversal, input-file symlinks escaping the selected root, duplicate conflicting entries, and unsupported protected fields. Treat Markdown links as text unless the caller explicitly requests a bounded local-file import; do not fetch URLs or follow arbitrary links automatically. A large ingestion can be explicitly partitioned into normal bounded batches with resumable request IDs. Report committed progress accurately if a later batch fails.

## 5. Export, backup, and deferred scope

| Operation | What it preserves | What it allows afterward |
| --- | --- | --- |
| Markdown knowledge export | Selected authored content, origin metadata, and visible exact-reference coverage | Inspection and deliberate creation/adoption through ordinary APIs |
| SQLite backup | Consistent database state including history, requests, attempts, and internal coordination records | Explicit quiesced restore with epoch rotation and reconciliation |
| Ordinary revision-checked edit | One authorized change to a current record | Continued local workflow subject to its existing rules |

Defer edited full-snapshot merge, two-way editor synchronization, imported executable queues, preservation of foreign operational IDs, general revision/graph remapping, and automatic procedure installation/execution. These are distinct features with significant conflict and ownership semantics. The first release remains useful without them: an agent can inspect text, capture evidence, maintain intent, retrieve reusable analysis, and coordinate local workers.

## 6. Delivery acceptance checklist

The following are implementation acceptance criteria, not tests claimed to have passed in this handoff:

| Area | Required observable behavior |
| --- | --- |
| Single authority | Editing canonical body through the API changes one revision; no conflicting duplicate operative prose exists |
| Concurrency | Competing processes cannot obtain two current claims for one Task |
| Retry recovery | A lost successful completion response replays after expiry; an old claim receipt cannot restart work |
| Partial execution | A later Python failure preserves earlier receipts and accurately identifies committed/uncertain calls |
| History | Claimed context and Goal evaluation reconstruct exact prior item/guidance revisions |
| Worker result | Expired workers can retain late evidence but cannot change current outcome |
| Guidance | Work/read modes cannot update guidance; standard worker context includes current guidance |
| Change consumption | Filtered empty pages advance scanned cursors; checkpoint CAS prevents skipped uncommitted effects |
| Capture intake | Repeat captures deduplicate across Sources; failed/partial scans do not claim complete coverage |
| Knowledge pack | Every exact reference is resolved to its stated revision or visibly omitted; no tokens escape |
| Ingestion | Foreign IDs/state/authority cannot overwrite local records or create an executable imported queue |
| Recovery | Restore rotates epoch and blocks all unfinished work until explicit work-authorized reconciliation |

Implement the smallest vertical slice first: Rust CLI → bounded Monty execution → validated host operation → SQLite transaction → readable item view. Then add concurrent claims/receipts, coherent context retrieval, Source/Concern bookkeeping, and narrow file delivery. Treat the runtime feasibility checks and any illustrative spikes elsewhere in this package according to their stated limits; they are not evidence that this full contract has been implemented.
