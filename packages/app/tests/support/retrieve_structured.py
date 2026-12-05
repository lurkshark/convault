"""Report the observations behind the Assessment pinned by a support task."""
import context


def references(record, relation):
    return [link for link in record["links"] if link["relation"] == relation]


def read_reference(link):
    return context.read_item(link["target_id"], revision=link["target_revision"])


task = context.read_item(args["task_id"])
goal = read_reference(references(task, "part_of")[0])
assessment = read_reference(references(goal, "informed_by")[0])
evidence = {}
for link in references(assessment, "based_on"):
    record = read_reference(link)
    evidence[record["id"]] = {"revision": record["revision"], "body": record["body"]}
evidence
