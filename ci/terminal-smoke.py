"""Drive the launch screen and benchmark tab through a Unix pseudo-terminal."""

import errno
import fcntl
import os
import pty
import select
import struct
import subprocess
import sys
import termios
import time


def expect(master, marker, output, timeout=45):
    deadline = time.monotonic() + timeout
    while marker not in output:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([master], [], [], remaining)[0]:
            raise TimeoutError(f"Terminal did not display {marker!r}")
        try:
            chunk = os.read(master, 65536)
        except OSError as error:
            if error.errno != errno.EIO:
                raise
            chunk = b""
        if not chunk:
            raise RuntimeError(f"Terminal exited before displaying {marker!r}")
        output.extend(chunk)


def main(command, through_launch=False):
    master, slave = pty.openpty()
    output = bytearray()
    try:
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 120, 0, 0))
        with subprocess.Popen(command, stdin=slave, stdout=slave, stderr=slave) as process:
            os.close(slave)
            slave = None
            try:
                if through_launch:
                    expect(master, b"Let there be light", output)
                    output.clear()
                    os.write(master, b"\r")
                expect(master, b"Overview", output)
                if through_launch:
                    # Only a loaded simulation snapshot supplies this Overview detail.
                    expect(master, b" particles", output)
                os.write(master, b"4")
                expect(master, b"not run yet", output)
                os.write(master, b"r")
                expect(master, b"finished", output)
                os.write(master, b"q")
                if process.wait(timeout=15):
                    raise RuntimeError(f"Terminal exited with {process.returncode}")
            except BaseException:
                print(repr(output[-3000:]), file=sys.stderr)
                process.kill()
                raise
    finally:
        os.close(master)
        if slave is not None:
            os.close(slave)
    start = "entered through launch, loaded the sample, " if through_launch else ""
    print(f"Terminal smoke passed: {start}opened Benchmarks, ran mock workload, and quit")


if __name__ == "__main__":
    command = sys.argv[1:]
    through_launch = command[:1] == ["--launch"]
    if through_launch:
        command = command[1:]
    if not command:
        sys.exit("usage: python3 ci/terminal-smoke.py [--launch] COMMAND [ARG ...]")
    main(command, through_launch)
