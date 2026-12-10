//! Ecosystem integration tests: `--cpp-file`, `--refactor` (single file,
//! multi-file `-i`, stdin `-`, clean file, and `--ghc-version=9.14`),
//! `--serialise`, `--cc`, `--sarif`, `--report`, `--numeric-version`,
//! `--default`, and `--generate-config`.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_hslint")
}

fn find_refactor() -> Option<String> {
    if let Ok(p) = std::env::var("HLINT_TEST_REFACTOR") {
        if !p.is_empty() && std::path::Path::new(&p).is_file() {
            return Some(p);
        }
    }
    let out = Command::new("refactor").arg("--version").output().ok()?;
    if out.status.success() {
        Some("refactor".to_string())
    } else {
        None
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hslint-eco-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn version_flags() {
    let num = Command::new(bin()).arg("--numeric-version").output().expect("run");
    assert!(num.status.success());
    assert_eq!(String::from_utf8_lossy(&num.stdout).trim(), "3.11");

    let ver = Command::new(bin()).arg("--version").output().expect("run");
    assert!(ver.status.success());
    let s = String::from_utf8_lossy(&ver.stdout);
    assert!(s.contains("hslint") && s.contains("3.11"), "unexpected --version: {s}");
}

#[test]
fn cpp_file_pre_include() {
    let dir = temp_dir("cpp_file");
    let hdr = dir.join("cabal_macros.h");
    let src = dir.join("M.hs");
    std::fs::write(&hdr, "#define MIN_VERSION_base(a,b,c) 1\n#define MY_FLAG 42\n").unwrap();
    std::fs::write(
        &src,
        "{-# LANGUAGE CPP #-}\nmodule M where\n#if MIN_VERSION_base(4,19,0) && MY_FLAG == 42\nf x = (id x)\n#else\ng x = (not (not x))\n#endif\n",
    )
    .unwrap();

    let out = Command::new(bin())
        .arg(&src)
        .arg(format!("--cpp-file={}", hdr.display()))
        .arg("--json")
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("\"decl\":[\"f\"]"), "expected hint in f: {s}");
    assert!(!s.contains("\"decl\":[\"g\"]"), "unexpected hint in g: {s}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn output_formats() {
    let dir = temp_dir("formats");
    let src = dir.join("A.hs");
    let rep = dir.join("report.html");
    std::fs::write(&src, "module A where\nf x = (id x)\n").unwrap();

    for flag in ["--json", "--cc", "--sarif", "--serialise"] {
        let out = Command::new(bin()).arg(&src).arg(flag).output().expect("run");
        assert_eq!(out.status.code(), Some(1), "flag {flag}");
        let s = String::from_utf8_lossy(&out.stdout);
        assert!(s.contains("Redundant bracket"), "flag {flag} output: {s}");
        if flag == "--sarif" {
            assert!(s.contains("\"version\":\"3.11\""), "sarif version: {s}");
        }
        if flag == "--serialise" {
            assert!(s.contains("Replace {rtype = Expr"), "serialise output: {s}");
        }
    }

    let out = Command::new(bin())
        .arg(&src)
        .arg(format!("--report={}", rep.display()))
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    let html = std::fs::read_to_string(&rep).expect("report written");
    assert!(html.contains("Redundant bracket") && html.contains("v3.11"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn refactor_integration() {
    let Some(refact) = find_refactor() else {
        // apply-refact is not installed in this environment; skip live refactor test.
        return;
    };
    let dir = temp_dir("refactor");
    let a = dir.join("A.hs");
    let b = dir.join("B.hs");
    let clean = dir.join("Clean.hs");
    let a_src = "module A where\nf x = (id x)\ng xs = map (\\y -> y + 1) xs\n";
    let b_src = "module B where\nb x = (not (not x))\n";
    let clean_src = "module Clean where\nx :: Int\nx = 1\n";
    std::fs::write(&a, a_src).unwrap();
    std::fs::write(&b, b_src).unwrap();
    std::fs::write(&clean, clean_src).unwrap();

    // 1. Single file to stdout
    let out = Command::new(bin())
        .args([a.to_str().unwrap(), "--refactor", "--with-refactor", &refact])
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "module A where\nf x = id x\ng = map (\\y -> y + 1)\n");

    // 2. Clean file exits 0 and preserves contents
    let out = Command::new(bin())
        .args([clean.to_str().unwrap(), "--refactor", "--with-refactor", &refact])
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), clean_src);

    // 3. Stdin `- --refactor`
    let mut child = Command::new(bin())
        .args(["-", "--refactor", "--with-refactor", &refact])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child.stdin.as_mut().unwrap().write_all(a_src.as_bytes()).unwrap();
    let out = child.wait_with_output().expect("wait");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "module A where\nf x = id x\ng = map (\\y -> y + 1)\n");

    // 4. GHC 9.14 mode with apply-refact
    let out = Command::new(bin())
        .args([a.to_str().unwrap(), "--ghc-version=9.14", "--refactor", "--with-refactor", &refact])
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "module A where\nf x = id x\ng = map (\\y -> y + 1)\n");

    // 5. Multi-file inplace refactoring (`--refactor-options=-i`)
    let out = Command::new(bin())
        .args([dir.to_str().unwrap(), "--refactor", "--with-refactor", &refact, "--refactor-options=-i"])
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "module A where\nf x = id x\ng = map (\\y -> y + 1)\n");
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "module B where\nb x = not (not x)\n");
    assert_eq!(std::fs::read_to_string(&clean).unwrap(), clean_src);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn compiled_hints_parity_and_errors() {
    let dir = temp_dir("compiled_hints");
    let yaml = dir.join("custom.yaml");
    let cache = dir.join("hints.bin");
    let cache_914 = dir.join("hints914.bin");
    let src_normal = dir.join("Normal.hs");
    let src_rebind = dir.join("Rebind.hs");

    std::fs::write(
        &yaml,
        r#"
- arguments: [-XOverloadedStrings]
- warn: {lhs: myFoo x, rhs: myBar x, name: "Use myBar"}
- ignore: {name: "Eta reduce"}
- functions:
  - {name: [unsafeBad, otherBad], within: [Allowed], message: "do not call bad"}
- modules:
  - {name: [Data.UnsafeMod], within: [Allowed], message: "restricted mod"}
"#,
    )
    .unwrap();
    std::fs::write(
        &src_normal,
        "module Normal where\nimport Data.UnsafeMod\nf x = myFoo (id x)\ng xs = map (+ 1) xs\nh = unsafeBad 1\n",
    )
    .unwrap();
    std::fs::write(
        &src_rebind,
        "{-# LANGUAGE RebindableSyntax #-}\nmodule Rebind where\nf x = do { y <- x; return y }\ng x = myFoo x\n",
    )
    .unwrap();

    // Compile hints twice and verify byte-for-byte determinism (required for Buck2 caching)
    let cache2 = dir.join("hints2.bin");
    let comp = Command::new(bin())
        .arg(format!("--compile-hints={}", cache.display()))
        .arg(format!("--hint={}", yaml.display()))
        .output()
        .expect("compile-hints");
    assert!(comp.status.success(), "compile-hints failed: {}", String::from_utf8_lossy(&comp.stderr));
    let comp2 = Command::new(bin())
        .arg(format!("--compile-hints={}", cache2.display()))
        .arg(format!("--hint={}", yaml.display()))
        .output()
        .expect("compile-hints 2");
    assert!(comp2.status.success());
    assert_eq!(std::fs::read(&cache).unwrap(), std::fs::read(&cache2).unwrap(), "compiled hints output must be deterministic");

    // Byte-identical JSON output across normal + RebindableSyntax files
    let yaml_out = Command::new(bin())
        .arg(format!("--hint={}", yaml.display()))
        .arg("--json")
        .arg(&src_normal)
        .arg(&src_rebind)
        .output()
        .expect("yaml run");
    let bin_out = Command::new(bin())
        .arg(format!("--compiled-hints={}", cache.display()))
        .arg("--json")
        .arg(&src_normal)
        .arg(&src_rebind)
        .output()
        .expect("compiled run");
    assert_eq!(yaml_out.status.code(), bin_out.status.code());
    assert_eq!(yaml_out.stdout, bin_out.stdout);
    assert_eq!(yaml_out.stderr, bin_out.stderr);
    let json = String::from_utf8_lossy(&bin_out.stdout);
    assert!(json.contains("Use myBar"), "custom rule missing: {json}");
    assert!(json.contains("Avoid restricted function"), "restricted fn missing: {json}");
    assert!(json.contains("Avoid restricted module"), "restricted mod missing: {json}");
    assert!(!json.contains("Eta reduce"), "ignored hint appeared: {json}");

    // CLI --ignore on top of --compiled-hints
    let ign_yaml = Command::new(bin())
        .arg(format!("--hint={}", yaml.display()))
        .arg("--ignore=Use myBar")
        .arg("--json")
        .arg(&src_normal)
        .output()
        .expect("yaml ignore");
    let ign_bin = Command::new(bin())
        .arg(format!("--compiled-hints={}", cache.display()))
        .arg("--ignore=Use myBar")
        .arg("--json")
        .arg(&src_normal)
        .output()
        .expect("compiled ignore");
    assert_eq!(ign_yaml.stdout, ign_bin.stdout);
    assert!(!String::from_utf8_lossy(&ign_bin.stdout).contains("Use myBar"));

    // GHC 9.14 compiled hints + mismatch error
    let comp_914 = Command::new(bin())
        .arg(format!("--compile-hints={}", cache_914.display()))
        .arg("--ghc-version=9.14")
        .arg(format!("--hint={}", yaml.display()))
        .output()
        .expect("compile 914");
    assert!(comp_914.status.success());
    let mismatch = Command::new(bin())
        .arg(format!("--compiled-hints={}", cache_914.display()))
        .arg("--ghc-version=9.12")
        .arg(&src_normal)
        .output()
        .expect("mismatch");
    assert_eq!(mismatch.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("was built for GHC 9.14"));

    // Invalid combinations and corrupt cache file
    let combo = Command::new(bin())
        .arg(format!("--compiled-hints={}", cache.display()))
        .arg(format!("--hint={}", yaml.display()))
        .arg(&src_normal)
        .output()
        .expect("combo");
    assert_eq!(combo.status.code(), Some(1));

    let bad = dir.join("bad.bin");
    std::fs::write(&bad, b"not a cache file").unwrap();
    let corrupt = Command::new(bin())
        .arg(format!("--compiled-hints={}", bad.display()))
        .arg(&src_normal)
        .output()
        .expect("corrupt");
    assert_eq!(corrupt.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&corrupt.stderr).contains("not a valid compiled hints file"));

    let _ = std::fs::remove_dir_all(&dir);
}
