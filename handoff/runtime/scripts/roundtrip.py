import ctx

record = ctx.fixture_add_observation(args["body"])
same = ctx.fixture_read_record(record["id"])

assert same["kind"] == "observation"
assert same["body"] == args["body"]
assert same["revision"] == 1
assert same["created_at"] == "2000-01-01T00:00:00Z"
assert same["provenance"]["source"]["revision"] == 1
assert same["provenance"]["source"]["id"] == "src_fixture"
assert same["tags"] == ["smoke"]

"roundtrip-ok"
