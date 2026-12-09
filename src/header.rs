//! Reading the file-header pragmas (`LANGUAGE`, `OPTIONS_GHC`), as GHC's
//! `getOptions` and `parseDynamicFilePragma` do, and computing the
//! extensions a file is parsed with.

use crate::exts::{extension_implies, read_extension, Ext, ExtFlags, ExtSet, Language};

/// The flags found in the header of a file, in order.
pub fn header_flags(src: &str) -> Vec<String> {
    header_flags_at(src).into_iter().map(|x| x.0).collect()
}

/// A header flag: the flag, the byte offset GHC reports it at, and whether
/// it came from a `LANGUAGE` pragma (rather than `OPTIONS_GHC`).
pub type HeaderFlag = (String, usize, bool);

/// Drop the origin of header flags.
fn untag(xs: Vec<HeaderFlag>) -> Vec<(String, usize)> {
    xs.into_iter().map(|(a, b, _)| (a, b)).collect()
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
            while i < b.len() && (b[i] as char).is_ascii_whitespace() {
                i += 1;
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
        // pragma name
        let mut j = i + 3;
        while j < b.len() && (b[j] as char).is_ascii_whitespace() {
            j += 1;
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
        let body = &src[j..end];
        match name.as_str() {
            "options_ghc" | "options" => {
                match to_args(body) {
                    Some(args) => out.extend(args.into_iter().map(|a| (a, i, false))),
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
    let skip = |mut p: usize| -> usize {
        loop {
            while p < b.len() && (b[p] as char).is_ascii_whitespace() {
                p += 1;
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
                p = skip_nested(b, p);
                continue;
            }
            // unknown and ignored pragmas are comments
            if b[p..].starts_with(b"{-#") && pragma_token(src, p).is_none() {
                p = skip_nested(b, p);
                continue;
            }
            return p;
        }
    };
    // where GHC puts the token at `p`: a pragma that reads its text starts
    // after its name
    let token_at = |p: usize| -> usize {
        match pragma_token(src, p) {
            Some((name, end)) if matches!(name.as_str(), "options" | "options_ghc" | "options_haddock" | "include") => end,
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
        p = skip(p);
        // a constructor name
        match ident_end(p) {
            Some(q) => {
                let word = &src[p..q];
                let is_conid = word.chars().next().is_some_and(|c| c.is_uppercase()) && !word.contains('.');
                if !is_conid {
                    return Err(p);
                }
                items.push((format!("-X{}", word), p, true));
                last_tok = p;
                p = q;
            }
            None => {
                // the end of the input is the EOF token; `}' fails as no
                // layout context is open
                let lexable = p >= b.len() || b[p..].starts_with(b"#-}") || b[p..].starts_with(b"{-#") || b"()[],;`{".contains(&b[p]);
                return Err(if lexable { token_at(p) } else { last_tok });
            }
        }
        p = skip(p);
        if b[p..].starts_with(b"#-}") {
            return Ok((items, p + 3));
        }
        if p < b.len() && b[p] == b',' {
            last_tok = p;
            p += 1;
            continue;
        }
        let lexable = p >= b.len() || ident_end(p).is_some() || b[p..].starts_with(b"{-#") || b"()[];`{".contains(&b[p]);
        return Err(if lexable { token_at(p) } else { last_tok });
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
    let ns = p + 3 + (rest.len() - rest.trim_start().len());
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

/// GHC's `toArgs`: split an OPTIONS string into arguments.
/// GHC's `toArgs`: `None` for an unterminated string or a string not
/// followed by a space.
fn to_args(s: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut chars = s.chars().peekable();
    let mut has = false;
    while let Some(c) = chars.next() {
        if in_quote {
            if c == '\\' {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            } else if c == '"' {
                in_quote = false;
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quote = true;
            has = true;
        } else if c.is_whitespace() {
            if has || !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                has = false;
            }
        } else {
            cur.push(c);
        }
    }
    if in_quote {
        return None;
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    Some(out)
}

/// The extension settings HLint parses with before reading the file.
#[derive(Clone, Debug)]
pub struct BaseFlags {
    pub language: Option<Language>,
    pub enabled: Vec<Ext>,
    pub disabled: Vec<Ext>,
}

impl BaseFlags {
    /// `withExtensions (concatMap impliedEnables enable) (concatMap impliedDisables disable)`
    pub fn initial(&self) -> ExtFlags {
        let mut mods = Vec::new();
        for e in &self.enabled {
            mods.push((true, *e));
            for x in extension_implies(*e).0 {
                mods.push((true, x));
            }
        }
        for e in &self.disabled {
            mods.push((false, *e));
            for x in extension_implies(*e).1 {
                mods.push((false, x));
            }
        }
        ExtFlags { language: None, mods }
    }
}

fn set_ext(flags: &mut ExtFlags, e: Ext) {
    flags.mods.push((true, e));
    let (on, off) = extension_implies_ordered(e);
    // `foldr ($) (xopt_set dflags f) deps`: the deps are applied from the
    // last to the first.
    let mut deps: Vec<(bool, Ext)> = Vec::new();
    for x in on {
        deps.push((true, x));
    }
    for x in off {
        deps.push((false, x));
    }
    for (b, x) in deps.into_iter().rev() {
        if b {
            set_ext(flags, x);
        } else {
            flags.mods.push((false, x));
        }
    }
}

/// The implications of an extension in `impliedXFlags` order.
fn extension_implies_ordered(e: Ext) -> (Vec<Ext>, Vec<Ext>) {
    let mut on = Vec::new();
    let mut off = Vec::new();
    for (a, b, c) in crate::exts::IMPLIED_X_FLAGS.iter() {
        if *a == e {
            if *b {
                on.push(*c)
            } else {
                off.push(*c)
            }
        }
    }
    (on, off)
}

/// The result of reading a file's header.
pub struct FileFlags {
    pub exts: ExtSet,
    pub flags: ExtFlags,
}

/// Apply the header flags of a file on top of the base flags. Returns an
/// error message for an unsupported extension.
pub fn file_flags(base: &BaseFlags, header: &[String]) -> Result<FileFlags, String> {
    let at: Vec<HeaderFlag> = header.iter().map(|h| (h.clone(), 0, true)).collect();
    file_flags_at(base, &at).map_err(|e| match e {
        FlagError::Unsupported(m, _) => m,
        FlagError::Safe(xs) => xs.iter().map(|x| x.0.clone()).collect::<Vec<_>>().join("\n"),
    })
}

/// An error in the header flags.
pub enum FlagError {
    /// An unsupported extension, at an offset.
    Unsupported(String, usize),
    /// Incompatible Safe Haskell flags: each message, with the offset and
    /// length of the flag.
    Safe(Vec<(String, usize, usize)>),
}

/// As `file_flags`, with the offset of a bad flag.
pub fn file_flags_at(base: &BaseFlags, header: &[HeaderFlag]) -> Result<FileFlags, FlagError> {
    let mut flags = base.initial();
    // `combineSafeFlags`
    let mut safe_mode: Option<&str> = None;
    let mut safe_errs = Vec::new();
    for (arg, off, from_language) in header {
        if let Some(x) = arg.strip_prefix("-X") {
            if let Some(l) = Language::read(x) {
                flags.language = Some(l);
                continue;
            }
            if let Some(e) = read_extension(x) {
                // JavaScriptFFI is only supported on the JavaScript and
                // Wasm backends (`checkExtension` on LANGUAGE pragmas)
                if e == Ext::JavaScriptFFI && *from_language {
                    return Err(FlagError::Unsupported(format!("Unsupported extension: {}", x), *off));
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
                    None => safe_mode = Some(x),
                    Some(a) if a == x => {}
                    Some(a) => safe_errs.push((format!("Incompatible Safe Haskell flags! ({}, {})", a, x), *off, x.len())),
                }
                continue;
            }
            // an unknown flag in OPTIONS_GHC is left over and ignored
            if *from_language {
                return Err(FlagError::Unsupported(format!("Unsupported extension: {}", x), *off));
            }
        } else if arg == "-cpp" {
            set_ext(&mut flags, Ext::Cpp);
        } else if arg == "-fglasgow-exts" {
            for e in GLASGOW_EXTS {
                set_ext(&mut flags, *e);
            }
        } else if arg == "-fno-glasgow-exts" {
            for e in GLASGOW_EXTS {
                flags.mods.push((false, *e));
            }
        }
    }
    if !safe_errs.is_empty() {
        return Err(FlagError::Safe(safe_errs));
    }
    // lang_set to the command line's language
    flags.language = base.language;
    Ok(FileFlags { exts: flags.flatten(), flags })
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
