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


def read_terminal(master):
    try:
        return os.read(master, 65536)
    except OSError as error:
        # Linux reports EIO when the last slave descriptor closes.
        if error.errno != errno.EIO:
            raise
        return b""


def expect(master, marker, output, timeout=45):
    deadline = time.monotonic() + timeout
    while marker not in output:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([master], [], [], remaining)[0]:
            raise TimeoutError(f"Terminal did not display {marker!r}")
        chunk = read_terminal(master)
        if not chunk:
            raise RuntimeError(f"Terminal exited before displaying {marker!r}")
        output.extend(chunk)


def wait_for_exit(master, process, timeout=15):
    # The completion marker can arrive in the middle of a large redraw.
    # Drain the PTY so the dashboard can finish writing and process the quit key.
    deadline = time.monotonic() + timeout
    while process.poll() is None:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError("Terminal did not quit after the benchmark")
        if select.select([master], [], [], min(remaining, 0.1))[0] and not read_terminal(master):
            break
    return process.wait(timeout=max(0, deadline - time.monotonic()))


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
                    # HELD requires a loaded, paused snapshot at any dashboard width.
                    expect(master, b"HELD", output)
                # Overview also shows the benchmark summary. Require the workload
                # panel after switching tabs before starting the mock run.
                output.clear()
                os.write(master, b"4")
                expect(master, b"MOCK workload", output)
                expect(master, b"not run yet", output)
                output.clear()
                os.write(master, b"r")
                expect(master, b"finished", output)
                os.write(master, b"q")
                if wait_for_exit(master, process):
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
