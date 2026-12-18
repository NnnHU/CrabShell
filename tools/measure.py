#!/usr/bin/env python3
"""Launch CrabShell, then report where its resident memory is and when it painted.

Usage: measure.py BINARY [RENDERER]

Prints the first-frame line from the app, the resident set after settling, and
the largest memory mappings.
"""

import os
import subprocess
import sys
import time


def mappings(pid):
    """Mapping name -> {Rss, Pss} in kilobytes, aggregated over the mapping's areas."""
    sizes, name = {}, None
    with open(f"/proc/{pid}/smaps") as file:
        for line in file:
            fields = line.split()
            # An area header starts with an address range followed by permissions such as `rw-p`.
            if len(fields) >= 4 and "-" in fields[0] and fields[1].endswith(("p", "s")):
                name = os.path.basename(fields[5]) if len(fields) > 5 else "[anonymous]"
            elif line.startswith(("Rss:", "Pss:")):
                total = sizes.setdefault(name, {"Rss:": 0, "Pss:": 0})
                total[line.split(":")[0] + ":"] += int(fields[1])
    return sizes


def rss_mb(pid):
    with open(f"/proc/{pid}/status") as file:
        for line in file:
            if line.startswith("VmRSS:"):
                return int(line.split()[1]) / 1024
    return 0.0


def main():
    binary, renderer = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else "wgpu"
    env = dict(os.environ, CRABSHELL_METRICS="1", CRABSHELL_RENDERER=renderer)
    if len(sys.argv) > 3:
        env["CRABSHELL_BACKEND"] = sys.argv[3]
    started = time.monotonic()
    log = open("/tmp/crabshell-proto/measure.log", "w")
    process = subprocess.Popen([binary], env=env, stdout=log, stderr=subprocess.STDOUT)
    try:
        time.sleep(3)
        sizes = mappings(process.pid)
        print(f"renderer={renderer} rss after 3 s: {rss_mb(process.pid):.1f} MB")
        for name, total in sorted(sizes.items(), key=lambda item: -item[1]["Rss:"])[:16]:
            print(f"  rss {total['Rss:'] / 1024:7.1f} MB  pss {total['Pss:'] / 1024:7.1f} MB  {name}")
    finally:
        process.terminate()
        process.wait()
        log.close()
    with open("/tmp/crabshell-proto/measure.log") as file:
        print("app says:", file.read().strip())


if __name__ == "__main__":
    main()
