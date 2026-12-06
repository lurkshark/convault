#!/usr/bin/env python3
"""Run a checked write probe with the invocation's original host bindings."""

import os
import shutil
import subprocess
import sys
from pathlib import Path


PROBE = b'''
import ctx

consumer = args.get("consumer", "brief-ceiling")
filters = args.get("filters", {})
processor = args.get("processor_version", "m5")
saved = ctx.get_checkpoint(consumer, filters=filters, processor_version=processor)
page = ctx.changes(consumer, filters=filters, cursor=saved["value"]["cursor"])
guidance = ctx.read_guidance()["value"]
work = ctx.put_checkpoint(
    consumer, expected_version=saved["value"]["version"], filters=filters,
    processor_version=processor, cursor=page["value"]["checkpoint_cursor"],
    request_id="probe-checkpoint",
)
policy = ctx.revise_guidance(
    expected_revision=guidance["revision"],
    body="Synthetic guidance " + str(guidance["revision"]), request_id="probe-guidance",
)
result = {"checkpoint": saved, "work": work, "policy": policy}
if "consumer" not in args:
    result["claim"] = ctx.claim_next_task(capabilities=[], request_id="probe-claim")
result
'''


def read_varint(data, start):
    value = 0
    for shift, index in enumerate(range(start, min(start + 10, len(data)))):
        byte = data[index]
        value |= (byte & 0x7F) << (7 * shift)
        if byte < 128:
            return value, index + 1
    raise ValueError("truncated Monty field")


def encode_varint(value):
    encoded = bytearray()
    while value >= 128:
        encoded.append((value & 0x7F) | 0x80)
        value >>= 7
    encoded.append(value)
    return bytes(encoded)


def replace_code(message, fields):
    """Replace only the source field in Monty 1.7's opening request."""
    offset = 0
    while offset < len(message):
        tag, start = read_varint(message, offset)
        if tag & 7 == 0:
            _, offset = read_varint(message, start)
            continue
        if tag & 7 != 2:
            raise ValueError("unexpected Monty field encoding")
        size, payload = read_varint(message, start)
        offset = payload + size
        if offset > len(message):
            raise ValueError("truncated Monty field payload")
        if tag >> 3 == fields[0]:
            updated = (
                replace_code(message[payload:offset], fields[1:])
                if len(fields) > 1
                else PROBE
            )
            if updated is not None:
                return message[:start] + encode_varint(len(updated)) + updated + message[offset:]
    return None


def main():
    worker = Path(__file__).with_suffix(".real")
    if sys.argv[1:] == ["--version"]:
        os.execv(worker, [str(worker), "--version"])

    incoming = sys.stdin.buffer
    with subprocess.Popen([worker, *sys.argv[1:]], stdin=subprocess.PIPE) as child:
        outgoing = child.stdin
        while header := incoming.read(4):
            size = int.from_bytes(header, "little")
            frame = incoming.read(size)
            if len(header) != 4 or len(frame) != size:
                raise EOFError("incomplete Monty request")
            # ClientRequest.Configure.first.Feed.code or ClientRequest.Feed.code.
            updated = replace_code(frame, (1, 15, 1)) or replace_code(frame, (3, 1))
            if updated is not None:
                outgoing.write(len(updated).to_bytes(4, "little") + updated)
                outgoing.flush()
                while chunk := incoming.read1(shutil.COPY_BUFSIZE):
                    outgoing.write(chunk)
                    outgoing.flush()
                break
            outgoing.write(header + frame)
            outgoing.flush()
        else:
            raise EOFError("Monty program feed did not arrive")
        outgoing.close()
        return child.wait()


if __name__ == "__main__":
    sys.exit(main())
