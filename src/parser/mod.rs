//! A recursive-descent parser for Haskell following GHC's `Parser.y`. Node
//! spans follow GHC: from the first token of a construct to its last real
//! (non-virtual) token.

mod decl;
mod expr;
mod pat;
mod ty;

use crate::ast::*;
use crate::exts::ExtSet;
use crate::lexer::{Comment, LexError, Lexer, LexerSnapshot, Tok, Token};
use crate::span::{Loc, Span, Str};

#[derive(Clone, Debug)]
pub struct ParseError {
    pub span: Span,
    pub msg: String,
    /// GHC's diagnostic code.
    pub code: u32,
}

impl ParseError {
    pub fn new(span: Span, code: u32, msg: impl Into<String>) -> ParseError {
        ParseError { span, msg: msg.into(), code }
    }
}

impl From<LexError> for ParseError {
    fn from(e: LexError) -> ParseError {
        ParseError { span: Span::new(e.file, e.loc, e.end), msg: e.msg, code: e.code }
    }
}

pub type PResult<T> = Result<T, ParseError>;

pub struct Parser<'a> {
    pub lex: Lexer<'a>,
    pub tok: Token,
    /// End of the last real token consumed.
    prev_end: Loc,
    prev_file: u32,
    /// Start of the last real token consumed.
    prev_start: Loc,
    /// GHC's `failOpFewArgs` for an operator heading a type, which fails
    /// only once the whole `btype` is parsed.
    pub ty_op_err: Option<ParseError>,
    /// Set whenever the parser builds an expression node that `check_expr_context`
    /// can flag (`PAs`/`PLazy`/`PBang`/`POr`/`PBoxedSum`/`PArrApp`/`PArrForm`
    /// or a zero-parameter lambda), so clean modules skip the full AST walk.
    pub has_expr_ctx_cand: bool,
}

#[derive(Clone)]
pub struct ParserSnapshot {
    lex: LexerSnapshot,
    tok: Token,
    prev_end: Loc,
    prev_file: u32,
    prev_start: Loc,
}

/// The result of parsing a module.
pub struct ParsedModule {
    pub module: Module,
    pub comments: Vec<Comment>,
    pub files: Vec<String>,
}

/// The errors of GHC's `DisambECP HsExpr` instance: pattern and command
/// syntax left in an expression.
/// The error for an expression that is only valid as a pattern or a
/// command, or is otherwise not a valid expression.
fn expr_context_error(e: &LExpr) -> Option<ParseError> {
    use crate::pretty::doc::{beside, nest, sep, text, vcat};
    use crate::pretty::ppr::{ppr_lexpr, ppr_prefix_occ, show_msg};
    let err = |code: u32, msg: String| Some(ParseError { span: e.span, msg, code });
    match &e.node {
        Expr::PAs(n, x) => err(
            84077,
            show_msg(vcat(vec![
                sep(vec![text("@-pattern in expression context:"), nest(4, beside(beside(ppr_prefix_occ(&n.node), text("@")), ppr_lexpr(x)))]),
                text("Type application syntax requires a space before '@'"),
            ])),
        ),
        Expr::PLazy(x) => err(
            27207,
            show_msg(vcat(vec![
                sep(vec![text("Lazy pattern in expression context:"), nest(4, beside(text("~"), ppr_lexpr(x)))]),
                text("Did you mean to add a space after the '~'?"),
            ])),
        ),
        Expr::PBang(x) => err(
            95644,
            show_msg(vcat(vec![
                sep(vec![text("Bang pattern in expression context:"), nest(4, beside(text("!"), ppr_lexpr(x)))]),
                text("Did you mean to add a space after the '!'?"),
            ])),
        ),
        Expr::Par(x) if matches!(x.node, Expr::POr(_)) => {
            err(66718, show_msg(sep(vec![text("Or pattern in expression context:"), nest(4, ppr_lexpr(e))])))
        }
        Expr::PBoxedSum(..) => err(9550, show_msg(sep(vec![text("Boxed sums not supported:"), nest(2, ppr_lexpr(e))]))),
        // `checkLamMatchGroup`
        Expr::Lam(LamVariant::Single, mg) if mg.alts.node.first().is_some_and(|m| m.node.pats.node.is_empty()) => {
            err(71614, "A lambda requires at least one parameter".to_string())
        }
        Expr::PArrApp(..) | Expr::PArrForm(..) => {
            err(66043, show_msg(vcat(vec![text("Arrow command found where an expression was expected:"), nest(2, ppr_lexpr(e))])))
        }
        _ => None,
    }
}

fn check_expr_context(decls: &[LDecl]) -> Vec<ParseError> {
    use crate::visit::{walk_expr, Visitor};
    struct V(Vec<ParseError>);
    impl<'a> Visitor<'a> for V {
        fn visit_expr(&mut self, e: &'a LExpr) {
            let found = expr_context_error(e);
            // the parser reduces the children first
            walk_expr(self, e);
            if let Some(f) = found {
                self.0.push(f);
            }
        }
    }
    let mut v = V(Vec::new());
    for d in decls {
        v.visit_decl(d);
    }
    v.0
}

/// Resolve an expression as GHC's `runPV` does when it builds it in an
/// expression context: lazy, bang and as-patterns, or-patterns and arrow
/// commands are recorded as non-fatal errors and become `_` holes, children
/// first.
pub fn resolve_expr(lex: &mut Lexer, e: &mut LExpr) {
    use crate::visit::{walk_expr_mut, MutVisitor};
    struct V<'b, 'a>(&'b mut Lexer<'a>);
    impl MutVisitor for V<'_, '_> {
        fn visit_expr(&mut self, e: &mut LExpr) {
            walk_expr_mut(self, e);
            let hole = match &e.node {
                Expr::PLazy(_) | Expr::PBang(_) | Expr::PAs(..) | Expr::PArrApp(..) | Expr::PArrForm(..) => true,
                Expr::Par(x) => matches!(x.node, Expr::POr(_)),
                _ => false,
            };
            if !hole {
                return;
            }
            if let Some(err) = expr_context_error(e) {
                self.0.nonfatal.push(LexError { loc: err.span.start(), end: err.span.end(), file: err.span.file, msg: err.msg, code: err.code });
            }
            e.node = Expr::UnboundVar(RdrName::var("_"));
        }
    }
    V(lex).visit_expr(e);
}

/// The span of the quoter of a quasi-quote token with a quoter of `len`
/// characters. GHC 9.14 locates the quoter, just after the `[`; GHC 9.12
/// does not, and the whole quasi-quote stands in.
pub fn quoter_span(t: &Token, len: usize) -> Span {
    if !crate::ghc::is_914() {
        return t.span;
    }
    let sc = t.span.sc + 1;
    Span { sl: t.span.sl, sc, el: t.span.sl, ec: sc + len as u32, file: t.span.file }
}

pub fn is_virtual(t: &Token) -> bool {
    t.span.sl == t.span.el && t.span.sc == t.span.ec && t.start == t.end
}

impl<'a> Parser<'a> {
    pub fn new(src: &'a str, file: &str, exts: ExtSet) -> PResult<Parser<'a>> {
        Self::new_with(src, file, exts, false)
    }

    /// A parser whose lexer reads multiline strings as GHC 9.12.3 does when
    /// `strings_9_12_3` is set.
    pub fn new_with(src: &'a str, file: &str, exts: ExtSet, strings_9_12_3: bool) -> PResult<Parser<'a>> {
        let mut lex = Lexer::new(src, file, exts);
        lex.strings_9_12_3 |= strings_9_12_3;
        let tok = lex.next_token()?;
        Ok(Parser { lex, tok, prev_end: Loc::new(1, 1), prev_file: 0, prev_start: Loc::new(1, 1), ty_op_err: None, has_expr_ctx_cand: false })
    }

    pub fn snapshot(&self) -> ParserSnapshot {
        ParserSnapshot {
            lex: self.lex.snapshot(),
            tok: self.tok.clone(),
            prev_end: self.prev_end,
            prev_file: self.prev_file,
            prev_start: self.prev_start,
        }
    }

    pub fn restore(&mut self, s: ParserSnapshot) {
        self.lex.restore(s.lex);
        self.tok = s.tok;
        self.prev_end = s.prev_end;
        self.prev_file = s.prev_file;
        self.prev_start = s.prev_start;
    }

    #[inline]
    pub fn t(&self) -> &Tok {
        &self.tok.tok
    }

    pub fn advance(&mut self) -> PResult<Token> {
        let next = self.lex.next_token()?;
        let old = std::mem::replace(&mut self.tok, next);
        if !is_virtual(&old) {
            self.prev_end = old.span.end();
            self.prev_start = old.span.start();
            self.prev_file = old.span.file;
        }
        Ok(old)
    }

    /// Start a span at the current token.
    #[inline]
    pub fn start(&self) -> Span {
        self.tok.span
    }

    /// The span from `start` to the end of the last real token.
    #[inline]
    pub fn span_from(&self, start: Span) -> Span {
        let s = Span { sl: start.sl, sc: start.sc, el: self.prev_end.line, ec: self.prev_end.col, file: start.file };
        if (s.el, s.ec) < (s.sl, s.sc) {
            Span { el: s.sl, ec: s.sc, ..s }
        } else {
            s
        }
    }

    pub fn err<T>(&self, msg: impl Into<String>) -> PResult<T> {
        Err(ParseError { span: self.tok.span, msg: msg.into(), code: 58481 })
    }

    pub fn parse_error_here<T>(&self) -> PResult<T> {
        if let Tok::StringMulti(..) = self.tok.tok {
            // GHC reports the opening quotes, the text its lexer matched
            let s = self.tok.span;
            let span = Span { el: s.sl, ec: s.sc + 3, ..s };
            return Err(ParseError { span, msg: "parse error on input `\"\"\"'".to_string(), code: 58481 });
        }
        let qq_body = match &self.tok.tok {
            Tok::QuasiQuote(b) => Some(&b.2),
            Tok::QQuasiQuote(b) => Some(&b.3),
            _ => None,
        };
        if let Some(body) = qq_body {
            // GHC's last token is the opening `[quoter|', and the text it
            // reports is that many bytes before the end of the quote
            let s = self.tok.span;
            let open = &self.lex.src[self.tok.start as usize..];
            let open_len = open.find('|').map_or(0, |i| i + 1);
            let span = Span { el: s.sl, ec: body.sc, ..s };
            let end = self.tok.end as usize;
            let bytes = &self.lex.src.as_bytes()[end.saturating_sub(open_len)..end];
            let text = String::from_utf8_lossy(bytes);
            return Err(ParseError { span, msg: format!("parse error on input {}", ascii_quotes(&text)), code: 58481 });
        }
        let text = &self.lex.src[self.tok.start as usize..self.tok.end as usize];
        if text.is_empty() {
            return Err(ParseError {
                span: self.tok.span,
                msg: "parse error (possibly incorrect indentation or mismatched brackets)".to_string(),
                code: 58481,
            });
        }
        Err(ParseError { span: self.tok.span, msg: format!("parse error on input {}", ascii_quotes(&text)), code: 58481 })
    }

    /// Report the first pending expression error within `s`.
    pub fn flush_pending(&mut self, s: Span) -> PResult<()> {
        let inside = |p: &LexError| p.file == s.file && p.loc >= s.start() && p.end <= s.end();
        match self.lex.pending.iter().filter(|p| inside(p)).min_by_key(|p| p.loc).cloned() {
            Some(e) => Err(ParseError::from(e)),
            None => Ok(()),
        }
    }

    pub fn expect(&mut self, t: Tok) -> PResult<Token> {
        if *self.t() == t {
            self.advance()
        } else {
            self.parse_error_here()
        }
    }

    pub fn eat(&mut self, t: &Tok) -> PResult<bool> {
        if self.t() == t {
            self.advance()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub fn is(&self, t: &Tok) -> bool {
        self.t() == t
    }

    /// Peek at the token after the current one.
    pub fn peek2(&mut self) -> PResult<Token> {
        let s = self.lex.snapshot();
        let next = self.lex.next_token();
        self.lex.restore(s);
        next.map_err(ParseError::from)
    }

    /// GHC's `close`: a virtual close brace, or the error rule that pops the
    /// layout context.
    pub fn close_layout(&mut self) -> PResult<()> {
        if *self.t() == Tok::VCCurly {
            self.advance()?;
            Ok(())
        } else {
            if !self.lex.pop_context() {
                return self.parse_error_here();
            }
            Ok(())
        }
    }

    /// Parse a block: `{ items }` or a layout block. `item` parses one item
    /// and returns None if the current token cannot start an item.
    pub fn block<T>(&mut self, mut item: impl FnMut(&mut Self) -> PResult<Option<T>>) -> PResult<(Vec<T>, Span)> {
        let start = self.start();
        if *self.t() == Tok::OCurly {
            self.advance()?;
            let mut items = Vec::new();
            loop {
                while *self.t() == Tok::Semi {
                    self.advance()?;
                }
                if *self.t() == Tok::CCurly {
                    break;
                }
                match item(self)? {
                    Some(x) => items.push(x),
                    None => return self.parse_error_here(),
                }
                if *self.t() == Tok::Semi {
                    continue;
                }
                if *self.t() == Tok::CCurly {
                    break;
                }
                return self.parse_error_here();
            }
            self.expect(Tok::CCurly)?;
            Ok((items, self.span_from(start)))
        } else if *self.t() == Tok::VOCurly {
            self.advance()?;
            let mut items = Vec::new();
            let mut first: Option<Span> = None;
            let mut last_end: Option<(Loc, u32)> = None;
            loop {
                while *self.t() == Tok::Semi {
                    self.advance()?;
                }
                if matches!(self.t(), Tok::VCCurly | Tok::Eof) {
                    break;
                }
                let s = self.start();
                match item(self)? {
                    Some(x) => {
                        if first.is_none() {
                            first = Some(s);
                        }
                        last_end = Some((self.prev_end, self.prev_file));
                        items.push(x)
                    }
                    None => break,
                }
                if *self.t() == Tok::Semi {
                    continue;
                }
                break;
            }
            self.close_layout()?;
            let span = match (first, last_end) {
                (Some(f), Some((e, _))) => Span { sl: f.sl, sc: f.sc, el: e.line, ec: e.col, file: f.file },
                _ => crate::span::NO_SPAN,
            };
            Ok((items, span))
        } else {
            self.parse_error_here()
        }
    }

    // -----------------------------------------------------------------
    // Names

    pub fn is_varid_tok(t: &Tok) -> bool {
        matches!(
            t,
            Tok::VarId(_)
                | Tok::As
                | Tok::Qualified
                | Tok::Hiding
                | Tok::Export
                | Tok::Label
                | Tok::Dynamic
                | Tok::StdCallConv
                | Tok::CCallConv
                | Tok::CApiConv
                | Tok::PrimCallConv
                | Tok::JavaScriptCallConv
                | Tok::Group
                | Tok::Stock
                | Tok::Anyclass
                | Tok::Via
                | Tok::Unit
                | Tok::Dependency
                | Tok::Signature
                | Tok::Unsafe
                | Tok::Safe
                | Tok::Interruptible
                | Tok::Family
                | Tok::Role
                | Tok::Splice
                | Tok::Quote
        )
    }

    pub fn varid_text(t: &Tok) -> Option<&str> {
        Some(match t {
            Tok::VarId(s) => s.as_str(),
            Tok::As => "as",
            Tok::Qualified => "qualified",
            Tok::Hiding => "hiding",
            Tok::Export => "export",
            Tok::Label => "label",
            Tok::Dynamic => "dynamic",
            Tok::StdCallConv => "stdcall",
            Tok::CCallConv => "ccall",
            Tok::CApiConv => "capi",
            Tok::PrimCallConv => "prim",
            Tok::JavaScriptCallConv => "javascript",
            Tok::Group => "group",
            Tok::Stock => "stock",
            Tok::Anyclass => "anyclass",
            Tok::Via => "via",
            Tok::Unit => "unit",
            Tok::Dependency => "dependency",
            Tok::Signature => "signature",
            Tok::Unsafe => "unsafe",
            Tok::Safe => "safe",
            Tok::Interruptible => "interruptible",
            Tok::Family => "family",
            Tok::Role => "role",
            Tok::Splice => "splice",
            Tok::Quote => "quote",
            _ => return None,
        })
    }

    /// `tyvarid`: as `varid`, but `family` and `role` are keywords.
    pub fn tyvarid_text(t: &Tok) -> Option<&str> {
        match t {
            Tok::Family | Tok::Role => None,
            t => Self::varid_text(t),
        }
    }

    /// `varid`: an unqualified variable identifier (`tyvarid` for type
    /// variables).
    pub fn varid(&mut self, ns: NameSpace) -> PResult<LName> {
        if let Tok::VarId(_) = self.t() {
            let t = self.advance()?;
            let Tok::VarId(s) = t.tok else { unreachable!() };
            return Ok(Located::new(t.span, RdrName { qual: None, occ: s, ns, exact: false }));
        }
        let text = if ns == NameSpace::TvName { Self::tyvarid_text(self.t()) } else { Self::varid_text(self.t()) };
        if let Some(s) = text {
            let s = Str::from(s);
            let t = self.advance()?;
            Ok(Located::new(t.span, RdrName { qual: None, occ: s, ns, exact: false }))
        } else {
            self.parse_error_here()
        }
    }

    /// Variable symbol tokens (`varsym`), including `-`, `.` and `*`.
    pub fn varsym_text(t: &Tok, allow_minus: bool) -> Option<Str> {
        match t {
            Tok::VarSym(s) => Some(s.clone()),
            Tok::Minus if allow_minus => Some(Str::from("-")),
            Tok::Dot => Some(Str::from(".")),
            Tok::Star(u) => Some(Str::from(if *u { "★" } else { "*" })),
            _ => None,
        }
    }

    pub fn is_qvarsym(t: &Tok) -> bool {
        Self::varsym_text(t, true).is_some() || matches!(t, Tok::QVarSym(..))
    }

    pub fn is_qconsym(t: &Tok) -> bool {
        matches!(t, Tok::ConSym(_) | Tok::QConSym(..) | Tok::Colon)
    }

    /// Consume a qvarsym/qconsym token and return its name.
    pub fn sym_name(&mut self, allow_minus: bool) -> PResult<RdrName> {
        let n = match self.t() {
            Tok::QVarSym(q, s) => RdrName::qual(q, s, NameSpace::Var),
            Tok::QConSym(q, s) => RdrName::qual(q, s, NameSpace::Data),
            Tok::ConSym(s) => RdrName::unqual(s, NameSpace::Data),
            Tok::Colon => RdrName::exact(":", NameSpace::Data),
            t => match Self::varsym_text(t, allow_minus) {
                Some(s) => RdrName::unqual(&s, NameSpace::Var),
                None => return self.parse_error_here(),
            },
        };
        self.advance()?;
        Ok(n)
    }

    /// `qvar` or `qcon` in expressions, not parenthesised forms.
    pub fn qvarid_or_qconid(&mut self) -> Option<RdrName> {
        match self.t() {
            Tok::QVarId(q, s) => Some(RdrName::qual(q, s, NameSpace::Var)),
            Tok::QConId(q, s) => Some(RdrName::qual(q, s, NameSpace::Data)),
            Tok::ConId(s) => Some(RdrName::unqual(s, NameSpace::Data)),
            t => Self::varid_text(t).map(|s| RdrName::unqual(s, NameSpace::Var)),
        }
    }

    /// `modid`
    pub fn modid(&mut self) -> PResult<Located<Str>> {
        let s = match self.t() {
            Tok::ConId(s) => s.clone(),
            Tok::QConId(q, s) => Str::from(format!("{}.{}", q, s)),
            _ => return self.parse_error_here(),
        };
        let t = self.advance()?;
        Ok(Located::new(t.span, s))
    }

    /// Operators in expressions: `qop`. Returns the operator as an
    /// expression (a variable, or a hole for `` `_` ``).
    pub fn is_qop_start(&self) -> bool {
        let t = self.t();
        Self::is_qvarsym(t) || Self::is_qconsym(t) || *t == Tok::Backquote
    }

    pub fn qop(&mut self, allow_minus: bool) -> PResult<LExpr> {
        let start = self.start();
        if *self.t() == Tok::Backquote {
            self.advance()?;
            let e = if *self.t() == Tok::Underscore {
                self.advance()?;
                Expr::UnboundVar(RdrName::var("_"))
            } else {
                let n = match self.qvarid_or_qconid() {
                    Some(n) => n,
                    None => return self.parse_error_here(),
                };
                let nt = self.advance()?;
                Expr::Var(Located::new(nt.span, n))
            };
            self.expect(Tok::Backquote)?;
            let span = self.span_from(start);
            let e = match e {
                Expr::Var(n) => Expr::Var(Located::new(span, n.node)),
                e => e,
            };
            return Ok(Located::new(span, e));
        }
        let n = self.sym_name(allow_minus)?;
        let span = self.span_from(start);
        Ok(Located::new(span, Expr::Var(Located::new(span, n))))
    }

    // -----------------------------------------------------------------
    // Module

    pub fn parse_module(&mut self) -> PResult<ParsedModule> {
        let file_span_start = Span::point(0, Loc::new(1, 1));
        let mut name = None;
        let mut warning = None;
        let mut exports = None;
        let mut header_span = None;
        let (imports, decls);
        if *self.t() == Tok::Module {
            let hstart = self.start();
            self.advance()?;
            name = Some(self.modid()?);
            warning = self.maybe_warning_pragma()?;
            if *self.t() == Tok::OParen {
                exports = Some(self.export_list()?);
            }
            self.expect(Tok::Where)?;
            header_span = Some(self.span_from(hstart));
            let (i, d) = self.body()?;
            imports = i;
            decls = d;
        } else {
            // missing_module_keyword: push a layout context at the column
            // of the first token.
            if *self.t() == Tok::OCurly {
                let (i, d) = self.body()?;
                imports = i;
                decls = d;
            } else {
                let col = self.tok.span.sc;
                self.lex.push_ctx(crate::lexer::Ctx::Layout(col, true));
                let (i, d) = self.top()?;
                self.close_layout_eof()?;
                imports = i;
                decls = d;
            }
        }
        if *self.t() != Tok::Eof {
            return self.parse_error_here();
        }
        let end = self.tok.span;
        let span = Span { sl: 1, sc: 1, el: end.el, ec: end.ec, file: file_span_start.file };
        let decls = getmonobind_decls(decls);
        if let Some(e) = self.lex.pending.iter().min_by_key(|p| (p.loc, p.end)).cloned() {
            return Err(ParseError::from(e));
        }
        // The non-fatal errors: GHC reports the last one added, which is
        // roughly the one that ends last.
        let mut errs: Vec<ParseError> = self.lex.nonfatal.iter().cloned().map(ParseError::from).collect();
        if self.has_expr_ctx_cand {
            errs.extend(check_expr_context(&decls));
        }
        if let Some(e) = errs.into_iter().max_by_key(|e| (e.span.el, e.span.ec)) {
            return Err(e);
        }
        let module = Module { name, warning, exports, imports, decls, span, header_span };
        let comments = std::mem::take(&mut self.lex.comments);
        let files = std::mem::take(&mut self.lex.files);
        Ok(ParsedModule { module, comments, files })
    }

    fn close_layout_eof(&mut self) -> PResult<()> {
        // Close whatever layout is left, as GHC's error rule does at EOF.
        while matches!(self.t(), Tok::VCCurly | Tok::Semi) {
            self.advance()?;
        }
        if *self.t() == Tok::Eof {
            self.lex.pop_context();
            Ok(())
        } else {
            self.parse_error_here()
        }
    }

    fn body(&mut self) -> PResult<(Vec<LImportDecl>, Vec<LDecl>)> {
        if *self.t() == Tok::OCurly {
            self.advance()?;
            let r = self.top()?;
            self.expect(Tok::CCurly)?;
            Ok(r)
        } else if *self.t() == Tok::VOCurly {
            self.advance()?;
            let r = self.top()?;
            // close
            while *self.t() == Tok::Semi {
                self.advance()?;
            }
            self.close_layout()?;
            Ok(r)
        } else {
            self.parse_error_here()
        }
    }

    /// `top`: semis, imports, then top declarations.
    fn top(&mut self) -> PResult<(Vec<LImportDecl>, Vec<LDecl>)> {
        let mut imports = Vec::new();
        let mut decls = Vec::new();
        loop {
            while *self.t() == Tok::Semi {
                self.advance()?;
            }
            if *self.t() == Tok::Import {
                imports.push(self.importdecl()?);
                if *self.t() == Tok::Semi {
                    continue;
                }
                // `importdecls_semi`: only the end of the body may follow an
                // import without a semicolon
                return Ok((imports, decls));
            } else {
                break;
            }
        }
        loop {
            while *self.t() == Tok::Semi {
                self.advance()?;
            }
            if matches!(self.t(), Tok::VCCurly | Tok::CCurly | Tok::Eof) {
                break;
            }
            match self.topdecl()? {
                Some(d) => decls.push(d),
                None => break,
            }
            if *self.t() == Tok::Semi {
                continue;
            }
            break;
        }
        Ok((imports, decls))
    }

    fn export_list(&mut self) -> PResult<Located<Vec<LIE>>> {
        let start = self.start();
        self.expect(Tok::OParen)?;
        let items = self.ie_list(true)?;
        self.expect(Tok::CParen)?;
        Ok(Located::new(self.span_from(start), items))
    }

    /// `exportlist`/`importlist`: items separated by single commas, with an
    /// optional trailing comma, or a lone comma.
    fn ie_list(&mut self, is_export: bool) -> PResult<Vec<LIE>> {
        let mut items = Vec::new();
        if *self.t() == Tok::Comma {
            self.advance()?;
            return Ok(items);
        }
        while *self.t() != Tok::CParen {
            items.push(self.export_item(is_export)?);
            if *self.t() != Tok::Comma {
                break;
            }
            self.advance()?;
        }
        Ok(items)
    }

    /// An export or import item.
    fn export_item(&mut self, is_export: bool) -> PResult<LIE> {
        let start = self.start();
        if is_export {
            let _ = self.maybe_warning_pragma()?;
        }
        if *self.t() == Tok::Module {
            self.advance()?;
            let m = self.modid()?;
            return Ok(Located::new(self.span_from(start), IE::Module(m)));
        }
        if *self.t() == Tok::Pattern {
            let ps = self.start();
            self.advance()?;
            let n = self.qcon()?;
            let wspan = self.span_from(ps);
            let w = Located::new(wspan, IEWrappedName::Pattern(Anno(ps), n));
            return Ok(Located::new(self.span_from(start), IE::Var(w)));
        }
        // `default C` is an export only
        if is_export && *self.t() == Tok::Default {
            let ps = self.start();
            self.advance()?;
            let n = self.qtycon()?;
            let wspan = self.span_from(ps);
            let w = Located::new(wspan, IEWrappedName::Name(n));
            return Ok(Located::new(self.span_from(start), IE::ThingAbs(w)));
        }
        let w = self.qcname_ext()?;
        // export_subspec
        if *self.t() == Tok::OParen {
            self.advance()?;
            let mut subs = Vec::new();
            let mut wildcard = IEWildcard::No;
            let mut idx = 0;
            loop {
                if *self.t() == Tok::CParen {
                    break;
                }
                if *self.t() == Tok::DotDot {
                    self.advance()?;
                    wildcard = IEWildcard::Wildcard(idx);
                } else {
                    subs.push(self.qcname_ext()?);
                    idx += 1;
                }
                if *self.t() == Tok::Comma {
                    self.advance()?;
                    // `qcnames1`: no trailing comma
                    if *self.t() == Tok::CParen {
                        return self.parse_error_here();
                    }
                    continue;
                }
                break;
            }
            self.expect(Tok::CParen)?;
            let span = self.span_from(start);
            // `mkModuleImpExp`
            if matches!(wildcard, IEWildcard::Wildcard(_)) && !subs.is_empty() && !self.lex.exts.has(crate::exts::Ext::PatternSynonyms) {
                return Err(ParseError::new(w.span, 89515, "Illegal export form"));
            }
            if let IEWrappedName::Name(n) | IEWrappedName::Data(_, n) = &w.node {
                if matches!(n.node.ns, NameSpace::Var) && !n.node.exact {
                    let shown = crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(&n.node));
                    let mut msg = format!("Expecting a type constructor but found a variable, {}.", ascii_quotes(&shown));
                    if n.node.is_sym() {
                        msg.push_str(&format!("\nIf {} is a type constructor then enable ExplicitNamespaces and use the 'type' keyword.", ascii_quotes(&shown)));
                    }
                    return Err(ParseError::new(w.span, 18208, msg));
                }
            }
            if matches!(wildcard, IEWildcard::Wildcard(_)) && subs.is_empty() {
                return Ok(Located::new(span, IE::ThingAll(w)));
            }
            return Ok(Located::new(span, IE::ThingWith(w, wildcard, subs)));
        }
        let span = self.span_from(start);
        let n = w.node.name();
        let is_var = !n.node.exact
            && !matches!(n.node.ns, NameSpace::TcClsName | NameSpace::Data)
            && matches!(w.node, IEWrappedName::Name(_) | IEWrappedName::Data(..));
        if is_var {
            Ok(Located::new(span, IE::Var(w)))
        } else {
            Ok(Located::new(span, IE::ThingAbs(w)))
        }
    }

    /// `qcname_ext`: qvar, an "ordinary" tycon, or `type` oqtycon.
    fn qcname_ext(&mut self) -> PResult<LIEWrappedName> {
        let start = self.start();
        if *self.t() == Tok::Type {
            let kw = self.advance()?;
            let n = self.oqtycon()?;
            self.require_explicit_namespaces(&kw, n.span);
            return Ok(Located::new(self.span_from(start), IEWrappedName::Type(Anno(start), n)));
        }
        // GHC 9.14 adds the `data` namespace
        if *self.t() == Tok::Data && crate::ghc::is_914() {
            let kw = self.advance()?;
            let n = self.qvarcon()?;
            self.require_explicit_namespaces(&kw, n.span);
            return Ok(Located::new(self.span_from(start), IEWrappedName::Data(Anno(start), n)));
        }
        let n = self.qcname()?;
        Ok(Located::new(n.span, IEWrappedName::Name(n)))
    }

    /// `requireExplicitNamespaces`: a namespace keyword in an import or
    /// export item needs `ExplicitNamespaces`. GHC 9.12 reports the error at
    /// the name, and GHC 9.14 at the keyword.
    fn require_explicit_namespaces(&mut self, kw: &Token, name: Span) {
        if self.lex.exts.has(crate::exts::Ext::ExplicitNamespaces) {
            return;
        }
        let (span, msg) = if crate::ghc::is_914() {
            let word = if kw.tok == Tok::Data { "data" } else { "type" };
            (kw.span, format!("Illegal keyword `{}'", word))
        } else {
            (name, "Illegal keyword 'type'".to_string())
        };
        self.lex.nonfatal.push(crate::lexer::LexError { loc: span.start(), end: span.end(), file: span.file, msg, code: 47007 });
    }


    /// `qcname`: qvar | oqtycon_no_varcon
    fn qcname(&mut self) -> PResult<LName> {
        let start = self.start();
        match self.t() {
            Tok::QConId(..) => {
                let Tok::QConId(q, s) = self.advance()?.tok else { unreachable!() };
                Ok(Located::new(self.span_from(start), RdrName::qual(&q, &s, NameSpace::TcClsName)))
            }
            Tok::ConId(_) => {
                let Tok::ConId(s) = self.advance()?.tok else { unreachable!() };
                Ok(Located::new(self.span_from(start), RdrName::unqual(&s, NameSpace::TcClsName)))
            }
            Tok::QVarId(..) => {
                let Tok::QVarId(q, s) = self.advance()?.tok else { unreachable!() };
                Ok(Located::new(self.span_from(start), RdrName::qual(&q, &s, NameSpace::Var)))
            }
            Tok::OParen => {
                self.advance()?;
                let n = match self.t() {
                    Tok::ConSym(s) => RdrName::unqual(s, NameSpace::TcClsName),
                    Tok::QConSym(q, s) => RdrName::qual(q, s, NameSpace::TcClsName),
                    Tok::Colon => RdrName::exact(":", NameSpace::Data),
                    Tok::QVarSym(q, s) => RdrName::qual(q, s, NameSpace::Var),
                    t => match Self::varsym_text(t, true) {
                        Some(s) => RdrName::unqual(&s, NameSpace::Var),
                        None => return self.parse_error_here(),
                    },
                };
                self.advance()?;
                self.expect(Tok::CParen)?;
                Ok(Located::new(self.span_from(start), n))
            }
            t => {
                if let Some(s) = Self::varid_text(t) {
                    let s = Str::from(s);
                    self.advance()?;
                    Ok(Located::new(self.span_from(start), RdrName::unqual(&s, NameSpace::Var)))
                } else {
                    self.parse_error_here()
                }
            }
        }
    }

    /// `oqtycon`: qtycon | ( qtyconsym )
    pub fn oqtycon(&mut self) -> PResult<LName> {
        let start = self.start();
        if *self.t() == Tok::OParen {
            self.advance()?;
            // with StarIsType `*` is not an operator
            if let Tok::Star(_) = self.t() {
                return self.parse_error_here();
            }
            let n = self.qtyconsym()?;
            self.expect(Tok::CParen)?;
            return Ok(Located::new(self.span_from(start), n.node));
        }
        self.qtycon()
    }

    pub fn qtycon(&mut self) -> PResult<LName> {
        match self.t() {
            Tok::QConId(..) => {
                let t = self.advance()?;
                let Tok::QConId(q, s) = t.tok else { unreachable!() };
                Ok(Located::new(t.span, RdrName { qual: Some(q), occ: s, ns: NameSpace::TcClsName, exact: false }))
            }
            Tok::ConId(_) => {
                let t = self.advance()?;
                let Tok::ConId(s) = t.tok else { unreachable!() };
                Ok(Located::new(t.span, RdrName { qual: None, occ: s, ns: NameSpace::TcClsName, exact: false }))
            }
            _ => self.parse_error_here(),
        }
    }

    pub fn qtyconsym(&mut self) -> PResult<LName> {
        let n = match self.t() {
            Tok::QConSym(q, s) => RdrName::qual(q, s, NameSpace::TcClsName),
            Tok::QVarSym(q, s) => RdrName::qual(q, s, NameSpace::TcClsName),
            Tok::ConSym(s) => RdrName::unqual(s, NameSpace::TcClsName),
            Tok::VarSym(s) => RdrName::unqual(s, NameSpace::TcClsName),
            Tok::Colon => RdrName::exact(":", NameSpace::Data),
            Tok::Minus => RdrName::unqual("-", NameSpace::TcClsName),
            Tok::Dot => RdrName::unqual(".", NameSpace::TcClsName),
            Tok::Star(_) => RdrName::unqual("*", NameSpace::TcClsName),
            Tok::Tilde => RdrName::unqual("~", NameSpace::TcClsName),
            _ => return self.parse_error_here(),
        };
        let t = self.advance()?;
        Ok(Located::new(t.span, n))
    }

    /// `qcon`: qconid | ( qconsym ) | syscon
    pub fn qcon(&mut self) -> PResult<LName> {
        let start = self.start();
        match self.t().clone() {
            Tok::QConId(q, s) => {
                self.advance()?;
                Ok(Located::new(start, RdrName::qual(&q, &s, NameSpace::Data)))
            }
            Tok::ConId(s) => {
                self.advance()?;
                Ok(Located::new(start, RdrName::unqual(&s, NameSpace::Data)))
            }
            Tok::OParen => {
                self.advance()?;
                let n = match self.t().clone() {
                    Tok::ConSym(s) => {
                        self.advance()?;
                        RdrName::unqual(&s, NameSpace::Data)
                    }
                    Tok::QConSym(q, s) => {
                        self.advance()?;
                        RdrName::qual(&q, &s, NameSpace::Data)
                    }
                    Tok::Colon => {
                        self.advance()?;
                        RdrName::exact(":", NameSpace::Data)
                    }
                    Tok::CParen => RdrName::exact("()", NameSpace::Data),
                    Tok::Comma => {
                        let mut n = 0;
                        while *self.t() == Tok::Comma {
                            self.advance()?;
                            n += 1;
                        }
                        RdrName::exact(&format!("({})", ",".repeat(n)), NameSpace::Data)
                    }
                    _ => return self.parse_error_here(),
                };
                self.expect(Tok::CParen)?;
                Ok(Located::new(self.span_from(start), n))
            }
            Tok::OBrack => {
                self.advance()?;
                self.expect(Tok::CBrack)?;
                Ok(Located::new(self.span_from(start), RdrName::exact("[]", NameSpace::Data)))
            }
            Tok::OUbxParen => {
                // '(#' '#)' | '(#' commas '#)'
                self.advance()?;
                let mut n = 0;
                while *self.t() == Tok::Comma {
                    self.advance()?;
                    n += 1;
                }
                self.expect(Tok::CUbxParen)?;
                Ok(Located::new(self.span_from(start), RdrName::exact(&format!("(#{}#)", ",".repeat(n)), NameSpace::Data)))
            }
            _ => self.parse_error_here(),
        }
    }

    // -----------------------------------------------------------------
    // Imports

    pub fn importdecl(&mut self) -> PResult<LImportDecl> {
        let start = self.start();
        self.expect(Tok::Import)?;
        let mut source = false;
        if let Tok::SourcePrag(_) = self.t() {
            self.advance()?;
            self.expect(Tok::ClosePrag)?;
            source = true;
        }
        let pre_level = self.maybe_splice()?;
        let mut safe = false;
        if *self.t() == Tok::Safe {
            self.advance()?;
            safe = true;
        }
        let mut qualified = ImportQualified::Not;
        if *self.t() == Tok::Qualified {
            self.advance()?;
            qualified = ImportQualified::Pre;
        }
        let mut pkg_qual = None;
        if let Tok::String(src, s) = self.t().clone() {
            let t = self.advance()?;
            // `looksLikePackageName`
            if !s.split('-').all(|c| c.chars().all(|x| x.is_alphanumeric()) && !c.chars().all(|x| x.is_ascii_digit())) {
                self.lex.nonfatal.push(crate::lexer::LexError {
                    loc: t.span.start(),
                    end: t.span.end(),
                    file: t.span.file,
                    msg: format!("Parse error: {}\nVersion number or non-alphanumeric character in package name", ascii_quotes(&s)),
                    code: 21926,
                });
            }
            pkg_qual = Some((src, s));
        }
        let module = self.modid()?;
        let post_level = self.maybe_splice()?;
        // `importDeclLevelStyle`
        let level = match (pre_level, post_level) {
            (Some(_), Some((l, t))) => {
                self.lex.nonfatal.push(crate::lexer::LexError {
                    loc: t.span.start(),
                    end: t.span.end(),
                    file: t.span.file,
                    msg: "Multiple occurrences of a splice or quote keyword".to_string(),
                    code: 26105,
                });
                Some(ImportLevelStyle::Post(l))
            }
            (None, Some((l, _))) => Some(ImportLevelStyle::Post(l)),
            (Some((l, _)), None) => Some(ImportLevelStyle::Pre(l)),
            (None, None) => None,
        };
        if *self.t() == Tok::Qualified {
            let t = self.advance()?;
            // `checkImportDecl`
            let err = |msg: &str, code: u32| crate::lexer::LexError {
                loc: t.span.start(),
                end: t.span.end(),
                file: t.span.file,
                msg: msg.to_string(),
                code,
            };
            if !self.lex.exts.has(crate::exts::Ext::ImportQualifiedPost) {
                self.lex.nonfatal.push(err("Found `qualified' in postpositive position. ", 87491));
            }
            if qualified == ImportQualified::Pre {
                self.lex.nonfatal.push(err("Multiple occurrences of 'qualified'", 5661));
            }
            qualified = ImportQualified::Post;
        }
        let mut as_ = None;
        if *self.t() == Tok::As {
            self.advance()?;
            as_ = Some(self.modid()?);
        }
        let mut list = None;
        if *self.t() == Tok::OParen || *self.t() == Tok::Hiding {
            let ls = self.start();
            let kind = if *self.t() == Tok::Hiding {
                self.advance()?;
                ImportListKind::EverythingBut
            } else {
                ImportListKind::Exactly
            };
            self.expect(Tok::OParen)?;
            let items = self.ie_list(false)?;
            self.expect(Tok::CParen)?;
            // `checkImportSpec`: no wildcard with other names
            if let Some(it) = items.iter().find(|i| matches!(i.node, IE::ThingWith(_, IEWildcard::Wildcard(_), _))) {
                return Err(ParseError::new(
                    it.span,
                    81284,
                    "Illegal import form, this syntax can only be used to bundle\npattern synonyms with types in module exports.",
                ));
            }
            list = Some((kind, Located::new(self.span_from(ls), items)));
        }
        let span = self.span_from(start);
        Ok(Located::new(span, ImportDecl { module, pkg_qual, source, safe, qualified, as_, list, level }))
    }

    /// `maybe_splice`: the level of an import, with its token.
    fn maybe_splice(&mut self) -> PResult<Option<(ImportLevel, Token)>> {
        let level = match self.t() {
            Tok::Splice => ImportLevel::Splice,
            Tok::Quote => ImportLevel::Quote,
            _ => return Ok(None),
        };
        Ok(Some((level, self.advance()?)))
    }

    pub fn maybe_warning_pragma(&mut self) -> PResult<Option<Located<WarningTxt>>> {
        let start = self.start();
        match self.t().clone() {
            Tok::DeprecatedPrag(_) => {
                self.advance()?;
                let msgs = self.strings()?;
                self.expect(Tok::ClosePrag)?;
                Ok(Some(Located::new(self.span_from(start), WarningTxt { deprecated: true, category: None, msgs })))
            }
            Tok::WarningPrag(_) => {
                self.advance()?;
                let category = self.warning_category()?;
                let msgs = self.strings()?;
                self.expect(Tok::ClosePrag)?;
                Ok(Some(Located::new(self.span_from(start), WarningTxt { deprecated: false, category, msgs })))
            }
            _ => Ok(None),
        }
    }

    pub fn warning_category(&mut self) -> PResult<Option<Located<Str>>> {
        if *self.t() == Tok::In {
            let start = self.start();
            self.advance()?;
            if let Tok::String(src, _) = self.t().clone() {
                self.advance()?;
                return Ok(Some(Located::new(self.span_from(start), src)));
            }
            return self.parse_error_here();
        }
        Ok(None)
    }

    pub fn strings(&mut self) -> PResult<Vec<Located<(Str, String)>>> {
        match self.t().clone() {
            Tok::String(src, s) => {
                let t = self.advance()?;
                Ok(vec![Located::new(t.span, (src, s))])
            }
            Tok::OBrack => {
                self.advance()?;
                let mut v = Vec::new();
                loop {
                    if let Tok::String(src, s) = self.t().clone() {
                        let t = self.advance()?;
                        v.push(Located::new(t.span, (src, s)));
                        if *self.t() == Tok::Comma {
                            self.advance()?;
                            continue;
                        }
                    }
                    break;
                }
                self.expect(Tok::CBrack)?;
                Ok(v)
            }
            _ => self.parse_error_here(),
        }
    }
}

/// A description of a token for error messages, as GHC shows it.
pub fn token_desc(t: &Token) -> String {
    match &t.tok {
        Tok::VCCurly => "virtual }".to_string(),
        Tok::VOCurly => "virtual {".to_string(),
        Tok::Eof => "<eof>".to_string(),
        Tok::Semi if is_virtual(t) => "virtual ;".to_string(),
        _ => String::new(),
    }
}

/// GHC's `getMonoBind`, applied over a list of declarations: merge adjacent
/// function clauses of the same function.
pub fn getmonobind_decls(decls: Vec<LDecl>) -> Vec<LDecl> {
    let mut out: Vec<LDecl> = Vec::with_capacity(decls.len());
    let mut iter = decls.into_iter().peekable();
    while let Some(d) = iter.next() {
        match d.node {
            Decl::Val(Bind::Fun { id, matches }) if fun_has_args(&matches) => {
                let mut span = d.span;
                let mut alts = matches.alts.node;
                while let Some(next) = iter.peek() {
                    let same = match &next.node {
                        Decl::Val(Bind::Fun { id: id2, .. }) => id2.node.occ == id.node.occ && id2.node.qual == id.node.qual,
                        _ => false,
                    };
                    if !same {
                        break;
                    }
                    let next = iter.next().unwrap();
                    span = span.combine(next.span);
                    if let Decl::Val(Bind::Fun { matches: m2, .. }) = next.node {
                        alts.extend(m2.alts.node);
                    }
                }
                let alts_span = alts.iter().fold(crate::span::NO_SPAN, |s, m| s.combine(m.span));
                out.push(Located::new(
                    span,
                    Decl::Val(Bind::Fun { id, matches: MatchGroup { origin: matches.origin, alts: Located::new(alts_span, alts), ann: ListAnn::default() } }),
                ));
            }
            node => out.push(Located::new(d.span, node)),
        }
    }
    out
}

pub fn getmonobind_binds(binds: Vec<LBind>) -> Vec<LBind> {
    let mut out: Vec<LBind> = Vec::with_capacity(binds.len());
    let mut iter = binds.into_iter().peekable();
    while let Some(d) = iter.next() {
        match d.node {
            Bind::Fun { id, matches } if fun_has_args(&matches) => {
                let mut span = d.span;
                let mut alts = matches.alts.node;
                while let Some(next) = iter.peek() {
                    let same = match &next.node {
                        Bind::Fun { id: id2, .. } => id2.node.occ == id.node.occ && id2.node.qual == id.node.qual,
                        _ => false,
                    };
                    if !same {
                        break;
                    }
                    let next = iter.next().unwrap();
                    span = span.combine(next.span);
                    if let Bind::Fun { matches: m2, .. } = next.node {
                        alts.extend(m2.alts.node);
                    }
                }
                let alts_span = alts.iter().fold(crate::span::NO_SPAN, |s, m| s.combine(m.span));
                out.push(Located::new(span, Bind::Fun { id, matches: MatchGroup { origin: matches.origin, alts: Located::new(alts_span, alts), ann: ListAnn::default() } }));
            }
            node => out.push(Located::new(d.span, node)),
        }
    }
    out
}

fn fun_has_args(m: &MatchGroup) -> bool {
    m.alts.node.len() == 1 && !m.alts.node[0].node.pats.node.is_empty()
}

/// Parse a whole module. An error comes with the name of the file its
/// span is in (a `LINE` pragma can name another file).
pub fn parse_module(src: &str, file: &str, exts: ExtSet) -> Result<ParsedModule, (ParseError, String)> {
    match parse_module_with(src, file, exts, false) {
        // GHC 9.12.1's lexer crashes on this file, which stops HLint 3.11.
        // Lex it as GHC 9.12.3, which fixed the crash, does.
        Err((e, _)) if e.code == crate::lexer::LEXER_CRASH => parse_module_with(src, file, exts, true),
        r => r,
    }
}

fn parse_module_with(src: &str, file: &str, exts: ExtSet, strings_9_12_3: bool) -> Result<ParsedModule, (ParseError, String)> {
    let mut p = Parser::new_with(src, file, exts, strings_9_12_3).map_err(|e| (e, file.to_string()))?;
    p.parse_module().map_err(|e| {
        let name = p.lex.files.get(e.span.file as usize).cloned().unwrap_or_else(|| file.to_string());
        (e, name)
    })
}

/// Parse a standalone expression (GHC's `parseExpression`), as HLint does
/// for the rules in its configuration.
pub fn parse_expression(src: &str, exts: ExtSet) -> PResult<LExpr> {
    let mut p = Parser::new(src, "<interactive>", exts)?;
    // The lexer starts at the beginning of a line with no layout context.
    let e = p.exp()?;
    while *p.t() == Tok::Semi {
        p.advance()?;
    }
    if *p.t() != Tok::Eof {
        return p.parse_error_here();
    }
    Ok(e)
}

/// Parse a single import declaration.
pub fn parse_import(src: &str, exts: ExtSet) -> PResult<LImportDecl> {
    let mut p = Parser::new(src, "<interactive>", exts)?;
    let i = p.importdecl()?;
    while *p.t() == Tok::Semi {
        p.advance()?;
    }
    if *p.t() != Tok::Eof {
        return p.parse_error_here();
    }
    Ok(i)
}

/// Parse a single declaration.
pub fn parse_decl(src: &str, exts: ExtSet) -> PResult<LDecl> {
    let mut p = Parser::new(src, "<interactive>", exts)?;
    let d = match p.topdecl()? {
        Some(d) => d,
        None => return p.parse_error_here(),
    };
    while *p.t() == Tok::Semi {
        p.advance()?;
    }
    if *p.t() != Tok::Eof {
        return p.parse_error_here();
    }
    Ok(d)
}

/// GHC's `quotes` without Unicode: `x', unless the text already starts or
/// ends with a quote.
pub fn ascii_quotes(s: &str) -> String {
    if s.starts_with('\'') || s.ends_with('\'') {
        s.to_string()
    } else {
        format!("`{}'", s)
    }
}
