//! Reading the file-header pragmas (`LANGUAGE`, `OPTIONS_GHC`), as GHC's
//! `getOptions` and `parseDynamicFilePragma` do, and computing the
//! extensions a file is parsed with.

use crate::exts::{extension_implies, read_extension, Ext, ExtFlags, ExtSet, Language};

/// The flags found in the header of a file, in order.
pub fn header_flags(src: &str) -> Vec<String> {
    header_flags_at(src).into_iter().map(|x| x.0).collect()
}

/// The header flags, each with the byte offset GHC reports it at.
pub fn header_flags_at(src: &str) -> Vec<(String, usize)> {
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
            return out;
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
        let end = match src[j..].find("#-}") {
            Some(e) => j + e,
            None => return out,
        };
        let body = &src[j..end];
        match name.as_str() {
            "language" => {
                let body = blank_comments(body);
                let mut off = j;
                for e in body.split(',') {
                    let lead = e.len() - e.trim_start().len();
                    let e2 = e.trim();
                    if !e2.is_empty() {
                        out.push((format!("-X{}", e2), off + lead));
                    }
                    off += e.len() + 1;
                }
                i = end + 3;
            }
            "options_ghc" | "options" => {
                out.extend(to_args(body).into_iter().map(|a| (a, i)));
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
                    return out;
                }
                i = skip_nested(b, i);
            }
        }
    }
}

/// Replace the comments in a pragma body with spaces, keeping offsets.
fn blank_comments(body: &str) -> String {
    let b = body.as_bytes();
    let mut out = body.as_bytes().to_vec();
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"--") {
            let mut j = i + 2;
            while j < b.len() && b[j] == b'-' {
                j += 1;
            }
            let is_comment = j >= b.len() || {
                let c = body[j..].chars().next().unwrap_or('\n');
                c == '\n' || !"!#$%&*+./<=>?@\\^|-~:".contains(c)
            };
            if is_comment {
                while i < b.len() && b[i] != b'\n' {
                    out[i] = b' ';
                    i += 1;
                }
                continue;
            }
        }
        if b[i..].starts_with(b"{-") {
            let e = skip_nested(b, i).min(b.len());
            for x in &mut out[i..e] {
                if *x != b'\n' {
                    *x = b' ';
                }
            }
            i = e;
            continue;
        }
        i += 1;
    }
    // only ASCII bytes were replaced, so the result is valid UTF-8 again
    // once multi-byte characters inside comments are fully blanked
    String::from_utf8(out).unwrap_or_else(|_| body.to_string())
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
fn to_args(s: &str) -> Vec<String> {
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
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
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
    let at: Vec<(String, usize)> = header.iter().map(|h| (h.clone(), 0)).collect();
    file_flags_at(base, &at).map_err(|e| e.0)
}

/// As `file_flags`, with the offset of a bad flag.
pub fn file_flags_at(base: &BaseFlags, header: &[(String, usize)]) -> Result<FileFlags, (String, usize)> {
    let mut flags = base.initial();
    for (arg, off) in header {
        if let Some(x) = arg.strip_prefix("-X") {
            if let Some(l) = Language::read(x) {
                flags.language = Some(l);
                continue;
            }
            if let Some(e) = read_extension(x) {
                // JavaScriptFFI is only supported on the JavaScript and
                // Wasm backends
                if e == Ext::JavaScriptFFI {
                    return Err((format!("Unsupported extension: {}", x), *off));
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
                continue;
            }
            return Err((format!("Unsupported extension: {}", x), *off));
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
