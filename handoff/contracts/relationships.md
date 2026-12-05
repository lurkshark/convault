# Canonical relationships

All domain items and their evidence references belong to one vault. Cross-vault material is deliberately ingested with origin metadata; foreign references cannot be passed as if locally resolvable.

| Owner / field | Target | Meaning |
| --- | --- | --- |
| Observation.source_ref | exact Source revision | Recipe used for the original capture. Further acquisitions are scan facts. |
| Concern.source_ids | current Source identities | Candidate retrieval recipes; not ownership or automatic subscriptions. |
| Assessment.basis | exact item revisions | Material actually considered; may be empty for an explicitly unsupported hypothesis. |
| Assessment.superseded_by | exact active Assessment at transition time | Replacement selected explicitly; updates predecessor only. |
| Goal.concern_refs | exact Concern revisions | Motivating standing priorities. Empty for directly requested work. |
| Goal.basis | exact item revisions | Context used to formulate the outcome. |
| Goal.result_refs | exact item revisions | Evidence considered when explicitly evaluating completion. |
| Goal.evaluated_ref | exact preceding revision of itself | Goal definition evaluated by finish_goal. |
| Task.goal_id | current Goal identity | Exactly one owner; immutable. |
| Task.dependencies | current Task identities in same Goal | Eligibility constraints; acyclic; current done state required. |
| Task.basis | exact item revisions | Selected context for the action. |
| Task.result_refs | exact item revisions | Returned result evidence. |
| Item.related_to | current item identities | Nonoperative contextual links; never creates dependency or authority. |

Validate kind restrictions where stated and existence of every exact reference. General basis/result references may point to any existing kind, but do not promote observations into instructions. For self-reference, only older revisions exist when authoring; never allow fabricated/future revisions. Host-created evaluated_ref is the narrowly defined completion case.

Source acquisition also maintains a unique Source–Observation association, distinct from the original source_ref and supported by capture/report attribution. Its first insertion emits the discovery event in chapter 03; later reports do not repeat it. This association is durable semantic data, not a disposable search projection.

list_links derives inbound and outbound edges from the canonical fields and durable acquisition associations and returns relation, source ItemRef, and either exact target ref or current target identity plus current ref. Do not maintain a second mutable relation list that can disagree with fields. An optional SQL relation index is a rebuildable projection.

Current lifecycle changes can be returned alongside a historical reference: an Assessment may now be retracted, a Concern paused, or a Source archived. Preserve the referenced historical meaning and clearly label this additional current-state information.

Titles, tags, related_to links, retrieval counts, and mere citation do not confer action authority. Vault guidance remains a separate mandatory context surface.
