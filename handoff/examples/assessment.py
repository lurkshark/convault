"""Proposed v0.2 guest API: an assessment grounded in an exact captured revision.

args: observation_id, observation_revision, request_id. Keep these fixed when
retrying an uncertain request; a new interpretation/update is a new operation.
This source is illustrative until connected to the production domain service.
"""
import context

evidence = context.read_item(
    args["observation_id"], revision=args["observation_revision"]
)
result = context.create_assessment(
    title="The empty-response retry path may explain the checkout timeout",
    conclusion="The captured event is consistent with a retry-path defect.",
    body="The event identifies an empty response followed by repeated retries. "
         "A code inspection and reproduction would distinguish a retry defect "
         "from an upstream response problem.",
    basis=[{"item_id": evidence["id"], "revision": evidence["revision"]}],
    scope="The checkout path and build represented by the captured event.",
    uncertainty="This is a working hypothesis; the event alone does not establish causation.",
    tags=["hypothesis"],
    request_id=args["request_id"],
)
result
