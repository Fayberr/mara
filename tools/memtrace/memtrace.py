#!/usr/bin/env python3
"""Where the heap of a running window app comes from.

Usage:
  tools/memtrace/memtrace.py path/to/binary [args...]
  tools/memtrace/memtrace.py --top 30 --group 3 path/to/binary

Runs the program under `xvfb-run` with an LD_PRELOAD shim that records each live allocation with
its stack, and prints the live heap grouped by the innermost frames of interest (allocator and
collection internals are skipped), plus total allocation count and peak. Build the program with
symbols (`strip = false`) or the frames show as addresses.
"""

import argparse
import collections
import os
import re
import signal
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SKIP = re.compile(
    r"^(<?alloc::|<?core::|<?std::|<?hashbrown::|<?smallvec::|__libc|malloc$|calloc$|realloc$|memalign$|"
    r"posix_memalign$|aligned_alloc$|record$|_?__rust|__rdl|__rg|\?\?)|raw_vec|RawVec|"
    r"finish_grow|to_vec|::Allocator>|GlobalAlloc"
)


def build_shim(out):
    subprocess.run(
        ["cc", "-O2", "-shared", "-fPIC", "-o", out, os.path.join(HERE, "shim.c"), "-ldl",
         "-lpthread"],
        check=True,
    )


def symbolize(maps, addresses):
    """Maps absolute addresses to function names using nm on each mapped file."""
    ranges = []
    for start, end, offset, path in maps:
        ranges.append((start, end, offset, path))
    by_file = collections.defaultdict(list)
    for a in addresses:
        for start, end, offset, path in ranges:
            if start <= a < end:
                by_file[path].append((a, a - start + offset))
                break
    names = {}
    for path, items in by_file.items():
        if not path.startswith("/"):
            continue
        offsets = [hex(o - 1) for _, o in items]  # return address: step back into the call
        proc = subprocess.run(["addr2line", "-f", "-C", "-e", path, *offsets],
                              capture_output=True, text=True)
        lines = proc.stdout.splitlines()
        lib = os.path.basename(path)
        for i, (a, _) in enumerate(items):
            fn = lines[2 * i] if 2 * i < len(lines) else "??"
            if fn == "??":
                dyn = subprocess.run(["nm", "-D", "-C", "--defined-only", "-n", path],
                                     capture_output=True, text=True).stdout.splitlines()
                off = items[i][1] - 1
                best = None
                for row in dyn:
                    parts = row.split(" ", 2)
                    if len(parts) == 3 and parts[0] and int(parts[0], 16) <= off:
                        best = parts[2]
                fn = f"{lib}:{best}" if best else f"{lib}:??"
            names[a] = fn
    return names


def run(args):
    work = tempfile.mkdtemp(prefix="memtrace-")
    shim = os.path.join(work, "shim.so")
    out = os.path.join(work, "dump.txt")
    build_shim(shim)
    inner = ["xvfb-run", "-a", "-s", "-screen 0 1280x960x24", sys.executable, "-I",
             os.path.abspath(__file__), "--inside", shim, out, "--", *args.command]
    subprocess.run(inner, check=True)
    totals = None
    allocs = []
    maps = []
    with open(out, encoding="utf-8") as f:
        for line in f:
            kind, _, rest = line.rstrip("\n").partition(" ")
            if kind == "totals":
                totals = [int(x) for x in rest.split()]
            elif kind == "alloc":
                parts = rest.split()
                allocs.append((int(parts[0]), [int(x, 16) for x in parts[1:]]))
            elif kind == "map":
                fields = rest.split()
                if len(fields) > 5 and "x" in fields[1]:
                    start, end = (int(x, 16) for x in fields[0].split("-"))
                    maps.append((start, end, int(fields[2], 16), fields[5]))
    names = symbolize(maps, sorted({a for _, stack in allocs for a in stack}))
    for name in os.listdir(work):
        os.remove(os.path.join(work, name))
    os.rmdir(work)

    groups = collections.Counter()
    counts = collections.Counter()
    for size, stack in allocs:
        frames = [names.get(a, "??") for a in stack]
        frames = [f for f in frames if not SKIP.search(f) and not f.startswith("shim.so")]
        key = " <- ".join(shorten(f) for f in frames[: args.group]) or "(runtime)"
        groups[key] += size
        counts[key] += 1
    count, total_bytes, live, peak = totals
    print(f"allocations since start {count}, {total_bytes / 1e6:.1f} MB; live {live / 1024:.0f} KiB"
          f" in {len(allocs)} blocks, peak {peak / 1024:.0f} KiB")
    for key, size in groups.most_common(args.top):
        print(f"{size / 1024:8.1f} KiB {counts[key]:6d}x  {key}")


def shorten(name):
    name = re.sub(r"::h[0-9a-f]{16}$", "", name)
    return name if len(name) <= 110 else name[:107] + "..."


def inside(shim, out, command):
    sys.dont_write_bytecode = True  # keep __pycache__ out of tools/
    sys.path.insert(0, os.path.dirname(HERE))
    from importlib.machinery import SourceFileLoader

    mem = SourceFileLoader("mem_tool", os.path.join(os.path.dirname(HERE), "mem")).load_module()
    env = dict(os.environ, LD_PRELOAD=shim, MEMTRACE_OUT=out)
    proc = subprocess.Popen(command, env=env, stdout=subprocess.DEVNULL)
    try:
        mem.wait_for_window(proc)
        time.sleep(1.0)
        proc.send_signal(signal.SIGUSR2)
        for _ in range(200):
            time.sleep(0.05)
            if os.path.exists(out) and os.path.getsize(out) > 0:
                break
        time.sleep(0.3)
    finally:
        proc.terminate()
        proc.wait(timeout=10)


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--inside":
        split = sys.argv.index("--")
        inside(sys.argv[2], sys.argv[3], sys.argv[split + 1:])
        return
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--top", type=int, default=30)
    parser.add_argument("--group", type=int, default=3, help="frames per group")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if not args.command:
        parser.error("name a program to run")
    run(args)


if __name__ == "__main__":
    main()
