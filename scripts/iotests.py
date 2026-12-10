#!/usr/bin/env python3
"""Run HLint's tests/*.test input/output cases with the reference HLint and
hslint, and compare their stdout and exit codes.

Usage: iotests.py HLINT_SOURCE_DIR [TEST_NAME...]

The environment variable REF overrides the reference HLint binary, and
NEWARGS gives extra arguments for hslint only, such as --ghc-version=9.14.
"""
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

REF = os.environ.get("REF", "/nix/store/2fr9ma87vhdvynsv9l162dbc4qv3dryl-hlint-3.10/bin/.hlint-wrapped")
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NEW = os.path.join(ROOT, "target", "release", "hslint")
NEWARGS = shlex.split(os.environ.get("NEWARGS", ""))

INTEREST = ("----", "FILE", "RUN", "OUTPUT", "EXIT", "STDIN", "LINK")


def parse(text):
    cases = []
    cur = None

    def blank():
        return {"files": [], "links": [], "stdin": None, "run": None, "output": "", "exit": None}

    cur = blank()
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    i = 0

    def grab(i):
        out = []
        while i < len(lines) and not lines[i].startswith(INTEREST):
            out.append(lines[i])
            i += 1
        while out and out[-1] == "":
            out.pop()
        return out, i

    while i < len(lines):
        x = lines[i]
        i += 1
        if x.startswith("RUN "):
            cur["run"] = x[4:]
        elif x.startswith("EXIT "):
            cur["exit"] = int(x[5:])
        elif x.startswith("STDIN "):
            cur["stdin"] = x[6:]
        elif x.startswith("LINK "):
            name, target = x[5:].split(None, 1)
            cur["links"].append((name, target))
        elif x.startswith("FILE-BYTES "):
            body, i = grab(i)
            cur["files"].append((x[11:], "bytes", "\n".join(body) + "\n"))
        elif x.startswith("FILE "):
            body, i = grab(i)
            cur["files"].append((x[5:], "text", "\n".join(body) + "\n"))
        elif x == "OUTPUT":
            body, i = grab(i)
            cur["output"] = "\n".join(body) + "\n"
        elif x.startswith("----"):
            if cur != blank():
                cases.append(cur)
            cur = blank()
        else:
            raise SystemExit("Unknown test item: " + x)
    if cur != blank():
        cases.append(cur)
    return cases


def to_bytes(s):
    out = bytearray()
    i = 0
    while i < len(s):
        m = re.match(r"\\x([0-9a-fA-F]{2})", s[i:])
        if m:
            out.append(int(m.group(1), 16))
            i += 4
        else:
            out.extend(s[i].encode("utf-8"))
            i += 1
    return bytes(out)


def run(exe, args, cwd, stdin):
    inp = open(os.path.join(cwd, stdin), "rb") if stdin else subprocess.DEVNULL
    p = subprocess.run([exe] + args, cwd=cwd, stdin=inp, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    out = p.stdout.decode("utf-8", "replace")
    lines = [l.rstrip() for l in out.split("\n")]
    while lines and lines[-1] == "":
        lines.pop()
    return lines, p.returncode


def main():
    src = sys.argv[1]
    only = sys.argv[2:]
    tests = sorted(f for f in os.listdir(os.path.join(src, "tests")) if f.endswith(".test"))
    same = differ = 0
    for t in tests:
        if only and t[:-5] not in only:
            continue
        cases = parse(open(os.path.join(src, "tests", t), encoding="utf-8").read())
        for k, c in enumerate(cases, 1):
            work = tempfile.mkdtemp()
            for d in ("data", "tests"):
                shutil.copytree(os.path.join(src, d), os.path.join(work, d), symlinks=True)
            for name, kind, body in c["files"]:
                path = os.path.join(work, name)
                os.makedirs(os.path.dirname(path) or work, exist_ok=True)
                with open(path, "wb") as f:
                    f.write(to_bytes(body) if kind == "bytes" else body.encode("utf-8"))
            for name, target in c["links"]:
                path = os.path.join(work, name)
                os.makedirs(os.path.dirname(path) or work, exist_ok=True)
                os.symlink(target, path)
            args = shlex.split(c["run"] or "")
            r = run(REF, args, work, c["stdin"])
            n = run(NEW, args + NEWARGS, work, c["stdin"])
            shutil.rmtree(work)
            if r == n:
                same += 1
            else:
                differ += 1
                print(f"=== {t} #{k}: RUN {c['run']}")
                print(f"  exit ref={r[1]} new={n[1]}")
                for a, b in zip(r[0] + ["<EOF>"] * 99, n[0] + ["<EOF>"] * 99):
                    if a != b:
                        print(f"  ref: {a}\n  new: {b}")
                        break
    print(f"same {same} differ {differ}")


main()
