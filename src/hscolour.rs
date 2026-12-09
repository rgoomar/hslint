//! A port of HsColour's terminal output (`Language.Haskell.HsColour.TTY`
//! with `defaultColourPrefs`), which HLint uses to colour the code in its
//! text output.

/// Colour Haskell source as HTML with CSS classes, as HsColour's
/// `CSS.hscolour False 1` does.
pub fn hscolour_html(src: &str) -> String {
    let toks = mark_defs(glue(chunk(src)).into_iter().map(|s| (classify(&s), s)).collect());
    let mut out = String::from("<pre>");
    for (t, s) in toks {
        let cls = css_class(t);
        if !cls.is_empty() {
            out.push_str(&format!("<span class='{}'>", cls));
        }
        if t == TokenType::Comment {
            render_comment(&mut out, &s);
        } else {
            escape(&mut out, &s);
        }
        if !cls.is_empty() {
            out.push_str("</span>");
        }
    }
    out.push_str("</pre>");
    out
}

fn css_class(t: TokenType) -> &'static str {
    use TokenType::*;
    match t {
        Keyword => "hs-keyword",
        Keyglyph => "hs-keyglyph",
        Layout => "hs-layout",
        Comment => "hs-comment",
        Conid => "hs-conid",
        Varid => "hs-varid",
        Conop => "hs-conop",
        Varop => "hs-varop",
        String => "hs-str",
        Char => "hs-chr",
        Number => "hs-num",
        Cpp => "hs-cpp",
        Error => "hs-sel",
        Definition => "hs-definition",
        Space => "",
    }
}

/// HsColour's HTML `escape`.
fn escape(out: &mut std::string::String, s: &str) {
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            c => out.push(c),
        }
    }
}

/// `renderComment`: links in comments become hyperlinks.
fn render_comment(out: &mut std::string::String, s: &str) {
    let mut s = s;
    while !s.is_empty() {
        if s.starts_with("http://") {
            let is_url = |c: char| is_alpha_num(c) || ":/?#[]@!$&'()*+,;=-._~%".contains(c);
            let n = s.find(|c: char| !is_url(c)).unwrap_or(s.len());
            let link = &s[..n];
            out.push_str(&format!("<a href=\"{}\">", link));
            escape(out, link);
            out.push_str("</a>");
            s = &s[n..];
        } else {
            let c = s.chars().next().unwrap();
            escape(out, &s[..c.len_utf8()]);
            s = &s[c.len_utf8()..];
        }
    }
}

/// Colour Haskell source with ANSI escape codes, as `hscolour
/// defaultColourPrefs` does.
pub fn hscolour(src: &str) -> String {
    let toks = mark_defs(glue(chunk(src)).into_iter().map(|s| (classify(&s), s)).collect());
    let mut out = String::with_capacity(src.len() * 2);
    for (t, s) in toks {
        out.push_str("\x1b[");
        out.push_str(codes(t));
        out.push('m');
        out.push_str(&s);
        out.push_str("\x1b[0m");
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TokenType {
    Space,
    Keyword,
    Keyglyph,
    Layout,
    Comment,
    Conid,
    Varid,
    Conop,
    Varop,
    String,
    Char,
    Number,
    Cpp,
    Error,
    Definition,
}

/// `colourise defaultColourPrefs`, rendered by `renderAttrG`.
fn codes(t: TokenType) -> &'static str {
    use TokenType::*;
    match t {
        Space | Conid | Varid => "0",
        Comment => "34;2",
        Keyword => "32;4",
        Keyglyph => "31",
        Layout | Varop => "36",
        Conop => "31;1",
        String | Char | Number => "35",
        Cpp => "35;2",
        Error => "1;35",
        Definition => "34",
    }
}

use unicode_general_category::{get_general_category, GeneralCategory as G};

/// Haskell's `isAlpha`: a letter.
fn is_alpha(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    matches!(get_general_category(c), G::UppercaseLetter | G::LowercaseLetter | G::TitlecaseLetter | G::ModifierLetter | G::OtherLetter)
}

/// Haskell's `isAlphaNum`: a letter or a number.
fn is_alpha_num(c: char) -> bool {
    is_alpha(c) || (!c.is_ascii() && matches!(get_general_category(c), G::DecimalNumber | G::LetterNumber | G::OtherNumber)) || c.is_ascii_digit()
}

/// Haskell's `isLower`.
fn is_lower(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_lowercase();
    }
    get_general_category(c) == G::LowercaseLetter
}

/// Haskell's `isSpace`.
fn is_space(c: char) -> bool {
    let u = c as u32;
    if u <= 0x377 {
        u == 32 || (9..=13).contains(&u) || u == 0xa0
    } else {
        get_general_category(c) == G::SpaceSeparator
    }
}

fn is_linear_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\x0c')
}

/// `chunk`: basic Haskell lexing that keeps whitespace.
fn chunk(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut s = src;
    while let Some(c) = s.chars().next() {
        if c == '\r' {
            s = &s[1..];
        } else if c == '\n' {
            out.push("\n".to_string());
            s = &s[1..];
        } else if is_linear_space(c) {
            let n = s.find(|c: char| !is_linear_space(c)).unwrap_or(s.len());
            out.push(s[..n].to_string());
            s = &s[n..];
        } else if s.starts_with("{-") {
            let (com, rest) = nest_comment(0, &s[2..]);
            out.push(format!("{{-{}", com));
            s = rest;
        } else {
            match lex(s) {
                None => {
                    out.push(c.to_string());
                    s = &s[c.len_utf8()..];
                }
                Some((tok, rest)) => {
                    if tok.len() >= 2 && tok.chars().all(|c| c == '-') {
                        // an end-of-line comment
                        let n = rest.find('\n').unwrap_or(rest.len());
                        let com: String = rest[..n].chars().filter(|c| *c != '\r').collect();
                        out.push(format!("{}{}", tok, com));
                        s = &rest[n..];
                    } else {
                        out.push(tok.to_string());
                        s = rest;
                    }
                }
            }
        }
    }
    out
}

/// `nestcomment`: the rest of a nested comment, and what follows it.
fn nest_comment(depth: usize, s: &str) -> (String, &str) {
    let mut out = String::new();
    let mut depth = depth;
    let mut s = s;
    loop {
        if s.is_empty() {
            return (out, s);
        }
        if s.starts_with("{-") {
            out.push_str("{-");
            depth += 1;
            s = &s[2..];
        } else if s.starts_with("-}") {
            out.push_str("-}");
            s = &s[2..];
            if depth == 0 {
                return (out, s);
            }
            depth -= 1;
        } else {
            let c = s.chars().next().unwrap();
            out.push(c);
            s = &s[c.len_utf8()..];
        }
    }
}

fn is_punc_char(c: char) -> bool {
    ",;()[]{}`".contains(c)
}

fn is_symbol_char(c: char) -> bool {
    if c.is_ascii() {
        "!#$%&*+./<=>?@\\^|-~:".contains(c)
    } else {
        !is_punc_char(c) && crate::lexer::is_symbol(c)
    }
}

/// The Prelude's `lex`: the first token of `s` and the rest, or `None`.
fn lex(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start_matches(is_space);
    let c = match s.chars().next() {
        None => return Some(("", "")),
        Some(c) => c,
    };
    let n = if c == '\'' {
        lex_char_lit(s)?
    } else if c == '"' {
        lex_string(s)?
    } else if is_punc_char(c) {
        1
    } else if is_symbol_char(c) {
        s.find(|c: char| !is_symbol_char(c)).unwrap_or(s.len())
    } else if is_alpha(c) || c == '_' {
        let rest = &s[c.len_utf8()..];
        c.len_utf8() + rest.find(|c: char| !(is_alpha_num(c) || c == '_' || c == '\'')).unwrap_or(rest.len())
    } else if c.is_ascii_digit() {
        lex_number(s)
    } else {
        return None;
    };
    Some((&s[..n], &s[n..]))
}

fn digits_len(s: &str, radix: u32) -> usize {
    s.find(|c: char| !c.is_digit(radix)).unwrap_or(s.len())
}

/// `lexNumber`, on input starting with a digit.
fn lex_number(s: &str) -> usize {
    let b = s.as_bytes();
    if b[0] == b'0' && b.len() > 1 {
        let radix = match b[1] {
            b'o' | b'O' => 8,
            b'x' | b'X' => 16,
            _ => 0,
        };
        if radix != 0 {
            let d = digits_len(&s[2..], radix);
            if d > 0 {
                return 2 + d;
            }
        }
    }
    let mut n = digits_len(s, 10);
    // `lexFrac`
    if s[n..].starts_with('.') {
        let d = digits_len(&s[n + 1..], 10);
        if d > 0 {
            n += 1 + d;
        }
    }
    // `lexExp`
    if s[n..].starts_with(['e', 'E']) {
        let r = &s[n + 1..];
        let sign = usize::from(r.starts_with(['-', '+']));
        let d = digits_len(&r[sign..], 10);
        if d > 0 {
            n += 1 + sign + d;
        } else if sign == 1 {
            let d = digits_len(r, 10);
            if d > 0 {
                n += 1 + d;
            }
        }
    }
    n
}

/// `lexCharE`: one character or escape at the start of `s`: its length and
/// whether it was the plain character `c`.
fn lex_char_e(s: &str) -> Option<(usize, Option<char>)> {
    let c = s.chars().next()?;
    if c != '\\' {
        return Some((c.len_utf8(), Some(c)));
    }
    let r = &s[1..];
    let e = r.chars().next()?;
    let n = if "abfnrtv\\\"'".contains(e) {
        1
    } else if e == '^' {
        match r[1..].chars().next() {
            Some(d) if ('@'..='_').contains(&d) => 2,
            _ => return None,
        }
    } else if e.is_ascii_digit() || ((e == 'o' || e == 'x' || e == 'X' || e == 'O') && r.len() > 1) {
        let (radix, skip) = match e {
            'o' | 'O' => (8, 1),
            'x' | 'X' => (16, 1),
            _ => (10, 0),
        };
        let d = digits_len(&r[skip..], radix);
        if d == 0 {
            return None;
        }
        let v = u64::from_str_radix(&r[skip..skip + d], radix).unwrap_or(u64::MAX);
        if v > 0x10FFFF {
            return None;
        }
        skip + d
    } else {
        const ASCII: &[&str] = &[
            "SOH", "SO", "NUL", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "HT", "LF", "VT", "FF", "CR", "SI", "DLE", "DC1",
            "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US", "SP", "DEL",
        ];
        ASCII.iter().find(|a| r.starts_with(*a))?.len()
    };
    Some((1 + n, None))
}

/// `lexLitChar` for a character literal: its length.
fn lex_char_lit(s: &str) -> Option<usize> {
    let (n, c) = lex_char_e(&s[1..])?;
    if c == Some('\'') {
        return None;
    }
    if s[1 + n..].starts_with('\'') {
        Some(n + 2)
    } else {
        None
    }
}

/// `lexString`: the length of a string literal.
fn lex_string(s: &str) -> Option<usize> {
    let mut p = 1;
    loop {
        let r = &s[p..];
        if r.starts_with("\\&") {
            p += 2;
            continue;
        }
        if r.starts_with('\\') && r[1..].chars().next().is_some_and(is_space) {
            let after = r[1..].trim_start_matches(is_space);
            if !after.starts_with('\\') {
                return None;
            }
            p += r.len() - after.len() + 1;
            continue;
        }
        let (n, c) = lex_char_e(r)?;
        p += n;
        if c == Some('"') {
            return Some(p);
        }
    }
}

fn is_upper(c: char) -> bool {
    crate::lexer::is_large(c)
}

/// `glue`: join tokens into qualified names, backquoted operators, tuples
/// and CPP lines.
fn glue(toks: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let s = &toks[i];
        if s == "`" {
            // `varid` as an operator: glue the rest first
            let rest = glue(toks[i + 1..].to_vec());
            if rest.len() >= 2 && rest[1] == "`" {
                out.push(format!("`{}`", rest[0]));
                out.extend(glue(rest[2..].to_vec()));
            } else {
                out.push("`".to_string());
                out.extend(rest);
            }
            return out;
        }
        if s.chars().next().is_some_and(is_upper) && i + 2 < toks.len() && toks[i + 1] == "." {
            // a qualified name
            let mut v = vec![format!("{}.{}", s, toks[i + 2])];
            v.extend(toks[i + 3..].iter().cloned());
            out.extend(glue(v));
            return out;
        }
        if s.len() >= 2 && s.chars().all(|c| c == '-') {
            let mut j = i + 1;
            let mut com = s.clone();
            while j < toks.len() && !toks[j].contains('\n') {
                com.push_str(&toks[j]);
                j += 1;
            }
            out.push(com);
            i = j;
            continue;
        }
        if s == "(" {
            let mut j = i + 1;
            while j < toks.len() && toks[j] == "," {
                j += 1;
            }
            if j < toks.len() && toks[j] == ")" {
                out.push(format!("({})", ",".repeat(j - i - 1)));
                i = j + 1;
            } else {
                out.push("(".to_string());
                i += 1;
            }
            continue;
        }
        if s == "[" && toks.get(i + 1).is_some_and(|t| t == "]") {
            out.push("[]".to_string());
            i += 2;
            continue;
        }
        if s == "\n" && toks.get(i + 1).is_some_and(|t| t == "#") {
            out.push("\n".to_string());
            let mut j = i + 2;
            let mut line = "#".to_string();
            while j < toks.len() && !toks[j].contains('\n') {
                line.push_str(&toks[j]);
                j += 1;
            }
            out.push(line);
            i = j;
            continue;
        }
        out.push(s.clone());
        i += 1;
    }
    out
}

const KEYWORDS: &[&str] = &[
    "case", "class", "data", "default", "deriving", "do", "else", "forall", "if", "import", "in", "infix", "infixl", "infixr", "instance",
    "let", "module", "newtype", "of", "qualified", "then", "type", "where", "_", "foreign", "ccall", "as", "safe", "unsafe", "family",
];
const KEYGLYPHS: &[&str] = &["..", "::", "=", "\\", "|", "<-", "->", "@", "~", "=>", "[", "]"];

fn is_tuple_tail(t: &str) -> bool {
    t.trim_start_matches(',') == ")"
}

fn classify(s: &str) -> TokenType {
    use TokenType::*;
    let h = match s.chars().next() {
        None => return Space,
        Some(h) => h,
    };
    if is_space(h) {
        Space
    } else if s.chars().all(|c| c == '-') || (s.starts_with("--") && s.chars().any(is_space)) || s.starts_with("{-") {
        Comment
    } else if KEYWORDS.contains(&s) {
        Keyword
    } else if KEYGLYPHS.contains(&s) {
        Keyglyph
    } else if s.len() == 1 && ";{}(),".contains(h) {
        Layout
    } else if is_upper(h) || s == "[]" || (h == '(' && is_tuple_tail(&s[1..])) {
        Conid
    } else if h == '#' {
        Cpp
    } else if is_lower(h) {
        Varid
    } else if "!#$%&*+./<=>?@\\^|-~".contains(h) || h == '`' {
        Varop
    } else if h == ':' {
        Conop
    } else if h == '"' {
        String
    } else if h == '\'' {
        Char
    } else if h.is_ascii_digit() {
        Number
    } else {
        Error
    }
}

/// `markDefs`: a variable at the start of a line is a definition.
fn mark_defs(toks: Vec<(TokenType, String)>) -> Vec<(TokenType, String)> {
    let mut out = Vec::with_capacity(toks.len());
    let mut line_start = true;
    let mut i = 0;
    while i < toks.len() {
        let (t, s) = &toks[i];
        if line_start {
            line_start = false;
            if *t == TokenType::Varid {
                out.push((TokenType::Definition, s.clone()));
                i += 1;
                continue;
            }
            if *t == TokenType::Varop && s == ">" {
                if let (Some((TokenType::Space, sp)), Some((TokenType::Varid, d))) = (toks.get(i + 1), toks.get(i + 2)) {
                    if sp == " " {
                        out.push((TokenType::Varop, ">".to_string()));
                        out.push((TokenType::Space, " ".to_string()));
                        out.push((TokenType::Definition, d.clone()));
                        i += 3;
                        continue;
                    }
                }
            }
        }
        if *t == TokenType::Space && s == "\n" {
            line_start = true;
        }
        out.push((*t, s.clone()));
        i += 1;
    }
    out
}
