//! Files on which HLint 3.11 (with `ghc-lib-parser` 9.12.1) crashes, because of
//! two bugs in the lexer of GHC 9.12.1 that GHC 9.12.3 fixed (GHC issues #25609
//! and #25937).
//! HLint has no output to compare with, so `tests/lexer_crashes/expected.json`
//! is hslint's own output, checked by hand: each file is linted, and its
//! strings are read as GHC 9.12.3 reads them.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn ghc_9_12_1_lexer_crashes() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/lexer_crashes");
    let out = Command::new(env!("CARGO_BIN_EXE_hslint"))
        .args(["inputs", "--json", "-j1"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let got = String::from_utf8(out.stdout).unwrap();
    let want = std::fs::read_to_string(dir.join("expected.json")).unwrap();
    assert_eq!(got, want);
    assert_eq!(out.status.code(), Some(1));
}
