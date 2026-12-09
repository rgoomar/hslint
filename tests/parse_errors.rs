//! Small files that GHC's parser rejects, or that only just parse, checked
//! against HLint 3.10's JSON output for them (`tests/parse_errors/expected.json`).
//! They cover the order in which GHC reports errors, its message layout and
//! the error positions.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn parse_error_cases() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/parse_errors");
    let out = Command::new(env!("CARGO_BIN_EXE_hslint-rs"))
        .args(["inputs", "--json", "-j1"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let got = String::from_utf8(out.stdout).unwrap();
    let want = std::fs::read_to_string(dir.join("expected.json")).unwrap();
    if got != want {
        let first = got.lines().zip(want.lines()).position(|(g, w)| g != w);
        let line = first.map(|k| (got.lines().nth(k).unwrap_or(""), want.lines().nth(k).unwrap_or("")));
        panic!("output differs from HLint's at line {:?}:\n  got:  {:?}\n  want: {:?}", first, line.map(|l| l.0), line.map(|l| l.1));
    }
    assert_eq!(out.status.code(), Some(1));
}
