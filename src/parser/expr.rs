//! Expression grammar (`exp`, `infixexp`, `fexp`, `aexp`, ...).

use super::{quoter_span, PResult, Parser};
use crate::ast::*;
use crate::exts::Ext;
use crate::lexer::Tok;
use crate::span::{Span, Str, NO_SPAN};

pub fn bx<T>(x: T) -> Box<T> {
    Box::new(x)
}

impl<'a> Parser<'a> {
    /// Can the current token start an `aexp`?
    pub fn starts_aexp(&self) -> bool {
        let t = self.t();
        if Self::is_varid_tok(t) {
            return true;
        }
        matches!(
            t,
            Tok::QVarId(..)
                | Tok::ConId(_)
                | Tok::QConId(..)
                | Tok::OParen
                | Tok::OBrack
                | Tok::OUbxParen
                | Tok::Char(..)
                | Tok::String(..)
                | Tok::StringMulti(..)
                | Tok::Integer(..)
                | Tok::Rational(..)
                | Tok::PrimChar(..)
                | Tok::PrimString(..)
                | Tok::PrimInt(..)
                | Tok::PrimWord(..)
                | Tok::PrimIntN(..)
                | Tok::PrimWordN(..)
                | Tok::PrimFloat(..)
                | Tok::PrimDouble(..)
                | Tok::Underscore
                | Tok::DupIpVarId(_)
                | Tok::LabelVarId(..)
                | Tok::Dollar
                | Tok::DollarDollar
                | Tok::SimpleQuote
                | Tok::TyQuote
                | Tok::OpenExpQuote(_)
                | Tok::OpenTExpQuote(_)
                | Tok::OpenTypQuote
                | Tok::OpenPatQuote
                | Tok::OpenDecQuote
                | Tok::QuasiQuote(..)
                | Tok::QQuasiQuote(..)
                | Tok::Lam
                | Tok::Let
                | Tok::If
                | Tok::Case
                | Tok::Do(_)
                | Tok::Mdo(_)
                | Tok::Proc
                | Tok::Tilde
                | Tok::Bang
                | Tok::PrefixMinus
                | Tok::OParenBar
        )
    }

    fn starts_exp10(&self) -> bool {
        self.starts_aexp() || matches!(self.t(), Tok::Minus | Tok::Static | Tok::SccPrag(_))
    }

    /// `exp`: `infixexp :: ctype`, `infixexp`, pragma-prefixed, `type atype`.
    pub fn exp(&mut self) -> PResult<LExpr> {
        self.exp_gen(false)
    }

    /// `exp2`: like exp, but allowing view patterns and arrows.
    pub fn exp2(&mut self) -> PResult<LExpr> {
        self.exp_gen(true)
    }

    fn exp_gen(&mut self, infix2: bool) -> PResult<LExpr> {
        let start = self.start();
        if let Tok::SccPrag(src) = self.t().clone() {
            // exp_prag(exp_gen)
            self.advance()?;
            let label = self.scc_label()?;
            self.expect(Tok::ClosePrag)?;
            let e = self.exp_gen(infix2)?;
            let span = self.span_from(start);
            return Ok(Located::new(span, Expr::PragE(PragE::Scc(src, label), bx(e))));
        }
        if *self.t() == Tok::Type {
            self.advance()?;
            let t = self.atype()?;
            return Ok(Located::new(self.span_from(start), Expr::EmbTy(bx(t))));
        }
        let e = if infix2 { self.infixexp2()? } else { self.infixexp(false)? };
        if *self.t() == Tok::DColon {
            self.reject_pragma(&e);
        }
        match self.t() {
            Tok::LArrowTail | Tok::RArrowTail | Tok::LLArrowTail | Tok::RRArrowTail => {
                let (ho, ltr) = match self.t() {
                    Tok::LArrowTail => (false, true),
                    Tok::RArrowTail => (false, false),
                    Tok::LLArrowTail => (true, true),
                    _ => (true, false),
                };
                self.advance()?;
                let r = self.exp()?;
                let span = self.span_from(start);
                let (f, a) = if ltr { (e, r) } else { (r, e) };
                self.has_expr_ctx_cand = true;
                Ok(Located::new(span, Expr::PArrApp(bx(f), bx(a), ho, ltr)))
            }
            Tok::DColon => {
                self.advance()?;
                let t = self.ctype()?;
                let span = self.span_from(start);
                let sig = sig_type_from(t);
                Ok(Located::new(span, Expr::ExprWithTySig(bx(e), bx(sig))))
            }
            _ => Ok(e),
        }
    }

    /// `infixexp2`: infixexp, possibly followed by `->` (view pattern or
    /// function arrow), or a context or forall.
    fn infixexp2(&mut self) -> PResult<LExpr> {
        let start = self.start();
        if *self.t() == Tok::Forall {
            let tele = self.forall_telescope()?;
            let e = self.infixexp2()?;
            return Ok(Located::new(self.span_from(start), Expr::ForAll(bx(tele.node), bx(e))));
        }
        let e = self.infixexp(true)?;
        match self.t() {
            Tok::Percent => {
                // infixexp expmult '->' infixexp2
                self.advance()?;
                let m = self.aexp()?;
                self.expect(Tok::RArrow)?;
                let r = self.infixexp2()?;
                Ok(Located::new(self.span_from(start), Expr::FunArr(Some(bx(m)), bx(e), bx(r))))
            }
            Tok::Lolly => {
                self.advance()?;
                let r = self.infixexp2()?;
                Ok(Located::new(self.span_from(start), Expr::FunArr(None, bx(e), bx(r))))
            }
            Tok::RArrow => {
                self.advance()?;
                let r = self.infixexp2()?;
                Ok(Located::new(self.span_from(start), Expr::PView(bx(e), bx(r))))
            }
            Tok::DArrow => {
                self.advance()?;
                let r = self.infixexp2()?;
                let ctx = match e.node {
                    Expr::ExplicitTuple(args, _) => {
                        args.into_iter().filter_map(|a| if let TupArg::Present(x) = a.node { Some(x) } else { None }).collect()
                    }
                    _ => vec![e.clone()],
                };
                Ok(Located::new(self.span_from(start), Expr::Qual(Located::new(e.span, ctx), bx(r))))
            }
            _ => Ok(e),
        }
    }

    /// `infixexp`: exp10 (qop exp10p)*. Operator applications are built
    /// left-nested; fixities are resolved afterwards. If `section_ok`, an
    /// operator that is not followed by an operand is left for the caller
    /// (a left section).
    pub fn infixexp(&mut self, section_ok: bool) -> PResult<LExpr> {
        let start = self.start();
        let mut e = self.exp10()?;
        loop {
            if !self.is_qop_start() {
                break;
            }
            let snap = self.snapshot();
            let op = self.qop(true)?;
            if !self.starts_exp10() {
                if section_ok {
                    self.restore(snap);
                    break;
                }
            }
            let rhs = self.exp10p()?;
            self.reject_pragma(&e);
            let span = self.span_from(start);
            e = Located::new(span, Expr::OpApp(bx(e), bx(op), bx(rhs)));
        }
        Ok(e)
    }

    /// The label of an SCC pragma (`getSCC` for strings).
    fn scc_label(&mut self) -> PResult<Str> {
        let label = match self.t().clone() {
            Tok::String(src, s) => {
                if s.contains(' ') {
                    return Err(super::ParseError::new(self.tok.span, 76176, "Spaces are not allowed in SCCs"));
                }
                src
            }
            Tok::VarId(s) => s,
            _ => return self.parse_error_here(),
        };
        self.advance()?;
        Ok(label)
    }

    /// `rejectPragmaPV`: a pragma may not be the left operand of an
    /// operator or a signature (a non-fatal error).
    fn reject_pragma(&mut self, e: &LExpr) {
        match &e.node {
            Expr::OpApp(_, _, r) => self.reject_pragma(r),
            Expr::PragE(..) => {
                let d = crate::pretty::ppr::ppr_lexpr(e);
                let msg = match &e.node {
                    Expr::PragE(PragE::Scc(src, lbl), _) => {
                        let open = if src.is_empty() { "{-# SCC".to_string() } else { src.to_string() };
                        format!("A pragma is not allowed in this position: {} {} #-}}", open, lbl)
                    }
                    _ => crate::pretty::ppr::show(&d),
                };
                self.lex.nonfatal.push(crate::lexer::LexError { loc: e.span.start(), end: e.span.end(), file: e.span.file, msg, code: 85314 });
            }
            _ => {}
        }
    }

    fn exp10p(&mut self) -> PResult<LExpr> {
        let start = self.start();
        if let Tok::SccPrag(src) = self.t().clone() {
            self.advance()?;
            let label = self.scc_label()?;
            self.expect(Tok::ClosePrag)?;
            let e = self.exp10p()?;
            return Ok(Located::new(self.span_from(start), Expr::PragE(PragE::Scc(src, label), bx(e))));
        }
        self.exp10()
    }

    /// `exp10`: `- fexp` or fexp.
    fn exp10(&mut self) -> PResult<LExpr> {
        let start = self.start();
        if *self.t() == Tok::Minus {
            self.advance()?;
            let e = self.fexp()?;
            return Ok(Located::new(self.span_from(start), Expr::NegApp(bx(e))));
        }
        self.fexp()
    }

    /// `fexp`: application.
    /// `checkExpBlockArguments`: a block in a function application needs
    /// `BlockArguments` (a non-fatal error).
    fn check_block_argument(&mut self, e: &LExpr) {
        if self.lex.exts.has(Ext::BlockArguments) {
            return;
        }
        let (what, code) = match &e.node {
            Expr::Do(DoFlavour::DoExpr(m), ..) => (format!("{}do block", m.as_ref().map(|m| format!("{}.", m)).unwrap_or_default()), 52095),
            Expr::Do(DoFlavour::MDoExpr(m), ..) => (format!("{}mdo block", m.as_ref().map(|m| format!("{}.", m)).unwrap_or_default()), 67630),
            Expr::Case(..) => ("case expression".to_string(), 25037),
            Expr::Lam(v, _) => {
                let kw = match v {
                    LamVariant::Single => "lambda",
                    LamVariant::Case => "\\case",
                    LamVariant::Cases => "\\cases",
                };
                (format!("{} expression", kw), 6074)
            }
            Expr::Let(..) => ("let expression".to_string(), 90355),
            Expr::If(..) => ("if expression".to_string(), 1239),
            Expr::Proc(..) => ("proc expression".to_string(), 4807),
            _ => return,
        };
        use crate::pretty::doc::{nest, text, vcat};
        let d = vcat(vec![text(&format!("Unexpected {} in function application:", what)), nest(4, crate::pretty::ppr::ppr_lexpr(e))]);
        let msg = crate::pretty::ppr::show_msg(d);
        self.lex.nonfatal.push(crate::lexer::LexError { loc: e.span.start(), end: e.span.end(), file: e.span.file, msg, code });
    }

    pub fn fexp(&mut self) -> PResult<LExpr> {
        let start = self.start();
        let mut e = if *self.t() == Tok::Static {
            self.advance()?;
            let a = self.aexp()?;
            Located::new(self.span_from(start), Expr::Static(bx(a)))
        } else {
            self.aexp()?
        };
        loop {
            if *self.t() == Tok::TypeApp {
                self.advance()?;
                let t = self.atype()?;
                self.check_block_argument(&e);
                e = Located::new(self.span_from(start), Expr::AppType(bx(e), bx(t)));
            } else if self.starts_aexp() {
                let a = self.aexp()?;
                self.check_block_argument(&e);
                self.check_block_argument(&a);
                e = Located::new(self.span_from(start), Expr::App(bx(e), bx(a)));
            } else {
                break;
            }
        }
        Ok(e)
    }

    /// `aexp`
    pub fn aexp(&mut self) -> PResult<LExpr> {
        let start = self.start();
        match self.t() {
            Tok::Tilde => {
                self.advance()?;
                let e = self.aexp()?;
                self.has_expr_ctx_cand = true;
                Ok(Located::new(self.span_from(start), Expr::PLazy(bx(e))))
            }
            Tok::Bang => {
                self.advance()?;
                let e = self.aexp()?;
                self.has_expr_ctx_cand = true;
                Ok(Located::new(self.span_from(start), Expr::PBang(bx(e))))
            }
            Tok::PrefixMinus => {
                self.advance()?;
                let e = self.aexp()?;
                Ok(Located::new(self.span_from(start), Expr::NegApp(bx(e))))
            }
            Tok::Let => {
                self.advance()?;
                let binds = self.binds()?;
                self.expect(Tok::In)?;
                let e = self.exp()?;
                Ok(Located::new(self.span_from(start), Expr::Let(binds, bx(e))))
            }
            Tok::Lam => self.lambda(),
            Tok::If => self.if_expr(),
            Tok::Case => {
                self.advance()?;
                let scrut = self.exp()?;
                self.expect(Tok::Of)?;
                let ann = ListAnn { braces: *self.t() == Tok::OCurly, comments: false };
                let alts = self.altslist(MatchContext::CaseAlt, false)?;
                let span = self.span_from(start);
                Ok(Located::new(span, Expr::Case(bx(scrut), MatchGroup { origin: Origin::FromSource, alts, ann })))
            }
            Tok::Do(_) => {
                let Tok::Do(q) = self.advance()?.tok else { unreachable!() };
                let ann = ListAnn { braces: *self.t() == Tok::OCurly, comments: false };
                let stmts = self.stmtlist()?;
                let span = self.span_from(start);
                Ok(Located::new(span, Expr::Do(DoFlavour::DoExpr(q), stmts, ann)))
            }
            Tok::Mdo(_) => {
                let Tok::Mdo(q) = self.advance()?.tok else { unreachable!() };
                let ann = ListAnn { braces: *self.t() == Tok::OCurly, comments: false };
                let stmts = self.stmtlist()?;
                let span = self.span_from(start);
                Ok(Located::new(span, Expr::Do(DoFlavour::MDoExpr(q), stmts, ann)))
            }
            Tok::Proc => {
                self.advance()?;
                let p = self.aexp()?;
                let p = self.expr_to_pat(p)?;
                self.expect(Tok::RArrow)?;
                let c = self.exp()?;
                let span = self.span_from(start);
                let cmd = self.expr_to_cmd(c)?;
                Ok(Located::new(span, Expr::Proc(bx(p), bx(Located::new(span, bx(cmd))))))
            }
            _ => {
                // qvar TIGHT_INFIX_AT aexp (`Tok::At` is tight-infix so `@` must immediately follow)
                if self.lex.peek_byte() == Some(b'@') && (Self::is_varid_tok(self.t()) || matches!(self.t(), Tok::QVarId(..))) {
                    let nxt = self.peek2()?;
                    if nxt.tok == Tok::At {
                        let n = self.qvarid_or_qconid().unwrap();
                        let nt = self.advance()?;
                        self.advance()?; // @
                        let e = self.aexp()?;
                        let span = self.span_from(start);
                        self.has_expr_ctx_cand = true;
                        return Ok(Located::new(span, Expr::PAs(Located::new(nt.span, n), bx(e))));
                    }
                }
                if *self.t() == Tok::OParen
                    && !self.lex.peek_nonspace_byte().is_some_and(|b| {
                        b.is_ascii_lowercase()
                            || b.is_ascii_digit()
                            || matches!(b, b'(' | b')' | b'[' | b']' | b'"' | b'\'' | b'_')
                    })
                    && matches!(self.peek2()?.tok, Tok::VarSym(_) | Tok::QVarSym(..))
                {
                    // `(op)@p`
                    let s = self.snapshot();
                    if let Ok(n) = self.qvar() {
                        if *self.t() == Tok::At {
                            self.advance()?;
                            let e = self.aexp()?;
                            let span = self.span_from(start);
                            self.has_expr_ctx_cand = true;
                            return Ok(Located::new(span, Expr::PAs(n, bx(e))));
                        }
                    }
                    self.restore(s);
                }
                self.aexp1()
            }
        }
    }

    fn lambda(&mut self) -> PResult<LExpr> {
        let start = self.start();
        self.expect(Tok::Lam)?;
        match self.t() {
            Tok::Lcase => {
                self.advance()?;
                let ann = ListAnn { braces: *self.t() == Tok::OCurly, comments: false };
                let alts = self.altslist(MatchContext::LamAlt(LamVariant::Case), false)?;
                let span = self.span_from(start);
                Ok(Located::new(span, Expr::Lam(LamVariant::Case, MatchGroup { origin: Origin::FromSource, alts, ann })))
            }
            Tok::Lcases => {
                self.advance()?;
                let ann = ListAnn { braces: *self.t() == Tok::OCurly, comments: false };
                let alts = self.altslist(MatchContext::LamAlt(LamVariant::Cases), true)?;
                let span = self.span_from(start);
                Ok(Located::new(span, Expr::Lam(LamVariant::Cases, MatchGroup { origin: Origin::FromSource, alts, ann })))
            }
            _ => {
                let pats = self.argpats()?;
                let arrow = self.start();
                self.expect(Tok::RArrow)?;
                let body = self.exp()?;
                let span = self.span_from(start);
                let grhs_span = self.span_from(arrow);
                let pats_span = list_span(&pats);
                if pats.is_empty() {
                    self.has_expr_ctx_cand = true;
                }
                let m = Match {
                    ctxt: MatchContext::LamAlt(LamVariant::Single),
                    pats: Located::new(pats_span, pats),
                    grhss: GRHSs {
                        grhss: vec![Located::new(grhs_span, GRHS { guards: vec![], body })],
                        binds: LocalBinds::Empty,
                        ann: ListAnn::default(),
                    },
                };
                let alts = Located::new(span, vec![Located::new(span, m)]);
                Ok(Located::new(span, Expr::Lam(LamVariant::Single, MatchGroup { origin: Origin::FromSource, alts, ann: ListAnn::default() })))
            }
        }
    }

    /// `argpats`: apat or `@atype`, zero or more.
    pub fn argpats(&mut self) -> PResult<Vec<LPat>> {
        let mut pats = Vec::new();
        loop {
            if *self.t() == Tok::TypeApp {
                let start = self.start();
                self.advance()?;
                let t = self.atype()?;
                pats.push(Located::new(self.span_from(start), Pat::Invis(bx(t))));
            } else if self.starts_aexp() {
                let e = self.aexp()?;
                pats.push(self.expr_to_pat(e)?);
            } else {
                break;
            }
        }
        Ok(pats)
    }

    fn if_expr(&mut self) -> PResult<LExpr> {
        let start = self.start();
        self.expect(Tok::If)?;
        if *self.t() == Tok::Vbar || *self.t() == Tok::OCurly {
            // MultiWayIf
            let explicit = *self.t() == Tok::OCurly;
            if explicit {
                self.advance()?;
            }
            let mut grhss = Vec::new();
            while *self.t() == Tok::Vbar {
                grhss.push(self.gdpat(true)?);
            }
            if explicit {
                self.expect(Tok::CCurly)?;
            } else {
                self.close_layout()?;
            }
            let span = self.span_from(start);
            return Ok(Located::new(span, Expr::MultiIf(grhss)));
        }
        let c = self.exp()?;
        let semi1 = self.eat(&Tok::Semi)?;
        self.expect(Tok::Then)?;
        let t = self.exp()?;
        let semi2 = self.eat(&Tok::Semi)?;
        self.expect(Tok::Else)?;
        let e = self.exp()?;
        let span = self.span_from(start);
        // `checkDoAndIfThenElse`
        if (semi1 || semi2) && !self.lex.exts.has(Ext::DoAndIfThenElse) {
            use crate::pretty::doc::{beside, beside_sp, nest, text, vcat};
            use crate::pretty::ppr::ppr_lexpr;
            let semi = |b: bool| if b { text(";") } else { crate::pretty::doc::empty() };
            let expr = beside_sp(
                beside_sp(
                    beside_sp(beside_sp(beside_sp(text("if"), beside(ppr_lexpr(&c), semi(semi1))), text("then")), beside(ppr_lexpr(&t), semi(semi2))),
                    text("else"),
                ),
                ppr_lexpr(&e),
            );
            let msg = crate::pretty::ppr::show_msg(vcat(vec![text("Unexpected semi-colons in conditional:"), nest(4, expr)]));
            let at = c.span.combine(e.span);
            self.lex.nonfatal.push(crate::lexer::LexError { loc: at.start(), end: at.end(), file: at.file, msg, code: 75254 });
        }
        Ok(Located::new(span, Expr::If(bx(c), bx(t), bx(e))))
    }

    /// `gdpat`: `| guardquals -> exp` (or `=` when `eq` is false... see gdrh).
    pub fn gdpat(&mut self, arrow: bool) -> PResult<LGRHS> {
        let start = self.start();
        self.expect(Tok::Vbar)?;
        let guards = self.guardquals()?;
        if arrow {
            self.expect(Tok::RArrow)?;
        } else {
            self.expect(Tok::Equal)?;
        }
        let body = self.exp()?;
        Ok(Located::new(self.span_from(start), GRHS { guards, body }))
    }

    pub fn guardquals(&mut self) -> PResult<Vec<LStmt>> {
        let mut v = vec![self.qual()?];
        while *self.t() == Tok::Comma {
            self.advance()?;
            v.push(self.qual()?);
        }
        Ok(v)
    }

    /// `qual`: `bindpat <- exp` | `exp` | `let binds`.
    pub fn qual(&mut self) -> PResult<LStmt> {
        let start = self.start();
        if *self.t() == Tok::Let {
            self.advance()?;
            let binds = self.binds()?;
            if *self.t() == Tok::In {
                // `let ... in e` is an expression statement
                self.advance()?;
                let e = self.exp()?;
                let span = self.span_from(start);
                let le = Located::new(span, Expr::Let(binds, bx(e)));
                return self.finish_qual_expr(start, le);
            }
            return Ok(Located::new(self.span_from(start), Stmt::Let(binds)));
        }
        let e = self.exp()?;
        self.finish_qual_expr(start, e)
    }

    fn finish_qual_expr(&mut self, start: Span, e: LExpr) -> PResult<LStmt> {
        if *self.t() == Tok::LArrow {
            self.advance()?;
            let p = self.expr_to_pat(e)?;
            let rhs = self.exp()?;
            return Ok(Located::new(self.span_from(start), Stmt::Bind(p, rhs)));
        }
        let span = e.span;
        Ok(Located::new(span, Stmt::Body(e)))
    }

    /// `altslist(pats)`: case alternatives.
    pub fn altslist(&mut self, ctxt: MatchContext, multi: bool) -> PResult<Located<Vec<LMatch>>> {
        let start = self.start();
        if *self.t() == Tok::OCurly {
            let (alts, _) = self.block(|p| p.alt(ctxt.clone(), multi).map(Some))?;
            return Ok(Located::new(self.span_from(start), alts));
        }
        if *self.t() != Tok::VOCurly {
            return self.parse_error_here();
        }
        let (alts, span) = self.block(|p| {
            if p.starts_alt(multi) { p.alt(ctxt.clone(), multi).map(Some) } else { Ok(None) }
        })?;
        Ok(Located::new(span, alts))
    }

    /// Whether an alternative can start here: `pats1` is an expression,
    /// `argpats` a sequence of `aexp`s (so not `-`).
    fn starts_alt(&self, multi: bool) -> bool {
        if multi {
            return self.starts_aexp() || matches!(self.t(), Tok::TypeApp | Tok::RArrow | Tok::Vbar | Tok::Type);
        }
        self.starts_exp10() || *self.t() == Tok::Type
    }

    fn alt(&mut self, ctxt: MatchContext, multi: bool) -> PResult<LMatch> {
        let start = self.start();
        let pats = if multi {
            self.argpats()?
        } else {
            vec![self.pat()?]
        };
        let pats_span = list_span(&pats);
        let grhss = self.alt_rhs()?;
        let span = self.span_from(start);
        Ok(Located::new(span, Match { ctxt, pats: Located::new(pats_span, pats), grhss }))
    }

    /// `pat`: an expression converted to a pattern (with or-patterns).
    pub fn pat(&mut self) -> PResult<LPat> {
        let start = self.start();
        let e = self.exp()?;
        if *self.t() != Tok::Semi {
            return self.expr_to_pat(e);
        }
        // `orpats`: the patterns are checked as the rule reduces, the last
        // one first
        let mut es = vec![e];
        while *self.t() == Tok::Semi {
            self.advance()?;
            es.push(self.exp()?);
        }
        let ps = self.or_pats(es)?;
        Ok(Located::new(self.span_from(start), Pat::Or(ps)))
    }

    /// The patterns of `orpats`, checked last first, and `hintOrPats`.
    pub fn or_pats(&mut self, es: Vec<LExpr>) -> PResult<Vec<LPat>> {
        let span = es[0].span.combine(es[es.len() - 1].span);
        let mut ps = Vec::with_capacity(es.len());
        for e in es.into_iter().rev() {
            ps.push(self.expr_to_pat(e)?);
        }
        ps.reverse();
        if !self.lex.exts.has(Ext::OrPatterns) {
            let p = Located::new(span, Pat::Or(ps.clone()));
            let msg = crate::pretty::ppr::msg_with("Illegal or-pattern:", crate::pretty::ppr::ppr_lpat(&p));
            self.lex.nonfatal.push(crate::lexer::LexError { loc: span.start(), end: span.end(), file: span.file, msg, code: 29847 });
        }
        Ok(ps)
    }

    fn alt_rhs(&mut self) -> PResult<GRHSs> {
        let grhss = if *self.t() == Tok::RArrow {
            let start = self.start();
            self.advance()?;
            let body = self.exp()?;
            vec![Located::new(self.span_from(start), GRHS { guards: vec![], body })]
        } else if *self.t() == Tok::Vbar {
            let mut v = Vec::new();
            while *self.t() == Tok::Vbar {
                v.push(self.gdpat(true)?);
            }
            v
        } else {
            return self.parse_error_here();
        };
        let binds = self.wherebinds()?;
        Ok(GRHSs { grhss, binds, ann: ListAnn::default() })
    }

    /// `stmtlist`
    pub fn stmtlist(&mut self) -> PResult<Located<Vec<LStmt>>> {
        let start = self.start();
        if *self.t() == Tok::OCurly {
            let (stmts, _) = self.block(|p| p.stmt().map(Some))?;
            return Ok(Located::new(self.span_from(start), stmts));
        }
        let (stmts, span) = self.block(|p| if p.starts_stmt() { p.stmt().map(Some) } else { Ok(None) })?;
        Ok(Located::new(span, stmts))
    }

    fn starts_stmt(&self) -> bool {
        self.starts_exp10() || matches!(self.t(), Tok::Let | Tok::Rec | Tok::Type)
    }

    fn stmt(&mut self) -> PResult<LStmt> {
        if *self.t() == Tok::Rec {
            let start = self.start();
            self.advance()?;
            let stmts = self.stmtlist()?;
            return Ok(Located::new(self.span_from(start), Stmt::Rec(stmts)));
        }
        self.qual()
    }

    /// `aexp1`: record construction/update and field selection.
    fn aexp1(&mut self) -> PResult<LExpr> {
        let start = self.start();
        let mut e = self.aexp2()?;
        loop {
            match self.t() {
                Tok::OCurly => {
                    e = self.record_braces(start, e)?;
                }
                Tok::Proj(false) => {
                    let ds = self.start();
                    self.advance()?;
                    let f = self.field()?;
                    let fspan = self.span_from(ds);
                    let span = self.span_from(start);
                    e = Located::new(span, Expr::GetField(bx(e), Located::new(fspan, f.node)));
                }
                _ => break,
            }
        }
        Ok(e)
    }

    /// `field`: a varid used as a field name.
    fn field(&mut self) -> PResult<Located<Str>> {
        let n = self.varid(NameSpace::Var)?;
        Ok(Located::new(n.span, n.node.occ))
    }

    fn record_braces(&mut self, start: Span, e: LExpr) -> PResult<LExpr> {
        let r = self.record_braces_inner(start, e)?;
        self.check_record_syntax(r.span, || crate::pretty::ppr::show_expr(&r));
        Ok(r)
    }

    fn record_braces_inner(&mut self, start: Span, e: LExpr) -> PResult<LExpr> {
        self.expect(Tok::OCurly)?;
        let mut fields: Vec<Located<RecField<LExpr>>> = Vec::new();
        let mut proj_fields: Vec<Located<RecProjField>> = Vec::new();
        let mut dotdot = None;
        loop {
            // `fbinds`: no field after a trailing comma
            if *self.t() == Tok::CCurly && fields.is_empty() && proj_fields.is_empty() {
                break;
            }
            if *self.t() == Tok::DotDot {
                let t = self.advance()?;
                dotdot = Some(Located::new(t.span, fields.len()));
                break;
            }
            let fstart = self.start();
            // field.field = e (OverloadedRecordUpdate syntax)
            let lhs = self.qvar()?;
            if *self.t() == Tok::Proj(false) {
                let mut path = vec![Located::new(lhs.span, lhs.node.occ.clone())];
                while *self.t() == Tok::Proj(false) {
                    self.advance()?;
                    let f = self.field()?;
                    path.push(f);
                }
                let pspan = self.span_from(fstart);
                if *self.t() == Tok::Equal {
                    self.advance()?;
                    let rhs = self.texp()?;
                    proj_fields.push(Located::new(
                        self.span_from(fstart),
                        RecProjField { lhs: Located::new(pspan, path), rhs, pun: false },
                    ));
                } else {
                    let last = path.last().unwrap().clone();
                    let var = Located::new(last.span, Expr::Var(Located::new(last.span, RdrName::var(&last.node))));
                    proj_fields.push(Located::new(pspan, RecProjField { lhs: Located::new(pspan, path), rhs: var, pun: true }));
                }
            } else if *self.t() == Tok::Equal {
                self.advance()?;
                let rhs = self.texp()?;
                fields.push(Located::new(self.span_from(fstart), RecField { lhs, rhs, pun: false }));
            } else {
                let pun_rhs = Located::new(NO_SPAN, Expr::Var(Located::new(NO_SPAN, RdrName::var("pun-right-hand-side"))));
                fields.push(Located::new(lhs.span, RecField { lhs, rhs: pun_rhs, pun: true }));
            }
            if *self.t() == Tok::Comma {
                self.advance()?;
                continue;
            }
            break;
        }
        self.expect(Tok::CCurly)?;
        let span = self.span_from(start);
        // mkRecConstrOrUpdate
        if let Expr::Var(n) = &e.node {
            if n.node.is_con() || (n.node.exact && n.node.ns == NameSpace::Data) {
                if let Some(p) = proj_fields.first() {
                    return Err(super::ParseError::new(
                        p.span,
                        26832,
                        "Use of OverloadedRecordDot '.' not valid ('.' isn't allowed when constructing records or in record patterns)",
                    ));
                }
                return Ok(Located::new(span, Expr::RecordCon(n.clone(), bx(RecFields { fields, dotdot }))));
            }
        }
        // The errors of an update are GHC's `DisambECP HsExpr` errors: a
        // pattern reports others, so they wait until the expression is used.
        let pend = |p: &mut Self, at: Span, code: u32, msg: &str| {
            p.lex.pending.push(crate::lexer::LexError { loc: at.start(), end: at.end(), file: at.file, msg: msg.to_string(), code });
        };
        let mut failed = false;
        if let Some(dd) = &dotdot {
            pend(self, dd.span, 70712, "You cannot use `..' in a record update");
            failed = true;
        }
        // mkRdrRecordUpd
        if self.lex.exts.has(Ext::OverloadedRecordUpdate) || !proj_fields.is_empty() {
            if !failed && self.lex.exts.has(Ext::OverloadedRecordUpdate) {
                if let Some(q) = fields.iter().find(|f| f.node.lhs.node.qual.is_some()) {
                    pend(self, q.node.lhs.span, 94863, "Fields cannot be qualified when OverloadedRecordUpdate is enabled");
                }
            } else if !failed {
                pend(self, e.span, 82135, "Illegal overloaded record update");
            }
            // `toProjUpdates`, keeping the order the fields were written in
            let mut all: Vec<Located<RecProjField>> = fields
                .into_iter()
                .map(|f| {
                    let l = f.node.lhs;
                    let path = vec![Located::new(l.span, l.node.occ.clone())];
                    let rhs = if f.node.pun { Located::new(NO_SPAN, Expr::Var(Located::new(NO_SPAN, RdrName::var(&l.node.occ)))) } else { f.node.rhs };
                    Located::new(f.span, RecProjField { lhs: Located::new(l.span, path), rhs, pun: f.node.pun })
                })
                .collect();
            all.extend(proj_fields);
            all.sort_by_key(|f| (f.span.sl, f.span.sc));
            return Ok(Located::new(span, Expr::RecordUpd(bx(e), RecUpdFields::Overloaded(all))));
        }
        Ok(Located::new(span, Expr::RecordUpd(bx(e), RecUpdFields::Regular(fields))))
    }

    /// `qvar`: qvarid | ( varsym ) | ( qvarsym )
    pub fn qvar(&mut self) -> PResult<LName> {
        let start = self.start();
        match self.t() {
            Tok::QVarId(..) => {
                let Tok::QVarId(q, s) = self.advance()?.tok else { unreachable!() };
                Ok(Located::new(start, RdrName::qual(&q, &s, NameSpace::Var)))
            }
            Tok::OParen => {
                self.advance()?;
                let n = match self.t() {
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
            _ => self.varid(NameSpace::Var),
        }
    }

    /// `var`: varid | ( varsym )
    pub fn var(&mut self) -> PResult<LName> {
        let start = self.start();
        if *self.t() == Tok::OParen {
            self.advance()?;
            let n = match Self::varsym_text(self.t(), true) {
                Some(s) => RdrName::unqual(&s, NameSpace::Var),
                None => return self.parse_error_here(),
            };
            self.advance()?;
            self.expect(Tok::CParen)?;
            return Ok(Located::new(self.span_from(start), n));
        }
        self.varid(NameSpace::Var)
    }

    fn lit_expr(&mut self) -> PResult<Option<LExpr>> {
        if !matches!(
            self.t(),
            Tok::Char(..)
                | Tok::String(..)
                | Tok::StringMulti(..)
                | Tok::PrimChar(..)
                | Tok::PrimString(..)
                | Tok::PrimInt(..)
                | Tok::PrimWord(..)
                | Tok::PrimIntN(..)
                | Tok::PrimWordN(..)
                | Tok::PrimFloat(_)
                | Tok::PrimDouble(_)
                | Tok::Integer(..)
                | Tok::Rational(_)
        ) {
            return Ok(None);
        }
        let t = self.advance()?;
        let e = match t.tok {
            Tok::Char(s, c) => Expr::Lit(Lit::Char(s, c)),
            Tok::String(s, v) => Expr::Lit(Lit::String(s, v)),
            Tok::StringMulti(s, v) => Expr::Lit(Lit::String(s, v)),
            Tok::PrimChar(s, c) => Expr::Lit(Lit::CharPrim(s, c)),
            Tok::PrimString(s, v) => Expr::Lit(Lit::StringPrim(s, v)),
            Tok::PrimInt(s, v) => Expr::Lit(Lit::IntPrim(s, v)),
            Tok::PrimWord(s, v) => Expr::Lit(Lit::WordPrim(s, v)),
            Tok::PrimIntN(s, v, n) => Expr::Lit(match n {
                8 => Lit::Int8Prim(s, v),
                16 => Lit::Int16Prim(s, v),
                32 => Lit::Int32Prim(s, v),
                _ => Lit::Int64Prim(s, v),
            }),
            Tok::PrimWordN(s, v, n) => Expr::Lit(match n {
                8 => Lit::Word8Prim(s, v),
                16 => Lit::Word16Prim(s, v),
                32 => Lit::Word32Prim(s, v),
                _ => Lit::Word64Prim(s, v),
            }),
            Tok::PrimFloat(s) => {
                let neg = s.starts_with('-');
                Expr::Lit(Lit::FloatPrim(FracLit { src: s, neg }))
            }
            Tok::PrimDouble(s) => {
                let neg = s.starts_with('-');
                Expr::Lit(Lit::DoublePrim(FracLit { src: s, neg }))
            }
            Tok::Integer(s, v) => {
                let neg = s.starts_with('-');
                Expr::OverLit(OverLit { val: OverLitVal::Integral(IntegralLit { src: s, neg, val: v }) })
            }
            Tok::Rational(s) => {
                let neg = s.starts_with('-');
                Expr::OverLit(OverLit { val: OverLitVal::Fractional(FracLit { src: s, neg }) })
            }
            _ => unreachable!(),
        };
        Ok(Some(Located::new(t.span, e)))
    }

    /// `aexp2`
    pub fn aexp2(&mut self) -> PResult<LExpr> {
        let start = self.start();
        if let Some(e) = self.lit_expr()? {
            return Ok(e);
        }
        match self.t() {
            Tok::QVarId(..) | Tok::ConId(_) | Tok::QConId(..) => {
                let t = self.advance()?;
                let n = match t.tok {
                    Tok::QVarId(q, s) => RdrName { qual: Some(q), occ: s, ns: NameSpace::Var, exact: false },
                    Tok::ConId(s) => RdrName { qual: None, occ: s, ns: NameSpace::Data, exact: false },
                    Tok::QConId(q, s) => RdrName { qual: Some(q), occ: s, ns: NameSpace::Data, exact: false },
                    _ => unreachable!(),
                };
                Ok(Located::new(t.span, Expr::Var(Located::new(t.span, n))))
            }
            Tok::OParen => self.paren_expr(),
            Tok::OParenBar => {
                // `(| aexp cmdargs |)`
                self.advance()?;
                let op = self.aexp()?;
                let mut args = Vec::new();
                while *self.t() != Tok::CParenBar {
                    args.push(self.aexp()?);
                }
                self.advance()?;
                self.has_expr_ctx_cand = true;
                Ok(Located::new(self.span_from(start), Expr::PArrForm(bx(op), args)))
            }
            Tok::OBrack => self.list_expr(),
            Tok::OUbxParen => self.unboxed_expr(),
            Tok::Underscore => {
                let t = self.advance()?;
                Ok(Located::new(t.span, Expr::UnboundVar(RdrName::var("_"))))
            }
            Tok::DupIpVarId(_) => {
                let t = self.advance()?;
                let Tok::DupIpVarId(s) = t.tok else { unreachable!() };
                Ok(Located::new(t.span, Expr::IPVar(s)))
            }
            Tok::LabelVarId(..) => {
                let t = self.advance()?;
                let Tok::LabelVarId(src, s) = t.tok else { unreachable!() };
                Ok(Located::new(t.span, Expr::OverLabel(src, s)))
            }
            Tok::Dollar => {
                self.advance()?;
                let e = self.aexp2()?;
                let span = self.span_from(start);
                Ok(Located::new(span, Expr::UntypedSplice(Splice::Expr(bx(e)))))
            }
            Tok::DollarDollar => {
                self.advance()?;
                let e = self.aexp2()?;
                Ok(Located::new(self.span_from(start), Expr::TypedSplice(bx(e))))
            }
            Tok::SimpleQuote => {
                self.advance()?;
                let n = if *self.t() == Tok::OParen || *self.t() == Tok::OBrack {
                    // 'qvar with parens (a variable operator commits to it),
                    // or 'qcon like '() '[] '(,)
                    let nx = self.peek2()?;
                    let var_op = *self.t() == Tok::OParen && (Self::varsym_text(&nx.tok, true).is_some() || matches!(nx.tok, Tok::QVarSym(..)));
                    if var_op {
                        self.qvar()?
                    } else {
                        self.qcon()?
                    }
                } else if matches!(self.t(), Tok::ConId(_) | Tok::QConId(..) | Tok::OUbxParen) {
                    self.qcon()?
                } else {
                    self.qvar()?
                };
                Ok(Located::new(self.span_from(start), Expr::UntypedBracket(bx(Quote::VarBr(true, n)))))
            }
            Tok::TyQuote => {
                let q = self.advance()?;
                let starts_tycon = matches!(
                    self.t(),
                    Tok::OParen | Tok::OBrack | Tok::OUbxParen | Tok::ConId(_) | Tok::QConId(..) | Tok::ConSym(_) | Tok::QConSym(..)
                );
                if Self::varid_text(self.t()).is_none() && !starts_tycon {
                    // `reportEmptyDoubleQuotes`
                    return Err(super::ParseError::new(q.span, 11861, "Parser error on `''`\nCharacter literals may not be empty"));
                }
                let n = if let Some(s) = Self::varid_text(self.t()) {
                    let s = Str::from(s);
                    let t = self.advance()?;
                    Located::new(t.span, RdrName::unqual(&s, NameSpace::TvName))
                } else {
                    self.gtycon()?
                };
                Ok(Located::new(self.span_from(start), Expr::UntypedBracket(bx(Quote::VarBr(false, n)))))
            }
            Tok::OpenExpQuote(has_e) => {
                let has_e = *has_e;
                self.advance()?;
                let e = self.exp()?;
                self.expect(Tok::CloseQuote)?;
                Ok(Located::new(self.span_from(start), Expr::UntypedBracket(bx(Quote::ExpBr(bx(e), has_e)))))
            }
            Tok::OpenTExpQuote(_) => {
                self.advance()?;
                let e = self.exp()?;
                self.expect(Tok::CloseTExpQuote)?;
                Ok(Located::new(self.span_from(start), Expr::TypedBracket(bx(e))))
            }
            Tok::OpenTypQuote => {
                self.advance()?;
                let t = self.ktype()?;
                self.expect(Tok::CloseQuote)?;
                Ok(Located::new(self.span_from(start), Expr::UntypedBracket(bx(Quote::TypBr(t)))))
            }
            Tok::OpenPatQuote => {
                self.advance()?;
                let e = self.infixexp(false)?;
                let p = self.expr_to_pat(e)?;
                self.expect(Tok::CloseQuote)?;
                Ok(Located::new(self.span_from(start), Expr::UntypedBracket(bx(Quote::PatBr(p)))))
            }
            Tok::OpenDecQuote => {
                self.advance()?;
                let decls = self.cvtopbody()?;
                self.expect(Tok::CloseQuote)?;
                Ok(Located::new(self.span_from(start), Expr::UntypedBracket(bx(Quote::DecBrL(decls)))))
            }
            Tok::QuasiQuote(_) => {
                let t = self.advance()?;
                let qlen = match &t.tok {
                    Tok::QuasiQuote(b) => b.0.chars().count(),
                    _ => unreachable!(),
                };
                let qspan = quoter_span(&t, qlen);
                let tspan = t.span;
                let Tok::QuasiQuote(b) = t.tok else { unreachable!() };
                let (q, body, bspan) = *b;
                let qn = Located::new(qspan, RdrName::var(&q));
                Ok(Located::new(tspan, Expr::UntypedSplice(Splice::QuasiQuote(bx((qn, Located::new(bspan, body)))))))
            }
            Tok::QQuasiQuote(_) => {
                let t = self.advance()?;
                let qlen = match &t.tok {
                    Tok::QQuasiQuote(b) => b.0.chars().count() + 1 + b.1.chars().count(),
                    _ => unreachable!(),
                };
                let qspan = quoter_span(&t, qlen);
                let tspan = t.span;
                let Tok::QQuasiQuote(b) = t.tok else { unreachable!() };
                let (m, q, body, bspan) = *b;
                let qn = Located::new(qspan, RdrName::qual(&m, &q, NameSpace::Var));
                Ok(Located::new(tspan, Expr::UntypedSplice(Splice::QuasiQuote(bx((qn, Located::new(bspan, body)))))))
            }
            t if Self::is_varid_tok(t) => {
                let n = self.varid(NameSpace::Var)?;
                Ok(Located::new(n.span, Expr::Var(n)))
            }
            _ => self.parse_error_here(),
        }
    }

    /// `gtycon`
    pub fn gtycon(&mut self) -> PResult<LName> {
        let start = self.start();
        match self.t() {
            Tok::OParen => {
                let s = self.snapshot();
                self.advance()?;
                if *self.t() == Tok::CParen {
                    self.advance()?;
                    return Ok(Located::new(self.span_from(start), RdrName::exact("()", NameSpace::TcClsName)));
                }
                if *self.t() == Tok::Comma {
                    let mut n = 0;
                    while *self.t() == Tok::Comma {
                        self.advance()?;
                        n += 1;
                    }
                    self.expect(Tok::CParen)?;
                    return Ok(Located::new(
                        self.span_from(start),
                        RdrName::exact(&format!("({})", ",".repeat(n)), NameSpace::TcClsName),
                    ));
                }
                if *self.t() == Tok::RArrow {
                    self.advance()?;
                    self.expect(Tok::CParen)?;
                    return Ok(Located::new(self.span_from(start), RdrName::exact("->", NameSpace::TcClsName)));
                }
                self.restore(s);
                self.oqtycon()
            }
            Tok::OBrack => {
                self.advance()?;
                self.expect(Tok::CBrack)?;
                Ok(Located::new(self.span_from(start), RdrName::exact("[]", NameSpace::TcClsName)))
            }
            Tok::OUbxParen => {
                // '(#' '#)' | '(#' commas '#)' | '(#' bars '#)'
                self.advance()?;
                let name = if *self.t() == Tok::Vbar {
                    let mut n = 0;
                    while *self.t() == Tok::Vbar {
                        self.advance()?;
                        n += 1;
                    }
                    format!("Sum{}#", n + 1)
                } else {
                    let mut n = 0;
                    while *self.t() == Tok::Comma {
                        self.advance()?;
                        n += 1;
                    }
                    format!("(#{}#)", ",".repeat(n))
                };
                self.expect(Tok::CUbxParen)?;
                Ok(Located::new(self.span_from(start), RdrName::exact(&name, NameSpace::TcClsName)))
            }
            _ => self.oqtycon(),
        }
    }

    /// Parenthesised expressions: units, tuples, sections, operators.
    fn paren_expr(&mut self) -> PResult<LExpr> {
        let start = self.start();
        self.expect(Tok::OParen)?;
        // ()
        if *self.t() == Tok::CParen {
            self.advance()?;
            let span = self.span_from(start);
            return Ok(Located::new(span, Expr::Var(Located::new(span, RdrName::exact("()", NameSpace::Data)))));
        }
        // `bars texp bars0`: a boxed sum, which GHC rejects
        if *self.t() == Tok::Vbar {
            let mut before = 0;
            while *self.t() == Tok::Vbar {
                self.advance()?;
                before += 1;
            }
            let e = self.texp()?;
            let mut after = 0;
            while *self.t() == Tok::Vbar {
                self.advance()?;
                after += 1;
            }
            self.expect(Tok::CParen)?;
            self.has_expr_ctx_cand = true;
            let r = Located::new(self.span_from(start), Expr::PBoxedSum(before + 1, before + after + 1, bx(e)));
            self.pend_boxed_sum(&r);
            return Ok(r);
        }
        // (,,) or tuple sections starting with commas
        if *self.t() == Tok::Comma {
            let mut n = 0;
            let s = self.snapshot();
            while *self.t() == Tok::Comma {
                self.advance()?;
                n += 1;
            }
            if *self.t() == Tok::CParen {
                self.advance()?;
                let span = self.span_from(start);
                let name = RdrName::exact(&format!("({})", ",".repeat(n)), NameSpace::Data);
                return Ok(Located::new(span, Expr::Var(Located::new(span, name))));
            }
            self.restore(s);
            return self.tuple_rest(start, Vec::new(), Boxity::Boxed, Tok::CParen);
        }
        // (.field) projection
        if *self.t() == Tok::Proj(true) {
            let mut fields = Vec::new();
            loop {
                let ds = self.start();
                if *self.t() == Tok::Proj(true) || *self.t() == Tok::Proj(false) {
                    self.advance()?;
                } else {
                    break;
                }
                let f = self.field()?;
                fields.push(Located::new(self.span_from(ds), f.node));
            }
            self.expect(Tok::CParen)?;
            return Ok(Located::new(self.span_from(start), Expr::Projection(fields)));
        }
        // (->): nothing else starts with an arrow
        if *self.t() == Tok::RArrow {
            self.advance()?;
            self.expect(Tok::CParen)?;
            let span = self.span_from(start);
            return Ok(Located::new(span, Expr::Var(Located::new(span, RdrName::exact("->", NameSpace::TcClsName)))));
        }
        // (op) or right section (op e)
        if self.is_qop_start() {
            let is_minus = *self.t() == Tok::Minus;
            let snap = self.snapshot();
            let op = self.qop(true)?;
            if *self.t() == Tok::CParen {
                // (op)
                self.advance()?;
                let span = self.span_from(start);
                match op.node {
                    Expr::Var(n) => return Ok(Located::new(span, Expr::Var(Located::new(span, n.node)))),
                    e => {
                        // (`_`) hole operator in parens
                        let inner = Located::new(op.span, e);
                        return Ok(Located::new(span, Expr::Par(bx(inner))));
                    }
                }
            }
            if !is_minus {
                // qopm infixexp: right section, which cannot end in an
                // operator
                let e = self.infixexp(false)?;
                let sspan = Span { sl: op.span.sl, sc: op.span.sc, el: self.prev_end.line, ec: self.prev_end.col, file: op.span.file };
                let sec = Located::new(sspan, Expr::SectionR(bx(op), bx(e)));
                return self.paren_after_texp(start, sec);
            }
            self.restore(snap);
        }
        let e = self.texp()?;
        self.paren_after_texp(start, e)
    }

    /// `PsErrUnsupportedBoxedSumExpr`, a fatal error once the expression is
    /// built as an expression.
    fn pend_boxed_sum(&mut self, e: &LExpr) {
        use crate::pretty::doc::{hang, text};
        let msg = crate::pretty::ppr::show_msg(hang(text("Boxed sums not supported:"), 2, crate::pretty::ppr::ppr_lexpr(e)));
        let s = e.span;
        self.lex.pending.push(crate::lexer::LexError { loc: s.start(), end: s.end(), file: s.file, msg, code: 9550 });
    }

    fn paren_after_texp(&mut self, start: Span, e: LExpr) -> PResult<LExpr> {
        match self.t() {
            Tok::CParen => {
                self.advance()?;
                Ok(Located::new(self.span_from(start), Expr::Par(bx(e))))
            }
            Tok::Vbar => {
                // `texp bars`: a boxed sum, which GHC rejects
                let mut after = 0;
                while *self.t() == Tok::Vbar {
                    self.advance()?;
                    after += 1;
                }
                self.expect(Tok::CParen)?;
                self.has_expr_ctx_cand = true;
                let r = Located::new(self.span_from(start), Expr::PBoxedSum(1, after + 1, bx(e)));
                self.pend_boxed_sum(&r);
                Ok(r)
            }
            Tok::Comma => {
                let first = Located::new(e.span, TupArg::Present(e));
                self.tuple_rest(start, vec![first], Boxity::Boxed, Tok::CParen)
            }
            Tok::Semi => {
                // or-patterns (p1; p2): the elements are expressions, not
                // sections
                if matches!(e.node, Expr::SectionL(..) | Expr::SectionR(..)) {
                    return self.parse_error_here();
                }
                let mut ps = vec![e];
                while *self.t() == Tok::Semi {
                    self.advance()?;
                    ps.push(self.exp2()?);
                }
                self.or_pats(ps.clone())?;
                self.expect(Tok::CParen)?;
                let span = self.span_from(start);
                let inner_span = ps.first().unwrap().span.combine(ps.last().unwrap().span);
                self.has_expr_ctx_cand = true;
                Ok(Located::new(span, Expr::Par(bx(Located::new(inner_span, Expr::POr(ps))))))
            }
            _ => self.parse_error_here(),
        }
    }

    /// The rest of a tuple after some elements; the current token is `,`
    /// or the start of an element.
    fn tuple_rest(&mut self, start: Span, mut args: Vec<Located<TupArg>>, boxity: Boxity, close: Tok) -> PResult<LExpr> {
        // args so far end just before a comma (or args is empty and we are
        // at a comma).
        if args.is_empty() {
            // leading missing element
            let ct = self.start();
            args.push(Located::new(ct, TupArg::Missing));
        }
        while *self.t() == Tok::Comma {
            let ct = self.advance()?;
            if *self.t() == Tok::Comma || *self.t() == close {
                args.push(Located::new(ct.span, TupArg::Missing));
            } else {
                let e = self.texp()?;
                args.push(Located::new(e.span, TupArg::Present(e)));
            }
        }
        self.expect(close)?;
        Ok(Located::new(self.span_from(start), Expr::ExplicitTuple(args, boxity)))
    }

    fn unboxed_expr(&mut self) -> PResult<LExpr> {
        let start = self.start();
        self.expect(Tok::OUbxParen)?;
        if *self.t() == Tok::CUbxParen {
            self.advance()?;
            let span = self.span_from(start);
            return Ok(Located::new(span, Expr::Var(Located::new(span, RdrName::exact("(##)", NameSpace::Data)))));
        }
        // sums: (# | e | #)
        let mut before = 0;
        while *self.t() == Tok::Vbar {
            self.advance()?;
            before += 1;
        }
        if *self.t() == Tok::Comma && before == 0 {
            let s = self.snapshot();
            let mut n = 0;
            while *self.t() == Tok::Comma {
                self.advance()?;
                n += 1;
            }
            if *self.t() == Tok::CUbxParen {
                self.advance()?;
                let span = self.span_from(start);
                let name = RdrName::exact(&format!("(#{}#)", ",".repeat(n)), NameSpace::Data);
                return Ok(Located::new(span, Expr::Var(Located::new(span, name))));
            }
            self.restore(s);
            return self.tuple_rest(start, Vec::new(), Boxity::Unboxed, Tok::CUbxParen);
        }
        let e = self.texp()?;
        if before > 0 || *self.t() == Tok::Vbar {
            let mut after = 0;
            while *self.t() == Tok::Vbar {
                self.advance()?;
                after += 1;
            }
            self.expect(Tok::CUbxParen)?;
            return Ok(Located::new(self.span_from(start), Expr::ExplicitSum(before + 1, before + after + 1, bx(e))));
        }
        if *self.t() == Tok::Comma {
            let first = Located::new(e.span, TupArg::Present(e));
            return self.tuple_rest(start, vec![first], Boxity::Unboxed, Tok::CUbxParen);
        }
        self.expect(Tok::CUbxParen)?;
        let span = self.span_from(start);
        Ok(Located::new(span, Expr::ExplicitTuple(vec![Located::new(e.span, TupArg::Present(e))], Boxity::Unboxed)))
    }

    /// `texp`: exp2, or a left section `infixexp qop`.
    pub fn texp(&mut self) -> PResult<LExpr> {
        let start = self.start();
        // Right sections inside tuples/lists: (op e)
        if self.is_qop_start() && *self.t() != Tok::Minus {
            // `qopm infixexp`
            let op = self.qop(true)?;
            if !self.starts_exp10() {
                return self.parse_error_here();
            }
            let e = self.infixexp(false)?;
            return Ok(Located::new(self.span_from(start), Expr::SectionR(bx(op), bx(e))));
        }
        let e = self.exp2()?;
        if self.is_qop_start() {
            // infixexp qop: left section
            let op = self.qop(true)?;
            return Ok(Located::new(self.span_from(start), Expr::SectionL(bx(e), bx(op))));
        }
        Ok(e)
    }

    fn list_expr(&mut self) -> PResult<LExpr> {
        let start = self.start();
        self.expect(Tok::OBrack)?;
        if *self.t() == Tok::CBrack {
            self.advance()?;
            let span = self.span_from(start);
            return Ok(Located::new(span, Expr::Var(Located::new(span, RdrName::exact("[]", NameSpace::Data)))));
        }
        let e1 = self.texp()?;
        match self.t().clone() {
            Tok::CBrack => {
                self.advance()?;
                Ok(Located::new(self.span_from(start), Expr::ExplicitList(vec![e1])))
            }
            Tok::DotDot => {
                self.advance()?;
                if *self.t() == Tok::CBrack {
                    self.advance()?;
                    return Ok(Located::new(self.span_from(start), Expr::ArithSeq(ArithSeqInfo::From(bx(e1)))));
                }
                let e2 = self.exp2()?;
                self.expect(Tok::CBrack)?;
                Ok(Located::new(self.span_from(start), Expr::ArithSeq(ArithSeqInfo::FromTo(bx(e1), bx(e2)))))
            }
            Tok::Comma => {
                self.advance()?;
                let e2 = self.texp()?;
                if *self.t() == Tok::DotDot {
                    self.advance()?;
                    if *self.t() == Tok::CBrack {
                        self.advance()?;
                        return Ok(Located::new(self.span_from(start), Expr::ArithSeq(ArithSeqInfo::FromThen(bx(e1), bx(e2)))));
                    }
                    let e3 = self.exp2()?;
                    self.expect(Tok::CBrack)?;
                    return Ok(Located::new(
                        self.span_from(start),
                        Expr::ArithSeq(ArithSeqInfo::FromThenTo(bx(e1), bx(e2), bx(e3))),
                    ));
                }
                let mut es = vec![e1, e2];
                while *self.t() == Tok::Comma {
                    self.advance()?;
                    es.push(self.texp()?);
                }
                self.expect(Tok::CBrack)?;
                Ok(Located::new(self.span_from(start), Expr::ExplicitList(es)))
            }
            Tok::Vbar => {
                self.advance()?;
                let stmts = self.pquals()?;
                self.expect(Tok::CBrack)?;
                let span = self.span_from(start);
                let mut stmts = stmts;
                let last = Located::new(e1.span, Stmt::Last(e1));
                let stmts_span = stmts.first().map(|s| s.span).unwrap_or(last.span).combine(last.span);
                stmts.push(last);
                let flavour = if self.lex.exts.has(Ext::MonadComprehensions) { DoFlavour::MonadComp } else { DoFlavour::ListComp };
                Ok(Located::new(span, Expr::Do(flavour, Located::new(stmts_span, stmts), ListAnn::default())))
            }
            _ => self.parse_error_here(),
        }
    }

    /// `flattenedpquals`
    fn pquals(&mut self) -> PResult<Vec<LStmt>> {
        let mut groups = vec![self.squals()?];
        while *self.t() == Tok::Vbar {
            self.advance()?;
            groups.push(self.squals()?);
        }
        if groups.len() == 1 {
            return Ok(groups.pop().unwrap());
        }
        let span = groups
            .iter()
            .flat_map(|g| g.iter())
            .fold(NO_SPAN, |s, x| s.combine(x.span));
        Ok(vec![Located::new(span, Stmt::Par(groups))])
    }

    fn squals(&mut self) -> PResult<Vec<LStmt>> {
        let mut v: Vec<LStmt> = Vec::new();
        loop {
            if *self.t() == Tok::Then {
                // transformqual
                let start = self.start();
                self.advance()?;
                let stmts = std::mem::take(&mut v);
                // `then group` needs `by` or `using` next; otherwise `group`
                // is a variable
                let group = *self.t() == Tok::Group && matches!(self.peek2()?.tok, Tok::By | Tok::Using);
                let st = if group {
                    self.advance()?;
                    if *self.t() == Tok::By {
                        self.advance()?;
                        let by = self.exp()?;
                        self.expect(Tok::Using)?;
                        let using = self.exp()?;
                        Stmt::Trans(bx(TransStmt { form: TransForm::Group, stmts, using, by: Some(by) }))
                    } else {
                        self.expect(Tok::Using)?;
                        let using = self.exp()?;
                        Stmt::Trans(bx(TransStmt { form: TransForm::Group, stmts, using, by: None }))
                    }
                } else {
                    let using = self.exp()?;
                    let by = if *self.t() == Tok::By {
                        self.advance()?;
                        Some(self.exp()?)
                    } else {
                        None
                    };
                    Stmt::Trans(bx(TransStmt { form: TransForm::Then, stmts, using, by }))
                };
                let span = self.span_from(start);
                v.push(Located::new(span, st));
            } else {
                v.push(self.qual()?);
            }
            if *self.t() == Tok::Comma {
                self.advance()?;
                continue;
            }
            break;
        }
        Ok(v)
    }
}

pub fn list_span<T>(xs: &[Located<T>]) -> Span {
    xs.iter().fold(NO_SPAN, |s, x| s.combine(x.span))
}

/// GHC's `hsTypeToHsSigType`: an outer invisible forall becomes the
/// signature's explicit binders.
pub fn sig_type_from(t: LType) -> LSigType {
    let span = t.span;
    match t.node {
        Type::ForAll(tele, body) => match *tele {
            ForAllTelescope::Invis(bndrs) => Located::new(span, SigType { bndrs: Some(bndrs), body: *body }),
            tele => Located::new(span, SigType { bndrs: None, body: Located::new(span, Type::ForAll(bx(tele), body)) }),
        },
        node => Located::new(span, SigType { bndrs: None, body: Located::new(span, node) }),
    }
}
