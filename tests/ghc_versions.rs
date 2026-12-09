//! Lints `tests/ghc_versions/inputs` as GHC 9.12 (the default) and as GHC
//! 9.14 (`--ghc-version=9.14`), and compares the JSON output with HLint's.
//!
//! The inputs cover the syntax that GHC 9.14 adds or changes: level imports,
//! `data` in import and export lists, field multiplicities, `SPECIALISE`
//! pragmas of expressions, type arguments in patterns, string gaps and
//! multiline strings, and new extensions and flags. Some cover parse errors
//! and hints where GHC 9.12 and 9.14 differ.
//!
//! `expected-9.12.json` is the output of HLint 3.10 (the rgoomar fork, with
//! `ghc-lib-parser` 9.12.1). `expected-9.14.json` is the output of the same
//! fork with HLint's port to GHC 9.14 (ndmitchell/hlint#1713) merged in, built
//! with GHC 9.14.1 and `ghc-lib-parser` 9.14.1. Both were made with
//! `hlint inputs --json -j1` in `tests/ghc_versions`.

use std::path::PathBuf;
use std::process::Command;

fn check(args: &[&str], expected: &str) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/ghc_versions");
    let out = Command::new(env!("CARGO_BIN_EXE_hslint-rs"))
        .args(["inputs", "--json", "-j1"])
        .args(args)
        .current_dir(&dir)
        .output()
        .expect("hslint-rs runs");
    let got = String::from_utf8(out.stdout).expect("the output is UTF-8");
    let want = std::fs::read_to_string(dir.join(expected)).expect("the expected output exists");
    assert_eq!(got, want, "output differs from {expected}");
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn ghc_9_12() {
    check(&[], "expected-9.12.json");
}

#[test]
fn ghc_9_14() {
    check(&["--ghc-version=9.14"], "expected-9.14.json");
}
