//! Literate Haskell: GHC's `unlit` as cpphs implements it (bird tracks and
//! \begin{code} blocks), keeping line numbers.

pub fn unlit(_file: &str, src: &str) -> String {
    let mut out = Vec::new();
    let mut in_code = false;
    for l in src.split('\n') {
        let t = l.trim_end();
        if t.starts_with("\\begin{code}") {
            in_code = true;
            out.push(String::new());
            continue;
        }
        if t.starts_with("\\end{code}") {
            in_code = false;
            out.push(String::new());
            continue;
        }
        if in_code {
            out.push(l.to_string());
        } else if let Some(rest) = l.strip_prefix('>') {
            out.push(format!(" {}", rest));
        } else {
            out.push(String::new());
        }
    }
    out.join("\n")
}
