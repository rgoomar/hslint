//! Parsing a module the way HLint's `parseModuleEx` does: decode, read the
//! header pragmas, run the C preprocessor, parse, and resolve fixities.

use crate::ast::Module;
use crate::cpp::{run_cpp, CppOptions};
use crate::exts::{Ext, ExtFlags, ExtSet};
use crate::fixity::{apply_fixities_module_with_local, fixities_from_module, Fixity, FixityTable};
use crate::header::{file_flags_at, BaseFlags};
use crate::lexer::Comment;
use crate::parser;
use crate::span::{Loc, Span};

#[derive(Clone, Debug)]
pub enum CppMode {
    Simple,
    Cpphs(CppOptions),
}

#[derive(Clone, Debug)]
pub struct ParseFlags {
    pub cpp: CppMode,
    pub base: BaseFlags,
    /// Fixities, earlier ones winning.
    pub fixities: Vec<(String, Fixity)>,
    pub fixity_table: FixityTable,
}

/// A parsed module with everything the hints need.
pub struct ModuleEx {
    pub module: Module,
    pub comments: Vec<Comment>,
    pub files: Vec<std::sync::Arc<str>>,
    /// The extensions the file was parsed with.
    pub exts: ExtSet,
    pub ext_flags: ExtFlags,
    /// The extensions given on the command line and configuration.
    pub configured: Vec<Ext>,
}

impl ModuleEx {
    pub fn file_name(&self, span: &Span) -> &str {
        self.files.get(span.file as usize).map(|s| &**s).unwrap_or("")
    }

    /// The span of an idea, with the file name.
    pub fn ispan(&self, s: Span) -> crate::idea::ISpan {
        if !s.is_real() {
            return crate::idea::ISpan::unhelpful();
        }
        let file = self.files.get(s.file as usize).cloned().unwrap_or_else(|| std::sync::Arc::from(""));
        crate::idea::ISpan { file, sl: s.sl as i64, sc: s.sc as i64, el: s.el as i64, ec: s.ec as i64 }
    }
}

#[derive(Clone, Debug)]
pub struct ParseFailure {
    pub file: String,
    pub loc: Loc,
    /// The end of the error's span.
    pub end: Loc,
    pub msg: String,
    /// Several lines of context with a `>` marker.
    pub context: String,
    /// The error aborts the whole run, as an unlit error does in HLint.
    pub fatal: bool,
}

/// HLint's `context`: up to five lines around the error line.
pub fn error_context(line: u32, src: &str) -> String {
    let lines: Vec<&str> = crate::idea::haskell_lines(src);
    let mut padded: Vec<&str> = lines.clone();
    for _ in 0..5 {
        padded.push("");
    }
    let line = line as i64;
    let drop = (line - 3).max(0) as usize;
    let ticks_all = ["  ", "  ", "> ", "  ", "  "];
    let tick_drop = (3 - line).max(0) as usize;
    let ticks: Vec<&str> = ticks_all.iter().skip(tick_drop).copied().collect();
    let taken: Vec<&str> = padded.iter().skip(drop).take(5).copied().collect();
    let mut rows: Vec<String> = ticks.iter().zip(taken.iter()).map(|(t, l)| format!("{}{}", t, l)).collect();
    // dropWhile (all isSpace), dropWhileEnd (all isSpace)
    while rows.first().map(|r| r.trim().is_empty()).unwrap_or(false) {
        rows.remove(0);
    }
    while rows.last().map(|r| r.trim().is_empty()).unwrap_or(false) {
        rows.pop();
    }
    let mut s = String::new();
    for r in rows {
        s.push_str(&r);
        s.push('\n');
    }
    s
}

/// HLint's `decodeSource`: decode a file as UTF-8, reporting the first bad
/// byte (as `invalidUtf8Offset` finds it) when it is not valid.
pub fn decode_source(file: &str, bytes: &[u8]) -> Result<String, ParseFailure> {
    match std::str::from_utf8(bytes) {
        Ok(s) => Ok(s.to_string()),
        Err(_) => Err(invalid_utf8_failure(file, bytes)),
    }
}

/// Zero-copy version of `decode_source` that consumes owned `Vec<u8>`.
pub fn decode_source_owned(file: &str, bytes: Vec<u8>) -> Result<String, ParseFailure> {
    match String::from_utf8(bytes) {
        Ok(s) => Ok(s),
        Err(e) => Err(invalid_utf8_failure(file, e.as_bytes())),
    }
}

#[cold]
pub fn invalid_utf8_failure(file: &str, bytes: &[u8]) -> ParseFailure {
    let offset = invalid_utf8_offset(bytes);
    let before = &bytes[..offset];
    let line = before.iter().filter(|b| **b == b'\n').count() as u32 + 1;
    let line_start = before.iter().rposition(|b| *b == b'\n').map(|i| i + 1).unwrap_or(0);
    let col = lenient_decode(&bytes[line_start..offset]).chars().count() as u32 + 1;
    let lenient = lenient_decode(bytes);
    let msg = match bytes.get(offset) {
        Some(b) => format!("invalid UTF-8: cannot decode byte 0x{:02x}", b),
        None => "invalid UTF-8".to_string(),
    };
    ParseFailure { file: file.to_string(), loc: Loc::new(line, col), end: Loc::new(line, col), msg, context: error_context(line, &lenient), fatal: false }
}

/// HLint's `invalidUtf8Offset`: the first byte that does not start a
/// well-formed sequence (overlong forms and surrogates pass), or the length.
fn invalid_utf8_offset(bytes: &[u8]) -> usize {
    let n = bytes.len();
    let mut i = 0;
    while i < n {
        let len = match bytes[i] {
            0x00..=0x7F => 1,
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => return i,
        };
        if i + len > n || !bytes[i + 1..i + len].iter().all(|b| (0x80..0xC0).contains(b)) {
            return i;
        }
        i += len;
    }
    n
}

/// `decodeUtf8With lenientDecode`: each byte of a bad sequence becomes
/// U+FFFD.
fn lenient_decode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut rest = bytes;
    while !rest.is_empty() {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                break;
            }
            Err(e) => {
                let ok = e.valid_up_to();
                out.push_str(std::str::from_utf8(&rest[..ok]).unwrap());
                out.push('\u{FFFD}');
                rest = &rest[ok + 1..];
            }
        }
    }
    out
}

fn read_pragmas(base: &BaseFlags, file: &str, src: &str) -> Result<crate::header::FileFlags, ParseFailure> {
    let (h, herr) = crate::header::header_flags_checked(src);
    // a malformed header pragma is reported before the flags are checked
    if let Some(e) = herr {
        let (line, col) = offset_loc(src, e.off);
        return Err(ParseFailure {
            file: file.to_string(),
            loc: Loc::new(1, 1),
            end: Loc::new(1, 1),
            msg: ghc_error(file, line, col, e.code, &e.msg),
            context: src.to_string(),
            fatal: false,
        });
    }
    let r = file_flags_at(base, &h);
    r.map_err(|e| {
        let msg = match e {
            crate::header::FlagError::Panic => crate::header::panic_no_arg(),
            crate::header::FlagError::Unsupported(msg, off) => {
                let (line, col) = offset_loc(src, off);
                ghc_error(file, line, col, 46537, &msg)
            }
            crate::header::FlagError::Usage(errs) => {
                // GHC's `UsageError`: each error at its source span, then
                // the short usage
                let mut lines: Vec<String> = errs
                    .iter()
                    .map(|(msg, off, end)| {
                        let (line, col) = offset_loc(src, *off);
                        let (eline, ecol) = offset_loc(src, (*end).max(*off));
                        let span = if eline != line {
                            format!("({},{})-({},{})", line, col, eline, ecol.saturating_sub(1).max(1))
                        } else if ecol > col + 1 {
                            format!("{}:{}-{}", line, col, ecol - 1)
                        } else {
                            format!("{}:{}", line, col)
                        };
                        format!("{}:{}: {}", crate::idea::normalise(file), span, msg)
                    })
                    .collect();
                lines.push("Usage: For basic information, try the `--help' option.".to_string());
                lines.join("\n")
            }
        };
        ParseFailure { file: file.to_string(), loc: Loc::new(1, 1), end: Loc::new(1, 1), msg, context: src.to_string(), fatal: false }
    })
}

/// Parse a module from source text (already decoded).
pub fn parse_module_ex(flags: &ParseFlags, file: &str, src: &str) -> Result<ModuleEx, ParseFailure> {
    let src = src.strip_prefix('\u{FEFF}').unwrap_or(src);
    let mut ff = read_pragmas(&flags.base, file, src)?;
    let pre_owned: Option<String> = if ff.exts.has(Ext::Cpp) {
        let out = match &flags.cpp {
            CppMode::Simple => {
                let mut out = String::with_capacity(src.len());
                for (i, l) in src.split('\n').enumerate() {
                    if i > 0 {
                        out.push('\n');
                    }
                    if !l.trim_start().starts_with('#') {
                        out.push_str(l);
                    }
                }
                out
            }
            CppMode::Cpphs(opts) => match run_cpp(opts, file, src) {
                Ok(r) => {
                    for w in r.warnings {
                        eprintln!("{}", w);
                    }
                    r.text
                }
                Err(e) => {
                    return Err(ParseFailure {
                        file: file.to_string(),
                        loc: Loc::new(e.line, e.col),
                        end: Loc::new(e.line, e.col),
                        context: error_context(e.line, src),
                        msg: e.msg,
                        fatal: e.fatal,
                    })
                }
            },
        };
        ff = read_pragmas(&flags.base, file, &out)?;
        Some(out)
    } else {
        None
    };
    let pre: &str = pre_owned.as_deref().unwrap_or(src);
    let unlit_owned: Option<String> = if file.ends_with(".lhs") {
        match crate::unlit::unlit(file, pre) {
            Ok(t) => Some(t),
            Err(msg) => {
                return Err(ParseFailure {
                    file: file.to_string(),
                    loc: Loc::new(1, 1),
                    end: Loc::new(1, 1),
                    context: error_context(1, pre),
                    msg,
                    fatal: true,
                });
            }
        }
    } else {
        None
    };
    let text_ref: &str = unlit_owned.as_deref().unwrap_or(pre);
    match parser::parse_module(text_ref, file, ff.exts) {
        Ok(pm) => {
            let mut module = pm.module;
            crate::annotate::annotate_module(&mut module, &pm.comments);
            let fixes = fixities_from_module(&module);
            apply_fixities_module_with_local(&fixes, &flags.fixity_table, &mut module);
            Ok(ModuleEx {
                module,
                comments: pm.comments,
                files: pm.files.iter().map(|f| std::sync::Arc::from(f.as_str())).collect(),
                exts: ff.exts,
                ext_flags: ff.flags,
                configured: flags.base.enabled.clone(),
            })
        }
        Err((e, efile)) => {
            let line = e.span.sl;
            let msg = ghc_error(&efile, e.span.sl, e.span.sc, e.code, &e.msg);
            Err(ParseFailure { file: efile, loc: e.span.start(), end: e.span.end(), context: error_context(line, pre), msg, fatal: false })
        }
    }
}

/// The GHC line and column of a byte offset.
pub fn offset_loc(src: &str, off: usize) -> (u32, u32) {
    let mut line = 1;
    let mut col = 1;
    for c in src[..off.min(src.len())].chars() {
        if c == '\n' {
            line += 1;
            col = 1;
        } else {
            col = crate::span::advance_col(col, c);
        }
    }
    (line, col)
}

/// A GHC error message as `show` of a `SourceError` prints it.
pub fn ghc_error(file: &str, line: u32, col: u32, code: u32, msg: &str) -> String {
    let header = format!("{}:{}:{}: error: [GHC-{:05}]", crate::idea::normalise(file), line, col, code);
    // `hang header 4 msg`: one line if the message is one line and both fit
    // in the ribbon (67 characters at GHC's line length of 100)
    if !msg.contains('\n') && header.chars().count() + 1 + msg.chars().count() <= 67 {
        return format!("{} {}", header, msg);
    }
    let body: Vec<String> = msg.split('\n').map(|l| format!("    {}", l)).collect();
    format!("{}\n{}", header, body.join("\n"))
}
