//! Declarations, bindings and their helpers.

use super::expr::{bx, list_span};
use super::pat::{is_data_con, is_fun_lhs};
use super::ty::check_context;
use super::{getmonobind_decls, PResult, ParseError, Parser};
use crate::ast::*;
use crate::lexer::{InlineKind, Tok};
use crate::span::{Span, Str, NO_SPAN};

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum DeclCtx {
    Top,
    Local,
    Class,
    Instance,
}

impl<'a> Parser<'a> {
    pub fn topdecl(&mut self) -> PResult<Option<LDecl>> {
        self.decl_in(DeclCtx::Top)
    }

    /// Parse one declaration in the given context, or None if the current
    /// token cannot start one.
    pub fn decl_in(&mut self, ctx: DeclCtx) -> PResult<Option<LDecl>> {
        let start = self.start();
        let d = match self.t() {
            Tok::Class if ctx == DeclCtx::Top => self.class_decl()?,
            Tok::Data | Tok::Newtype if ctx == DeclCtx::Top => self.data_decl()?,
            Tok::Type if ctx == DeclCtx::Top => self.type_decl()?,
            Tok::Instance if ctx == DeclCtx::Top => self.instance_decl()?,
            Tok::Deriving if ctx == DeclCtx::Top => self.standalone_deriving()?,
            Tok::Default if ctx == DeclCtx::Top => self.default_decl()?,
            Tok::Foreign if ctx == DeclCtx::Top => self.foreign_decl()?,
            Tok::DeprecatedPrag(_) if ctx == DeclCtx::Top => {
                let Tok::DeprecatedPrag(src) = self.advance()?.tok else { unreachable!() };
                let decls = self.warn_decls(true)?;
                self.expect(Tok::ClosePrag)?;
                Located::new(self.span_from(start), Decl::Warning(WarnDecls { src, decls }))
            }
            Tok::WarningPrag(_) if ctx == DeclCtx::Top => {
                let Tok::WarningPrag(src) = self.advance()?.tok else { unreachable!() };
                let decls = self.warn_decls(false)?;
                self.expect(Tok::ClosePrag)?;
                Located::new(self.span_from(start), Decl::Warning(WarnDecls { src, decls }))
            }
            Tok::RulesPrag(_) if ctx == DeclCtx::Top => {
                let Tok::RulesPrag(src) = self.advance()?.tok else { unreachable!() };
                let rules = self.rules()?;
                self.expect(Tok::ClosePrag)?;
                Located::new(self.span_from(start), Decl::Rule(RuleDecls { src, rules }))
            }
            Tok::AnnPrag(_) if ctx == DeclCtx::Top => {
                let Tok::AnnPrag(src) = self.t().clone() else { unreachable!() };
                self.annotation(src)?
            }
            // Class bodies: associated types and default signatures
            Tok::Data | Tok::Type if ctx == DeclCtx::Class => self.at_decl_cls()?,
            Tok::Default if ctx == DeclCtx::Class => {
                self.advance()?;
                let e = self.infixexp(false)?;
                let v = self.check_val_sig_lhs(&e)?;
                self.expect(Tok::DColon)?;
                let t = self.sigtype()?;
                Located::new(self.span_from(start), Decl::Sig(Sig::ClassOpSig(true, vec![v], t)))
            }
            Tok::Data | Tok::Newtype | Tok::Type if ctx == DeclCtx::Instance => self.at_decl_inst()?,
            Tok::Infix | Tok::Infixl | Tok::Infixr => self.fixity_decl()?,
            Tok::Pattern => self.pattern_synonym()?,
            Tok::InlinePrag(..)
            | Tok::OpaquePrag(_)
            | Tok::SpecPrag(_)
            | Tok::SpecInlinePrag(..)
            | Tok::MinimalPrag(_)
            | Tok::CompletePrag(_)
            | Tok::SccPrag(_) => self.sig_pragma()?,
            _ => {
                if !self.starts_aexp() && !matches!(self.t(), Tok::Minus | Tok::Percent | Tok::Static) {
                    return Ok(None);
                }
                self.value_decl(ctx)?
            }
        };
        Ok(Some(d))
    }

    /// `decl_no_th`/`sigdecl` for expressions-headed declarations.
    fn value_decl(&mut self, ctx: DeclCtx) -> PResult<LDecl> {
        let start = self.start();
        let mult = if *self.t() == Tok::Percent {
            // PREFIX_PERCENT atype infixexp opt_sig rhs
            self.advance()?;
            let m = self.atype()?;
            match &m.node {
                Type::Lit(TyLit::Num(src, 1)) if &**src == "1" => MultAnn::One,
                _ => MultAnn::Ty(bx(m)),
            }
        } else {
            MultAnn::None
        };
        let has_mult = !matches!(mult, MultAnn::None);
        let lhs = self.infixexp(false)?;
        if has_mult {
            // `%p x = rhs` and `%p x :: sig = rhs` are pattern bindings
            let lhs = if *self.t() == Tok::DColon {
                self.advance()?;
                let sig = self.sigtype()?;
                let ty = match sig.node.bndrs {
                    None => sig.node.body,
                    Some(b) => Located::new(sig.span, Type::ForAll(bx(ForAllTelescope::Invis(b)), bx(sig.node.body))),
                };
                let p = self.expr_to_pat(lhs)?;
                let pspan = p.span.combine(ty.span);
                Located::new(pspan, Pat::Sig(bx(p), bx(ty)))
            } else {
                self.expr_to_pat(lhs)?
            };
            let rhs = self.rhs()?;
            return Ok(Located::new(self.span_from(start), Decl::Val(Bind::Pat { lhs, mult, rhs })));
        }
        let mult = MultAnn::None;
        match self.t() {
            Tok::DColon => {
                self.advance()?;
                let sig = self.sigtype()?;
                if matches!(self.t(), Tok::Equal | Tok::Vbar) {
                    // x :: ty = rhs, a pattern binding
                    let ty = match sig.node.bndrs {
                        None => sig.node.body,
                        Some(b) => Located::new(sig.span, Type::ForAll(bx(ForAllTelescope::Invis(b)), bx(sig.node.body))),
                    };
                    let p = self.expr_to_pat(lhs)?;
                    let pspan = p.span.combine(ty.span);
                    let p = Located::new(pspan, Pat::Sig(bx(p), bx(ty)));
                    let rhs = self.rhs()?;
                    return Ok(Located::new(self.span_from(start), Decl::Val(Bind::Pat { lhs: p, mult, rhs })));
                }
                let v = self.check_val_sig_lhs(&lhs)?;
                let span = self.span_from(start);
                let s = if ctx == DeclCtx::Class || ctx == DeclCtx::Instance {
                    Sig::ClassOpSig(false, vec![v], sig)
                } else {
                    Sig::TypeSig(vec![v], sig)
                };
                Ok(Located::new(span, Decl::Sig(s)))
            }
            Tok::Comma => {
                // `var ',' sig_vars`: only a plain variable may come first
                match &lhs.node {
                    Expr::Var(n) if n.node.qual.is_none() && !n.node.exact && !is_data_con(&n.node) => {}
                    _ => return self.parse_error_here(),
                }
                let v = self.check_val_sig_lhs(&lhs)?;
                let mut vs = vec![v];
                while *self.t() == Tok::Comma {
                    self.advance()?;
                    vs.push(self.var()?);
                }
                self.expect(Tok::DColon)?;
                let sig = self.sigtype()?;
                let span = self.span_from(start);
                let s = if ctx == DeclCtx::Class || ctx == DeclCtx::Instance {
                    Sig::ClassOpSig(false, vs, sig)
                } else {
                    Sig::TypeSig(vs, sig)
                };
                Ok(Located::new(span, Decl::Sig(s)))
            }
            Tok::Equal | Tok::Vbar => {
                let rhs = self.rhs()?;
                let span = self.span_from(start);
                self.check_val_def(span, lhs, rhs)
            }
            _ => {
                if ctx == DeclCtx::Top {
                    // a bare top-level splice
                    let span = lhs.span;
                    let d = match lhs.node {
                        Expr::UntypedSplice(s) => SpliceDecl { splice: s, explicit: true },
                        node => SpliceDecl { splice: Splice::Expr(bx(Located::new(span, node))), explicit: false },
                    };
                    return Ok(Located::new(span, Decl::Splice(d)));
                }
                if ctx == DeclCtx::Local {
                    if let Expr::UntypedSplice(s) = lhs.node {
                        return Ok(Located::new(lhs.span, Decl::Splice(SpliceDecl { splice: s, explicit: true })));
                    }
                }
                self.parse_error_here()
            }
        }
    }

    fn check_val_sig_lhs(&self, e: &LExpr) -> PResult<LName> {
        // `checkValSigLhs`
        match &e.node {
            Expr::Var(n) if n.node.qual.is_some() || n.node.exact => {
                Err(ParseError::new(e.span, 94426, "Invalid qualified name in type signature."))
            }
            Expr::Var(n) if is_data_con(&n.node) => Err(ParseError::new(
                e.span,
                94426,
                format!(
                    "Invalid data constructor {} in type signature:\nYou can only define data constructors in data type declarations.",
                    crate::parser::ascii_quotes(&crate::pretty::ppr::show_expr(e))
                ),
            )),
            Expr::Var(n) => Ok(Located::new(e.span, n.node.clone())),
            _ => Err(ParseError::new(
                e.span,
                94426,
                "Invalid type signature:\nA type signature should be of form <variables> :: <type>.",
            )),
        }
    }

    /// GHC's `checkValDef`: a function binding or a pattern binding.
    fn check_val_def(&mut self, span: Span, lhs: LExpr, rhs: GRHSs) -> PResult<LDecl> {
        // the right-hand side was built as an expression first
        let l = lhs.span;
        self.lex.pending.retain(|p| !(p.file == l.file && p.loc >= l.start() && p.end <= l.end()));
        self.flush_pending(span)?;
        // the whole left-hand side is built as a pattern before it is split
        self.build_pat(&lhs)?;
        if let Some(f) = is_fun_lhs(&lhs) {
            let mut pats = Vec::new();
            let infix_fun = if f.infix { Some(&f.fun.node) } else { None };
            for a in f.args {
                pats.push(self.check_built_pat(a, infix_fun)?);
            }
            let pats_span = list_span(&pats);
            let m = Match {
                ctxt: MatchContext::FunRhs { fun: f.fun.clone(), infix: f.infix, strict: false },
                pats: Located::new(pats_span, pats),
                grhss: rhs,
            };
            let mg = MatchGroup { origin: Origin::FromSource, alts: Located::new(span, vec![Located::new(span, m)]), ann: ListAnn::default() };
            return Ok(Located::new(span, Decl::Val(Bind::Fun { id: f.fun, matches: mg })));
        }
        let p = self.check_built_pat(lhs, None)?;
        // `checkPatBind`: a banged variable is a strict function binding
        if let Pat::Bang(inner) = &p.node {
            if let Pat::Var(v) = &inner.node {
                let m = Match {
                    ctxt: MatchContext::FunRhs { fun: v.clone(), infix: false, strict: true },
                    pats: crate::hs::noloc(vec![]),
                    grhss: rhs,
                };
                let mg = MatchGroup { origin: Origin::FromSource, alts: Located::new(span, vec![Located::new(span, m)]), ann: ListAnn::default() };
                return Ok(Located::new(span, Decl::Val(Bind::Fun { id: v.clone(), matches: mg })));
            }
        }
        Ok(Located::new(span, Decl::Val(Bind::Pat { lhs: p, mult: MultAnn::None, rhs })))
    }

    /// `rhs`: `= exp wherebinds` or guarded right-hand sides.
    pub fn rhs(&mut self) -> PResult<GRHSs> {
        let grhss = if *self.t() == Tok::Equal {
            let start = self.start();
            self.advance()?;
            let body = self.exp()?;
            vec![Located::new(self.span_from(start), GRHS { guards: vec![], body })]
        } else if *self.t() == Tok::Vbar {
            let mut v = Vec::new();
            while *self.t() == Tok::Vbar {
                v.push(self.gdpat(false)?);
            }
            v
        } else {
            return self.parse_error_here();
        };
        let binds = self.wherebinds()?;
        Ok(GRHSs { grhss, binds, ann: ListAnn::default() })
    }

    pub fn wherebinds(&mut self) -> PResult<LocalBinds> {
        if *self.t() == Tok::Where {
            self.advance()?;
            return self.binds();
        }
        Ok(LocalBinds::Empty)
    }

    /// `binds`: a declaration list (or implicit-parameter bindings).
    pub fn binds(&mut self) -> PResult<LocalBinds> {
        // Implicit parameter bindings: ?x = e
        let is_ip = {
            let s = self.snapshot();
            let mut r = false;
            if matches!(self.t(), Tok::OCurly | Tok::VOCurly) {
                self.advance()?;
                while *self.t() == Tok::Semi {
                    self.advance()?;
                }
                // `dbind`: `?x =`; otherwise `?x` starts an expression
                r = matches!(self.t(), Tok::DupIpVarId(_)) && self.peek2()?.tok == Tok::Equal;
            }
            self.restore(s);
            r
        };
        if is_ip {
            let (bs, span) = self.block(|p| {
                if let Tok::DupIpVarId(n) = p.t().clone() {
                    let start = p.start();
                    let nt = p.advance()?;
                    p.expect(Tok::Equal)?;
                    let e = p.exp()?;
                    Ok(Some(Located::new(p.span_from(start), IPBind { name: Located::new(nt.span, n), expr: e })))
                } else {
                    Ok(None)
                }
            })?;
            return Ok(LocalBinds::IP(Located::new(span, ()), bs));
        }
        let explicit = *self.t() == Tok::OCurly;
        let start = self.start();
        let (decls, span) = self.block(|p| p.decl_in(DeclCtx::Local))?;
        let span = if explicit { self.span_from(start) } else { span };
        // `cvBindGroup`'s `drop_bad_decls`
        for d in &decls {
            if let Decl::Splice(s) = &d.node {
                let shown = crate::pretty::ppr::show(&crate::pretty::ppr::ppr_splice(&s.splice, true));
                self.lex.nonfatal.push(crate::lexer::LexError {
                    loc: d.span.start(),
                    end: d.span.end(),
                    file: d.span.file,
                    msg: format!("Declaration splices are allowed only at the top level:\n  {}", shown),
                    code: 8451,
                });
            }
        }
        let (binds, sigs) = partition_binds(decls)?;
        if binds.is_empty() && sigs.is_empty() {
            return Ok(LocalBinds::Val(Located::new(span, ()), vec![], vec![]));
        }
        Ok(LocalBinds::Val(Located::new(span, ()), binds, sigs))
    }

    /// `[d| ... |]` contents.
    pub fn cvtopbody(&mut self) -> PResult<Vec<LDecl>> {
        // `cvtopdecls0`: no semicolon before the first declaration
        if matches!(self.t(), Tok::OCurly | Tok::VOCurly) && self.peek2()?.tok == Tok::Semi {
            self.advance()?;
            return self.parse_error_here();
        }
        let (decls, _) = self.block(|p| p.decl_in(DeclCtx::Top))?;
        Ok(getmonobind_decls(decls))
    }

    fn fixity_decl(&mut self) -> PResult<LDecl> {
        let start = self.start();
        let dir = match self.t() {
            Tok::Infix => FixityDir::InfixN,
            Tok::Infixl => FixityDir::InfixL,
            _ => FixityDir::InfixR,
        };
        self.advance()?;
        let mut prec_span = None;
        let prec = if let Tok::Integer(_, v) = self.t() {
            let v = *v as i64;
            prec_span = Some(self.advance()?.span);
            v
        } else {
            9
        };
        let namespace = match self.t() {
            Tok::Type => {
                self.advance()?;
                Some(true)
            }
            Tok::Data => {
                self.advance()?;
                Some(false)
            }
            _ => None,
        };
        let mut names = vec![self.op_name()?];
        while *self.t() == Tok::Comma {
            self.advance()?;
            names.push(self.op_name()?);
        }
        // `checkPrecP`: only `->` may have any precedence
        if let Some(ps) = prec_span {
            if !(0..=9).contains(&prec) && !names.iter().all(|n| n.node.exact && &*n.node.occ == "->") {
                return Err(ParseError::new(ps, 25078, format!("Precedence out of range: {}", prec)));
            }
        }
        Ok(Located::new(self.span_from(start), Decl::Sig(Sig::FixSig(FixitySig { namespace, names, prec, dir }))))
    }

    /// `op`: varop | conop | `->`
    fn op_name(&mut self) -> PResult<LName> {
        let start = self.start();
        if *self.t() == Tok::Backquote {
            self.advance()?;
            let n = match self.t().clone() {
                Tok::ConId(s) => RdrName::unqual(&s, NameSpace::Data),
                t => match Self::varid_text(&t) {
                    Some(s) => RdrName::var(s),
                    None => return self.parse_error_here(),
                },
            };
            self.advance()?;
            self.expect(Tok::Backquote)?;
            return Ok(Located::new(self.span_from(start), n));
        }
        if *self.t() == Tok::RArrow {
            self.advance()?;
            return Ok(Located::new(self.span_from(start), RdrName::exact("->", NameSpace::TcClsName)));
        }
        let n = self.sym_name(true)?;
        Ok(Located::new(self.span_from(start), n))
    }

    fn activation(&mut self) -> PResult<Activation> {
        if *self.t() != Tok::OBrack {
            return Ok(Activation::Always);
        }
        self.advance()?;
        let tilde = match self.t() {
            Tok::Tilde => {
                self.advance()?;
                true
            }
            Tok::VarSym(s) if s == "~" => {
                self.advance()?;
                true
            }
            Tok::VarSym(_) => {
                // `rule_activation_marker`: a non-fatal error
                let t = self.advance()?;
                self.lex.nonfatal.push(crate::lexer::LexError {
                    loc: t.span.start(),
                    end: t.span.end(),
                    file: t.span.file,
                    msg: "Invalid rule activation marker".to_string(),
                    code: 50396,
                });
                false
            }
            _ => false,
        };
        let act = match self.t().clone() {
            Tok::Integer(src, v) => {
                self.advance()?;
                if tilde {
                    Activation::ActiveBefore(src, v as i64)
                } else {
                    Activation::Active(src, v as i64)
                }
            }
            _ => Activation::Never,
        };
        self.expect(Tok::CBrack)?;
        Ok(act)
    }

    fn sig_pragma(&mut self) -> PResult<LDecl> {
        let start = self.start();
        let sig = match self.t().clone() {
            Tok::InlinePrag(src, kind, conlike) => {
                self.advance()?;
                let act = self.activation()?;
                let n = self.qvarcon()?;
                self.expect(Tok::ClosePrag)?;
                let kind = match kind {
                    InlineKind::Inline => InlineSpec::Inline,
                    InlineKind::Inlinable => InlineSpec::Inlinable,
                    InlineKind::NoInline => InlineSpec::NoInline,
                };
                Sig::InlineSig(n, InlinePragma { src, kind, conlike, activation: act })
            }
            Tok::OpaquePrag(src) => {
                self.advance()?;
                let n = self.qvar()?;
                self.expect(Tok::ClosePrag)?;
                Sig::InlineSig(n, InlinePragma { src, kind: InlineSpec::Opaque, conlike: false, activation: Activation::Never })
            }
            Tok::SccPrag(src) => {
                self.advance()?;
                let n = self.qvar()?;
                let label = if let Tok::String(s, v) = self.t().clone() {
                    let t = self.advance()?;
                    Some(Located::new(t.span, (s, v)))
                } else {
                    None
                };
                self.expect(Tok::ClosePrag)?;
                Sig::SCCFunSig(src, n, label)
            }
            Tok::SpecPrag(src) | Tok::SpecInlinePrag(src, _) => {
                let inl = match self.t() {
                    Tok::SpecInlinePrag(_, true) => InlineSpec::Inline,
                    Tok::SpecInlinePrag(_, false) => InlineSpec::NoInline,
                    _ => InlineSpec::NoUserInline,
                };
                let prag = self.advance()?;
                // `SPECIALISE instance`, but not `SPECIALISE INLINE instance`
                if *self.t() == Tok::Instance && matches!(prag.tok, Tok::SpecPrag(_)) {
                    self.advance()?;
                    let t = self.sigtype()?;
                    self.expect(Tok::ClosePrag)?;
                    Sig::SpecInstSig(src, t)
                } else if crate::ghc::is_914() {
                    let act = self.activation()?;
                    self.spec_sig_914(InlinePragma { src, kind: inl, conlike: false, activation: act })?
                } else {
                    let act = self.activation()?;
                    let n = self.qvar()?;
                    self.expect(Tok::DColon)?;
                    let mut tys = vec![self.sigtype()?];
                    while *self.t() == Tok::Comma {
                        self.advance()?;
                        tys.push(self.sigtype()?);
                    }
                    self.expect(Tok::ClosePrag)?;
                    Sig::SpecSig(n, tys, InlinePragma { src, kind: inl, conlike: false, activation: act })
                }
            }
            Tok::MinimalPrag(src) => {
                self.advance()?;
                let bf_start = self.start();
                let bf = if *self.t() == Tok::ClosePrag {
                    Located::new(NO_SPAN, BooleanFormula::And(vec![]))
                } else {
                    self.boolformula()?
                };
                let _ = bf_start;
                self.expect(Tok::ClosePrag)?;
                Sig::MinimalSig(src, bf)
            }
            Tok::CompletePrag(src) => {
                self.advance()?;
                let mut names = vec![self.qcon()?];
                while *self.t() == Tok::Comma {
                    self.advance()?;
                    names.push(self.qcon()?);
                }
                let tc = if *self.t() == Tok::DColon {
                    self.advance()?;
                    Some(self.gtycon()?)
                } else {
                    None
                };
                self.expect(Tok::ClosePrag)?;
                Sig::CompleteMatchSig(src, names, tc)
            }
            _ => return self.parse_error_here(),
        };
        Ok(Located::new(self.span_from(start), Decl::Sig(sig)))
    }

    pub(crate) fn qvarcon(&mut self) -> PResult<LName> {
        if matches!(self.t(), Tok::ConId(_) | Tok::QConId(..)) {
            return self.qcon();
        }
        if *self.t() == Tok::OParen {
            // a variable operator commits to `qvar`
            let nx = self.peek2()?;
            if Self::varsym_text(&nx.tok, true).is_some() || matches!(nx.tok, Tok::QVarSym(..)) {
                return self.qvar();
            }
            return self.qcon();
        }
        self.qvar()
    }

    fn boolformula(&mut self) -> PResult<Located<BooleanFormula>> {
        let start = self.start();
        let a = self.boolformula_and()?;
        if *self.t() == Tok::Vbar {
            self.advance()?;
            let b = self.boolformula()?;
            return Ok(Located::new(self.span_from(start), BooleanFormula::Or(vec![a, b])));
        }
        Ok(a)
    }

    fn boolformula_and(&mut self) -> PResult<Located<BooleanFormula>> {
        let start = self.start();
        let mut xs = vec![self.boolformula_atom()?];
        while *self.t() == Tok::Comma {
            self.advance()?;
            xs.push(self.boolformula_atom()?);
        }
        Ok(Located::new(self.span_from(start), BooleanFormula::And(xs)))
    }

    fn boolformula_atom(&mut self) -> PResult<Located<BooleanFormula>> {
        let start = self.start();
        if *self.t() == Tok::OParen {
            let nx = self.peek2()?;
            if !super::Parser::is_qvarsym(&nx.tok) {
                self.advance()?;
                let f = self.boolformula()?;
                self.expect(Tok::CParen)?;
                return Ok(Located::new(self.span_from(start), BooleanFormula::Parens(bx(f))));
            }
        }
        let n = self.name_var()?;
        Ok(Located::new(n.span, BooleanFormula::Var(n)))
    }

    fn name_var(&mut self) -> PResult<LName> {
        if matches!(self.t(), Tok::ConId(_)) || (*self.t() == Tok::OParen && matches!(self.peek2()?.tok, Tok::ConSym(_) | Tok::Colon)) {
            return self.qcon();
        }
        self.var()
    }

    fn warn_decls(&mut self, deprecated: bool) -> PResult<Vec<Located<WarnDecl>>> {
        let mut v = Vec::new();
        loop {
            while *self.t() == Tok::Semi {
                self.advance()?;
            }
            if *self.t() == Tok::ClosePrag {
                break;
            }
            let start = self.start();
            let category = if deprecated { None } else { self.warning_category()? };
            let namespace = match self.t() {
                Tok::Type => {
                    self.advance()?;
                    Some(true)
                }
                Tok::Data => {
                    self.advance()?;
                    Some(false)
                }
                _ => None,
            };
            let mut names = vec![self.name_var()?];
            while *self.t() == Tok::Comma {
                self.advance()?;
                names.push(self.name_var()?);
            }
            let msgs = self.strings()?;
            v.push(Located::new(self.span_from(start), WarnDecl { namespace, names, txt: WarningTxt { deprecated, category, msgs } }));
            if *self.t() == Tok::Semi {
                continue;
            }
            break;
        }
        Ok(v)
    }

    fn rules(&mut self) -> PResult<Vec<Located<RuleDecl>>> {
        let mut v = Vec::new();
        loop {
            while *self.t() == Tok::Semi {
                self.advance()?;
            }
            let start = self.start();
            let (src, name) = match self.t().clone() {
                Tok::String(s, n) => (s, n),
                _ => break,
            };
            let nt = self.advance()?;
            let act = self.activation()?;
            let RuleBndrs { ty_bndrs, tm_bndrs } = self.rule_foralls()?.unwrap_or_default();
            let lhs = self.infixexp(false)?;
            self.expect(Tok::Equal)?;
            let rhs = self.exp()?;
            v.push(Located::new(
                self.span_from(start),
                RuleDecl { name: Located::new(nt.span, (src, name)), act, ty_bndrs, tm_bndrs, lhs, rhs },
            ));
            if *self.t() == Tok::Semi {
                continue;
            }
            break;
        }
        Ok(v)
    }

    fn expect_dot(&mut self) -> PResult<()> {
        match self.t() {
            Tok::Dot | Tok::Proj(_) => {
                self.advance()?;
                Ok(())
            }
            Tok::VarSym(s) if s == "." => {
                self.advance()?;
                Ok(())
            }
            _ => self.parse_error_here(),
        }
    }

    /// `rule_foralls`: none, `forall vs.`, or `forall tvs. forall vs.`
    fn rule_foralls(&mut self) -> PResult<Option<RuleBndrs>> {
        if *self.t() != Tok::Forall {
            return Ok(None);
        }
        self.advance()?;
        let vars = self.rule_vars()?;
        self.expect_dot()?;
        if *self.t() != Tok::Forall {
            return Ok(Some(RuleBndrs { ty_bndrs: None, tm_bndrs: vars }));
        }
        self.advance()?;
        let vars2 = self.rule_vars()?;
        self.expect_dot()?;
        let ty_bndrs = vars
            .into_iter()
            .map(|r| match r.node {
                RuleBndr::Plain(n) => Located::new(r.span, TyVarBndr { flag: BndrFlag::Specified, name: Some(n), kind: None }),
                RuleBndr::Sig(n, k) => Located::new(r.span, TyVarBndr { flag: BndrFlag::Specified, name: Some(n), kind: Some(k) }),
            })
            .collect();
        Ok(Some(RuleBndrs { ty_bndrs: Some(ty_bndrs), tm_bndrs: vars2 }))
    }

    /// GHC 9.14's `SPECIALISE` pragma, after the activation: `rule_foralls
    /// infixexp sigtypes_maybe '#-}'`, built by `mkSpecSig`.
    fn spec_sig_914(&mut self, inl: InlinePragma) -> PResult<Sig> {
        let bndrs = self.rule_foralls()?;
        let mut e = self.infixexp(false)?;
        let mut sigs = None;
        if *self.t() == Tok::DColon {
            let colon = self.advance()?;
            let mut tys = vec![self.sigtype()?];
            while *self.t() == Tok::Comma {
                self.advance()?;
                tys.push(self.sigtype()?);
            }
            sigs = Some((colon.span, tys));
        }
        self.expect(Tok::ClosePrag)?;
        // the expression is built in an expression context (`runPV`)
        crate::parser::resolve_expr(&mut self.lex, &mut e);
        let Some((colon, mut tys)) = sigs else {
            return Ok(Sig::SpecSigE(bx((bndrs.unwrap_or_default(), e, inl))));
        };
        let last = tys.last().map_or(colon, |t| t.span);
        if tys.len() == 1 {
            let span = e.span.combine(Span { sl: colon.sl, sc: colon.sc, ..last });
            let ty = tys.remove(0);
            return Ok(Sig::SpecSigE(bx((bndrs.unwrap_or_default(), Located::new(span, Expr::ExprWithTySig(Box::new(e), bx(ty))), inl))));
        }
        match (bndrs, e.node) {
            (None, Expr::Var(n)) => Ok(Sig::SpecSig(n, tys, inl)),
            _ => Err(ParseError::new(colon.combine(last), 62037, "SPECIALISE expression doesn't support multiple type ascriptions")),
        }
    }

    fn rule_vars(&mut self) -> PResult<Vec<Located<RuleBndr>>> {
        let mut v = Vec::new();
        loop {
            let start = self.start();
            if *self.t() == Tok::OParen {
                self.advance()?;
                let n = self.varid(NameSpace::Var)?;
                self.expect(Tok::DColon)?;
                let t = self.ctype()?;
                self.expect(Tok::CParen)?;
                v.push(Located::new(self.span_from(start), RuleBndr::Sig(n, t)));
            } else if Self::varid_text(self.t()).is_some() {
                let n = self.varid(NameSpace::Var)?;
                v.push(Located::new(n.span, RuleBndr::Plain(n)));
            } else {
                break;
            }
        }
        Ok(v)
    }

    fn annotation(&mut self, src: Str) -> PResult<LDecl> {
        let start = self.start();
        self.advance()?;
        let provenance = match self.t() {
            Tok::Type => {
                self.advance()?;
                // `otycon`: unqualified
                let n = if *self.t() == Tok::OParen {
                    if matches!(self.peek2()?.tok, Tok::QConSym(..) | Tok::QVarSym(..)) {
                        self.advance()?;
                        return self.parse_error_here();
                    }
                    self.oqtycon()?
                } else {
                    if let Tok::QConId(..) = self.t() {
                        return self.parse_error_here();
                    }
                    self.qtycon()?
                };
                AnnProvenance::Type(n)
            }
            Tok::Module => {
                self.advance()?;
                AnnProvenance::Module
            }
            _ => AnnProvenance::Value(self.name_var()?),
        };
        let e = self.aexp()?;
        self.expect(Tok::ClosePrag)?;
        Ok(Located::new(self.span_from(start), Decl::Ann(AnnDecl { src, provenance, expr: e })))
    }

    fn default_decl(&mut self) -> PResult<LDecl> {
        let start = self.start();
        self.expect(Tok::Default)?;
        let class = if matches!(self.t(), Tok::ConId(_) | Tok::QConId(..)) { Some(self.qtycon()?) } else { None };
        self.expect(Tok::OParen)?;
        let mut tys = Vec::new();
        if *self.t() != Tok::CParen {
            tys.push(self.ktype()?);
            while *self.t() == Tok::Comma {
                self.advance()?;
                tys.push(self.ktype()?);
            }
        }
        self.expect(Tok::CParen)?;
        Ok(Located::new(self.span_from(start), Decl::Default(DefaultDecl { class, tys })))
    }

    fn foreign_decl(&mut self) -> PResult<LDecl> {
        let start = self.start();
        self.expect(Tok::Foreign)?;
        let is_import = match self.t() {
            Tok::Import => true,
            Tok::Export => false,
            _ => return self.parse_error_here(),
        };
        self.advance()?;
        let cconv = match self.t() {
            Tok::StdCallConv => "stdcall",
            Tok::CCallConv => "ccall",
            Tok::CApiConv => "capi",
            Tok::PrimCallConv => "prim",
            Tok::JavaScriptCallConv => "javascript",
            _ => return self.parse_error_here(),
        };
        self.advance()?;
        let safety = if is_import {
            match self.t() {
                Tok::Unsafe => {
                    self.advance()?;
                    Some(Str::from("unsafe"))
                }
                Tok::Safe => {
                    self.advance()?;
                    Some(Str::from("safe"))
                }
                Tok::Interruptible => {
                    self.advance()?;
                    Some(Str::from("interruptible"))
                }
                _ => None,
            }
        } else {
            None
        };
        // GHC 9.14 also takes a multiline string (GHC #25157)
        let entity = match self.t().clone() {
            Tok::String(s, v) => {
                let t = self.advance()?;
                Some(Located::new(t.span, (s, v)))
            }
            Tok::StringMulti(s, v) if crate::ghc::is_914() => {
                let t = self.advance()?;
                Some(Located::new(t.span, (s, v)))
            }
            _ => None,
        };
        let name = self.var()?;
        self.expect(Tok::DColon)?;
        let ty = self.sigtype()?;
        // `mkImport`, once the declaration is parsed: the entity string of a
        // C import
        if let (true, Some(e)) = (is_import && matches!(cconv, "ccall" | "capi" | "stdcall"), &entity) {
            match c_import_entity(&e.node.1, cconv == "capi") {
                None => return Err(ParseError::new(e.span, 26204, "Malformed entity string")),
                Some(true) if cconv == "capi" => return Err(ParseError::new(e.span, 72744, "Wrapper stubs can't be used with CApiFFI.")),
                _ => {}
            }
        }
        let d = if is_import {
            ForeignDecl::Import { name, ty, cconv: Str::from(cconv), safety, entity }
        } else {
            ForeignDecl::Export { name, ty, cconv: Str::from(cconv), entity }
        };
        Ok(Located::new(self.span_from(start), Decl::Foreign(d)))
    }

    fn pattern_synonym(&mut self) -> PResult<LDecl> {
        let start = self.start();
        self.expect(Tok::Pattern)?;
        // pattern synonym signature: pattern P, Q :: ty
        let s = self.snapshot();
        // only a signature has `,' or `::' after the first name
        let is_sig = self.qcon().is_ok() && matches!(self.t(), Tok::Comma | Tok::DColon);
        self.restore(s);
        if is_sig {
            let mut names = vec![self.qcon()?];
            while *self.t() == Tok::Comma {
                self.advance()?;
                names.push(self.qcon()?);
            }
            self.expect(Tok::DColon)?;
            let ty = self.sigtype()?;
            return Ok(Located::new(self.span_from(start), Decl::Sig(Sig::PatSynSig(names, ty))));
        }
        // pattern_synonym_lhs
        let (id, args) = if Self::varid_text(self.t()).is_some() {
            let l = self.varid(NameSpace::Var)?;
            let op = if *self.t() == Tok::Backquote {
                self.advance()?;
                let n = self.qcon()?;
                self.expect(Tok::Backquote)?;
                n
            } else {
                let st = self.start();
                let n = self.sym_name(false)?;
                Located::new(self.span_from(st), n)
            };
            let r = self.varid(NameSpace::Var)?;
            (op, PatSynArgs::Infix(l, r))
        } else {
            let con = self.qcon()?;
            if *self.t() == Tok::OCurly {
                self.advance()?;
                // `cvars1`: at least one, no trailing comma
                let mut fs = Vec::new();
                loop {
                    fs.push(self.var()?);
                    if *self.t() == Tok::Comma {
                        self.advance()?;
                        continue;
                    }
                    break;
                }
                self.expect(Tok::CCurly)?;
                (con, PatSynArgs::Record(fs))
            } else {
                let mut vs = Vec::new();
                while Self::varid_text(self.t()).is_some() {
                    vs.push(self.varid(NameSpace::Var)?);
                }
                (con, PatSynArgs::Prefix(vs))
            }
        };
        let (dir_bidir, explicit) = match self.t() {
            Tok::Equal => (true, false),
            Tok::LArrow => (false, true),
            _ => return self.parse_error_here(),
        };
        self.advance()?;
        let e = self.exp()?;
        let def = self.expr_to_pat(e)?;
        let dir = if dir_bidir {
            PatSynDir::ImplicitBidirectional
        } else if explicit && *self.t() == Tok::Where {
            self.advance()?;
            let (decls, span) = self.block(|p| p.decl_in(DeclCtx::Local))?;
            // `mkPatSynMatchGroup`: each declaration is a constructor pattern
            // binding of the pattern synonym's name
            use crate::pretty::ppr::{show, show_decl, show_pat};
            let mut alts = Vec::new();
            for d in decls {
                let bad = |code: u32, msg: String| Err(ParseError::new(d.span, code, msg));
                match &d.node {
                    Decl::Val(Bind::Pat { lhs, rhs, .. }) if matches!(lhs.node, Pat::Con(..)) => {
                        let Pat::Con(ln, details) = &lhs.node else { unreachable!() };
                        if ln.node != id.node {
                            let name = show(&crate::pretty::ppr::ppr_rdr(&id.node));
                            return bad(24737, format!("pattern synonym 'where' clause must bind the pattern synonym's name {}\n{}", crate::parser::ascii_quotes(&name), show_decl(&d)));
                        }
                        let (pats, infix) = match details {
                            ConPatDetails::Prefix(_, ps) => (ps.clone(), false),
                            ConPatDetails::Infix(a, b) => (vec![(**a).clone(), (**b).clone()], true),
                            ConPatDetails::Rec(_) => {
                                return bad(28021, format!("record syntax not supported for pattern synonym declarations:\n{}", show_pat(lhs)));
                            }
                        };
                        let pspan = list_span(&pats);
                        let m = Match {
                            ctxt: MatchContext::FunRhs { fun: ln.clone(), infix, strict: false },
                            pats: Located::new(pspan, pats),
                            grhss: rhs.clone(),
                        };
                        alts.push(Located::new(d.span, m));
                    }
                    _ => return bad(65536, format!("pattern synonym 'where' clause must contain a single binding:\n{}", show_decl(&d))),
                }
            }
            if alts.is_empty() {
                let name = show(&crate::pretty::ppr::ppr_rdr(&id.node));
                return Err(ParseError::new(
                    id.span,
                    13248,
                    format!("pattern synonym 'where' clause cannot be empty\nIn the pattern synonym declaration for:  {}", name),
                ));
            }
            PatSynDir::ExplicitBidirectional(MatchGroup { origin: Origin::FromSource, alts: Located::new(span, alts), ann: ListAnn::default() })
        } else {
            PatSynDir::Unidirectional
        };
        Ok(Located::new(self.span_from(start), Decl::Val(Bind::PatSyn(PatSynBind { id, args, def, dir }))))
    }

    // -----------------------------------------------------------------
    // Type and class declarations

    /// `tycl_hdr`: an optional context, then the declaration head.
    fn tycl_hdr(&mut self) -> PResult<(Option<Located<Vec<LType>>>, LType)> {
        let s = self.snapshot();
        let b = self.btype()?;
        if *self.t() == Tok::DArrow {
            self.advance()?;
            let ctx = check_context(b);
            let t = self.type_()?;
            return Ok((Some(ctx), t));
        }
        if matches!(self.t(), Tok::RArrow | Tok::Lolly | Tok::Percent) {
            // `tycl_hdr : type`, which `checkTyClHdr` rejects
            self.restore(s);
            return Ok((None, self.type_()?));
        }
        Ok((None, b))
    }

    /// GHC's `checkTyClHdr` and `checkTyVars`: split a declaration head
    /// into the name, its binders and whether it was infix. `what` and
    /// `eq_or_where` describe the declaration in error messages.
    fn check_tycl_hdr(&self, t: &LType, what: &str, eq_or_where: &str) -> PResult<(LName, Vec<LTyVarBndr>, bool)> {
        use crate::pretty::ppr::{ppr_ltype, ppr_rdr, show};
        fn is_tc_name(n: &RdrName) -> bool {
            // `(:)` is a data constructor
            if n.exact && &*n.occ == ":" {
                return false;
            }
            matches!(n.ns, NameSpace::TcClsName | NameSpace::Data) || n.is_sym()
        }
        // `checkTyClHdr`
        let malformed = |at: Span| {
            ParseError::new(at, 47568, crate::pretty::ppr::msg_with("Malformed head of type or class declaration:", ppr_ltype(t)))
        };
        let mut args: Vec<TypeArg> = Vec::new();
        let mut cur = t;
        let (name, infix) = loop {
            match &cur.node {
                // a promoted name is a data constructor
                Type::TyVar(Promoted::NotPromoted, n) if is_tc_name(&n.node) => break (n.clone(), false),
                Type::Op(Promoted::NotPromoted, l, op, r) if is_tc_name(&op.node) => {
                    args.insert(0, TypeArg::Val((**r).clone()));
                    args.insert(0, TypeArg::Val((**l).clone()));
                    break ((**op).clone(), true);
                }
                Type::Par(inner) => cur = inner,
                Type::App(f, a) => {
                    args.insert(0, TypeArg::Val((**a).clone()));
                    cur = f;
                }
                Type::AppKind(f, k) => {
                    args.insert(0, TypeArg::Ty(Anno(k.span), (**k).clone()));
                    cur = f;
                }
                Type::Tuple(TupleSort::BoxedOrConstraint, ts) if args.is_empty() => {
                    args = ts.iter().map(|x| TypeArg::Val(x.clone())).collect();
                    let name = format!("({})", ",".repeat(ts.len().saturating_sub(1)));
                    break (Located::new(cur.span, RdrName::exact(&name, NameSpace::TcClsName)), false);
                }
                _ => return Err(malformed(cur.span)),
            }
        };
        // `checkTyVars`: a type variable or wildcard, possibly with a kind
        // signature, inside any number of parentheses
        let nargs = args.len();
        let unexpected = |bad: &LType| {
            let tc = show(&ppr_rdr(&name.node));
            let params: Vec<String> = (0..nargs).map(all_name_string).collect();
            let mut form = vec![what.to_string(), tc.clone()];
            form.extend(params);
            if !eq_or_where.is_empty() {
                form.push(eq_or_where.to_string());
            }
            use crate::pretty::doc::{beside_sp, nest, text, vcat};
            let d = vcat(vec![
                beside_sp(text("Unexpected type"), crate::pretty::ppr::ghc_quotes(ppr_ltype(bad))),
                text(&format!("In the {} declaration for {}", what, crate::parser::ascii_quotes(&tc))),
                vcat(vec![text(&format!("A {} declaration should have form", what)), nest(2, text(&form.join(" ")))]),
            ]);
            ParseError::new(bad.span, 77878, crate::pretty::ppr::show_msg(d))
        };
        let to_bndr = |t: &LType, flag: BndrFlag, span: Span| -> PResult<LTyVarBndr> {
            let mut cur = t;
            while let Type::Par(inner) = &cur.node {
                cur = inner;
            }
            // `isRdrTyVar`: a promoted variable (`'a`) is in the variable
            // name space, so it is not a type variable
            let var = |v: &LType| match &v.node {
                Type::TyVar(Promoted::NotPromoted, n) if !is_tc_name(&n.node) => Some(Some(n.clone())),
                Type::Wildcard => Some(None),
                _ => None,
            };
            let (name, kind) = match &cur.node {
                Type::KindSig(v, k) => match var(v) {
                    Some(n) => (n, Some((**k).clone())),
                    None => return Err(unexpected(cur)),
                },
                _ => match var(cur) {
                    Some(n) => (n, None),
                    None => return Err(unexpected(cur)),
                },
            };
            Ok(Located::new(span, TyVarBndr { flag, name, kind }))
        };
        let mut bndrs = Vec::new();
        for a in &args {
            match a {
                TypeArg::Val(x) => bndrs.push(to_bndr(x, BndrFlag::Specified, x.span)?),
                TypeArg::Ty(_, k) => {
                    // the binder includes the `@`, which is prefix
                    let mut span = k.span;
                    span.sc -= 1;
                    bndrs.push(to_bndr(k, BndrFlag::Invisible, span)?);
                }
                TypeArg::Arg(_) => {}
            }
        }
        Ok((name, bndrs, infix))
    }

    fn class_decl(&mut self) -> PResult<LDecl> {
        let start = self.start();
        self.expect(Tok::Class)?;
        let (ctxt, hdr) = self.tycl_hdr()?;
        let mut fundeps = Vec::new();
        if *self.t() == Tok::Vbar {
            self.advance()?;
            loop {
                let fs = self.start();
                let mut l = Vec::new();
                while Self::tyvarid_text(self.t()).is_some() {
                    l.push(self.varid(NameSpace::TvName)?);
                }
                self.expect(Tok::RArrow)?;
                let mut r = Vec::new();
                while Self::tyvarid_text(self.t()).is_some() {
                    r.push(self.varid(NameSpace::TvName)?);
                }
                fundeps.push(Located::new(self.span_from(fs), (l, r)));
                if *self.t() == Tok::Comma {
                    self.advance()?;
                    continue;
                }
                break;
            }
        }
        let mut decls = Vec::new();
        if *self.t() == Tok::Where {
            self.advance()?;
            let (ds, _) = self.block(|p| p.decl_in(DeclCtx::Class))?;
            decls = ds;
        }
        // `mkClassDecl` checks the head once the declaration is parsed
        let (name, tyvars, infix) = self.check_tycl_hdr(&hdr, "class", "where ...")?;
        let span = self.span_from(start);
        let decls = getmonobind_decls(decls);
        let mut sigs = Vec::new();
        let mut meths = Vec::new();
        let mut ats = Vec::new();
        let mut at_defs = Vec::new();
        for d in decls {
            match d.node {
                Decl::Sig(s) => sigs.push(Located::new(d.span, s)),
                Decl::Val(b) => meths.push(Located::new(d.span, b)),
                Decl::TyCl(TyClDecl::Family(f)) => ats.push(Located::new(d.span, *f)),
                Decl::Inst(InstDecl::TyFamInst(t)) => at_defs.push(Located::new(d.span, *t)),
                _ => {}
            }
        }
        Ok(Located::new(span, Decl::TyCl(TyClDecl::Class { ctxt, name, tyvars, infix, fundeps, sigs, meths, ats, at_defs })))
    }

    fn capi_ctype(&mut self) -> PResult<Option<Located<(Str, Option<Str>, Str)>>> {
        if let Tok::CtypePrag(src) = self.t().clone() {
            let start = self.start();
            self.advance()?;
            let mut strs = Vec::new();
            while let Tok::String(s, _) = self.t().clone() {
                self.advance()?;
                strs.push(s);
            }
            self.expect(Tok::ClosePrag)?;
            let (h, c) = if strs.len() >= 2 { (Some(strs[0].clone()), strs[1].clone()) } else { (None, strs.first().cloned().unwrap_or_default()) };
            return Ok(Some(Located::new(self.span_from(start), (src, h, c))));
        }
        Ok(None)
    }

    fn data_decl(&mut self) -> PResult<LDecl> {
        let start = self.start();
        let is_newtype = *self.t() == Tok::Newtype;
        self.advance()?;
        if !is_newtype && *self.t() == Tok::Family {
            // data family
            self.advance()?;
            let hdr = self.type_()?;
            let rs = self.start();
            let result = if *self.t() == Tok::DColon {
                self.advance()?;
                let k = self.kind()?;
                Located::new(self.span_from(rs), FamilyResultSig::Kind(k))
            } else {
                Located::new(NO_SPAN, FamilyResultSig::NoSig)
            };
            // `mkFamDecl` checks the head once the declaration is parsed
            let (name, tyvars, infix) = self.check_tycl_hdr(&hdr, "data family", "")?;
            let span = self.span_from(start);
            return Ok(Located::new(
                span,
                Decl::TyCl(TyClDecl::Family(bx(FamilyDecl { info: FamilyInfo::Data, top_level: true, name, tyvars, infix, result, injectivity: None }))),
            ));
        }
        if *self.t() == Tok::Instance {
            self.advance()?;
            let d = self.data_fam_inst(is_newtype, start)?;
            return Ok(Located::new(self.span_from(start), Decl::Inst(InstDecl::DataFamInst(bx(d)))));
        }
        let ctype = self.capi_ctype()?;
        let (ctxt, hdr) = self.tycl_hdr()?;
        let mut defn = self.data_defn_rest(is_newtype, false, ctxt)?;
        // `mkTyData` checks the head once the declaration is parsed
        let (name, tyvars, infix) = self.check_tycl_hdr(&hdr, if is_newtype { "newtype" } else { "data" }, "= ...")?;
        self.check_data_defn(is_newtype, &mut defn, start, &name.node)?;
        defn.ctype = ctype;
        Ok(Located::new(self.span_from(start), Decl::TyCl(TyClDecl::Data { name, tyvars, infix, defn: bx(defn) })))
    }

    /// Constructors, an optional kind signature and deriving clauses.
    fn data_defn_rest(&mut self, is_newtype: bool, type_data: bool, ctxt: Option<Located<Vec<LType>>>) -> PResult<DataDefn> {
        let mut kind_sig = None;
        let mut cons = Vec::new();
        if *self.t() == Tok::Equal {
            self.advance()?;
            cons.push(self.constr()?);
            while *self.t() == Tok::Vbar {
                self.advance()?;
                cons.push(self.constr()?);
            }
        } else {
            if *self.t() == Tok::DColon {
                self.advance()?;
                kind_sig = Some(self.kind()?);
            }
            if *self.t() == Tok::Where {
                self.advance()?;
                let (cs, _) = self.block(|p| {
                    if matches!(p.t(), Tok::ConId(_) | Tok::OParen | Tok::QConId(..) | Tok::OBrack | Tok::OUbxParen) { p.gadt_constr().map(Some) } else { Ok(None) }
                })?;
                cons = cs;
            }
        }
        let derivs = self.derivings()?;
        let cons = if is_newtype && cons.len() == 1 {
            DataDefnCons::NewTypeCon(bx(cons.pop().unwrap()))
        } else {
            DataDefnCons::DataTypeCons(type_data, cons)
        };
        Ok(DataDefn { ctxt, ctype: None, kind_sig, cons, derivs })
    }

    /// `checkNewOrData` and `checkDatatypeContext`, once the declaration is
    /// parsed.
    fn check_data_defn(&mut self, is_newtype: bool, defn: &mut DataDefn, start: Span, name: &RdrName) -> PResult<()> {
        let n = match &defn.cons {
            DataDefnCons::NewTypeCon(_) => 1,
            DataDefnCons::DataTypeCons(_, cs) => cs.len(),
        };
        // `checkNewOrData`
        if is_newtype && n != 1 {
            const N: [&str; 11] = ["none", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
            let n = N.get(n).map(|s| s.to_string()).unwrap_or_else(|| n.to_string());
            let tc = crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(name));
            return Err(ParseError::new(
                self.span_from(start),
                5380,
                {
                    use crate::pretty::doc::{nest, sep, text, vcat};
                    crate::pretty::ppr::show_msg(vcat(vec![
                        sep(vec![
                            text("A newtype must have exactly one constructor,"),
                            nest(2, text(&format!("but {} has {}", crate::parser::ascii_quotes(&tc), n))),
                        ]),
                        text(&format!("In the newtype declaration for {}", crate::parser::ascii_quotes(&tc))),
                    ]))
                },
            ));
        }
        // `checkDatatypeContext`
        if let Some(c) = &defn.ctxt {
            if !self.lex.exts.has(crate::exts::Ext::DatatypeContexts) {
                let d = match c.node.as_slice() {
                    [t] => crate::pretty::ppr::show_type(t),
                    ts => format!("({})", ts.iter().map(crate::pretty::ppr::show_type).collect::<Vec<_>>().join(", ")),
                };
                self.lex.nonfatal.push(crate::lexer::LexError {
                    loc: c.span.start(),
                    end: c.span.end(),
                    file: c.span.file,
                    msg: format!("Illegal datatype context: {} =>", d),
                    code: 87429,
                });
            }
        }
        Ok(())
    }

    pub fn kind(&mut self) -> PResult<LType> {
        self.ctype()
    }

    /// `constr`: a Haskell 98 data constructor.
    fn constr(&mut self) -> PResult<LConDecl> {
        let start = self.start();
        let mut forall = false;
        let mut ex_tvs = Vec::new();
        if *self.t() == Tok::Forall {
            self.advance()?;
            ex_tvs = self.tv_bndrs()?;
            self.expect_dot()?;
            forall = true;
        }
        // context => constr_stuff
        let s = self.snapshot();
        let mut ctxt = None;
        {
            let b = self.btype();
            match b {
                Ok(b) if *self.t() == Tok::DArrow => {
                    self.advance()?;
                    ctxt = Some(check_context(b));
                }
                _ => self.restore(s),
            }
        }
        if *self.t() == Tok::OUbxParen {
            if let Some((name, args)) = self.usum_constr()? {
                let span = self.span_from(start);
                return Ok(Located::new(span, ConDecl::H98 { name, forall, ex_tvs, ctxt, args }));
            }
        }
        let body = self.btype()?;
        let (name, args) = self.data_con_builder(body)?;
        let span = self.span_from(start);
        Ok(Located::new(span, ConDecl::H98 { name, forall, ex_tvs, ctxt, args }))
    }

    /// `'(#' usum_constr '#)'`: a constructor of an unboxed sum, as the
    /// declarations of `SumN#` have.
    fn usum_constr(&mut self) -> PResult<Option<(LName, ConDetails)>> {
        let s = self.snapshot();
        self.advance()?; // (#
        let mut before = 0usize;
        while *self.t() == Tok::Vbar {
            before += 1;
            self.advance()?;
        }
        let ty = match self.ktype() {
            Ok(t) => t,
            Err(_) => {
                self.restore(s);
                return Ok(None);
            }
        };
        let mut after = 0usize;
        while *self.t() == Tok::Vbar {
            after += 1;
            self.advance()?;
        }
        if (before == 0 && after == 0) || *self.t() != Tok::CUbxParen {
            self.restore(s);
            return Ok(None);
        }
        self.advance()?; // #)
        let arity = before + after + 1;
        let alt = before;
        let bars = |i: usize| vec!["|"; i].join(" ");
        let occ = format!("(# {}_{} #)", bars(alt), bars(arity - alt - 1));
        let name = crate::hs::noloc(RdrName::exact(&occ, NameSpace::Data));
        Ok(Some((name, ConDetails::Prefix(vec![ScaledType { mult: Arrow::Unrestricted, ty }]))))
    }

    /// `tyConToDataCon` and `checkNotPromotedDataCon`.
    fn to_data_con(&mut self, n: LName, promoted: bool) -> PResult<LName> {
        let mut n = n;
        let occ = &n.node.occ;
        let is_con = (n.node.exact && &**occ != "->") || occ.starts_with(':') || occ.starts_with('(') || occ.chars().next().is_some_and(crate::lexer::is_large) || &**occ == "[]";
        if !is_con {
            let shown = crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(&n.node));
            return Err(ParseError::new(n.span, 25742, format!("Not a data constructor: {}", crate::parser::ascii_quotes(&shown))));
        }
        if !n.node.exact {
            n.node.ns = NameSpace::Data;
        }
        if promoted {
            let shown = crate::pretty::ppr::show(&crate::pretty::ppr::ppr_prefix_occ(&n.node));
            self.lex.nonfatal.push(crate::lexer::LexError {
                loc: n.span.start(),
                end: n.span.end(),
                file: n.span.file,
                msg: format!("Illegal promotion quote mark in the declaration of\ndata/newtype constructor {}", shown),
                code: 80236,
            });
        }
        Ok(n)
    }

    /// GHC's `DataConBuilder`: read a constructor and its arguments from a
    /// type.
    fn data_con_builder(&mut self, t: LType) -> PResult<(LName, ConDetails)> {
        use crate::pretty::doc::{hang, text};
        use crate::pretty::ppr::{ppr_ltype, show};
        let span = t.span;
        let invalid = |t: &LType| {
            let d = hang(text("Cannot parse data constructor in a data/newtype declaration:"), 2, ppr_ltype(t));
            ParseError::new(t.span, 46574, crate::pretty::ppr::show_msg(d))
        };
        // `mkHsAppKindTyPV`: the leftmost kind application
        {
            let mut cur = &t;
            let mut kind_app = None;
            loop {
                match &cur.node {
                    Type::App(f, _) => cur = f,
                    Type::AppKind(f, k) => {
                        kind_app = Some((f, k));
                        cur = f;
                    }
                    _ => break,
                }
            }
            if let Some((f, k)) = kind_app {
                let at = Span { sc: k.span.sc - 1, ec: k.span.sc, el: k.span.sl, ..k.span };
                let d = hang(
                    text("Unexpected kind application in a data/newtype declaration:"),
                    2,
                    crate::pretty::doc::beside_sp(data_con_builder_doc(f), crate::pretty::doc::beside(text("@"), ppr_ltype(k))),
                );
                return Err(ParseError::new(at, 83653, crate::pretty::ppr::show_msg(d)));
            }
        }
        if let Type::Bang(b, inner) = &t.node {
            if let (Some((src, _)), None, false) = (&b.unpack, b.strict, matches!(inner.node, Type::Op(..))) {
                // `mkUnpackednessPV`: a non-fatal error at the pragma
                let end = crate::span::Loc::new(span.sl, span.sc + src.chars().count() as u32 + 4);
                self.lex.nonfatal.push(crate::lexer::LexError {
                    loc: span.start(),
                    end,
                    file: span.file,
                    msg: "{-# UNPACK #-} cannot be applied to a data constructor.".to_string(),
                    code: 40845,
                });
                let Type::Bang(_, inner) = t.node else { unreachable!() };
                return self.data_con_builder(*inner);
            }
        }
        match t.node {
            Type::Op(prom, l, op, r) => {
                // `mkHsOpTyPV`: `check_no_ops` on the right
                let mut rr = &*r;
                while let Type::Bang(_, x) = &rr.node {
                    rr = x;
                }
                if let Type::Op(..) = rr.node {
                    let d = hang(
                        text("Cannot parse an infix data constructor in a data/newtype declaration:"),
                        2,
                        crate::pretty::doc::hsep(vec![ppr_ltype(&l), crate::pretty::ppr::ppr_infix_occ(&op.node), ppr_ltype(&r)]),
                    );
                    let sp = l.span.combine(r.span);
                    self.lex.nonfatal.push(crate::lexer::LexError { loc: sp.start(), end: sp.end(), file: sp.file, msg: show(&d), code: 30670 });
                }
                let n = self.to_data_con(*op, prom == Promoted::IsPromoted)?;
                Ok((n, ConDetails::Infix(ScaledType { mult: Arrow::Unrestricted, ty: *l }, ScaledType { mult: Arrow::Unrestricted, ty: *r })))
            }
            Type::Bang(b, inner) => {
                // {-# UNPACK #-} applied to an infix constructor's left side
                if let Type::Op(_, l, op, r) = inner.node {
                    let lspan = span.combine(l.span);
                    let l2 = Located::new(lspan, Type::Bang(b, l));
                    let mut n = *op;
                    n.node.ns = NameSpace::Data;
                    return Ok((n, ConDetails::Infix(ScaledType { mult: Arrow::Unrestricted, ty: l2 }, ScaledType { mult: Arrow::Unrestricted, ty: *r })));
                }
                // `unpackedness infixtype`: the strict type is built, and
                // fails, before the pragma is added
                if let (Some(_), Some(strict)) = (&b.unpack, b.strict) {
                    let sspan = Span { sc: inner.span.sc.saturating_sub(1), ..inner.span };
                    return Err(invalid(&Located::new(sspan, Type::Bang(SrcBang { unpack: None, strict: Some(strict) }, inner))));
                }
                Err(invalid(&Located::new(span, Type::Bang(b, inner))))
            }
            _ => {
                let mut args = Vec::new();
                let mut cur = t;
                loop {
                    match cur.node {
                        Type::App(f, a) => {
                            args.push(*a);
                            cur = *f;
                        }
                        _ => break,
                    }
                }
                args.reverse();
                let name = match cur.node {
                    Type::TyVar(prom, n) => self.to_data_con(n, prom == Promoted::IsPromoted)?,
                    Type::Tuple(TupleSort::BoxedOrConstraint, ts) => {
                        let n = Located::new(cur.span, RdrName::exact(&format!("({})", ",".repeat(ts.len().saturating_sub(1))), NameSpace::Data));
                        let mut all = ts;
                        all.extend(args);
                        args = all;
                        n
                    }
                    Type::Tuple(TupleSort::Unboxed, ts) => {
                        let name = if ts.is_empty() { "(# #)".to_string() } else { format!("(#{}#)", ",".repeat(ts.len().saturating_sub(1))) };
                        let n = Located::new(cur.span, RdrName::exact(&name, NameSpace::Data));
                        let mut all = ts;
                        all.extend(args);
                        args = all;
                        n
                    }
                    Type::Par(inner) => {
                        if let Type::TyVar(_, n) = inner.node {
                            let mut n = n;
                            n.node.ns = NameSpace::Data;
                            Located::new(cur.span, n.node)
                        } else {
                            return Err(invalid(&Located::new(cur.span, Type::Par(inner))));
                        }
                    }
                    node => return Err(invalid(&Located::new(cur.span, node))),
                };
                if args.len() == 1 {
                    if let Type::Record(_) = &args[0].node {
                        let a = args.pop().unwrap();
                        if let Type::Record(fields) = a.node {
                            return Ok((name, ConDetails::Rec(Located::new(a.span, fields))));
                        }
                    }
                }
                Ok((name, ConDetails::Prefix(args.into_iter().map(|ty| ScaledType { mult: Arrow::Unrestricted, ty }).collect())))
            }
        }
    }

    /// `gadt_constr`: `C, D :: sigtype`
    fn gadt_constr(&mut self) -> PResult<LConDecl> {
        let start = self.start();
        let mut names = vec![self.con_name()?];
        while *self.t() == Tok::Comma {
            self.advance()?;
            names.push(self.con_name()?);
        }
        self.expect(Tok::DColon)?;
        let t = self.sigtype()?;
        let span = self.span_from(start);
        let bndrs = t.node.bndrs;
        let mut body = t.node.body;
        // `splitLHsGadtTy`: GHC 9.14 also splits the `forall`s after the
        // outer binders, unless that leaves a record constructor
        let mut inner = Vec::new();
        let sigma = if crate::ghc::is_914() && matches!(body.node, Type::ForAll(..)) { Some(body.clone()) } else { None };
        if sigma.is_some() {
            while let Type::ForAll(..) = &body.node {
                let Type::ForAll(tele, b) = body.node else { unreachable!() };
                inner.push(*tele);
                body = *b;
            }
        }
        let mut ctxt = None;
        if let Type::Qual(_, _) = &body.node {
            if let Type::Qual(c, b) = body.node {
                ctxt = Some(c);
                body = *b;
            } else {
                unreachable!()
            }
        }
        if let Some(sigma) = sigma
            && matches!(&body.node, Type::Fun(_, a, _) if matches!(a.node, Type::Record(_)))
        {
            inner.clear();
            ctxt = None;
            body = sigma;
        }
        // `mkGadtDecl`: a record argument, or `splitHsFunType`, which looks
        // through parentheses
        if let Type::Fun(arrow, a, _) = &body.node {
            if let Type::Record(_) = &a.node {
                // `PsErrIllegalGadtRecordMultiplicity` (non-fatal)
                let arr = match arrow {
                    Arrow::Unrestricted => None,
                    Arrow::Linear => Some("%1 ->".to_string()),
                    Arrow::Explicit(m) => Some(format!("%{} ->", crate::pretty::ppr::show_type(m))),
                };
                if let Some(arr) = arr {
                    self.lex.nonfatal.push(crate::lexer::LexError {
                        loc: body.span.start(),
                        end: body.span.end(),
                        file: body.span.file,
                        msg: format!("Parse error: `({})'\nRecord constructors in GADTs must use an ordinary, non-linear arrow.", arr),
                        code: 37475,
                    });
                }
                let Type::Fun(_, a, r) = body.node else { unreachable!() };
                let Type::Record(fields) = a.node else { unreachable!() };
                let gargs = GADTDetails::Rec(Located::new(a.span, fields));
                return Ok(Located::new(span, ConDecl::GADT { names, bndrs, inner, ctxt, args: gargs, res_ty: *r }));
            }
        }
        let mut args = Vec::new();
        let mut cur = body;
        loop {
            match cur.node {
                Type::Par(inner) => cur = *inner,
                Type::Fun(arrow, a, r) => {
                    args.push(ScaledType { mult: arrow, ty: *a });
                    cur = *r;
                }
                node => {
                    cur = Located::new(cur.span, node);
                    break;
                }
            }
        }
        Ok(Located::new(span, ConDecl::GADT { names, bndrs, inner, ctxt, args: GADTDetails::Prefix(args), res_ty: cur }))
    }

    fn con_name(&mut self) -> PResult<LName> {
        let start = self.start();
        match self.t().clone() {
            Tok::ConId(s) => {
                self.advance()?;
                Ok(Located::new(start, RdrName::unqual(&s, NameSpace::Data)))
            }
            Tok::OParen => {
                self.advance()?;
                let n = match self.t().clone() {
                    Tok::ConSym(s) => RdrName::unqual(&s, NameSpace::Data),
                    Tok::Colon => RdrName::exact(":", NameSpace::Data),
                    Tok::CParen => {
                        self.advance()?;
                        return Ok(Located::new(self.span_from(start), RdrName::exact("()", NameSpace::Data)));
                    }
                    // `sysdcon_nolist`: `(,,)`
                    Tok::Comma => {
                        let mut n = 0;
                        while *self.t() == Tok::Comma {
                            self.advance()?;
                            n += 1;
                        }
                        self.expect(Tok::CParen)?;
                        return Ok(Located::new(self.span_from(start), RdrName::exact(&format!("({})", ",".repeat(n)), NameSpace::Data)));
                    }
                    _ => return self.parse_error_here(),
                };
                self.advance()?;
                self.expect(Tok::CParen)?;
                Ok(Located::new(self.span_from(start), n))
            }
            // `sysdcon`: `[]` and unboxed tuple constructors
            Tok::OBrack => {
                self.advance()?;
                self.expect(Tok::CBrack)?;
                Ok(Located::new(self.span_from(start), RdrName::exact("[]", NameSpace::Data)))
            }
            Tok::OUbxParen => {
                self.advance()?;
                let mut n = 0;
                while *self.t() == Tok::Comma {
                    self.advance()?;
                    n += 1;
                }
                self.expect(Tok::CUbxParen)?;
                let name = if n == 0 { "(##)".to_string() } else { format!("(#{}#)", ",".repeat(n)) };
                Ok(Located::new(self.span_from(start), RdrName::exact(&name, NameSpace::Data)))
            }
            _ => self.parse_error_here(),
        }
    }

    fn derivings(&mut self) -> PResult<Vec<LDerivingClause>> {
        let mut v = Vec::new();
        while *self.t() == Tok::Deriving {
            let start = self.start();
            self.advance()?;
            let mut strategy = self.deriv_strategy_no_via()?;
            let ts = self.start();
            let tys = match self.t() {
                Tok::OParen => {
                    self.advance()?;
                    let mut tys = Vec::new();
                    if *self.t() != Tok::CParen {
                        tys.push(self.sigktype()?);
                        while *self.t() == Tok::Comma {
                            self.advance()?;
                            tys.push(self.sigktype()?);
                        }
                    }
                    self.expect(Tok::CParen)?;
                    Located::new(self.span_from(ts), DerivClauseTys::Multi(tys))
                }
                _ => {
                    let n = self.qtycon()?;
                    let tspan = n.span;
                    let ty = Located::new(tspan, Type::TyVar(Promoted::NotPromoted, n));
                    Located::new(tspan, DerivClauseTys::Single(Located::new(tspan, SigType { bndrs: None, body: ty })))
                }
            };
            if strategy.is_none() && *self.t() == Tok::Via {
                let vs = self.start();
                self.advance()?;
                let t = self.sigktype()?;
                strategy = Some(Located::new(self.span_from(vs), DerivStrategy::Via(t)));
            }
            v.push(Located::new(self.span_from(start), DerivingClause { strategy, tys }));
        }
        Ok(v)
    }

    fn deriv_strategy_no_via(&mut self) -> PResult<Option<Located<DerivStrategy>>> {
        let start = self.start();
        let s = match self.t() {
            Tok::Stock => DerivStrategy::Stock,
            Tok::Anyclass => DerivStrategy::Anyclass,
            Tok::Newtype => DerivStrategy::Newtype,
            _ => return Ok(None),
        };
        self.advance()?;
        Ok(Some(Located::new(self.span_from(start), s)))
    }

    fn type_decl(&mut self) -> PResult<LDecl> {
        let start = self.start();
        self.expect(Tok::Type)?;
        match self.t() {
            Tok::Family => {
                self.advance()?;
                let hdr = self.type_()?;
                let (result, injectivity) = self.fam_result_sig(true, false)?;
                let closed = *self.t() == Tok::Where;
                let info = if closed {
                    self.advance()?;
                    if matches!(self.t(), Tok::OCurly | Tok::VOCurly) {
                        let s = self.snapshot();
                        self.advance()?;
                        if *self.t() == Tok::DotDot {
                            self.advance()?;
                            if *self.t() == Tok::CCurly {
                                self.advance()?;
                            } else {
                                self.close_layout()?;
                            }
                            FamilyInfo::Closed(None)
                        } else {
                            self.restore(s);
                            let (eqns, _) = self.block(|p| if p.starts_type() { p.ty_fam_inst_eqn().map(Some) } else { Ok(None) })?;
                            FamilyInfo::Closed(Some(eqns))
                        }
                    } else {
                        return self.parse_error_here();
                    }
                } else {
                    FamilyInfo::Open
                };
                let (name, tyvars, infix) = self.check_tycl_hdr(&hdr, "type family", if closed { "where ..." } else { "" })?;
                let span = self.span_from(start);
                Ok(Located::new(span, Decl::TyCl(TyClDecl::Family(bx(FamilyDecl { info, top_level: true, name, tyvars, infix, result, injectivity })))))
            }
            Tok::Instance => {
                self.advance()?;
                let eqn = self.ty_fam_inst_eqn()?;
                Ok(Located::new(self.span_from(start), Decl::Inst(InstDecl::TyFamInst(bx(TyFamInstDecl { eqn: eqn.node })))))
            }
            Tok::Role => {
                self.advance()?;
                let name = self.oqtycon()?;
                let mut roles = Vec::new();
                loop {
                    match self.t().clone() {
                        Tok::VarId(s) => {
                            let t = self.advance()?;
                            roles.push(Located::new(t.span, Some(s)));
                        }
                        Tok::Underscore => {
                            let t = self.advance()?;
                            roles.push(Located::new(t.span, None));
                        }
                        _ => break,
                    }
                }
                // `mkRoleAnnotDecl`
                for r in &roles {
                    if let Some(s) = &r.node {
                        if !matches!(&**s, "nominal" | "representational" | "phantom") {
                            return Err(ParseError::new(r.span, 9009, format!("Illegal role name {}", crate::parser::ascii_quotes(s))));
                        }
                    }
                }
                Ok(Located::new(self.span_from(start), Decl::RoleAnnot(RoleAnnotDecl { name, roles })))
            }
            Tok::Data => {
                // type data
                self.advance()?;
                let (ctxt, hdr) = self.tycl_hdr()?;
                let mut defn = self.data_defn_rest(false, true, ctxt)?;
                let (name, tyvars, infix) = self.check_tycl_hdr(&hdr, "data", "= ...")?;
                self.check_data_defn(false, &mut defn, start, &name.node)?;
                Ok(Located::new(self.span_from(start), Decl::TyCl(TyClDecl::Data { name, tyvars, infix, defn: bx(defn) })))
            }
            _ => {
                // standalone kind signature: type T :: K
                // only `sks_vars` has `,' or `::' after the first name
                let s = self.snapshot();
                let mut names = Vec::new();
                let mut is_sks = false;
                if let Ok(n) = self.oqtycon() {
                    names.push(n);
                    is_sks = matches!(self.t(), Tok::Comma | Tok::DColon);
                }
                if is_sks {
                    while *self.t() == Tok::Comma {
                        self.advance()?;
                        names.push(self.oqtycon()?);
                    }
                    self.expect(Tok::DColon)?;
                    let kind = self.sigktype()?;
                    // `mkStandaloneKindSig`
                    let show_n = |n: &LName| crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(&n.node));
                    for n in &names {
                        if n.node.qual.is_some() || n.node.exact {
                            return Err(ParseError::new(n.span, 73413, format!("Expected an unqualified type constructor: {}", show_n(n))));
                        }
                    }
                    if names.len() > 1 {
                        let span = names[0].span.combine(names[names.len() - 1].span);
                        let list: Vec<String> = names.iter().map(show_n).collect();
                        return Err(ParseError::new(
                            span,
                            42569,
                            format!(
                                "Standalone kind signatures do not support multiple names at the moment:\n  {}\nSee https://gitlab.haskell.org/ghc/ghc/issues/16754 for details.",
                                list.join(", ")
                            ),
                        ));
                    }
                    let name = names.into_iter().next().unwrap();
                    return Ok(Located::new(self.span_from(start), Decl::KindSig(StandaloneKindSig { name, kind })));
                }
                self.restore(s);
                let hdr = self.type_()?;
                self.expect(Tok::Equal)?;
                let rhs = self.ktype()?;
                // `mkTySynonym` checks the head once the declaration is parsed
                let (name, tyvars, infix) = self.check_tycl_hdr(&hdr, "type", "= ...")?;
                Ok(Located::new(self.span_from(start), Decl::TyCl(TyClDecl::Syn { name, tyvars, infix, rhs })))
            }
        }
    }

    /// Result signature of a type family: `:: kind`, `= tv`, with an
    /// optional injectivity annotation.
    /// `opt_tyfam_kind_sig opt_injective_info`, or for an associated type
    /// (`assoc`) `opt_at_kind_inj_sig`, where only `= r` comes with (and
    /// needs) an injectivity annotation.
    fn fam_result_sig(&mut self, allow_tv: bool, assoc: bool) -> PResult<(Located<FamilyResultSig>, Option<Located<(LName, Vec<LName>)>>)> {
        let start = self.start();
        let result = match self.t() {
            Tok::DColon => {
                self.advance()?;
                let k = self.kind()?;
                Located::new(self.span_from(start), FamilyResultSig::Kind(k))
            }
            Tok::Equal if allow_tv => {
                self.advance()?;
                let mut bs = self.tv_bndrs_one()?;
                Located::new(self.span_from(start), FamilyResultSig::Tyvar(bs.remove(0)))
            }
            _ => Located::new(NO_SPAN, FamilyResultSig::NoSig),
        };
        let mut inj = None;
        let tv = matches!(result.node, FamilyResultSig::Tyvar(_));
        if assoc && tv && *self.t() != Tok::Vbar {
            return self.parse_error_here();
        }
        if *self.t() == Tok::Vbar && (!assoc || tv) {
            let is = self.start();
            self.advance()?;
            let l = self.varid(NameSpace::TvName)?;
            self.expect(Tok::RArrow)?;
            let mut rs = Vec::new();
            while Self::tyvarid_text(self.t()).is_some() {
                rs.push(self.varid(NameSpace::TvName)?);
            }
            inj = Some(Located::new(self.span_from(is), (l, rs)));
        }
        Ok((result, inj))
    }

    /// `tv_bndr_no_braces`
    fn tv_bndrs_one(&mut self) -> PResult<Vec<LTyVarBndr>> {
        let start = self.start();
        if *self.t() == Tok::OParen {
            self.advance()?;
            let name = self.tyvar_wc()?;
            self.expect(Tok::DColon)?;
            let k = self.kind()?;
            self.expect(Tok::CParen)?;
            return Ok(vec![Located::new(self.span_from(start), TyVarBndr { flag: BndrFlag::Specified, name, kind: Some(k) })]);
        }
        let name = self.tyvar_wc()?;
        Ok(vec![Located::new(self.span_from(start), TyVarBndr { flag: BndrFlag::Specified, name, kind: None })])
    }

    /// `tyvar_wc`: a type variable or `_`.
    fn tyvar_wc(&mut self) -> PResult<Option<LName>> {
        if *self.t() == Tok::Underscore {
            self.advance()?;
            return Ok(None);
        }
        Ok(Some(self.varid(NameSpace::TvName)?))
    }

    /// `ty_fam_inst_eqn`
    fn ty_fam_inst_eqn(&mut self) -> PResult<Located<TyFamInstEqn>> {
        let parts = self.ty_fam_inst_eqn_parts()?;
        self.finish_ty_fam_inst_eqn(parts)
    }

    /// `mkTyFamInstEqn`, once the equation is parsed.
    fn finish_ty_fam_inst_eqn(&mut self, parts: (Span, Option<Vec<LTyVarBndr>>, LType, LType)) -> PResult<Located<TyFamInstEqn>> {
        let (start, bndrs, lhs, rhs) = parts;
        let (tycon, pats, infix) = split_fam_head(&lhs)?;
        Ok(Located::new(self.span_from(start), TyFamInstEqn { tycon, bndrs, pats, infix, rhs }))
    }

    /// The parts of `ty_fam_inst_eqn`: its start, binders and sides.
    fn ty_fam_inst_eqn_parts(&mut self) -> PResult<(Span, Option<Vec<LTyVarBndr>>, LType, LType)> {
        let start = self.start();
        let mut bndrs = None;
        if *self.t() == Tok::Forall {
            self.advance()?;
            let bs = self.tv_bndrs()?;
            // `fromSpecTyVarBndrs`
            if let Some(b) = bs.iter().find(|b| b.node.flag == BndrFlag::Inferred) {
                return Err(ParseError::new(b.span, 57342, "Inferred type variables are not allowed here"));
            }
            bndrs = Some(bs);
            self.expect_dot()?;
        }
        let lhs = self.type_()?;
        self.expect(Tok::Equal)?;
        let rhs = self.ktype()?;
        Ok((start, bndrs, lhs, rhs))
    }

    fn data_fam_inst(&mut self, is_newtype: bool, start: Span) -> PResult<DataFamInstDecl> {
        let ctype = self.capi_ctype()?;
        let mut bndrs = None;
        if *self.t() == Tok::Forall {
            self.advance()?;
            let bs = self.tv_bndrs()?;
            // `fromSpecTyVarBndrs`
            if let Some(b) = bs.iter().find(|b| b.node.flag == BndrFlag::Inferred) {
                return Err(ParseError::new(b.span, 57342, "Inferred type variables are not allowed here"));
            }
            bndrs = Some(bs);
            self.expect_dot()?;
        }
        let (ctxt, hdr) = self.tycl_hdr()?;
        let mut defn = self.data_defn_rest(is_newtype, false, ctxt)?;
        // `mkDataFamInst` checks the head once the declaration is parsed
        let (tycon, pats, infix) = split_fam_head(&hdr)?;
        self.check_data_defn(is_newtype, &mut defn, start, &tycon.node)?;
        defn.ctype = ctype;
        Ok(DataFamInstDecl { tycon, bndrs, pats, infix, defn })
    }

    fn at_decl_cls(&mut self) -> PResult<LDecl> {
        let start = self.start();
        if *self.t() == Tok::Data {
            self.advance()?;
            self.eat(&Tok::Family)?;
            let hdr = self.type_()?;
            let (result, _) = self.fam_result_sig(false, true)?;
            // `mkFamDecl` checks the head once the declaration is parsed
            let (name, tyvars, infix) = self.check_tycl_hdr(&hdr, "data family", "")?;
            let span = self.span_from(start);
            return Ok(Located::new(
                span,
                Decl::TyCl(TyClDecl::Family(bx(FamilyDecl { info: FamilyInfo::Data, top_level: false, name, tyvars, infix, result, injectivity: None }))),
            ));
        }
        // 'type' ...
        self.expect(Tok::Type)?;
        if *self.t() == Tok::Instance {
            self.advance()?;
            let eqn = self.ty_fam_inst_eqn()?;
            return Ok(Located::new(self.span_from(start), Decl::Inst(InstDecl::TyFamInst(bx(TyFamInstDecl { eqn: eqn.node })))));
        }
        if *self.t() == Tok::Forall {
            let eqn = self.ty_fam_inst_eqn()?;
            return Ok(Located::new(self.span_from(start), Decl::Inst(InstDecl::TyFamInst(bx(TyFamInstDecl { eqn: eqn.node })))));
        }
        let family = self.eat(&Tok::Family)?;
        // Either a family declaration or a default instance (type eqn).
        let s = self.snapshot();
        let hdr = self.type_()?;
        if *self.t() == Tok::Equal && !family {
            // could be `type F a = b` (default instance) or a result tyvar
            // sig `type F a = (r :: K) | r -> a`. Try the equation.
            self.restore(s);
            let s2 = self.snapshot();
            let eqn_err = match self.ty_fam_inst_eqn_parts() {
                Ok(parts) if !matches!(self.t(), Tok::Vbar) => {
                    // parsed, so its checks are the errors to report
                    let eqn = self.finish_ty_fam_inst_eqn(parts)?;
                    return Ok(Located::new(self.span_from(start), Decl::Inst(InstDecl::TyFamInst(bx(TyFamInstDecl { eqn: eqn.node })))));
                }
                Ok(_) => None,
                Err(e) => Some(e),
            };
            {
                {
                    self.restore(s2);
                    // GHC's parser gives up where neither form can go on
                    let family = (|| -> PResult<_> {
                        let hdr = self.type_()?;
                        let r = self.fam_result_sig(true, true)?;
                        Ok((hdr, r))
                    })();
                    let (hdr, (result, injectivity)) = match (family, eqn_err) {
                        (Ok(f), _) => f,
                        (Err(fe), Some(ee)) => return Err(if (ee.span.sl, ee.span.sc) > (fe.span.sl, fe.span.sc) { ee } else { fe }),
                        (Err(fe), None) => return Err(fe),
                    };
                    let (name, tyvars, infix) = self.check_tycl_hdr(&hdr, "type family", "")?;
                    let span = self.span_from(start);
                    return Ok(Located::new(
                        span,
                        Decl::TyCl(TyClDecl::Family(bx(FamilyDecl { info: FamilyInfo::Open, top_level: false, name, tyvars, infix, result, injectivity }))),
                    ));
                }
            }
        }
        let (result, injectivity) = self.fam_result_sig(true, true)?;
        let (name, tyvars, infix) = self.check_tycl_hdr(&hdr, "type family", "")?;
        let span = self.span_from(start);
        Ok(Located::new(
            span,
            Decl::TyCl(TyClDecl::Family(bx(FamilyDecl { info: FamilyInfo::Open, top_level: false, name, tyvars, infix, result, injectivity }))),
        ))
    }

    fn at_decl_inst(&mut self) -> PResult<LDecl> {
        let start = self.start();
        if *self.t() == Tok::Type {
            self.advance()?;
            self.eat(&Tok::Instance)?;
            let eqn = self.ty_fam_inst_eqn()?;
            return Ok(Located::new(self.span_from(start), Decl::Inst(InstDecl::TyFamInst(bx(TyFamInstDecl { eqn: eqn.node })))));
        }
        let is_newtype = *self.t() == Tok::Newtype;
        self.advance()?;
        self.eat(&Tok::Instance)?;
        let d = self.data_fam_inst(is_newtype, start)?;
        Ok(Located::new(self.span_from(start), Decl::Inst(InstDecl::DataFamInst(bx(d)))))
    }

    fn overlap_pragma(&mut self) -> PResult<Option<Located<(Str, OverlapMode)>>> {
        let start = self.start();
        let r = match self.t().clone() {
            Tok::OverlappablePrag(s) => (s, OverlapMode::Overlappable),
            Tok::OverlappingPrag(s) => (s, OverlapMode::Overlapping),
            Tok::OverlapsPrag(s) => (s, OverlapMode::Overlaps),
            Tok::IncoherentPrag(s) => (s, OverlapMode::Incoherent),
            _ => return Ok(None),
        };
        self.advance()?;
        self.expect(Tok::ClosePrag)?;
        Ok(Some(Located::new(self.span_from(start), r)))
    }

    fn instance_decl(&mut self) -> PResult<LDecl> {
        let start = self.start();
        self.expect(Tok::Instance)?;
        let _ = self.maybe_warning_pragma()?;
        let overlap = self.overlap_pragma()?;
        let poly_ty = self.sigtype()?;
        let mut decls = Vec::new();
        if *self.t() == Tok::Where {
            self.advance()?;
            let (ds, _) = self.block(|p| p.decl_in(DeclCtx::Instance))?;
            decls = ds;
        }
        let span = self.span_from(start);
        let decls = getmonobind_decls(decls);
        let mut binds = Vec::new();
        let mut sigs = Vec::new();
        let mut tyfam_insts = Vec::new();
        let mut datafam_insts = Vec::new();
        for d in decls {
            match d.node {
                Decl::Sig(s) => sigs.push(Located::new(d.span, s)),
                Decl::Val(b) => binds.push(Located::new(d.span, b)),
                Decl::Inst(InstDecl::TyFamInst(t)) => tyfam_insts.push(Located::new(d.span, *t)),
                Decl::Inst(InstDecl::DataFamInst(t)) => datafam_insts.push(Located::new(d.span, *t)),
                _ => {}
            }
        }
        Ok(Located::new(span, Decl::Inst(InstDecl::ClsInst(bx(ClsInstDecl { poly_ty, binds, sigs, tyfam_insts, datafam_insts, overlap })))))
    }

    fn standalone_deriving(&mut self) -> PResult<LDecl> {
        let start = self.start();
        self.expect(Tok::Deriving)?;
        let mut strategy = self.deriv_strategy_no_via()?;
        if strategy.is_none() && *self.t() == Tok::Via {
            let vs = self.start();
            self.advance()?;
            let t = self.sigktype()?;
            strategy = Some(Located::new(self.span_from(vs), DerivStrategy::Via(t)));
        }
        self.expect(Tok::Instance)?;
        let _ = self.maybe_warning_pragma()?;
        let overlap = self.overlap_pragma()?;
        let ty = self.sigtype()?;
        Ok(Located::new(self.span_from(start), Decl::Deriv(DerivDecl { ty, strategy, overlap })))
    }
}

/// Split the head of a type family equation or data instance into the
/// family name and its argument types.
/// GHC's `parseCImport`: whether a C import entity string parses, and if
/// so whether it is `wrapper`.
fn c_import_entity(s: &str, capi: bool) -> Option<bool> {
    let skip = |t: &str| t.trim_start_matches(|c: char| c.is_whitespace()).to_string();
    let id_char = |c: char| c.is_alphanumeric() || c == '_';
    let end = |t: &str| skip(t).is_empty();
    // `cid`: the function's own name, or an identifier
    let cid = |t: &str| -> bool {
        if end(t) {
            return true;
        }
        let mut it = t.chars();
        match it.next() {
            Some(c) if c.is_alphabetic() || c == '_' => {}
            _ => return false,
        }
        let rest = t.trim_start_matches(|c: char| id_char(c));
        // `many` is not maximal in ReadP: any split must leave only spaces
        end(rest)
    };
    let token = |t: &str, w: &str| -> Option<String> {
        let r = t.strip_prefix(w)?;
        if r.chars().next().is_some_and(id_char) {
            None
        } else {
            Some(r.to_string())
        }
    };
    let cimp = |t: &str| -> bool {
        if let Some(r) = t.strip_prefix('&') {
            return cid(&skip(r));
        }
        if cid(t) {
            return true;
        }
        if capi {
            if let Some(r) = token(t, "value") {
                return cid(&skip(&r));
            }
        }
        false
    };
    let s1 = skip(s);
    if s1.starts_with("dynamic") && end(&s1["dynamic".len()..]) {
        return Some(false);
    }
    if s1.starts_with("wrapper") && end(&s1["wrapper".len()..]) {
        return Some(true);
    }
    let mut starts = vec![s1.clone()];
    if let Some(r) = token(&s1, "static") {
        starts.push(skip(&r));
    }
    for st in starts {
        if cimp(&st) {
            return Some(false);
        }
        // a header file name
        let h = st.trim_start_matches(|c: char| !c.is_whitespace());
        if h.len() < st.len() && cimp(&skip(h)) {
            return Some(false);
        }
    }
    None
}

/// GHC's `allNameStringList`: a, b, ..., z, a1, b1, ...
fn all_name_string(i: usize) -> String {
    let c = (b'a' + (i % 26) as u8) as char;
    if i < 26 {
        c.to_string()
    } else {
        format!("{}{}", c, i / 26)
    }
}

/// The `Outputable` instance of GHC's `PrefixDataConBuilder`: the
/// constructor, then its fields.
fn data_con_builder_doc(t: &LType) -> crate::pretty::doc::Doc {
    use crate::pretty::ppr::ppr_ltype;
    let mut args = Vec::new();
    let mut cur = t;
    while let Type::App(f, a) = &cur.node {
        args.push(ppr_ltype(a));
        cur = f;
    }
    args.reverse();
    crate::pretty::doc::hang(ppr_ltype(cur), 2, crate::pretty::doc::sep(args))
}

fn split_fam_head(t: &LType) -> Result<(LName, Vec<TypeArg>, bool), ParseError> {
    // GHC's `checkTyClHdr`
    // `(:)` is a data constructor
    let is_tc = |n: &RdrName| !(n.exact && &*n.occ == ":") && (matches!(n.ns, NameSpace::TcClsName | NameSpace::Data) || n.is_sym());
    let mut args = Vec::new();
    let mut cur = t;
    let mut infix = false;
    loop {
        match &cur.node {
            Type::App(f, a) => {
                args.push(TypeArg::Val((**a).clone()));
                cur = f;
            }
            Type::AppKind(f, k) => {
                args.push(TypeArg::Ty(Anno(k.span), (**k).clone()));
                cur = f;
            }
            Type::Par(inner) => cur = inner,
            Type::Op(Promoted::NotPromoted, l, op, r) if is_tc(&op.node) => {
                args.push(TypeArg::Val((**r).clone()));
                args.push(TypeArg::Val((**l).clone()));
                infix = true;
                args.reverse();
                return Ok(((**op).clone(), args, infix));
            }
            Type::TyVar(Promoted::NotPromoted, n) if is_tc(&n.node) => {
                args.reverse();
                return Ok((n.clone(), args, infix));
            }
            Type::Tuple(TupleSort::BoxedOrConstraint, ts) if args.is_empty() => {
                let name = format!("({})", ",".repeat(ts.len().saturating_sub(1)));
                let args = ts.iter().map(|x| TypeArg::Val(x.clone())).collect();
                return Ok((Located::new(cur.span, RdrName::exact(&name, NameSpace::TcClsName)), args, false));
            }
            _ => {
                let msg = crate::pretty::ppr::msg_with("Malformed head of type or class declaration:", crate::pretty::ppr::ppr_ltype(t));
                return Err(ParseError::new(cur.span, 47568, msg));
            }
        }
    }
}

/// Partition local declarations into bindings and signatures, merging
/// function clauses (GHC's `cvBindGroup`).
pub fn partition_binds(decls: Vec<LDecl>) -> PResult<(Vec<LBind>, Vec<LSig>)> {
    let mut binds = Vec::new();
    let mut sigs = Vec::new();
    for d in getmonobind_decls(decls) {
        match d.node {
            Decl::Val(b) => binds.push(Located::new(d.span, b)),
            Decl::Sig(s) => sigs.push(Located::new(d.span, s)),
            Decl::Splice(_) => {}
            _ => {}
        }
    }
    Ok((binds, sigs))
}

#[allow(dead_code)]
fn _unused(_: Span) {}
