#!/usr/bin/env python3
"""Live differential parity test comparing hslint against upstream HLint 3.11.

Clones a pinned corpus of real-world Haskell codebases (plus a synthetic custom
YAML rule suite), runs both upstream HLint and hslint in `--json` mode, and
asserts identical exit codes and byte-identical JSON output on every target.
Also verifies `--compile-hints` / `--compiled-hints` produces identical output.
"""

from __future__ import annotations

import argparse
import difflib
import json
import os
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class RepoSpec:
    name: str
    url: str
    ref: str
    paths: tuple[str, ...] = (".",)


# Diverse real-world Haskell codebases spanning TH, CPP, FFI, MagicHash,
# UnboxedTuples, deriving strategies, custom .hlint.yaml configs, and large
# multi-package trees.
DEFAULT_REPOS: tuple[RepoSpec, ...] = (
    RepoSpec("hlint", "https://github.com/ndmitchell/hlint.git", "v3.10", ("src",)),
    RepoSpec("aeson", "https://github.com/haskell/aeson.git", "v2.2.3.0", ("src", "tests")),
    RepoSpec("text", "https://github.com/haskell/text.git", "2.1.2", ("src",)),
    RepoSpec("containers", "https://github.com/haskell/containers.git", "v0.7", ("containers/src",)),
    RepoSpec("bytestring", "https://github.com/haskell/bytestring.git", "0.12.2.0", ("Data",)),
    RepoSpec("conduit", "https://github.com/snoyberg/conduit.git", "conduit-1.3.5", ("conduit/src",)),
    RepoSpec("pandoc-types", "https://github.com/jgm/pandoc-types.git", "1.23.1", ("src",)),
    RepoSpec("cabal", "https://github.com/haskell/cabal.git", "Cabal-v3.12.1.0", ("Cabal-syntax/src", "Cabal/src")),
)


def clone_repo(spec: RepoSpec, dest: Path) -> None:
    if (dest / ".git").exists():
        return
    dest.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [
            "git",
            "clone",
            "--depth",
            "1",
            "--branch",
            spec.ref,
            "--single-branch",
            spec.url,
            str(dest),
        ],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )


def count_hs_files(cwd: Path, paths: tuple[str, ...]) -> int:
    total = 0
    for rel in paths:
        p = cwd / rel
        if p.is_file():
            total += 1
        elif p.is_dir():
            for _root, dirs, files in os.walk(p):
                dirs[:] = [d for d in dirs if not d.startswith(".") and not d.startswith("_") and d not in ("dist", "dist-newstyle")]
                total += sum(1 for f in files if f.endswith((".hs", ".lhs")) and not f.startswith("."))
    return total


def run_linter(cmd: list[str], cwd: Path) -> tuple[int, str, str, float]:
    t0 = time.perf_counter()
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, check=False)
    elapsed = time.perf_counter() - t0
    return proc.returncode, proc.stdout, proc.stderr, elapsed


def first_diff(expected: str, actual: str, label: str) -> str:
    try:
        exp_items = json.loads(expected)
        act_items = json.loads(actual)
        if isinstance(exp_items, list) and isinstance(act_items, list):
            for idx, (e, a) in enumerate(zip(exp_items, act_items)):
                if e != a:
                    return (
                        f"{label}: first differing hint at index {idx} "
                        f"(hlint={len(exp_items)}, hslint={len(act_items)}):\n"
                        f"  hlint : {json.dumps(e)}\n"
                        f"  hslint: {json.dumps(a)}"
                    )
            if len(exp_items) != len(act_items):
                return f"{label}: hint count mismatch (hlint={len(exp_items)}, hslint={len(act_items)})"
    except json.JSONDecodeError:
        pass
    lines = list(
        difflib.unified_diff(
            expected.splitlines()[:40],
            actual.splitlines()[:40],
            fromfile="hlint",
            tofile="hslint",
            lineterm="",
        )
    )
    return f"{label}: raw stdout differs:\n" + "\n".join(lines[:30])


def compare_target(
    name: str,
    cwd: Path,
    targets: tuple[str, ...],
    extra_args: list[str],
    hlint_bin: str,
    hslint_bin: str,
) -> tuple[bool, str]:
    n_files = count_hs_files(cwd, targets)
    h_rc, h_out, h_err, h_s = run_linter([hlint_bin, "--json", *extra_args, *targets], cwd)
    r_rc, r_out, r_err, r_s = run_linter([hslint_bin, "--json", *extra_args, *targets], cwd)

    if h_rc != r_rc:
        return False, f"{name}: exit code mismatch (hlint={h_rc}, hslint={r_rc})\nhlint stderr: {h_err[:300]}\nhslint stderr: {r_err[:300]}"
    if h_out != r_out:
        return False, first_diff(h_out, r_out, name)

    # Also verify --compile-hints / --compiled-hints produces byte-identical output.
    with tempfile.NamedTemporaryFile(suffix=".hints") as tmp:
        c_rc, _c_out, c_err, _ = run_linter([hslint_bin, f"--compile-hints={tmp.name}", *extra_args], cwd)
        if c_rc != 0:
            return False, f"{name}: --compile-hints failed (rc={c_rc}): {c_err}"
        b_rc, b_out, b_err, _ = run_linter([hslint_bin, f"--compiled-hints={tmp.name}", "--json", *targets], cwd)
        if b_rc != r_rc or b_out != r_out:
            return False, f"{name}: --compiled-hints mismatch (rc {b_rc} vs {r_rc}): {b_err}"

    n_hints = len(json.loads(r_out)) if r_out.strip() else 0
    speedup = h_s / r_s if r_s > 0 else float("inf")
    summary = f"PASS  {name:16s}  files={n_files:5d}  hints={n_hints:5d}  hlint={h_s:6.2f}s  hslint={r_s:5.2f}s  ({speedup:5.1f}x)"
    return True, summary


def run_synthetic_custom_rules(hlint_bin: str, hslint_bin: str) -> tuple[bool, str]:
    """Verify both tools fail identically on custom YAML rules, restrictions, and allowlists."""
    with tempfile.TemporaryDirectory(prefix="hslint-parity-synth-") as tmp:
        root = Path(tmp)
        yaml = root / "rules.yaml"
        yaml.write_text(
            "\n".join(
                [
                    "- arguments: [-XOverloadedStrings]",
                    '- warn: {lhs: myFoo x, rhs: myBar x, name: "Use myBar"}',
                    '- error: {lhs: forbiddenCall x, rhs: safeCall x, name: "Avoid forbiddenCall"}',
                    '- ignore: {name: "Eta reduce"}',
                    "- functions:",
                    '    - {name: [Data.Maybe.fromJust, Prelude.head], within: [Allowed], message: "partial function"}',
                    "- modules:",
                    '    - {name: [Data.UnsafeMod], within: [Allowed], message: "restricted module"}',
                ]
            )
            + "\n",
            encoding="utf-8",
        )
        (root / "Violations.hs").write_text(
            "module Violations where\n"
            "import Data.Maybe (fromJust)\n"
            "import Data.UnsafeMod\n"
            "a x = myFoo (id x)\n"
            "b x = forbiddenCall x\n"
            "c xs = map (+ 1) xs\n"
            "d = fromJust Nothing\n"
            "e xs = map (+ 1) (map (* 2) xs)\n",
            encoding="utf-8",
        )
        (root / "Allowed.hs").write_text(
            "module Allowed where\n"
            "import Data.Maybe (fromJust)\n"
            "import Data.UnsafeMod\n"
            "ok = fromJust Nothing\n",
            encoding="utf-8",
        )
        (root / "Rebind.hs").write_text(
            "{-# LANGUAGE RebindableSyntax #-}\n"
            "module Rebind where\n"
            "f x = do { y <- x; return y }\n"
            "g x = myFoo x\n",
            encoding="utf-8",
        )
        ok, msg = compare_target(
            "synthetic-yaml",
            root,
            ("Violations.hs", "Allowed.hs", "Rebind.hs"),
            [f"--hint={yaml}"],
            hlint_bin,
            hslint_bin,
        )
        if not ok:
            return False, msg
        # Also confirm violations actually failed (exit 1) rather than silently passing.
        rc, out, _, _ = run_linter([hslint_bin, f"--hint={yaml}", "--json", "Violations.hs"], root)
        if rc != 1 or len(json.loads(out)) < 4:
            return False, f"synthetic-yaml: expected >=4 findings and rc=1, got rc={rc}, out={out}"
        return True, msg


def main() -> int:
    parser = argparse.ArgumentParser(description="Differential parity check: hslint vs upstream HLint")
    parser.add_argument("--hlint", required=True, help="Path to upstream HLint binary")
    parser.add_argument("--hslint", required=True, help="Path to hslint binary")
    parser.add_argument("--work-dir", default="/tmp/hslint-parity-corpus", help="Directory for cloned repos")
    parser.add_argument("--repos", help="Comma-separated subset of default repos to check")
    parser.add_argument("--local-dir", action="append", default=[], help="Additional local directory to check")
    args = parser.parse_args()

    hlint_bin = str(Path(args.hlint).resolve())
    hslint_bin = str(Path(args.hslint).resolve())
    work_dir = Path(args.work_dir)

    print("Versions:")
    for label, b in [("hlint ", hlint_bin), ("hslint", hslint_bin)]:
        ver = subprocess.check_output([b, "--version"], text=True).strip()
        print(f"  {label}: {ver}")
    print()

    failures: list[str] = []

    ok, msg = run_synthetic_custom_rules(hlint_bin, hslint_bin)
    print(msg)
    if not ok:
        failures.append(msg)

    selected = set(args.repos.split(",")) if args.repos else None
    repos = [r for r in DEFAULT_REPOS if selected is None or r.name in selected]

    for spec in repos:
        repo_dir = work_dir / spec.name
        clone_repo(spec, repo_dir)
        ok, msg = compare_target(spec.name, repo_dir, spec.paths, [], hlint_bin, hslint_bin)
        print(msg)
        if not ok:
            failures.append(msg)

    for local in args.local_dir:
        p = Path(local).resolve()
        ok, msg = compare_target(p.name, p, (".",), [], hlint_bin, hslint_bin)
        print(msg)
        if not ok:
            failures.append(msg)

    print()
    if failures:
        print(f"FAILED: {len(failures)} parity mismatch(es)", file=sys.stderr)
        return 1
    print("ALL PARITY CHECKS PASSED (100% byte-identical JSON output and exit codes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
