//! Literate Haskell: cpphs's `unlit`, which HLint uses (bird tracks and
//! `\begin{code}` blocks), keeping line numbers.

enum Classified {
    Program(String),
    Blank,
    Comment,
    Include(String),
    Pre(String),
}

/// cpphs's `inlines`: split on DOS, Mac and Unix line endings.
fn inlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\r' => {
                out.push(&s[start..i]);
                if i + 1 < b.len() && b[i + 1] == b'\n' {
                    i += 1;
                }
                start = i + 1;
            }
            b'\n' => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(&s[start..]);
    out
}

fn classify(lines: &[&str]) -> Vec<Classified> {
    let mut out = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        i += 1;
        if l == "\\begin{code}" {
            out.push(Classified::Blank);
            while i < lines.len() {
                let x = lines[i];
                i += 1;
                if let Some(rest) = x.strip_prefix('\\') {
                    if rest.starts_with("end{code}") {
                        out.push(Classified::Blank);
                        break;
                    }
                }
                out.push(Classified::Program(x.to_string()));
            }
            continue;
        }
        if let Some(x) = l.strip_prefix('>') {
            out.push(Classified::Program(format!(" {}", x)));
            continue;
        }
        if let Some(x) = l.strip_prefix('#') {
            let words: Vec<&str> = x.split_whitespace().collect();
            match words.first() {
                Some(n) if n.chars().all(|c| c.is_ascii_digit()) => {
                    out.push(Classified::Include(format!("# {} {}", n.parse::<u64>().unwrap_or(0), words[1..].join(" "))))
                }
                _ => out.push(Classified::Pre(x.to_string())),
            }
            continue;
        }
        if l.chars().all(crate::hschar::is_space) {
            out.push(Classified::Blank);
        } else {
            out.push(Classified::Comment);
        }
    }
    out
}

/// Remove the literate comments. A program line next to a comment line is
/// an error, as in cpphs.
pub fn unlit(file: &str, src: &str) -> Result<String, String> {
    let cls = classify(&inlines(src));
    let mut prev_prog = false;
    let mut prev_comment = false;
    let mut n = 0usize;
    let mut out = String::with_capacity(src.len());
    for c in &cls {
        n += 1;
        match c {
            Classified::Comment if prev_prog && n > 1 => return Err(message(file, n - 1, "program", "comment")),
            Classified::Program(_) if prev_comment && n > 1 => return Err(message(file, n - 1, "comment", "program")),
            _ => {}
        }
        match c {
            Classified::Program(s) => out.push_str(s),
            Classified::Pre(s) => {
                out.push('#');
                out.push_str(s);
            }
            Classified::Include(s) => out.push_str(s),
            Classified::Blank | Classified::Comment => {}
        }
        out.push('\n');
        // `Pre` and `Include` lines keep the previous classification
        match c {
            Classified::Program(_) => {
                prev_prog = true;
                prev_comment = false;
            }
            Classified::Comment => {
                prev_prog = false;
                prev_comment = true;
            }
            Classified::Blank => {
                prev_prog = false;
                prev_comment = false;
            }
            Classified::Pre(_) | Classified::Include(_) => {}
        }
    }
    Ok(out)
}

fn message(file: &str, n: usize, p: &str, c: &str) -> String {
    if file.is_empty() || file == "\"\"" {
        format!("Line {}: {} line before {} line.\n", n, p, c)
    } else {
        format!("In file {} at line {}: {} line before {} line.\n", file, n, p, c)
    }
}
