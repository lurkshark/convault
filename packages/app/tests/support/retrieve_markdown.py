"""Follow the same historical links using bounded Markdown reads."""
import context


def linked_paths(text, relation):
    prefix = "- `" + relation + "` "
    return [line.split("](")[1][:-1] for line in text.splitlines() if line.startswith(prefix)]


def read_excerpt(path):
    return context.read_text(path, start_line=1, end_line=40)


task = read_excerpt("/tasks/" + args["task_id"] + ".md")
goal = read_excerpt(linked_paths(task, "part_of")[0])
assessment = read_excerpt(linked_paths(goal, "informed_by")[0])
evidence = {}
for path in linked_paths(assessment, "based_on"):
    _, _, item_id, filename = path.split("/")
    observation = read_excerpt(path)
    body = observation.split("\n## Body\n\n", 1)[1].rstrip("\n")
    evidence[item_id] = {"revision": int(filename.split(".")[0]), "body": body}
evidence
