//! HLint's input/output tests (`tests/hlint/tests/*.test`, copied from
//! HLint), run against hslint-rs as HLint's `Test.InputOutput` runs them.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Default, PartialEq)]
struct Case {
    files: Vec<(String, bool, String)>,
    links: Vec<(String, String)>,
    stdin: Option<String>,
    run: Option<String>,
    output: String,
    exit: Option<i32>,
}

const INTEREST: [&str; 7] = ["----", "FILE", "RUN", "OUTPUT", "EXIT", "STDIN", "LINK"];

fn parse(text: &str) -> Vec<Case> {
    let lines: Vec<&str> = text.lines().collect();
    let mut cases = Vec::new();
    let mut cur = Case::default();
    let grab = |i: &mut usize| -> String {
        let mut out: Vec<&str> = Vec::new();
        while *i < lines.len() && !INTEREST.iter().any(|p| lines[*i].starts_with(p)) {
            out.push(lines[*i]);
            *i += 1;
        }
        while out.last() == Some(&"") {
            out.pop();
        }
        let mut s = String::new();
        for l in out {
            s.push_str(&l.replace("__VERSION__", "3.10"));
            s.push('\n');
        }
        s
    };
    let mut i = 0;
    while i < lines.len() {
        let x = lines[i];
        i += 1;
        if let Some(r) = x.strip_prefix("RUN ") {
            cur.run = Some(r.to_string());
        } else if let Some(c) = x.strip_prefix("EXIT ") {
            cur.exit = Some(c.trim().parse().unwrap());
        } else if let Some(f) = x.strip_prefix("STDIN ") {
            cur.stdin = Some(f.to_string());
        } else if let Some(l) = x.strip_prefix("LINK ") {
            let mut ws = l.splitn(2, ' ');
            cur.links.push((ws.next().unwrap().to_string(), ws.next().unwrap_or("").trim().to_string()));
        } else if let Some(f) = x.strip_prefix("FILE-BYTES ") {
            let body = grab(&mut i);
            cur.files.push((f.to_string(), true, body));
        } else if let Some(f) = x.strip_prefix("FILE ") {
            let body = grab(&mut i);
            cur.files.push((f.to_string(), false, body));
        } else if x == "OUTPUT" {
            cur.output = grab(&mut i);
        } else if x.starts_with("----") {
            if cur != Case::default() {
                cases.push(std::mem::take(&mut cur));
            }
        } else {
            panic!("Unknown test item: {}", x);
        }
    }
    if cur != Case::default() {
        cases.push(cur);
    }
    cases
}

/// FILE-BYTES: `\xNN` is the byte NN.
fn bytes(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"\\x") && i + 3 < b.len() && b[i + 2].is_ascii_hexdigit() && b[i + 3].is_ascii_hexdigit() {
            out.push(u8::from_str_radix(&s[i + 2..i + 4], 16).unwrap());
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// Split a RUN line as `splitArgs` does: words, with double quotes.
fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut has = false;
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            ' ' if !quoted => {
                if has || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => cur.push(c),
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn match_star(want: &[char], got: &[char]) -> bool {
    match (want.first(), got.first()) {
        (Some('*'), _) => (0..=got.len()).any(|k| match_star(&want[1..], &got[k..])),
        (Some('/'), Some('\\')) if got.get(1) == Some(&'\\') && want.get(1).is_some_and(|c| *c != '/') => match_star(&want[1..], &got[2..]),
        (Some(w), Some(g)) => (w == g || (*w == '/' && *g == '\\')) && match_star(&want[1..], &got[1..]),
        (None, None) => true,
        _ => false,
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        let t = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &t);
        } else {
            std::fs::copy(&p, &t).unwrap();
        }
    }
}

#[test]
fn hlint_input_output() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/hlint");
    let exe = env!("CARGO_BIN_EXE_hslint-rs");
    let mut tests: Vec<PathBuf> =
        std::fs::read_dir(root.join("tests")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "test")).collect();
    tests.sort();
    let mut failures = Vec::new();
    let mut count = 0;
    for t in &tests {
        let cases = parse(&std::fs::read_to_string(t).unwrap());
        // files persist between the cases of one test file
        let work = std::env::temp_dir().join(format!("hslint-rs-io-{}-{}", std::process::id(), t.file_stem().unwrap().to_string_lossy()));
        let _ = std::fs::remove_dir_all(&work);
        copy_dir(&root, &work);
        for (k, c) in cases.iter().enumerate() {
            count += 1;
            for (name, is_bytes, body) in &c.files {
                let p = work.join(name);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, if *is_bytes { bytes(body) } else { body.clone().into_bytes() }).unwrap();
            }
            for (name, target) in &c.links {
                let p = work.join(name);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                #[cfg(unix)]
                std::os::unix::fs::symlink(target, &p).unwrap();
            }
            let args = split_args(c.run.as_deref().unwrap_or(""));
            let stdin = match &c.stdin {
                Some(f) => Stdio::from(std::fs::File::open(work.join(f)).unwrap()),
                None => Stdio::null(),
            };
            // HOME is the working directory, so no user configuration is read
            let out = Command::new(exe).args(&args).current_dir(&work).env("HOME", &work).stdin(stdin).output().unwrap();
            for (name, _) in &c.links {
                let _ = std::fs::remove_file(work.join(name));
            }
            // HLint's harness prints an uncaught exception to stdout; ours
            // goes to stderr
            let text = if out.stdout.is_empty() && !out.status.success() {
                String::from_utf8_lossy(&out.stderr).trim_start_matches("hslint-rs: ").to_string()
            } else {
                String::from_utf8_lossy(&out.stdout).to_string()
            };
            let mut got: Vec<String> = text.lines().map(|l| l.trim_end().to_string()).collect();
            while got.last().is_some_and(|l| l.is_empty()) {
                got.pop();
            }
            let mut want: Vec<String> = c.output.lines().map(|l| l.to_string()).collect();
            // `matchStarStar`: a "**" line matches any number of lines
            if let Some(p) = want.iter().position(|l| l == "**") {
                let w2: Vec<String> = want[p + 1..].to_vec();
                let g1: Vec<String> = got.iter().take(p).cloned().collect();
                let g2: Vec<String> = got.iter().skip(p).cloned().collect();
                let tail: Vec<String> = g2[g2.len().saturating_sub(w2.len())..].to_vec();
                want = want[..p].iter().cloned().chain(w2).collect();
                got = g1.into_iter().chain(tail).collect();
            }
            let code = out.status.code().unwrap_or(-1);
            let name = format!("{} #{}: RUN {}", t.file_name().unwrap().to_string_lossy(), k + 1, c.run.as_deref().unwrap_or(""));
            if c.exit.is_some_and(|e| e != code) {
                failures.push(format!("{}\n  wrong exit code: got {} want {:?}", name, code, c.exit));
                continue;
            }
            let ok = got.len() == want.len()
                && want.iter().zip(&got).all(|(w, g)| match_star(&w.chars().collect::<Vec<_>>(), &g.chars().collect::<Vec<_>>()));
            if !ok {
                let line = want.iter().zip(&got).position(|(w, g)| !match_star(&w.chars().collect::<Vec<_>>(), &g.chars().collect::<Vec<_>>()));
                failures.push(format!("{}\n  differs at line {:?}\n  got:\n{}", name, line, got.join("\n")));
            }
        }
        let _ = std::fs::remove_dir_all(&work);
    }
    assert!(failures.is_empty(), "{} of {} cases failed:\n{}", failures.len(), count, failures.join("\n"));
}
