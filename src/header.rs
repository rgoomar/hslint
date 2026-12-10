//! Reading the file-header pragmas (`LANGUAGE`, `OPTIONS_GHC`), as GHC's
//! `getOptions` and `parseDynamicFilePragma` do, and computing the
//! extensions a file is parsed with.

use crate::exts::{extension_implies, read_extension, Ext, ExtFlags, ExtSet, Language};

/// The flags found in the header of a file, in order.
pub fn header_flags(src: &str) -> Vec<String> {
    header_flags_at(src).into_iter().map(|x| x.0).collect()
}

/// A header flag, with the span GHC gives it.
#[derive(Clone, Debug)]
pub struct HeaderFlag {
    pub arg: String,
    /// The byte offsets of the start and end of the flag's span.
    pub off: usize,
    pub end: usize,
    /// Whether it came from a `LANGUAGE` pragma (rather than `OPTIONS_GHC`).
    pub from_language: bool,
}

/// Drop the origin of header flags.
fn untag(xs: Vec<HeaderFlag>) -> Vec<(String, usize)> {
    xs.into_iter().map(|h| (h.arg, h.off)).collect()
}

/// An error reading a header pragma: the GHC code, the message and the
/// byte offset it is reported at.
pub struct HeaderError {
    pub code: u32,
    pub msg: String,
    pub off: usize,
}

/// The header flags, each with the byte offset GHC reports it at.
pub fn header_flags_at(src: &str) -> Vec<(String, usize)> {
    untag(header_flags_checked(src).0)
}

/// The header flags up to the first pragma GHC cannot read, and that error.
pub fn header_flags_checked(src: &str) -> (Vec<HeaderFlag>, Option<HeaderError>) {
    let b = src.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    loop {
        // skip whitespace and comments
        loop {
            while let Some(c) = src[i..].chars().next().filter(|c| crate::lexer::is_white(*c)) {
                i += c.len_utf8();
            }
            if b[i..].starts_with(b"--") {
                // a line comment only if not followed by a symbol
                let mut j = i + 2;
                while j < b.len() && b[j] == b'-' {
                    j += 1;
                }
                let is_comment = j >= b.len() || {
                    let c = src[j..].chars().next().unwrap_or('\n');
                    c == '\n' || !"!#$%&*+./<=>?@\\^|-~:".contains(c)
                };
                if is_comment {
                    while i < b.len() && b[i] != b'\n' {
                        i += 1;
                    }
                    continue;
                }
            }
            if b[i..].starts_with(b"{-") && !b[i..].starts_with(b"{-#") {
                i = skip_nested(b, i);
                continue;
            }
            if b[i..].starts_with(b"#!") && (i == 0 || b[i - 1] == b'\n') {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            break;
        }
        if !b[i..].starts_with(b"{-#") {
            return (out, None);
        }
        // pragma name, after `$whitechar*`
        let mut j = i + 3;
        while let Some(c) = src[j..].chars().next().filter(|c| crate::lexer::is_whitechar(*c)) {
            j += c.len_utf8();
        }
        let ns = j;
        while j < b.len() && ((b[j] as char).is_ascii_alphanumeric() || b[j] == b'_') {
            j += 1;
        }
        let name = src[ns..j].to_ascii_lowercase();
        if name == "language" {
            // `parseLanguage`: constructor names separated by commas
            match language_items(src, i, j) {
                Ok((items, after)) => {
                    out.extend(items);
                    i = after;
                    continue;
                }
                Err(off) => {
                    let msg = "Cannot parse LANGUAGE pragma\nExpecting comma-separated list of language options,\neach starting with a capital letter\n  E.g. {-# LANGUAGE TemplateHaskell, GADTs #-}";
                    return (out, Some(HeaderError { code: 68686, msg: msg.to_string(), off }));
                }
            }
        }
        let end = match src[j..].find("#-}") {
            Some(e) => j + e,
            None => return (out, None),
        };
        // `lex_string_prag` reads with `alexGetChar`, which keeps only the
        // class of a character outside ASCII
        let body: String = src[j..end].chars().map(crate::lexer::squash_char).collect();
        let body = body.as_str();
        match name.as_str() {
            "options_ghc" | "options" => {
                match to_args(body, 0) {
                    Some(args) => {
                        // offsets in the squashed text are character indices
                        let offs: Vec<usize> = src[j..end].char_indices().map(|(k, _)| j + k).chain(std::iter::once(end)).collect();
                        let at = |k: usize| offs.get(k).copied().unwrap_or(end);
                        out.extend(args.into_iter().map(|(arg, off, e)| HeaderFlag { arg, off: at(off), end: at(e), from_language: false }))
                    }
                    None => {
                        let msg = format!(
                            "Error while parsing OPTIONS_GHC pragma.\nExpecting whitespace-separated list of GHC options.\n  E.g. {{-# OPTIONS_GHC -Wall -O2 #-}}\nInput was: {}",
                            crate::pretty::ppr::show_string(body)
                        );
                        return (out, Some(HeaderError { code: 24342, msg, off: j }));
                    }
                }
                i = end + 3;
            }
            "include" | "options_haddock" => {
                i = end + 3;
            }
            _ => {
                // Known pragmas that are tokens end the header; unknown
                // pragmas are comments.
                const TOKENS: &[&str] = &[
                    "rules", "inline", "inlinable", "inlineable", "notinline", "noinline", "opaque", "specialize",
                    "specialise", "source", "warning", "deprecated", "scc", "unpack", "nounpack", "ann", "minimal",
                    "overlaps", "overlappable", "overlapping", "incoherent", "ctype", "complete", "column", "line",
                ];
                if TOKENS.contains(&name.as_str()) {
                    return (out, None);
                }
                i = skip_nested(b, i);
            }
        }
    }
}

/// The items of a LANGUAGE pragma whose name ends at `j` (the pragma starts
/// at `start`), and the offset after it; or the offset of the token GHC
/// fails at.
fn language_items(src: &str, start: usize, j: usize) -> Result<(Vec<HeaderFlag>, usize), usize> {
    let b = src.as_bytes();
    let mut p = j;
    let mut last_tok = start;
    let mut items = Vec::new();
    // `None` where a comment does not end, which GHC's lexer fails on
    let skip = |mut p: usize| -> Option<usize> {
        loop {
            while let Some(c) = src[p..].chars().next().filter(|c| crate::lexer::is_white(*c)) {
                p += c.len_utf8();
            }
            if b[p..].starts_with(b"--") && !b[p..].starts_with(b"--}") {
                let mut q = p + 2;
                while q < b.len() && b[q] == b'-' {
                    q += 1;
                }
                let c = src[q..].chars().next().unwrap_or('\n');
                if c == '\n' || !"!#$%&*+./<=>?@\\^|-~:".contains(c) {
                    while p < b.len() && b[p] != b'\n' {
                        p += 1;
                    }
                    continue;
                }
            }
            if b[p..].starts_with(b"{-") && !b[p..].starts_with(b"{-#") {
                p = nested_end(b, p)?;
                continue;
            }
            // unknown and ignored pragmas are comments
            if b[p..].starts_with(b"{-#") && pragma_token(src, p).is_none() {
                p = nested_end(b, p)?;
                continue;
            }
            return Some(p);
        }
    };
    // where GHC puts the token at `p`: a pragma that reads its text starts
    // after its name. Such a pragma without its `#-}` makes the lexer fail,
    // and the stream ends at the last token.
    let token_at = |p: usize, last_tok: usize| -> usize {
        match pragma_token(src, p) {
            Some((name, end)) if matches!(name.as_str(), "options" | "options_ghc" | "options_haddock" | "include") => {
                if src[end..].contains("#-}") {
                    end
                } else {
                    last_tok
                }
            }
            _ => p,
        }
    };
    // the offset of an identifier or special token GHC's `option_prags`
    // state can lex here, or `None`
    let ident_end = |p: usize| -> Option<usize> {
        let mut q = p;
        let mut it = src[p..].chars();
        let c = it.next()?;
        if !(c.is_alphabetic() || c == '_') {
            return None;
        }
        q += c.len_utf8();
        for c in it {
            if c.is_alphanumeric() || c == '_' || c == '\'' || c == '.' {
                q += c.len_utf8();
            } else {
                break;
            }
        }
        Some(q)
    };
    loop {
        p = match skip(p) {
            Some(p) => p,
            None => return Err(last_tok),
        };
        // a constructor name
        match ident_end(p) {
            Some(q) => {
                let word = &src[p..q];
                let is_conid = word.chars().next().is_some_and(|c| c.is_uppercase()) && !word.contains('.');
                if !is_conid {
                    return Err(p);
                }
                items.push(HeaderFlag { arg: format!("-X{}", word), off: p, end: q, from_language: true });
                last_tok = p;
                p = q;
            }
            None => {
                // the end of the input is the EOF token; `}' fails as no
                // layout context is open
                let lexable = p >= b.len() || b[p..].starts_with(b"#-}") || b[p..].starts_with(b"{-#") || b"()[],;`{".contains(&b[p]);
                return Err(if lexable { token_at(p, last_tok) } else { last_tok });
            }
        }
        p = match skip(p) {
            Some(p) => p,
            None => return Err(last_tok),
        };
        if b[p..].starts_with(b"#-}") {
            return Ok((items, p + 3));
        }
        if p < b.len() && b[p] == b',' {
            last_tok = p;
            p += 1;
            continue;
        }
        let lexable = p >= b.len() || ident_end(p).is_some() || b[p..].starts_with(b"{-#") || b"()[];`{".contains(&b[p]);
        return Err(if lexable { token_at(p, last_tok) } else { last_tok });
    }
}

/// The pragma at `p` (which starts with `{-#`) if GHC's lexer makes it a
/// token: its lower-case name and the offset after the name.
fn pragma_token(src: &str, p: usize) -> Option<(String, usize)> {
    if !src[p..].starts_with("{-#") {
        return None;
    }
    const KNOWN: &[&str] = &[
        "options", "options_ghc", "options_haddock", "language", "include", "line", "rules", "inline", "inlinable",
        "inlineable", "notinline", "noinline", "opaque", "specialize", "specialise", "source", "warning", "deprecated",
        "scc", "unpack", "nounpack", "ann", "minimal", "overlaps", "overlappable", "overlapping", "incoherent", "ctype",
        "complete", "column",
    ];
    let rest = &src[p + 3..];
    let ns = p + 3 + rest.chars().take_while(|c| crate::lexer::is_whitechar(*c)).map(char::len_utf8).sum::<usize>();
    let mut e = ns;
    for c in src[ns..].chars() {
        if c.is_alphanumeric() || c == '_' {
            e += c.len_utf8();
        } else {
            break;
        }
    }
    let name = src[ns..e].to_lowercase();
    if KNOWN.contains(&name.as_str()) {
        Some((name, e))
    } else {
        None
    }
}

/// The end of the nested comment at `i`, if it ends.
fn nested_end(b: &[u8], i: usize) -> Option<usize> {
    let mut depth = 0;
    let mut i = i;
    while i < b.len() {
        if b[i..].starts_with(b"{-") {
            depth += 1;
            i += 2;
        } else if b[i..].starts_with(b"-}") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return Some(i);
            }
        } else {
            i += 1;
        }
    }
    None
}

fn skip_nested(b: &[u8], mut i: usize) -> usize {
    let mut depth = 0;
    while i < b.len() {
        if b[i..].starts_with(b"{-") {
            depth += 1;
            i += 2;
        } else if b[i..].starts_with(b"-}") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    i
}

/// GHC's `toArgs`: the arguments of an `OPTIONS_GHC` pragma whose text
/// starts at byte offset `base`, each with the offsets of its span.
fn to_args(s: &str, base: usize) -> Option<Vec<(String, usize, usize)>> {
    let skip = |p: usize| p + s[p..].len() - s[p..].trim_start_matches(is_hs_space).len();
    let mut out = Vec::new();
    let mut p = skip(0);
    if s[p..].starts_with('[') {
        // `readAsList`
        p = skip(p + 1);
        if s[p..].starts_with(']') && s[p + 1..].chars().all(is_hs_space) {
            return Some(out);
        }
        loop {
            p = skip(p);
            let (arg, e) = read_hs_string(s, p)?;
            out.push((arg, base + p, base + e));
            p = skip(e);
            if s[p..].starts_with(',') {
                p += 1;
                continue;
            }
            if s[p..].starts_with(']') && s[p + 1..].chars().all(is_hs_space) {
                return Some(out);
            }
            return None;
        }
    }
    // `toArgs'`
    let space_after = |e: usize| s[e..].chars().next().is_none_or(is_hs_space);
    loop {
        p = skip(p);
        if p >= s.len() {
            return Some(out);
        }
        if s[p..].starts_with('"') {
            let (arg, e) = read_hs_string(s, p)?;
            if !space_after(e) {
                return None;
            }
            out.push((arg, base + p, base + e));
            p = e;
            continue;
        }
        let q = s[p..].find(|c: char| is_hs_space(c) || c == '"').map_or(s.len(), |q| p + q);
        if s[q..].starts_with('"') {
            // the quotes are kept inside an argument
            let (part, e) = read_hs_string(s, q)?;
            if !space_after(e) {
                return None;
            }
            out.push((format!("{}{}", &s[p..q], crate::cpp::hs_show_string(&part)), base + p, base + e));
            p = e;
        } else {
            out.push((s[p..q].to_string(), base + p, base + q));
            p = q;
        }
    }
}

/// `reads :: ReadS String` on the string literal at `p`: its value and end.
fn read_hs_string(s: &str, p: usize) -> Option<(String, usize)> {
    const NAMES: &[(&str, u32)] = &[
        ("NUL", 0), ("SOH", 1), ("STX", 2), ("ETX", 3), ("EOT", 4), ("ENQ", 5), ("ACK", 6), ("BEL", 7), ("BS", 8), ("HT", 9),
        ("LF", 10), ("VT", 11), ("FF", 12), ("CR", 13), ("SO", 14), ("SI", 15), ("DLE", 16), ("DC1", 17), ("DC2", 18),
        ("DC3", 19), ("DC4", 20), ("NAK", 21), ("SYN", 22), ("ETB", 23), ("CAN", 24), ("EM", 25), ("SUB", 26), ("ESC", 27),
        ("FS", 28), ("GS", 29), ("RS", 30), ("US", 31), ("SP", 32), ("DEL", 127),
    ];
    let mut it = s[p..].char_indices().peekable();
    if it.next()?.1 != '"' {
        return None;
    }
    let mut out = String::new();
    while let Some((i, c)) = it.next() {
        match c {
            '"' => return Some((out, p + i + 1)),
            '\\' => {
                let (k, d) = it.next()?;
                let rest = &s[p + k..];
                match d {
                    'a' => out.push('\x07'),
                    'b' => out.push('\x08'),
                    'f' => out.push('\x0c'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'v' => out.push('\x0b'),
                    '\\' | '"' | '\'' => out.push(d),
                    '&' => {}
                    '^' => {
                        let (_, e) = it.next()?;
                        if !('@'..='_').contains(&e) {
                            return None;
                        }
                        out.push(char::from_u32(e as u32 - 64)?);
                    }
                    c if is_hs_space(c) => {
                        // a gap
                        loop {
                            let (_, e) = it.next()?;
                            if e == '\\' {
                                break;
                            }
                            if !is_hs_space(e) {
                                return None;
                            }
                        }
                    }
                    '0'..='9' | 'o' | 'x' => {
                        let (radix, digits) = match d {
                            'o' => (8, &rest[1..]),
                            'x' => (16, &rest[1..]),
                            _ => (10, rest),
                        };
                        let n = digits.chars().take_while(|c| c.is_digit(radix)).count();
                        if n == 0 {
                            return None;
                        }
                        let v = u32::from_str_radix(&digits[..n], radix).ok().filter(|v| *v <= 0x10FFFF)?;
                        out.push(char::from_u32(v).unwrap_or('\u{FFFD}'));
                        for _ in 0..n - if d == 'o' || d == 'x' { 0 } else { 1 } {
                            it.next();
                        }
                    }
                    _ => {
                        let (name, v) = NAMES.iter().filter(|(n, _)| rest.starts_with(n)).max_by_key(|(n, _)| n.len())?;
                        out.push(char::from_u32(*v)?);
                        for _ in 1..name.len() {
                            it.next();
                        }
                    }
                }
            }
            c => out.push(c),
        }
    }
    None
}

/// GHC's panic for a response file in a pragma.
/// GHC's panic for a response file (`@file`) in `OPTIONS_GHC`.
pub fn panic_no_arg() -> String {
    let version = if crate::ghc::is_914() { "9.14.1" } else { "9.12.1" };
    format!("panic! (the 'impossible' happened)\n  GHC version {}:\n\tprocessArgs: no arg yet\n\nPlease report this as a GHC bug:  https://www.haskell.org/ghc/reportabug\n", version)
}

/// The extension settings HLint parses with before reading the file.
#[derive(Clone, Debug)]
pub struct BaseFlags {
    pub language: Option<Language>,
    pub enabled: Vec<Ext>,
    pub disabled: Vec<Ext>,
    initial_mods: Vec<(bool, Ext)>,
    initial_exts: ExtSet,
}

impl BaseFlags {
    pub fn new(language: Option<Language>, enabled: Vec<Ext>, disabled: Vec<Ext>) -> Self {
        let mut mods = Vec::with_capacity(enabled.len() + disabled.len() + 32);
        for e in &enabled {
            mods.push((true, *e));
            for &x in extension_implies(*e).0 {
                mods.push((true, x));
            }
        }
        for e in &disabled {
            mods.push((false, *e));
            for &x in extension_implies(*e).1 {
                mods.push((false, x));
            }
        }
        let ef = ExtFlags { language, mods: mods.clone() };
        let initial_exts = ef.flatten();
        BaseFlags { language, enabled, disabled, initial_mods: mods, initial_exts }
    }

    /// `withExtensions (concatMap impliedEnables enable) (concatMap impliedDisables disable)`
    #[inline]
    pub fn initial(&self) -> ExtFlags {
        ExtFlags { language: None, mods: self.initial_mods.clone() }
    }
}

fn set_ext(flags: &mut ExtFlags, e: Ext) {
    flags.mods.push((true, e));
    let (on, off) = crate::exts::extension_implies_ordered(e);
    // `foldr ($) (xopt_set dflags f) deps`: off in reverse, then on in reverse.
    for &x in off.iter().rev() {
        flags.mods.push((false, x));
    }
    for &x in on.iter().rev() {
        set_ext(flags, x);
    }
}

/// The result of reading a file's header.
pub struct FileFlags {
    pub exts: ExtSet,
    pub flags: ExtFlags,
}

/// Apply the header flags of a file on top of the base flags. Returns an
/// error message for an unsupported extension.
pub fn file_flags(base: &BaseFlags, header: &[String]) -> Result<FileFlags, String> {
    let at: Vec<HeaderFlag> = header.iter().map(|h| HeaderFlag { arg: h.clone(), off: 0, end: 0, from_language: true }).collect();
    file_flags_at(base, &at).map_err(|e| match e {
        FlagError::Unsupported(m, _) => m,
        FlagError::Usage(xs) => xs.iter().map(|x| x.0.clone()).collect::<Vec<_>>().join("\n"),
        FlagError::Panic => panic_no_arg(),
    })
}

/// An error in the header flags.
pub enum FlagError {
    /// An unsupported extension, at an offset.
    Unsupported(String, usize),
    /// Errors in the flags (`processArgs`): each message, with the start
    /// and end offsets of the flag.
    Usage(Vec<(String, usize, usize)>),
    /// A response file (`@file`) that cannot be read, on which GHC panics.
    Panic,
}

/// As `file_flags`, with the offset of a bad flag.
pub fn file_flags_at(base: &BaseFlags, header: &[HeaderFlag]) -> Result<FileFlags, FlagError> {
    if header.is_empty() {
        return Ok(FileFlags {
            exts: base.initial_exts,
            flags: ExtFlags { language: base.language, mods: base.initial_mods.clone() },
        });
    }
    use crate::ghcflags::{dynamic_flags, OptKind};
    let mut flags = base.initial();
    // `combineSafeFlags`; `None` is `Sf_Ignore`
    let mut safe_mode: Option<Option<&str>> = None;
    let mut errs: Vec<(String, usize, usize)> = Vec::new();
    let mut k = 0;
    while k < header.len() {
        let h = &header[k];
        k += 1;
        let err = |msg: String| (msg, h.off, h.end);
        let arg = h.arg.as_str();
        if let Some(x) = arg.strip_prefix("-X") {
            if let Some(l) = Language::read(x) {
                flags.language = Some(l);
                continue;
            }
            if let Some(e) = read_extension(x) {
                // JavaScriptFFI is only supported on the JavaScript and
                // Wasm backends (`checkExtension` on LANGUAGE pragmas)
                if e == Ext::JavaScriptFFI && h.from_language {
                    return Err(FlagError::Unsupported(format!("Unsupported extension: {}", x), h.off));
                }
                set_ext(&mut flags, e);
                continue;
            }
            if let Some(n) = x.strip_prefix("No") {
                if let Some(e) = read_extension(n) {
                    flags.mods.push((false, e));
                    continue;
                }
            }
            if matches!(x, "Safe" | "Trustworthy" | "Unsafe") {
                match safe_mode {
                    None => safe_mode = Some(Some(x)),
                    Some(None) => {}
                    Some(Some(a)) if a == x => {}
                    Some(Some(a)) => errs.push(err(format!("Incompatible Safe Haskell flags! ({}, {})", a, x))),
                }
                continue;
            }
            if h.from_language {
                return Err(FlagError::Unsupported(format!("Unsupported extension: {}", x), h.off));
            }
        }
        match arg {
            "-cpp" => {
                set_ext(&mut flags, Ext::Cpp);
                continue;
            }
            "-fglasgow-exts" => {
                for e in GLASGOW_EXTS {
                    set_ext(&mut flags, *e);
                }
                continue;
            }
            "-fno-glasgow-exts" => {
                for e in GLASGOW_EXTS {
                    flags.mods.push((false, *e));
                }
                continue;
            }
            "-fno-safe-haskell" => {
                safe_mode = Some(None);
                continue;
            }
            _ => {}
        }
        // a response file: reading it fails for want of a location for the
        // error, as no argument has been set yet
        if let Some(f) = arg.strip_prefix('@') {
            if std::fs::read(f).is_err() {
                return Err(FlagError::Panic);
            }
            continue;
        }
        // `processArgs`: other flags only matter for their errors, and
        // anything unknown is left over
        let Some(a) = arg.strip_prefix('-') else { continue };
        let mut best: Option<(usize, OptKind, &str)> = None;
        for (name, kind) in dynamic_flags() {
            let Some(rest) = a.strip_prefix(name) else { continue };
            let ok = match kind {
                OptKind::NoArg | OptKind::SepArg => rest.is_empty(),
                _ => true,
            };
            let rest = rest.trim_matches(is_hs_space);
            if ok && best.is_none_or(|b| rest.chars().count() < b.0) {
                best = Some((rest.chars().count(), *kind, rest));
            }
        }
        let Some((_, kind, rest)) = best else { continue };
        let rest_no_eq = rest.strip_prefix('=').unwrap_or(rest);
        let missing = || format!("missing argument for flag: {}", arg);
        match kind {
            OptKind::NoArg | OptKind::OptPrefix | OptKind::AnySuffix => {}
            OptKind::HasArg if !rest_no_eq.is_empty() => {}
            OptKind::HasArg | OptKind::SepArg => {
                if k < header.len() {
                    k += 1;
                } else {
                    errs.push(err(missing()));
                }
            }
            OptKind::Prefix => {
                if rest_no_eq.is_empty() {
                    errs.push(err(missing()));
                }
            }
            OptKind::OptIntSuffix | OptKind::IntSuffix => {
                if !(kind == OptKind::OptIntSuffix && rest.is_empty()) {
                    match parse_hs_int(rest_no_eq) {
                        None => errs.push(err(format!("malformed integer argument in {}", arg))),
                        Some(n) if n <= 0 && a.starts_with('j') && kind == OptKind::OptIntSuffix => {
                            errs.push(err("Syntax: -j[n] where n > 0".to_string()))
                        }
                        Some(_) => {}
                    }
                }
            }
            OptKind::Word64Suffix => {
                if !rest_no_eq.chars().all(|c| c.is_ascii_digit()) || rest_no_eq.is_empty() {
                    errs.push(err(format!("malformed natural argument in {}", arg)));
                }
            }
            OptKind::FloatSuffix => {
                if parse_hs_float(rest_no_eq).is_none() {
                    errs.push(err(format!("malformed float argument in {}", arg)));
                }
            }
        }
    }
    if !errs.is_empty() {
        return Err(FlagError::Usage(errs));
    }
    // lang_set to the command line's language
    flags.language = base.language;
    Ok(FileFlags { exts: flags.flatten(), flags })
}

/// Haskell's `isSpace`.
fn is_hs_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c' | '\x0b' | '\u{a0}') || (!c.is_ascii() && c.is_whitespace())
}

/// `reads :: ReadS Int` with nothing left over.
fn parse_hs_int(s: &str) -> Option<i64> {
    let (neg, t) = match s.strip_prefix('-') {
        Some(t) => (true, t),
        None => (false, s),
    };
    let lower = t.to_ascii_lowercase();
    let v = if let Some(h) = lower.strip_prefix("0x") {
        i64::from_str_radix(h, 16).ok()?
    } else if let Some(o) = lower.strip_prefix("0o") {
        i64::from_str_radix(o, 8).ok()?
    } else {
        if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        t.parse::<i64>().unwrap_or(i64::MAX)
    };
    Some(if neg { -v } else { v })
}

/// `reads :: ReadS Double` with nothing left over.
fn parse_hs_float(s: &str) -> Option<f64> {
    let t = s.strip_prefix('-').unwrap_or(s);
    let digits = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit());
    let (mant, exp) = match t.find(['e', 'E']) {
        Some(i) => (&t[..i], Some(&t[i + 1..])),
        None => (t, None),
    };
    let mant_ok = match mant.split_once('.') {
        Some((a, b)) => digits(a) && digits(b),
        None => digits(mant),
    };
    let exp_ok = exp.is_none_or(|e| digits(e.strip_prefix(['-', '+']).unwrap_or(e)));
    if mant_ok && exp_ok || matches!(t, "NaN" | "Infinity") {
        s.parse::<f64>().ok().or(Some(0.0))
    } else {
        None
    }
}

pub fn glasgow_exts() -> &'static [Ext] {
    GLASGOW_EXTS
}

const GLASGOW_EXTS: &[Ext] = &[
    Ext::ConstrainedClassMethods,
    Ext::DeriveDataTypeable,
    Ext::DeriveFoldable,
    Ext::DeriveFunctor,
    Ext::DeriveGeneric,
    Ext::DeriveTraversable,
    Ext::EmptyDataDecls,
    Ext::ExistentialQuantification,
    Ext::ExplicitNamespaces,
    Ext::FlexibleContexts,
    Ext::FlexibleInstances,
    Ext::ForeignFunctionInterface,
    Ext::FunctionalDependencies,
    Ext::GeneralizedNewtypeDeriving,
    Ext::ImplicitParams,
    Ext::KindSignatures,
    Ext::LiberalTypeSynonyms,
    Ext::MagicHash,
    Ext::MultiParamTypeClasses,
    Ext::ParallelListComp,
    Ext::PatternGuards,
    Ext::PostfixOperators,
    Ext::RankNTypes,
    Ext::RecursiveDo,
    Ext::ScopedTypeVariables,
    Ext::StandaloneDeriving,
    Ext::TypeOperators,
    Ext::TypeSynonymInstances,
    Ext::UnboxedTuples,
    Ext::UnicodeSyntax,
    Ext::UnliftedFFITypes,
];
