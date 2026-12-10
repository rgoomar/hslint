//! Ideas (HLint's `Idea`), refactorings and their output formats.

use crate::config::{show_notes, Note, Severity};
use crate::span::Span;
use std::fmt::Write;
use std::sync::Arc;

/// A source span with its file name, as an idea reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ISpan {
    pub file: Arc<str>,
    pub sl: i64,
    pub sc: i64,
    pub el: i64,
    pub ec: i64,
}

impl ISpan {
    pub fn unhelpful() -> ISpan {
        ISpan { file: Arc::from("no-span"), sl: -1, sc: -1, el: -1, ec: -1 }
    }
    pub fn is_real(&self) -> bool {
        self.sl >= 0
    }
}

/// A refactoring span (`Refact.Types.SrcSpan`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RSpan {
    pub sl: i64,
    pub sc: i64,
    pub el: i64,
    pub ec: i64,
}

impl RSpan {
    pub fn of(s: Span) -> RSpan {
        if s.is_real() {
            RSpan { sl: s.sl as i64, sc: s.sc as i64, el: s.el as i64, ec: s.ec as i64 }
        } else {
            RSpan { sl: -1, sc: -1, el: -1, ec: -1 }
        }
    }
    fn show(&self, out: &mut String) {
        let _ = write!(out, "SrcSpan {{startLine = {}, startCol = {}, endLine = {}, endCol = {}}}", self.sl, self.sc, self.el, self.ec);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RType {
    Expr,
    Decl,
    Type,
    Pattern,
    Stmt,
    ModuleName,
    Bind,
    Match,
    Import,
}

impl RType {
    fn name(&self) -> &'static str {
        match self {
            RType::Expr => "Expr",
            RType::Decl => "Decl",
            RType::Type => "Type",
            RType::Pattern => "Pattern",
            RType::Stmt => "Stmt",
            RType::ModuleName => "ModuleName",
            RType::Bind => "Bind",
            RType::Match => "Match",
            RType::Import => "Import",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refactoring {
    Replace { rtype: RType, pos: RSpan, subts: Vec<(String, RSpan)>, orig: String },
    ModifyComment { pos: RSpan, new: String },
    InsertComment { pos: RSpan, new: String },
    Delete { rtype: RType, pos: RSpan },
    RemoveAsKeyword { pos: RSpan },
}

pub fn show_refactorings(rs: &[Refactoring]) -> String {
    let mut out = String::from("[");
    for (i, r) in rs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match r {
            Refactoring::Replace { rtype, pos, subts, orig } => {
                let _ = write!(out, "Replace {{rtype = {}, pos = ", rtype.name());
                pos.show(&mut out);
                out.push_str(", subts = [");
                for (j, (s, p)) in subts.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    out.push('(');
                    out.push_str(&crate::pretty::ppr::show_string(s));
                    out.push(',');
                    p.show(&mut out);
                    out.push(')');
                }
                let _ = write!(out, "], orig = {}}}", crate::pretty::ppr::show_string(orig));
            }
            Refactoring::ModifyComment { pos, new } => {
                out.push_str("ModifyComment {pos = ");
                pos.show(&mut out);
                let _ = write!(out, ", newComment = {}}}", crate::pretty::ppr::show_string(new));
            }
            Refactoring::InsertComment { pos, new } => {
                out.push_str("InsertComment {pos = ");
                pos.show(&mut out);
                let _ = write!(out, ", newComment = {}}}", crate::pretty::ppr::show_string(new));
            }
            Refactoring::Delete { rtype, pos } => {
                let _ = write!(out, "Delete {{rtype = {}, pos = ", rtype.name());
                pos.show(&mut out);
                out.push('}');
            }
            Refactoring::RemoveAsKeyword { pos } => {
                out.push_str("RemoveAsKeyword {pos = ");
                pos.show(&mut out);
                out.push('}');
            }
        }
    }
    out.push(']');
    out
}

#[derive(Clone, Debug)]
pub struct Idea {
    pub module: Vec<String>,
    pub decl: Vec<String>,
    pub severity: Severity,
    pub hint: String,
    pub span: ISpan,
    pub from: String,
    pub to: Option<String>,
    pub notes: Vec<Note>,
    pub refactorings: Vec<Refactoring>,
}

/// `normalise` from System.FilePath (POSIX), as GHC prints file paths:
/// repeated separators and `.` components go.
pub fn normalise(path: &str) -> String {
    let rest = path.trim_start_matches('/');
    let drive = if rest.len() < path.len() { "/" } else { "" };
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    let body = parts.join("/");
    let mut out = if drive.is_empty() && body.is_empty() { ".".to_string() } else { format!("{}{}", drive, body) };
    let is_dir = rest.ends_with('/') || rest.ends_with("/.");
    if is_dir && !rest.is_empty() && !out.ends_with('/') {
        out.push('/');
    }
    out
}

/// GHC's `ppr` for a `SrcSpan`, as `showSrcSpan` prints it.
pub fn show_src_span(s: &ISpan) -> String {
    if !s.is_real() {
        return "<no location info>".to_string();
    }
    let f = normalise(&s.file);
    if s.sl == s.el && s.sc == s.ec {
        format!("{}:{}:{}", f, s.sl, s.sc)
    } else if s.sl == s.el {
        if s.ec - s.sc <= 1 { format!("{}:{}:{}", f, s.sl, s.sc) } else { format!("{}:{}:{}-{}", f, s.sl, s.sc, s.ec - 1) }
    } else {
        let ec = if s.ec == 0 { s.ec } else { s.ec - 1 };
        format!("{}:({},{})-({},{})", f, s.sl, s.sc, s.el, ec)
    }
}

impl Idea {
    /// HLint's `Show Idea`.
    pub fn show_text(&self) -> String {
        self.show_ex(|s| s.to_string())
    }

    /// `showIdeaANSI`: the code coloured with ANSI escapes.
    pub fn show_ansi(&self) -> String {
        self.show_ex(crate::hscolour::hscolour)
    }

    /// `showEx`: show with a function applied to the code.
    fn show_ex(&self, tt: impl Fn(&str) -> String) -> String {
        let mut lines: Vec<String> = Vec::new();
        let head = if self.hint.is_empty() {
            format!("{}: ", show_src_span(&self.span))
        } else {
            format!("{}: {}: {}", show_src_span(&self.span), self.severity, self.hint)
        };
        lines.push(head);
        let mut f = |msg: &str, x: Option<&String>| {
            if let Some(x) = x {
                let x = tt(x);
                let xs: Vec<&str> = haskell_lines(&x);
                if xs.is_empty() {
                    lines.push(format!("{} you should remove it.", msg));
                } else {
                    lines.push(format!("{}:", msg));
                    for l in xs {
                        lines.push(format!("  {}", l));
                    }
                }
            }
        };
        f("Found", Some(&self.from));
        f("Perhaps", self.to.as_ref());
        let n = show_notes(&self.notes);
        if !n.is_empty() {
            lines.push(format!("Note: {}", n));
        }
        let mut out = String::new();
        for l in lines {
            out.push_str(&l);
            out.push('\n');
        }
        out
    }

    pub fn show_json(&self) -> String {
        let str_ = |x: &str| format!("\"{}\"", escape_json(x));
        let list = |xs: Vec<String>| format!("[{}]", xs.join(","));
        let fields: Vec<(&str, String)> = vec![
            ("module", list(self.module.iter().map(|m| str_(m)).collect())),
            ("decl", list(self.decl.iter().map(|m| str_(m)).collect())),
            ("severity", str_(&self.severity.to_string())),
            ("hint", str_(&self.hint)),
            ("file", str_(&self.span.file)),
            ("startLine", self.span.sl.to_string()),
            ("startColumn", self.span.sc.to_string()),
            ("endLine", self.span.el.to_string()),
            ("endColumn", self.span.ec.to_string()),
            ("from", str_(&self.from)),
            ("to", match &self.to {
                Some(t) => str_(t),
                None => "null".to_string(),
            }),
            ("note", list(self.notes.iter().map(|n| str_(&n.to_string())).collect())),
            ("refactorings", str_(&show_refactorings(&self.refactorings))),
        ];
        let inner: Vec<String> = fields.into_iter().map(|(k, v)| format!("\"{}\":{}", k, v)).collect();
        format!("{{{}}}", inner.join(","))
    }
}

/// Haskell's `lines`.
pub fn haskell_lines(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return vec![];
    }
    let mut v: Vec<&str> = s.split('\n').collect();
    if s.ends_with('\n') {
        v.pop();
    }
    v
}

/// `escapeJSON` from the extra package (bulk-copies normal byte runs).
pub fn escape_json(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 8);
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x20 && b != b'"' && b != b'\\' && b < 0x7f {
            i += 1;
            continue;
        }
        if b >= 0x80 {
            let c = s[i..].chars().next().unwrap();
            let clen = c.len_utf8();
            if c.is_control() {
                if start < i {
                    out.push_str(&s[start..i]);
                }
                let _ = write!(out, "\\u{:04x}", c as u32);
                i += clen;
                start = i;
            } else {
                i += clen;
            }
            continue;
        }
        if start < i {
            out.push_str(&s[start..i]);
        }
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            0x08 => out.push_str("\\b"),
            0x0c => out.push_str("\\f"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            _ => {
                let _ = write!(out, "\\u{:04x}", b as u32);
            }
        }
        i += 1;
        start = i;
    }
    if start < bytes.len() {
        out.push_str(&s[start..]);
    }
    out
}

pub fn show_ideas_json(ideas: &[Idea]) -> String {
    let mut out = String::with_capacity(ideas.len() * 256 + 2);
    out.push('[');
    for (idx, idea) in ideas.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n,");
        }
        out.push_str(&idea.show_json());
    }
    out.push(']');
    out
}
