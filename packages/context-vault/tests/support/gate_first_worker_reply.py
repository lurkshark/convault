"""Hold the first Monty response frame until the integration test releases it."""

import sys
import time
from pathlib import Path


def main():
    worker = Path(sys.argv[1])
    incoming = sys.stdin.buffer
    outgoing = sys.stdout.buffer
    header = incoming.read(4)
    if not header:
        return
    size = int.from_bytes(header, "little")
    frame = incoming.read(size)
    if len(header) != 4 or len(frame) != size:
        raise EOFError("incomplete first worker response")

    buffered = worker.with_suffix(".buffered")
    buffered.write_bytes(frame)
    buffered.replace(worker.with_suffix(".output"))
    release = worker.with_suffix(".release")
    while not release.exists():
        if not worker.parent.exists():
            return
        time.sleep(0.005)

    outgoing.write(header + frame)
    outgoing.flush()
    worker.with_suffix(".forwarded").touch()
    while chunk := incoming.read1(8192):
        outgoing.write(chunk)
        outgoing.flush()


if __name__ == "__main__":
    main()
