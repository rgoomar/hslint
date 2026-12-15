//! A port of cpphs, run with the options HLint uses: conditionals and
//! includes are evaluated, macros are expanded, C block comments are
//! stripped, and `#line` directives become `{-# LINE #-}` pragmas.

use rustc_hash::FxHashMap as HashMap;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct CppOptions {
    pub defines: Vec<(String, String)>,
    pub includes: Vec<String>,
    pub pre_include: Vec<String>,
    pub ansi: bool,
}

#[derive(Clone, Debug)]
pub struct CppError {
    pub line: u32,
    pub col: u32,
    pub msg: String,
    /// cpphs crashed, which ends HLint's whole run.
    pub fatal: bool,
}

#[derive(Clone, Debug)]
struct Posn {
    file: String,
    line: u32,
}

impl Posn {
    fn show(&self) -> String {
        format!("{}  at line {} col 1", self.file, self.line)
    }
}

/// Haskell's `show` for a string.
pub fn hs_show_string(s: &str) -> String {
    let mut out = String::from("\"");
    let mut prev_numeric_escape = false;
    for c in s.chars() {
        let pne = prev_numeric_escape;
        prev_numeric_escape = false;
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || (c as u32) >= 0x7f => {
                out.push_str(&format!("\\{}", c as u32));
                prev_numeric_escape = true;
            }
            c => {
                if pne && c.is_ascii_digit() {
                    out.push_str("\\&");
                }
                out.push(c);
            }
        }
    }
    out.push('"');
    out
}

fn clean_path(s: &str) -> String {
    s.replace('\\', "/")
}

// ---------------------------------------------------------------------
// Macro definitions

#[derive(Clone, Debug, PartialEq, Eq)]
enum ArgOrText {
    Arg,
    Text,
    Str,
}

#[derive(Clone, Debug)]
enum HashDefine {
    /// A `#line` directive that is not a line number, kept as its text.
    LineDrop(String),
    Pragma,
    AntiDefined { name: String },
    SymbolReplacement { name: String, replacement: String, linebreaks: usize },
    MacroExpansion { name: String, arguments: Vec<String>, expansion: Vec<(ArgOrText, String)>, linebreaks: usize },
    /// A `#define` or `#undef` without a name, on which cpphs crashes
    /// with this message.
    Crash(&'static str),
    /// A macro whose arguments do not end, an `error` in cpphs.
    Incomplete,
}

impl HashDefine {
    fn name(&self) -> &str {
        match self {
            HashDefine::AntiDefined { name } => name,
            HashDefine::SymbolReplacement { name, .. } => name,
            HashDefine::MacroExpansion { name, .. } => name,
            _ => "",
        }
    }
    fn linebreaks(&self) -> usize {
        match self {
            HashDefine::SymbolReplacement { linebreaks, .. } => *linebreaks,
            HashDefine::MacroExpansion { linebreaks, .. } => *linebreaks,
            _ => 0,
        }
    }
}

fn expand_macro(arguments: &[String], expansion: &[(ArgOrText, String)], params: &[String], layout: bool) -> String {
    let mut out = String::new();
    for (k, s) in expansion {
        match k {
            ArgOrText::Arg => {
                if let Some(i) = arguments.iter().position(|a| a == s) {
                    if let Some(p) = params.get(i) {
                        out.push_str(p);
                    }
                }
            }
            ArgOrText::Str => {
                out.push('"');
                if let Some(i) = arguments.iter().position(|a| a == s) {
                    if let Some(p) = params.get(i) {
                        out.push_str(p);
                    }
                }
                out.push('"');
            }
            ArgOrText::Text => {
                if layout {
                    out.push_str(s)
                } else {
                    out.extend(s.chars().filter(|c| *c != '\n'))
                }
            }
        }
    }
    out
}

fn all_space(s: &str) -> bool {
    s.chars().all(|c| c.is_whitespace())
}

/// cpphs's `parseHashDefine`: from the words of a directive line (after
/// the '#').
fn parse_hash_define(ansi: bool, def: &[String]) -> Option<HashDefine> {
    let skip = |xs: &[String]| -> usize {
        let mut i = 0;
        while i < xs.len() && all_space(&xs[i]) {
            i += 1;
        }
        i
    };
    let i = skip(def);
    let xs = &def[i..];
    let count: usize = def.iter().map(|w| w.matches('\n').count()).sum();
    match xs.first().map(|s| s.as_str()) {
        Some("line") => Some(HashDefine::LineDrop(format!("#line{}", xs[1..].concat()))),
        Some("pragma") => Some(HashDefine::Pragma),
        Some("define") => {
            let rest = &xs[1..];
            let j = skip(rest);
            let rest = &rest[j..];
            let Some(sym) = rest.first().cloned() else {
                return Some(HashDefine::Crash("Language/Preprocessor/Cpphs/HashDefine.hs:(89,5)-(94,80): Non-exhaustive patterns in function define"));
            };
            let after = &rest[1..];
            if after.first().map(|s| s.as_str()) == Some("(") {
                // macroHead
                let mut args: Vec<String> = Vec::new();
                let mut k = 1 + skip(&after[1..]);
                loop {
                    match after.get(k).map(|s| s.as_str()) {
                        Some(",") => {
                            k += 1;
                            k += skip(&after[k..]);
                        }
                        Some(")") => {
                            k += 1;
                            let body_start = k + skip(&after[k..]);
                            let body = &after[body_start..];
                            let expansion = classify_rhs(ansi, &args, body);
                            return Some(HashDefine::MacroExpansion { name: sym, arguments: args, expansion, linebreaks: count });
                        }
                        Some(v) => {
                            args.push(v.to_string());
                            k += 1;
                            k += skip(&after[k..]);
                        }
                        None => return Some(HashDefine::Incomplete),
                    }
                }
            } else {
                let j = skip(after);
                let mut ys: Vec<String> = after[j..].to_vec();
                while ys.last().map(|s| all_space(s)).unwrap_or(false) {
                    ys.pop();
                }
                let replacement: String = classify_rhs(ansi, &[], &ys).into_iter().map(|x| x.1).collect();
                Some(HashDefine::SymbolReplacement { name: sym, replacement, linebreaks: count })
            }
        }
        Some("undef") => {
            let rest = &xs[1..];
            let j = skip(rest);
            let Some(sym) = rest.get(j).cloned() else {
                return Some(HashDefine::Crash("Language/Preprocessor/Cpphs/HashDefine.hs:88:5-61: Non-exhaustive patterns in function undef"));
            };
            Some(HashDefine::AntiDefined { name: sym })
        }
        _ => None,
    }
}

fn classify_rhs(ansi: bool, args: &[String], ws: &[String]) -> Vec<(ArgOrText, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < ws.len() {
        if ansi && ws[i] == "#" && i + 1 < ws.len() && args.contains(&ws[i + 1]) {
            out.push((ArgOrText::Str, ws[i + 1].clone()));
            i += 2;
            continue;
        }
        if ansi && ws[i] == "##" {
            i += 1;
            continue;
        }
        if ansi && i + 2 < ws.len() && ws[i + 1] == "##" && all_space(&ws[i]) && all_space(&ws[i + 2]) {
            i += 3;
            continue;
        }
        if args.contains(&ws[i]) {
            out.push((ArgOrText::Arg, ws[i].clone()));
        } else {
            out.push((ArgOrText::Text, ws[i].clone()));
        }
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------
// Tokenising (cpphs's Tokenise module)

#[derive(Clone, Debug)]
enum WordStyle<'a> {
    Ident(std::borrow::Cow<'a, str>),
    Other(std::borrow::Cow<'a, str>),
    Cmd(Option<HashDefine>),
}

impl WordStyle<'_> {
    fn into_owned(self) -> WordStyle<'static> {
        match self {
            WordStyle::Ident(s) => WordStyle::Ident(std::borrow::Cow::Owned(s.into_owned())),
            WordStyle::Other(s) => WordStyle::Other(std::borrow::Cow::Owned(s.into_owned())),
            WordStyle::Cmd(c) => WordStyle::Cmd(c),
        }
    }
}

#[inline]
fn ident0_byte(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'`'
}
#[inline]
fn ident1_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'\'' || b == b'_' || b == b'`'
}
#[inline]
fn symbol_byte(b: u8) -> bool {
    matches!(b, b':' | b'!' | b'#' | b'$' | b'%' | b'&' | b'*' | b'+' | b'.' | b'/' | b'<' | b'=' | b'>' | b'?' | b'@' | b'\\' | b'^' | b'|' | b'-' | b'~')
}
#[inline]
fn single_byte(b: u8) -> bool {
    matches!(b, b'(' | b')' | b',' | b'[' | b']' | b';' | b'{' | b'}')
}
#[inline]
fn space_byte(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

fn ident0(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '`'
}
fn ident1(c: char) -> bool {
    c.is_alphanumeric() || c == '\'' || c == '_' || c == '`'
}
fn white(c: char) -> char {
    match c {
        '\n' => '\n',
        '\r' => '\r',
        _ => ' ',
    }
}

/// Tokenise text as Haskell (with `lang`), recognising `\n#` directives.
/// Scans UTF-8 bytes directly and borrows slices from `text` without
/// allocating a `Vec<char>` or per-token `String`s.
fn tokenise<'a>(strip_eol: bool, strip_comments: bool, ansi: bool, text: &'a str) -> Vec<WordStyle<'a>> {
    use std::borrow::Cow;
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut out: Vec<WordStyle<'a>> = Vec::with_capacity(n / 6 + 8);
    let mut i = 0usize;
    let mut acc_start: Option<usize> = None;
    let flush = |out: &mut Vec<WordStyle<'a>>, acc_start: &mut Option<usize>, end: usize| {
        if let Some(s) = acc_start.take() {
            if s < end {
                out.push(WordStyle::Other(Cow::Borrowed(&text[s..end])));
            }
        }
    };
    while i < n {
        let b = bytes[i];
        if b == b'\n' && i + 1 < n && bytes[i + 1] == b'#' {
            flush(&mut out, &mut acc_start, i);
            i += 2;
            let (cmd, ni) = lex_cpp_line(text, i, ansi);
            out.push(WordStyle::Cmd(cmd));
            i = ni;
            continue;
        }
        if b == b'-' && i + 1 < n && bytes[i + 1] == b'-' {
            flush(&mut out, &mut acc_start, i);
            let s = i;
            i = match memchr::memchr(b'\n', &bytes[i + 2..]) {
                Some(off) => i + 2 + off,
                None => n,
            };
            out.push(WordStyle::Other(Cow::Borrowed(&text[s..i])));
            continue;
        }
        if b == b'{' && i + 1 < n && bytes[i + 1] == b'-' {
            flush(&mut out, &mut acc_start, i);
            let s = i;
            i += 2;
            let mut depth = 0i32;
            while i < n {
                if bytes[i] == b'{' && i + 1 < n && bytes[i + 1] == b'-' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'-' && i + 1 < n && bytes[i + 1] == b'}' {
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                } else {
                    i += 1;
                }
            }
            out.push(WordStyle::Other(Cow::Borrowed(&text[s..i])));
            continue;
        }
        if strip_comments && b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            flush(&mut out, &mut acc_start, i);
            let mut s = String::from("  ");
            i += 2;
            while i < n && !(bytes[i] == b'*' && i + 1 < n && bytes[i + 1] == b'/') {
                if bytes[i] < 0x80 {
                    s.push(white(bytes[i] as char));
                    i += 1;
                } else {
                    let ch = text[i..].chars().next().unwrap();
                    s.push(' ');
                    i += ch.len_utf8();
                }
            }
            if i < n {
                s.push_str("  ");
                i += 2;
            }
            out.push(WordStyle::Other(Cow::Owned(s)));
            continue;
        }
        if strip_eol && b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            flush(&mut out, &mut acc_start, i);
            let end = match memchr::memchr(b'\n', &bytes[i + 2..]) {
                Some(off) => i + 2 + off,
                None => n,
            };
            let char_count = if text[i + 2..end].is_ascii() {
                end - (i + 2)
            } else {
                text[i + 2..end].chars().count()
            };
            let s = " ".repeat(2 + char_count);
            i = end;
            out.push(WordStyle::Other(Cow::Owned(s)));
            continue;
        }
        if b == b'"' {
            flush(&mut out, &mut acc_start, i);
            let s = i;
            i += 1;
            while i < n {
                if let Some(off) = memchr::memchr2(b'\\', b'"', &bytes[i..]) {
                    i += off;
                    if bytes[i] == b'\\' && i + 1 < n && (bytes[i + 1] == b'\\' || bytes[i + 1] == b'"') {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                } else {
                    i = n;
                    break;
                }
            }
            out.push(WordStyle::Other(Cow::Borrowed(&text[s..i])));
            continue;
        }
        if b == b'\'' {
            if i + 1 < n && bytes[i + 1] == b'\'' {
                flush(&mut out, &mut acc_start, i);
                acc_start = Some(i);
                i += 2;
                continue;
            }
            if i + 1 < n && bytes[i + 1] == b'\\' {
                flush(&mut out, &mut acc_start, i);
                let s = i;
                i += 1;
                while i < n {
                    if let Some(off) = memchr::memchr2(b'\\', b'\'', &bytes[i..]) {
                        i += off;
                        if bytes[i] == b'\\' && i + 1 < n && (bytes[i + 1] == b'\\' || bytes[i + 1] == b'\'') {
                            i += 2;
                            continue;
                        }
                        if bytes[i] == b'\'' {
                            i += 1;
                            break;
                        }
                        i += 1;
                    } else {
                        i = n;
                        break;
                    }
                }
                out.push(WordStyle::Other(Cow::Borrowed(&text[s..i])));
                continue;
            }
            if i + 1 < n {
                let c1_len = if bytes[i + 1] < 0x80 { 1 } else { text[i + 1..].chars().next().unwrap().len_utf8() };
                if i + 1 + c1_len < n && bytes[i + 1 + c1_len] == b'\'' {
                    flush(&mut out, &mut acc_start, i);
                    let end = i + 2 + c1_len;
                    out.push(WordStyle::Other(Cow::Borrowed(&text[i..end])));
                    i = end;
                    continue;
                }
            }
            flush(&mut out, &mut acc_start, i);
            acc_start = Some(i);
            i += 1;
            continue;
        }
        if single_byte(b) {
            flush(&mut out, &mut acc_start, i);
            out.push(WordStyle::Other(Cow::Borrowed(&text[i..i + 1])));
            i += 1;
            continue;
        }
        if space_byte(b) {
            flush(&mut out, &mut acc_start, i);
            let s = i;
            i += 1;
            while i < n && space_byte(bytes[i]) {
                i += 1;
            }
            out.push(WordStyle::Other(Cow::Borrowed(&text[s..i])));
            continue;
        }
        if symbol_byte(b) {
            flush(&mut out, &mut acc_start, i);
            let s = i;
            i += 1;
            while i < n && symbol_byte(bytes[i]) {
                i += 1;
            }
            out.push(WordStyle::Other(Cow::Borrowed(&text[s..i])));
            continue;
        }
        if ident0_byte(b) {
            flush(&mut out, &mut acc_start, i);
            let s = i;
            i += 1;
            while i < n {
                let nb = bytes[i];
                if ident1_byte(nb) {
                    i += 1;
                } else if nb < 0x80 {
                    break;
                } else {
                    let ch = text[i..].chars().next().unwrap();
                    if ident1(ch) {
                        i += ch.len_utf8();
                    } else {
                        break;
                    }
                }
            }
            out.push(WordStyle::Ident(Cow::Borrowed(&text[s..i])));
            continue;
        }
        if b >= 0x80 {
            let ch = text[i..].chars().next().unwrap();
            if ident0(ch) {
                flush(&mut out, &mut acc_start, i);
                let s = i;
                i += ch.len_utf8();
                while i < n {
                    let nb = bytes[i];
                    if ident1_byte(nb) {
                        i += 1;
                    } else if nb < 0x80 {
                        break;
                    } else {
                        let c2 = text[i..].chars().next().unwrap();
                        if ident1(c2) {
                            i += c2.len_utf8();
                        } else {
                            break;
                        }
                    }
                }
                out.push(WordStyle::Ident(Cow::Borrowed(&text[s..i])));
                continue;
            }
            if acc_start.is_none() {
                acc_start = Some(i);
            }
            i += ch.len_utf8();
            continue;
        }
        if acc_start.is_none() {
            acc_start = Some(i);
        }
        i += 1;
    }
    flush(&mut out, &mut acc_start, n);
    out
}

/// Lex a directive line (after "\n#") into words, as cpphs's `lexcpp`.
fn lex_cpp_line(text: &str, mut i: usize, ansi: bool) -> (Option<HashDefine>, usize) {
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut words: Vec<String> = Vec::new();
    let mut w = String::new();
    fn push(words: &mut Vec<String>, w: &mut String) {
        if !w.is_empty() {
            words.push(std::mem::take(w));
        }
    }
    while i < n {
        let b = bytes[i];
        if b == b'\n' {
            break;
        }
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            push(&mut words, &mut w);
            i += 2;
            while i < n && !(bytes[i] == b'*' && i + 1 < n && bytes[i + 1] == b'/') {
                if bytes[i] < 0x80 {
                    w.push(white(bytes[i] as char));
                    i += 1;
                } else {
                    let ch = text[i..].chars().next().unwrap();
                    w.push(' ');
                    i += ch.len_utf8();
                }
            }
            if i < n {
                i += 2;
            }
            push(&mut words, &mut w);
            continue;
        }
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            push(&mut words, &mut w);
            w.push_str("  ");
            i += 2;
            while i < n && bytes[i] != b'\n' {
                if bytes[i] == b'\\' && i + 1 < n && bytes[i + 1] == b'\n' {
                    w.push('\n');
                    i += 2;
                    continue;
                }
                if bytes[i] < 0x80 {
                    w.push(' ');
                    i += 1;
                } else {
                    let ch = text[i..].chars().next().unwrap();
                    w.push(' ');
                    i += ch.len_utf8();
                }
            }
            continue;
        }
        if b == b'\\' && i + 1 < n && bytes[i + 1] == b'\n' {
            push(&mut words, &mut w);
            words.push("\n".to_string());
            i += 2;
            continue;
        }
        if b == b'"' || b == b'\'' {
            push(&mut words, &mut w);
            words.push(text[i..i + 1].to_string());
            i += 1;
            continue;
        }
        if w.is_empty() && ident0_byte(b) {
            let s = i;
            i += 1;
            while i < n {
                let nb = bytes[i];
                if ident1_byte(nb) {
                    i += 1;
                } else if nb < 0x80 {
                    break;
                } else {
                    let ch = text[i..].chars().next().unwrap();
                    if ident1(ch) {
                        i += ch.len_utf8();
                    } else {
                        break;
                    }
                }
            }
            words.push(text[s..i].to_string());
            continue;
        }
        if single_byte(b) {
            push(&mut words, &mut w);
            words.push(text[i..i + 1].to_string());
            i += 1;
            continue;
        }
        if space_byte(b) {
            push(&mut words, &mut w);
            let s = i;
            i += 1;
            while i < n && space_byte(bytes[i]) {
                i += 1;
            }
            words.push(text[s..i].to_string());
            continue;
        }
        if symbol_byte(b) {
            push(&mut words, &mut w);
            let s = i;
            i += 1;
            while i < n && symbol_byte(bytes[i]) {
                i += 1;
            }
            words.push(text[s..i].to_string());
            continue;
        }
        if b < 0x80 {
            w.push(b as char);
            i += 1;
        } else {
            let ch = text[i..].chars().next().unwrap();
            if w.is_empty() && ident0(ch) {
                let s = i;
                i += ch.len_utf8();
                while i < n {
                    let nb = bytes[i];
                    if ident1_byte(nb) {
                        i += 1;
                    } else if nb < 0x80 {
                        break;
                    } else {
                        let c2 = text[i..].chars().next().unwrap();
                        if ident1(c2) {
                            i += c2.len_utf8();
                        } else {
                            break;
                        }
                    }
                }
                words.push(text[s..i].to_string());
                continue;
            }
            w.push(ch);
            i += ch.len_utf8();
        }
    }
    push(&mut words, &mut w);
    (parse_hash_define(ansi, &words), i)
}

fn define_macro(ansi: bool, s: &str) -> (String, HashDefine) {
    let text = format!("\n#define {}\n", s);
    let toks = tokenise(true, true, ansi, &text);
    for t in toks {
        if let WordStyle::Cmd(Some(hd)) = t {
            return (hd.name().to_string(), hd);
        }
    }
    (s.to_string(), HashDefine::SymbolReplacement { name: s.to_string(), replacement: "1".to_string(), linebreaks: 0 })
}

// ---------------------------------------------------------------------
// Pass 1: conditionals and includes

/// cpphs's `linesCpp`: split into lines, joining continued directive lines.
fn lines_cpp(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    if s.is_empty() {
        return out;
    }
    let bytes = s.as_bytes();
    let mut line_start = 0;
    let mut cur = String::new();
    let mut in_cont = false;
    let mut cpp_mode = bytes[0] == b'#';
    let mut pos = 0;
    while let Some(off) = memchr::memchr(b'\n', &bytes[pos..]) {
        let nl = pos + off;
        if cpp_mode && nl > line_start && bytes[nl - 1] == b'\\' {
            if !in_cont {
                cur.push_str(&s[line_start..nl - 1]);
                in_cont = true;
            } else {
                cur.push_str(&s[pos..nl - 1]);
            }
            cur.push('\n');
            pos = nl + 1;
            continue;
        }
        if in_cont {
            cur.push_str(&s[pos..nl]);
            out.push(std::mem::take(&mut cur));
            in_cont = false;
        } else {
            out.push(s[line_start..nl].to_string());
        }
        pos = nl + 1;
        line_start = pos;
        cpp_mode = pos < bytes.len() && bytes[pos] == b'#';
    }
    if in_cont {
        cur.push_str(&s[pos..]);
        out.push(cur);
    } else {
        out.push(s[line_start..].to_string());
    }
    out
}

fn reslash(s: &str) -> String {
    s.replace('\n', "\\\n")
}

enum KeepState {
    Keep(Vec<Posn>),
    Drop(usize, bool, Vec<Posn>),
}

type SymTab = HashMap<String, HashDefine>;

struct Pass1<'a> {
    opts: &'a CppOptions,
    out: Vec<(Posn, String)>,
    warnings: Vec<String>,
}

impl<'a> Pass1<'a> {
    fn run(&mut self, file: &str, input: &str) -> Result<(), CppError> {
        let mut syms: SymTab = HashMap::default();
        // `foldr insertST`: the first definition of a name wins
        for (s, d) in self.opts.defines.iter().rev() {
            let (n, hd) = define_macro(self.opts.ansi, &format!("{} {}", s, d));
            syms.insert(n, hd);
        }
        let mut lines: std::collections::VecDeque<String> = lines_cpp(input).into();
        lines.push_front(format!("#line 1 {}", hs_show_string(&clean_path(file))));
        let mut p = Posn { file: clean_path(file), line: 1 };
        let mut state = KeepState::Keep(Vec::new());
        while let Some(l) = lines.pop_front() {
            if l.starts_with('#') {
                let x = &l[1..];
                let ws: Vec<&str> = x.split_whitespace().collect();
                let cmd = ws.first().copied().unwrap_or("");
                match &mut state {
                    KeepState::Keep(ps) => {
                        let line: Vec<&str> = ws.iter().skip(1).copied().collect();
                        let sym = line.first().copied().unwrap_or("");
                        let rest: Vec<&str> = line.iter().skip(1).copied().collect();
                        let nl = 1 + l.matches('\n').count();
                        let skipn = |out: &mut Vec<(Posn, String)>, p: &mut Posn, retain: bool| {
                            if retain {
                                out.push((p.clone(), reslash(&l)));
                            } else {
                                for _ in 0..nl {
                                    out.push((p.clone(), String::new()));
                                }
                            }
                            p.line += nl as u32;
                        };
                        match cmd {
                            "define" => {
                                let def = format!("{} {}", sym, if rest.is_empty() { "1".to_string() } else { rest.join(" ") });
                                let (n, hd) = define_macro(self.opts.ansi, &def);
                                if let HashDefine::Incomplete = hd {
                                    return Err(CppError { line: 1, col: 1, msg: "incomplete macro definition:".to_string(), fatal: false });
                                }
                                syms.insert(n, hd);
                                skipn(&mut self.out, &mut p, true);
                            }
                            "undef" => {
                                syms.remove(sym);
                                skipn(&mut self.out, &mut p, true);
                            }
                            "ifndef" | "ifdef" | "if" => {
                                let b = match cmd {
                                    "ifndef" => !syms.contains_key(sym),
                                    "ifdef" => syms.contains_key(sym),
                                    _ => gather_defined(&p, &syms, &line.join(" "), &mut self.warnings)?,
                                };
                                let mut ps2 = ps.clone();
                                ps2.insert(0, p.clone());
                                skipn(&mut self.out, &mut p, false);
                                state = if b { KeepState::Keep(ps2) } else { KeepState::Drop(1, false, ps2) };
                            }
                            "else" => {
                                let ps2 = ps.clone();
                                skipn(&mut self.out, &mut p, false);
                                state = KeepState::Drop(1, false, ps2);
                            }
                            "elif" => {
                                let ps2 = ps.clone();
                                skipn(&mut self.out, &mut p, false);
                                state = KeepState::Drop(1, true, ps2);
                            }
                            "endif" => {
                                if ps.is_empty() {
                                    self.warnings.push(format!("Unmatched #endif at {}", p.show()));
                                    return Ok(());
                                }
                                let ps2 = ps[1..].to_vec();
                                skipn(&mut self.out, &mut p, false);
                                state = KeepState::Keep(ps2);
                            }
                            "pragma" => skipn(&mut self.out, &mut p, true),
                            c if c.starts_with('!') => skipn(&mut self.out, &mut p, false),
                            "include" => {
                                let name = include_file(&syms, &line.join(" "));
                                let (inc, content) = self.read_first(&name, &p);
                                let mut ins: Vec<String> = vec![format!("#line 1 {}", hs_show_string(&inc))];
                                ins.extend(lines_cpp(&content));
                                ins.push(format!("#line {} {}", p.line + 1, hs_show_string(&p.file)));
                                for x in ins.into_iter().rev() {
                                    lines.push_front(x);
                                }
                            }
                            "warning" => {
                                self.warnings.push(format!("{}\nin {}", l, p.show()));
                                skipn(&mut self.out, &mut p, false);
                            }
                            "error" => {
                                return Err(CppError { line: p.line, col: 1, msg: l.trim().to_string(), fatal: false });
                            }
                            // `read ""` for a `#line` without a number
                            "line" if sym.is_empty() => {
                                return Err(CppError { line: 1, col: 1, msg: "Prelude.read: no parse".to_string(), fatal: false });
                            }
                            _ => {
                                let is_line = (cmd == "line" && !sym.is_empty() && sym.chars().all(|c| c.is_ascii_digit()))
                                    || (!cmd.is_empty() && cmd.chars().all(|c| c.is_ascii_digit()));
                                if is_line {
                                    let (num, fname) = if cmd == "line" {
                                        (sym, if rest.is_empty() { None } else { Some(rest.join(" ")) })
                                    } else {
                                        (cmd, if line.is_empty() { None } else { Some(line.join(" ")) })
                                    };
                                    self.out.push((p.clone(), cpp2hask(&l)));
                                    p.line = num.parse().unwrap_or(1);
                                    if let Some(f) = fname {
                                        p.file = match f.strip_prefix('"') {
                                            Some(f2) => {
                                                let mut f2 = f2.to_string();
                                                f2.pop();
                                                f2
                                            }
                                            None => f,
                                        };
                                    }
                                } else {
                                    self.warnings.push(format!("Warning: unknown directive #{}\nin {}", cmd, p.show()));
                                    self.out.push((p.clone(), l.clone()));
                                    p.line += 1;
                                }
                            }
                        }
                    }
                    KeepState::Drop(n, b, ps) => {
                        let (n, b) = (*n, *b);
                        let nl = 1 + x.matches('\n').count();
                        let ps2 = ps.clone();
                        // the directive is read at its own position, then
                        // `skipn` moves past its lines
                        let next = match cmd {
                            "ifndef" | "if" | "ifdef" => {
                                let mut ps3 = ps2;
                                ps3.insert(0, p.clone());
                                KeepState::Drop(n + 1, b, ps3)
                            }
                            "elif" => {
                                let v = gather_defined(&p, &syms, &ws[1..].join(" "), &mut self.warnings)?;
                                if n == 1 && !b && v { KeepState::Keep(ps2) } else { KeepState::Drop(n, b, ps2) }
                            }
                            "else" => {
                                if n == 1 && b {
                                    KeepState::Drop(1, b, ps2)
                                } else if n == 1 {
                                    KeepState::Keep(ps2)
                                } else {
                                    KeepState::Drop(n, b, ps2)
                                }
                            }
                            "endif" => {
                                if ps2.is_empty() {
                                    self.warnings.push(format!("Unmatched #endif at {}", p.show()));
                                    return Ok(());
                                }
                                if n == 1 { KeepState::Keep(ps2[1..].to_vec()) } else { KeepState::Drop(n - 1, b, ps2[1..].to_vec()) }
                            }
                            _ => KeepState::Drop(n, b, ps2),
                        };
                        for _ in 0..nl {
                            self.out.push((p.clone(), String::new()));
                        }
                        p.line += nl as u32;
                        state = next;
                    }
                }
            } else {
                match state {
                    KeepState::Keep(_) => self.out.push((p.clone(), l)),
                    KeepState::Drop(..) => self.out.push((p.clone(), String::new())),
                }
                p.line += 1;
            }
        }
        if let KeepState::Keep(ps) = &state {
            if !ps.is_empty() {
                // the lines kept so far stay in the output
                let mut msg = "Unmatched #if: positions of open context are:\n".to_string();
                for q in ps {
                    msg.push_str(&q.show());
                    msg.push('\n');
                }
                self.warnings.push(msg);
            }
        }
        Ok(())
    }

    fn read_first(&mut self, name: &str, demand: &Posn) -> (String, String) {
        let dd = dirname(&demand.file);
        let mut dirs: Vec<String> = Vec::new();
        if name.starts_with('/') {
            dirs.push(String::new());
        } else {
            if !dd.is_empty() {
                dirs.push(dd.clone());
            }
            dirs.push(".".to_string());
            dirs.extend(self.opts.includes.iter().cloned());
        }
        for d in dirs.iter() {
            let f = if d.is_empty() { name.to_string() } else { format!("{}/{}", clean_path(d), clean_path(name)) };
            if Path::new(&f).is_file() {
                if let Ok(bytes) = std::fs::read(&f) {
                    return (f, String::from_utf8_lossy(&bytes).into_owned());
                }
            }
        }
        self.warnings.push(format!(
            "Warning: Can't find file \"{}\" in directories\n\t{}\n  Asked for by: {}",
            name,
            dirs.join("\n\t"),
            demand.show()
        ));
        (format!("missing file: {}", name), String::new())
    }
}

fn dirname(f: &str) -> String {
    match f.rfind(['/', '\\']) {
        Some(i) => f[..i].to_string(),
        None => String::new(),
    }
}

fn cpp2hask(line: &str) -> String {
    if line.starts_with("#line") {
        let ws: Vec<&str> = line.split_whitespace().skip(1).collect();
        format!("{{-# LINE {} #-}}", ws.join(" "))
    } else {
        line.to_string()
    }
}

fn include_file(st: &SymTab, name: &str) -> String {
    if let Some(n) = name.strip_prefix('"') {
        let mut n = n.to_string();
        n.pop();
        return n;
    }
    if let Some(n) = name.strip_prefix('<') {
        let mut n = n.to_string();
        n.pop();
        return n;
    }
    let ex = recursively_expand(st, name);
    if ex == name { name.to_string() } else { include_file(st, &ex) }
}

fn recursively_expand(st: &SymTab, inp: &str) -> String {
    let t = inp.trim_start();
    let sym: String = t.chars().take_while(|c| c.is_alphanumeric() || "'`_".contains(*c)).collect();
    if sym.is_empty() {
        return inp.to_string();
    }
    match st.get(&sym) {
        Some(HashDefine::SymbolReplacement { replacement, .. }) => recursively_expand(st, replacement),
        Some(HashDefine::AntiDefined { name }) => name.clone(),
        _ => sym,
    }
}

// ---------------------------------------------------------------------
// #if expressions

fn is_sym_char(c: char) -> bool {
    c.is_alphanumeric() || "'`_".contains(c)
}

/// cpphs's `preExpand`: expand macros in a conditional.
fn pre_expand(st: &SymTab, inp: &str, depth: usize) -> Result<String, String> {
    if depth > 200 {
        return Err("macro expansion too deep".to_string());
    }
    let cs: Vec<char> = inp.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        if !is_sym_char(cs[i]) {
            out.push(cs[i]);
            i += 1;
            continue;
        }
        let s = i;
        while i < cs.len() && is_sym_char(cs[i]) {
            i += 1;
        }
        let sym: String = cs[s..i].iter().collect();
        if sym == "defined" {
            // defined X | defined ( X )
            let mut j = i;
            while j < cs.len() && cs[j].is_whitespace() {
                j += 1;
            }
            let arg;
            if j < cs.len() && is_sym_char(cs[j]) {
                let a = j;
                while j < cs.len() && is_sym_char(cs[j]) {
                    j += 1;
                }
                arg = Some(cs[a..j].iter().collect::<String>());
            } else if j < cs.len() && cs[j] == '(' {
                j += 1;
                while j < cs.len() && cs[j].is_whitespace() {
                    j += 1;
                }
                let a = j;
                while j < cs.len() && is_sym_char(cs[j]) {
                    j += 1;
                }
                let x: String = cs[a..j].iter().collect();
                while j < cs.len() && cs[j].is_whitespace() {
                    j += 1;
                }
                if !x.is_empty() && j < cs.len() && cs[j] == ')' {
                    j += 1;
                    arg = Some(x);
                } else {
                    arg = None;
                }
            } else {
                arg = None;
            }
            match arg {
                Some(a) => {
                    i = j;
                    let v = match st.get(&a) {
                        None if a.chars().all(|c| c.is_ascii_digit()) => a.clone(),
                        None => "0".to_string(),
                        Some(HashDefine::AntiDefined { .. }) => "0".to_string(),
                        Some(_) => "1".to_string(),
                    };
                    out.push_str(&v);
                }
                None => out.push_str(&convert_sym(st, &sym, &[], depth)?),
            }
            continue;
        }
        // a call: `parenthesis (commit $ fragment `sepBy` skip (isWord ","))`;
        // once the `(' is read, failing to read the rest fails the
        // expansion
        let ws_end = |mut k: usize| {
            while k < cs.len() && cs[k].is_whitespace() {
                k += 1;
            }
            k
        };
        // `fragment = many1 (satisfy (`notElem` ",)"))`
        let fragment = |k: usize| {
            let mut e = k;
            while e < cs.len() && cs[e] != ',' && cs[e] != ')' {
                e += 1;
            }
            (e > k).then(|| (cs[k..e].iter().collect::<String>(), e))
        };
        let open = ws_end(i);
        if open < cs.len() && cs[open] == '(' {
            let mut j = open + 1;
            let mut args = Vec::new();
            if let Some((f, e)) = fragment(j) {
                args.push(f);
                j = e;
                loop {
                    let k = ws_end(j);
                    if k < cs.len() && cs[k] == ',' {
                        if let Some((f, e)) = fragment(k + 1) {
                            args.push(f);
                            j = e;
                            continue;
                        }
                    }
                    break;
                }
            }
            let close = ws_end(j);
            if close >= cs.len() || cs[close] != ')' {
                return Err("Missing closing bracket".to_string());
            }
            let mut args2 = Vec::new();
            for a in args {
                args2.push(pre_expand(st, &a, depth + 1)?);
            }
            i = close + 1;
            out.push_str(&convert_sym(st, &sym, &args2, depth)?);
            continue;
        }
        out.push_str(&convert_sym(st, &sym, &[], depth)?);
    }
    Ok(out)
}

fn convert_sym(st: &SymTab, sym: &str, args: &[String], depth: usize) -> Result<String, String> {
    match st.get(sym) {
        None => Ok(if args.is_empty() { sym.to_string() } else { "0".to_string() }),
        Some(HashDefine::SymbolReplacement { replacement, .. }) => pre_expand(st, replacement, depth + 1),
        Some(HashDefine::MacroExpansion { arguments, expansion, .. }) => {
            let e = expand_macro(arguments, expansion, args, false);
            pre_expand(st, &e, depth + 1)
        }
        Some(HashDefine::AntiDefined { .. }) => Ok(if args.is_empty() { sym.to_string() } else { "0".to_string() }),
        Some(_) => Ok(sym.to_string()),
    }
}

struct BoolParser<'s> {
    s: &'s [char],
    i: usize,
}

impl<'s> BoolParser<'s> {
    fn skip(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_whitespace() {
            self.i += 1;
        }
    }
    fn word(&mut self, w: &str) -> bool {
        self.skip();
        let cs: Vec<char> = w.chars().collect();
        if self.s[self.i..].starts_with(&cs) {
            self.i += cs.len();
            true
        } else {
            false
        }
    }
    fn bool_exp(&mut self) -> Option<bool> {
        let a = self.exp1()?;
        let save = self.i;
        if self.word("||") {
            let b = self.bool_exp()?;
            return Some(a || b);
        }
        self.i = save;
        Some(a)
    }
    fn exp1(&mut self) -> Option<bool> {
        let a = self.exp0()?;
        let save = self.i;
        if self.word("&&") {
            let b = self.exp1()?;
            return Some(a && b);
        }
        self.i = save;
        Some(a)
    }
    fn exp0(&mut self) -> Option<bool> {
        let save = self.i;
        self.skip();
        if self.i < self.s.len() && self.s[self.i] == '!' && !(self.i + 1 < self.s.len() && self.s[self.i + 1] == '=') {
            self.i += 1;
            let a = self.exp0()?;
            return Some(!a);
        }
        self.i = save;
        if let Some(v1) = self.arith1() {
            let save2 = self.i;
            if let Some(op) = self.cmp_op() {
                if let Some(v2) = self.arith1() {
                    return Some(match op {
                        ">=" => v1 >= v2,
                        ">" => v1 > v2,
                        "<=" => v1 <= v2,
                        "<" => v1 < v2,
                        "==" => v1 == v2,
                        _ => v1 != v2,
                    });
                }
            }
            self.i = save2;
            return Some(v1 != 0);
        }
        self.i = save;
        if self.word("(") {
            let b = self.bool_exp()?;
            if self.word(")") {
                return Some(b);
            }
        }
        self.i = save;
        None
    }
    fn cmp_op(&mut self) -> Option<&'static str> {
        for op in [">=", ">", "<=", "<", "==", "!="] {
            let save = self.i;
            if self.word(op) {
                return Some(op);
            }
            self.i = save;
        }
        None
    }
    fn arith1(&mut self) -> Option<i128> {
        let save = self.i;
        if let Some(v1) = self.arith0() {
            let save2 = self.i;
            if self.word("+") {
                if let Some(v2) = self.arith1() {
                    return Some(v1 + v2);
                }
            }
            self.i = save2;
            if self.word("-") {
                if let Some(v2) = self.arith1() {
                    return Some(v1 - v2);
                }
            }
            self.i = save2;
            return Some(v1);
        }
        self.i = save;
        if self.word("(") {
            if let Some(v) = self.arith1() {
                if self.word(")") {
                    return Some(v);
                }
            }
        }
        self.i = save;
        None
    }
    fn arith0(&mut self) -> Option<i128> {
        let save = self.i;
        if let Some(v1) = self.number() {
            let save2 = self.i;
            for op in ["*", "/", "%"] {
                if self.word(op) {
                    if let Some(v2) = self.arith0() {
                        return Some(match op {
                            "*" => v1.wrapping_mul(v2),
                            "/" => {
                                if v2 == 0 {
                                    0
                                } else {
                                    v1.div_euclid(v2)
                                }
                            }
                            _ => {
                                if v2 == 0 {
                                    0
                                } else {
                                    v1 % v2
                                }
                            }
                        });
                    }
                }
                self.i = save2;
            }
            return Some(v1);
        }
        self.i = save;
        if self.word("(") {
            if let Some(v) = self.arith0() {
                if self.word(")") {
                    return Some(v);
                }
            }
        }
        self.i = save;
        None
    }
    fn number(&mut self) -> Option<i128> {
        self.skip();
        let s = self.i;
        while self.i < self.s.len() && is_sym_char(self.s[self.i]) {
            self.i += 1;
        }
        if self.i == s {
            return None;
        }
        let w: String = self.s[s..self.i].iter().collect();
        let (digits, radix) = if let Some(x) = w.strip_prefix("0x") {
            (x, 16)
        } else if let Some(x) = w.strip_prefix("0o") {
            (x, 8)
        } else {
            (w.as_str(), 10)
        };
        let mut v: i128 = 0;
        let mut any = false;
        for c in digits.chars() {
            match c.to_digit(radix) {
                Some(d) => {
                    v = v.wrapping_mul(radix as i128).wrapping_add(d as i128);
                    any = true;
                }
                None => break,
            }
        }
        Some(if any { v } else { 0 })
    }
}

fn gather_defined(p: &Posn, st: &SymTab, inp: &str, warnings: &mut Vec<String>) -> Result<bool, CppError> {
    // HLint reads the position from the lines after the first, which give
    // none here, so it reports these at 1:1
    let s = pre_expand(st, inp, 0).map_err(|_| CppError {
        line: 1,
        col: 1,
        msg: format!("Cannot expand #if directive in file {}:", p.show()),
        fatal: false,
    })?;
    let cs: Vec<char> = s.chars().collect();
    let mut bp = BoolParser { s: &cs, i: 0 };
    match bp.bool_exp() {
        Some(b) => {
            let rest: String = cs[bp.i..].iter().collect();
            if rest.chars().any(|c| !c.is_whitespace()) && !rest.trim_start().starts_with("//") {
                warnings.push(format!("Warning: trailing characters after #if directive in file {}: {}", p.show(), rest));
            }
            Ok(b)
        }
        None => Err(CppError { line: 1, col: 1, msg: format!("Cannot parse #if directive in file {}:", p.show()), fatal: false }),
    }
}

// ---------------------------------------------------------------------
// Pass 2: macro expansion


/// cpphs's `parseMacroCall`, over any sequence of words.
fn parse_macro_call_at<'w, 'a: 'w>(ws: &dyn Fn(usize) -> Option<&'w WordStyle<'a>>) -> Option<(Vec<Vec<WordStyle<'a>>>, usize)> {
    let skip = |mut i: usize| -> usize {
        while let Some(WordStyle::Other(x)) = ws(i) {
            if all_space(x) {
                i += 1;
            } else {
                break;
            }
        }
        i
    };
    let mut i = skip(0);
    match ws(i) {
        Some(WordStyle::Other(x)) if &**x == "(" => {}
        _ => return None,
    }
    i += 1;
    i = skip(i);
    let mut args: Vec<Vec<WordStyle<'a>>> = Vec::new();
    let mut w: Vec<WordStyle<'a>> = Vec::new();
    let mut depth = 0;
    // `addone`: drop the trailing whitespace of an argument
    let trim = |mut w: Vec<WordStyle<'a>>| -> Vec<WordStyle<'a>> {
        while let Some(WordStyle::Other(x)) = w.last() {
            if all_space(x) {
                w.pop();
            } else {
                break;
            }
        }
        w
    };
    loop {
        let cur = ws(i)?;
        match cur {
            WordStyle::Other(x) if &**x == ")" && depth == 0 => {
                args.push(trim(w));
                return Some((args, i + 1));
            }
            WordStyle::Other(x) if &**x == "," && depth == 0 => {
                args.push(trim(std::mem::take(&mut w)));
                i += 1;
                i = skip(i);
                continue;
            }
            WordStyle::Other(x) if &**x == "(" => {
                depth += 1;
                w.push(cur.clone());
            }
            WordStyle::Other(x) if &**x == ")" => {
                depth -= 1;
                w.push(cur.clone());
            }
            WordStyle::Ident(_) | WordStyle::Other(_) => w.push(cur.clone()),
            WordStyle::Cmd(_) => return None,
        }
        i += 1;
    }
}

struct Pass2 {
    st: SymTab,
    file: String,
    /// The message cpphs crashed with.
    crash: Option<&'static str>,
    /// A macro definition did not end.
    incomplete: bool,
    /// The source position of each line of the input, for `__LINE__` and
    /// `__FILE__`, and the number of input newlines read so far.
    lines: Vec<Posn>,
    newlines: usize,
}

impl Pass2 {
    /// The source position of the current input token.
    fn posn(&self) -> Option<&Posn> {
        self.newlines.checked_sub(1).and_then(|k| self.lines.get(k))
    }
}

/// cpphs's `__DATE__` and `__TIME__`: the current UTC time, formatted
/// `"%d %b %Y"` or `"%H:%M:%S"` and quoted.
fn now_utc(date: bool) -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    if !date {
        return format!("\"{:02}:{:02}:{:02}\"", rem / 3600, rem % 3600 / 60, rem % 60);
    }
    // days since 1970-01-01 to a civil date (Howard Hinnant's algorithm)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("\"{:02} {} {}\"", d, MONTHS[(m - 1) as usize], y)
}

/// Expansion stops this deep, so that a recursive macro cannot loop.
const MAX_EXPANSION_DEPTH: u32 = 200;

impl Pass2 {
    fn process<'a>(&mut self, mut ws: Vec<WordStyle<'a>>, base: u32, out: &mut String) {
        let mut pos = 0usize;
        let mut front: Vec<(WordStyle<'a>, u32)> = Vec::new();
        loop {
            let (w, d) = if let Some(x) = front.pop() {
                x
            } else if pos < ws.len() {
                let w = std::mem::replace(&mut ws[pos], WordStyle::Other(std::borrow::Cow::Borrowed("")));
                pos += 1;
                (w, base)
            } else {
                break;
            };
            // input tokens move the line `__LINE__` gives
            if d == 0 {
                self.newlines += match &w {
                    WordStyle::Other(x) => memchr::memchr_iter(b'\n', x.as_bytes()).count(),
                    WordStyle::Ident(_) => 0,
                    WordStyle::Cmd(Some(hd)) => 1 + hd.linebreaks(),
                    WordStyle::Cmd(None) => 1,
                };
            }
            match w {
                WordStyle::Other(x) => out.push_str(&x),
                WordStyle::Cmd(None) => out.push('\n'),
                WordStyle::Cmd(Some(HashDefine::LineDrop(x))) => {
                    out.push('\n');
                    out.push_str(&x);
                }
                WordStyle::Cmd(Some(HashDefine::Pragma)) => out.push('\n'),
                WordStyle::Cmd(Some(HashDefine::Crash(msg))) => {
                    self.crash.get_or_insert(msg);
                    return;
                }
                WordStyle::Cmd(Some(HashDefine::Incomplete)) => {
                    self.incomplete = true;
                    return;
                }
                WordStyle::Cmd(Some(hd)) => {
                    let n = 1 + hd.linebreaks();
                    for _ in 0..n {
                        out.push('\n');
                    }
                    match &hd {
                        HashDefine::AntiDefined { name } => {
                            self.st.remove(name);
                        }
                        _ => {
                            self.st.insert(hd.name().to_string(), hd);
                        }
                    }
                }
                WordStyle::Ident(x) => {
                    let xs: &str = &x;
                    if xs.as_bytes().first() == Some(&b'_') && xs.len() >= 8 {
                        match xs {
                            "__FILE__" => {
                                let f = self.posn().map_or(self.file.clone(), |p| p.file.clone());
                                out.push_str(&hs_show_string(&f));
                                continue;
                            }
                            "__LINE__" => {
                                out.push_str(&self.posn().map_or(1, |p| p.line).to_string());
                                continue;
                            }
                            "__DATE__" | "__TIME__" => {
                                out.push_str(&now_utc(xs == "__DATE__"));
                                continue;
                            }
                            _ => {}
                        }
                    }
                    let hd = match self.st.get(xs) {
                        None => {
                            out.push_str(xs);
                            continue;
                        }
                        Some(hd) => hd.clone(),
                    };
                    if d > MAX_EXPANSION_DEPTH {
                        out.push_str(xs);
                        continue;
                    }
                    match hd {
                        HashDefine::SymbolReplacement { replacement, .. } => {
                            let r: String = replacement.chars().filter(|c| *c != '\n').collect();
                            let toks = tokenise(true, true, false, &r);
                            for t in toks.into_iter().rev() {
                                front.push((t.into_owned(), d + 1));
                            }
                        }
                        HashDefine::MacroExpansion { arguments, expansion, .. } => {
                            let flen = front.len();
                            let call = parse_macro_call_at(&|i| {
                                if i < flen {
                                    Some(&front[flen - 1 - i].0)
                                } else {
                                    ws.get(pos + (i - flen))
                                }
                            });
                            match call {
                                Some((args, used)) if args.len() == arguments.len() => {
                                    let mut args2 = Vec::new();
                                    for a in args {
                                        let mut s = String::new();
                                        self.process(a, d + 1, &mut s);
                                        args2.push(s);
                                    }
                                    for _ in 0..used {
                                        if front.pop().is_none() {
                                            pos += 1;
                                        }
                                    }
                                    let e = expand_macro(&arguments, &expansion, &args2, false);
                                    let toks = tokenise(true, true, false, &e);
                                    for t in toks.into_iter().rev() {
                                        front.push((t.into_owned(), d + 1));
                                    }
                                }
                                _ => out.push_str(xs),
                            }
                        }
                        HashDefine::AntiDefined { name } => out.push_str(&name),
                        _ => out.push_str(xs),
                    }
                }
            }
        }
    }
}

/// Does the input need the preprocessor at all? Without directives, C
/// comments or predefined macro names, the output equals the input.
fn needs_cpp(input: &str, opts: &CppOptions) -> bool {
    if !opts.pre_include.is_empty() {
        return true;
    }
    if input.starts_with('#') || input.contains("\n#") || input.contains("/*") {
        return true;
    }
    if input.contains("__") {
        return true;
    }
    for (d, _) in &opts.defines {
        if input.contains(d.as_str()) {
            return true;
        }
    }
    false
}

pub struct CppResult {
    pub text: String,
    pub warnings: Vec<String>,
}

/// Run cpphs on a file, and drop the initial `{-# LINE #-}` pragma as
/// HLint does.
pub fn run_cpp(opts: &CppOptions, file: &str, input: &str) -> Result<CppResult, CppError> {
    if !needs_cpp(input, opts) {
        return Ok(CppResult { text: input.to_string(), warnings: vec![] });
    }
    let pre_owned = if opts.pre_include.is_empty() {
        None
    } else {
        let mut s = String::with_capacity(input.len() + 128);
        for f in &opts.pre_include {
            s.push_str("#include \"");
            s.push_str(f);
            s.push_str("\"\n");
        }
        s.push_str("#line 1 \"");
        s.push_str(&clean_path(file));
        s.push_str("\"\n");
        s.push_str(input);
        Some(s)
    };
    let effective = pre_owned.as_deref().unwrap_or(input);
    let mut p1 = Pass1 { opts, out: Vec::new(), warnings: Vec::new() };
    p1.run(file, effective)?;
    // Pass 2
    let mut text = String::new();
    for (_, l) in p1.out.iter() {
        text.push('\n');
        text.push_str(l);
    }
    let toks = tokenise(false, true, opts.ansi, &text);
    let mut st: SymTab = HashMap::default();
    for (s, d) in opts.defines.iter().rev() {
        let (n, hd) = define_macro(opts.ansi, &format!("{} {}", s, d));
        st.insert(n, hd);
    }
    let lines = p1.out.iter().map(|(p, _)| p.clone()).collect();
    let mut p2 = Pass2 { st, file: clean_path(file), crash: None, incomplete: false, lines, newlines: 0 };
    let mut out = String::with_capacity(text.len());
    p2.process(toks, 0, &mut out);
    if let Some(msg) = p2.crash {
        return Err(CppError { line: 1, col: 1, msg: format!("{}\n", msg), fatal: true });
    }
    if p2.incomplete {
        return Err(CppError { line: 1, col: 1, msg: "incomplete macro definition:".to_string(), fatal: false });
    }
    // safetail: drop the leading "\n"
    let out = if let Some(s) = out.strip_prefix('\n') { s.to_string() } else { out };
    // dropLine: drop the first line if it is a LINE pragma
    let out = match out.split_once('\n') {
        Some((a, b)) if a.starts_with("{-# LINE ") => b.to_string(),
        None if out.starts_with("{-# LINE ") => String::new(),
        _ => out,
    };
    Ok(CppResult { text: out, warnings: p1.warnings })
}
