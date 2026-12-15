//! Type grammar (`ktype`, `ctype`, `btype`, `atype`, ...).

use super::expr::bx;
use super::{quoter_span, PResult, Parser};
use crate::ast::*;
use crate::lexer::Tok;
use crate::span::{Span, Str};

impl<'a> Parser<'a> {
    /// `ktype`: ctype, possibly with a kind signature.
    pub fn ktype(&mut self) -> PResult<LType> {
        let start = self.start();
        let t = self.ctype()?;
        if *self.t() == Tok::DColon {
            self.advance()?;
            let k = self.ctype()?;
            return Ok(Located::new(self.span_from(start), Type::KindSig(bx(t), bx(k))));
        }
        Ok(t)
    }

    /// `sigtype`
    pub fn sigtype(&mut self) -> PResult<LSigType> {
        let t = self.ctype()?;
        Ok(super::expr::sig_type_from(t))
    }

    /// `sigktype`
    pub fn sigktype(&mut self) -> PResult<LSigType> {
        let start = self.start();
        let t = self.ctype()?;
        if *self.t() == Tok::DColon {
            self.advance()?;
            let k = self.ctype()?;
            let span = self.span_from(start);
            return Ok(Located::new(span, SigType { bndrs: None, body: Located::new(span, Type::KindSig(bx(t), bx(k))) }));
        }
        Ok(super::expr::sig_type_from(t))
    }

    pub fn forall_telescope(&mut self) -> PResult<Located<ForAllTelescope>> {
        let start = self.start();
        self.expect(Tok::Forall)?;
        let bndrs = self.tv_bndrs()?;
        match self.t() {
            Tok::Dot => {
                self.advance()?;
                Ok(Located::new(self.span_from(start), ForAllTelescope::Invis(bndrs)))
            }
            Tok::RArrow => {
                self.advance()?;
                // `fromSpecTyVarBndrs`
                if let Some(b) = bndrs.iter().find(|b| b.node.flag == BndrFlag::Inferred) {
                    return Err(super::ParseError::new(b.span, 57342, "Inferred type variables are not allowed here"));
                }
                let bndrs = bndrs.into_iter().map(|mut b| {
                    b.node.flag = BndrFlag::Required;
                    b
                }).collect();
                Ok(Located::new(self.span_from(start), ForAllTelescope::Vis(bndrs)))
            }
            // In RULES and some other places a "." may lex as a varsym.
            Tok::VarSym(s) if s == "." => {
                self.advance()?;
                Ok(Located::new(self.span_from(start), ForAllTelescope::Invis(bndrs)))
            }
            _ => self.parse_error_here(),
        }
    }

    /// `ctype`
    pub fn ctype(&mut self) -> PResult<LType> {
        let start = self.start();
        if *self.t() == Tok::Forall {
            let tele = self.forall_telescope()?;
            let body = self.ctype()?;
            return Ok(Located::new(self.span_from(start), Type::ForAll(bx(tele.node), bx(body))));
        }
        // `ipvar '::' ctype`: nothing else in a type starts with `?x`
        if let Tok::DupIpVarId(s) = self.t().clone() {
            let it = self.advance()?;
            self.expect(Tok::DColon)?;
            let t = self.ctype()?;
            return Ok(Located::new(self.span_from(start), Type::IParam(Located::new(it.span, s), bx(t))));
        }
        let b = self.btype()?;
        if *self.t() == Tok::DArrow {
            self.advance()?;
            let ctx = check_context(b);
            let body = self.ctype()?;
            return Ok(Located::new(self.span_from(start), Type::Qual(ctx, bx(body))));
        }
        self.type_rest(start, b)
    }

    /// `type`: btype, possibly followed by an arrow.
    pub fn type_(&mut self) -> PResult<LType> {
        let start = self.start();
        let b = self.btype()?;
        self.type_rest(start, b)
    }

    fn type_rest(&mut self, start: Span, b: LType) -> PResult<LType> {
        match self.t() {
            Tok::RArrow => {
                self.advance()?;
                let r = self.ctype()?;
                Ok(Located::new(self.span_from(start), Type::Fun(Arrow::Unrestricted, bx(b), bx(r))))
            }
            Tok::Lolly => {
                self.advance()?;
                let r = self.ctype()?;
                Ok(Located::new(self.span_from(start), Type::Fun(Arrow::Linear, bx(b), bx(r))))
            }
            Tok::Percent => {
                // btype mult '->' ctype
                self.advance()?;
                let m = self.atype()?;
                self.expect(Tok::RArrow)?;
                let r = self.ctype()?;
                let arrow = match &m.node {
                    Type::Lit(TyLit::Num(_, 1)) => Arrow::Linear,
                    _ => Arrow::Explicit(bx(m)),
                };
                Ok(Located::new(self.span_from(start), Type::Fun(arrow, bx(b), bx(r))))
            }
            _ => Ok(b),
        }
    }

    /// Can the current token start an `atype`?
    /// Whether a type (`ktype`) can start here: an `atype`, `forall`, an
    /// unpackedness pragma or an operator (which `failOpFewArgs` rejects
    /// later).
    pub fn starts_type(&self) -> bool {
        self.starts_atype()
            || matches!(
                self.t(),
                Tok::Forall
                    | Tok::VarSym(_)
                    | Tok::ConSym(_)
                    | Tok::QVarSym(..)
                    | Tok::QConSym(..)
                    | Tok::Colon
                    | Tok::Minus
                    | Tok::Dot
                    | Tok::Backquote
                    | Tok::UnpackPrag(_)
                    | Tok::NounpackPrag(_)
            )
    }

    pub fn starts_atype(&self) -> bool {
        let t = self.t();
        Self::tyvarid_text(t).is_some()
            || matches!(
                t,
                Tok::ConId(_)
                    | Tok::QConId(..)
                    | Tok::QVarId(..)
                    | Tok::OParen
                    | Tok::OBrack
                    | Tok::OUbxParen
                    | Tok::Underscore
                    | Tok::Star(_)
                    | Tok::Tilde
                    | Tok::Bang
                    | Tok::OCurly
                    | Tok::SimpleQuote
                    | Tok::Integer(..)
                    | Tok::Char(..)
                    | Tok::String(..)
                    | Tok::StringMulti(..)
                    | Tok::QuasiQuote(..)
                    | Tok::QQuasiQuote(..)
                    | Tok::Dollar
                    | Tok::UnpackPrag(_)
                    | Tok::NounpackPrag(_)
            )
    }

    /// Is the current token a type operator (`tyop`)?
    fn is_tyop(&self) -> bool {
        match self.t() {
            Tok::QConSym(..) | Tok::QVarSym(..) | Tok::ConSym(_) | Tok::VarSym(_) | Tok::Colon | Tok::Minus | Tok::Dot => true,
            Tok::Backquote => true,
            Tok::SimpleQuote => true, // promoted operator, checked by caller
            _ => false,
        }
    }

    fn tyop(&mut self) -> PResult<(LName, Promoted)> {
        let start = self.start();
        let mut prom = Promoted::NotPromoted;
        if *self.t() == Tok::SimpleQuote {
            self.advance()?;
            prom = Promoted::IsPromoted;
        }
        if *self.t() == Tok::Backquote {
            self.advance()?;
            let n = match self.t().clone() {
                Tok::QConId(q, s) => RdrName::qual(&q, &s, NameSpace::TcClsName),
                Tok::ConId(s) => RdrName::unqual(&s, NameSpace::TcClsName),
                t => match Self::tyvarid_text(&t) {
                    Some(s) => RdrName::unqual(s, NameSpace::TvName),
                    None => return self.parse_error_here(),
                },
            };
            self.advance()?;
            self.expect(Tok::Backquote)?;
            return Ok((Located::new(self.span_from(start), n), prom));
        }
        let mut n = match self.t().clone() {
            Tok::QConSym(q, s) => RdrName::qual(&q, &s, NameSpace::TcClsName),
            Tok::QVarSym(q, s) => RdrName::qual(&q, &s, NameSpace::TcClsName),
            Tok::ConSym(s) => RdrName::unqual(&s, NameSpace::TcClsName),
            Tok::VarSym(s) => RdrName::unqual(&s, NameSpace::TcClsName),
            Tok::Colon => RdrName::exact(":", NameSpace::Data),
            Tok::Minus => RdrName::unqual("-", NameSpace::TcClsName),
            Tok::Dot => RdrName::unqual(".", NameSpace::TcClsName),
            _ => return self.parse_error_here(),
        };
        if prom == Promoted::IsPromoted && !n.exact {
            n.ns = NameSpace::Data;
        }
        self.advance()?;
        Ok((Located::new(self.span_from(start), n), prom))
    }

    /// `btype`: an `infixtype`, whose deferred errors are reported once it
    /// is parsed.
    pub fn btype(&mut self) -> PResult<LType> {
        let outer = self.ty_op_err.take();
        let r = self.infixtype();
        let err = std::mem::replace(&mut self.ty_op_err, outer);
        match (r, err) {
            (Ok(_), Some(e)) => Err(e),
            (r, _) => r,
        }
    }

    /// `infixtype`: right-nested operator applications.
    fn infixtype(&mut self) -> PResult<LType> {
        let start = self.start();
        // unpackedness infixtype
        if let Some(unpack) = self.unpackedness()? {
            let t = self.infixtype()?;
            return Ok(add_unpackedness(unpack, t, self.span_from(start)));
        }
        let lhs = self.ftype()?;
        if self.is_tyop() {
            if *self.t() == Tok::SimpleQuote {
                // a promoted operator: 'op
                let nx = self.peek2()?;
                if !matches!(nx.tok, Tok::ConSym(_) | Tok::QConSym(..) | Tok::Colon | Tok::VarSym(_) | Tok::Backquote) {
                    return Ok(lhs);
                }
            }
            let (op, prom) = self.tyop()?;
            let rhs = self.infixtype()?;
            return Ok(Located::new(self.span_from(start), Type::Op(prom, bx(lhs), bx(op), bx(rhs))));
        }
        Ok(lhs)
    }

    pub fn unpackedness(&mut self) -> PResult<Option<(Span, Str, bool)>> {
        let start = self.start();
        match self.t() {
            Tok::UnpackPrag(_) => {
                let Tok::UnpackPrag(src) = self.advance()?.tok else { unreachable!() };
                self.expect(Tok::ClosePrag)?;
                Ok(Some((self.span_from(start), src, true)))
            }
            Tok::NounpackPrag(_) => {
                let Tok::NounpackPrag(src) = self.advance()?.tok else { unreachable!() };
                self.expect(Tok::ClosePrag)?;
                Ok(Some((self.span_from(start), src, false)))
            }
            _ => Ok(None),
        }
    }

    /// `checkRecordSyntax`: record syntax needs `TraditionalRecordSyntax`
    /// (a non-fatal error).
    pub fn check_record_syntax(&mut self, span: Span, shown: impl FnOnce() -> String) {
        if !self.lex.exts.has(crate::exts::Ext::TraditionalRecordSyntax) {
            let msg = format!("Illegal record syntax: {}", shown());
            self.lex.nonfatal.push(crate::lexer::LexError { loc: span.start(), end: span.end(), file: span.file, msg, code: 65719 });
        }
    }

    /// `ftype`: type application.
    pub fn ftype(&mut self) -> PResult<LType> {
        let start = self.start();
        // `ftype : tyop` is `failOpFewArgs`, which fails once the `btype` is
        // parsed
        let is_op = |t: &Tok| {
            matches!(t, Tok::VarSym(_) | Tok::ConSym(_) | Tok::QVarSym(..) | Tok::QConSym(..) | Tok::Colon | Tok::Minus | Tok::Dot | Tok::Backquote)
        };
        let quoted_op = *self.t() == Tok::SimpleQuote && is_op(&self.peek2()?.tok);
        let mut t = if quoted_op || is_op(self.t()) {
            let (op, _) = self.tyop()?;
            let shown = crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(&op.node));
            if self.ty_op_err.is_none() {
                self.ty_op_err = Some(super::ParseError::new(op.span, 24180, format!("Operator applied to too few arguments: {}", shown)));
            }
            Located::new(op.span, Type::TyVar(Promoted::NotPromoted, op))
        } else {
            self.atype()?
        };
        loop {
            if *self.t() == Tok::TypeApp {
                self.advance()?;
                let k = self.atype()?;
                t = Located::new(self.span_from(start), Type::AppKind(bx(t), bx(k)));
            } else if let Some(unpack) = self.unpackedness()? {
                let a = self.atype()?;
                let aspan = unpack.0.combine(a.span);
                let a = add_unpackedness(unpack, a, aspan);
                t = Located::new(self.span_from(start), Type::App(bx(t), bx(a)));
            } else if self.starts_atype() && !matches!(self.t(), Tok::UnpackPrag(_) | Tok::NounpackPrag(_)) {
                if *self.t() == Tok::SimpleQuote {
                    // 'op is a promoted operator, not an argument
                    let nx = self.peek2()?;
                    if matches!(nx.tok, Tok::ConSym(_) | Tok::QConSym(..) | Tok::Colon | Tok::VarSym(_) | Tok::Backquote) {
                        break;
                    }
                }
                if *self.t() == Tok::OCurly {
                    // record syntax only as a constructor argument
                    let a = self.atype()?;
                    t = Located::new(self.span_from(start), Type::App(bx(t), bx(a)));
                    continue;
                }
                let a = self.atype()?;
                t = Located::new(self.span_from(start), Type::App(bx(t), bx(a)));
            } else {
                break;
            }
        }
        Ok(t)
    }

    /// `atype`
    pub fn atype(&mut self) -> PResult<LType> {
        let start = self.start();
        match self.t() {
            Tok::ConId(_) | Tok::QConId(..) => {
                let n = self.qtycon()?;
                Ok(Located::new(n.span, Type::TyVar(Promoted::NotPromoted, n)))
            }
            Tok::QVarId(..) => {
                let t = self.advance()?;
                let Tok::QVarId(q, s) = t.tok else { unreachable!() };
                Ok(Located::new(t.span, Type::TyVar(Promoted::NotPromoted, Located::new(t.span, RdrName { qual: Some(q), occ: s, ns: NameSpace::TvName, exact: false }))))
            }
            Tok::Underscore => {
                let t = self.advance()?;
                Ok(Located::new(t.span, Type::Wildcard))
            }
            Tok::Star(u) => {
                let u = *u;
                let t = self.advance()?;
                Ok(Located::new(t.span, Type::Star(u)))
            }
            Tok::Tilde => {
                self.advance()?;
                let t = self.atype()?;
                let span = self.span_from(start);
                Ok(Located::new(span, Type::Bang(SrcBang { unpack: None, strict: Some(false) }, bx(t))))
            }
            Tok::Bang => {
                self.advance()?;
                let t = self.atype()?;
                let span = self.span_from(start);
                Ok(Located::new(span, Type::Bang(SrcBang { unpack: None, strict: Some(true) }, bx(t))))
            }
            Tok::OCurly => {
                self.advance()?;
                let mut fields = Vec::new();
                loop {
                    // `fielddecls`: no field after a trailing comma
                    if *self.t() == Tok::CCurly && fields.is_empty() {
                        break;
                    }
                    fields.push(self.fielddecl()?);
                    if *self.t() == Tok::Comma {
                        self.advance()?;
                        continue;
                    }
                    break;
                }
                self.expect(Tok::CCurly)?;
                let t = Located::new(self.span_from(start), Type::Record(fields));
                self.check_record_syntax(t.span, || crate::pretty::ppr::show_type(&t));
                Ok(t)
            }
            Tok::OParen => self.paren_type(start, Promoted::NotPromoted),
            Tok::OUbxParen => {
                self.advance()?;
                if *self.t() == Tok::CUbxParen {
                    self.advance()?;
                    return Ok(Located::new(self.span_from(start), Type::Tuple(TupleSort::Unboxed, vec![])));
                }
                if *self.t() == Tok::Comma {
                    let mut n = 0;
                    while *self.t() == Tok::Comma {
                        self.advance()?;
                        n += 1;
                    }
                    self.expect(Tok::CUbxParen)?;
                    let span = self.span_from(start);
                    let name = RdrName::exact(&format!("(#{}#)", ",".repeat(n)), NameSpace::TcClsName);
                    return Ok(Located::new(span, Type::TyVar(Promoted::NotPromoted, Located::new(span, name))));
                }
                // `'(#' bars '#)'`: no type can start with a bar, so only more
                // bars or the closing bracket can follow
                if *self.t() == Tok::Vbar {
                    let mut n = 0;
                    while *self.t() == Tok::Vbar {
                        self.advance()?;
                        n += 1;
                    }
                    if *self.t() != Tok::CUbxParen {
                        return self.parse_error_here();
                    }
                    self.advance()?;
                    let span = self.span_from(start);
                    let name = RdrName::exact(&format!("Sum{}#", n + 1), NameSpace::TcClsName);
                    return Ok(Located::new(span, Type::TyVar(Promoted::NotPromoted, Located::new(span, name))));
                }
                // `comma_types1` or `bar_types2`: the first separator
                // decides
                let t1 = self.ktype()?;
                let mut ts = vec![t1];
                let sum = *self.t() == Tok::Vbar;
                let sepr = if sum { Tok::Vbar } else { Tok::Comma };
                while *self.t() == sepr {
                    self.advance()?;
                    ts.push(self.ktype()?);
                }
                self.expect(Tok::CUbxParen)?;
                let span = self.span_from(start);
                if sum {
                    Ok(Located::new(span, Type::Sum(ts)))
                } else {
                    Ok(Located::new(span, Type::Tuple(TupleSort::Unboxed, ts)))
                }
            }
            Tok::OBrack => {
                self.advance()?;
                if *self.t() == Tok::CBrack {
                    self.advance()?;
                    let span = self.span_from(start);
                    return Ok(Located::new(span, Type::TyVar(Promoted::NotPromoted, Located::new(span, RdrName::exact("[]", NameSpace::TcClsName)))));
                }
                let t1 = self.ktype()?;
                if *self.t() == Tok::Comma {
                    let mut ts = vec![t1];
                    while *self.t() == Tok::Comma {
                        self.advance()?;
                        ts.push(self.ktype()?);
                    }
                    self.expect(Tok::CBrack)?;
                    return Ok(Located::new(self.span_from(start), Type::ExplicitList(Promoted::NotPromoted, ts)));
                }
                self.expect(Tok::CBrack)?;
                Ok(Located::new(self.span_from(start), Type::List(bx(t1))))
            }
            Tok::SimpleQuote => {
                self.advance()?;
                match self.t() {
                    Tok::OParen => {
                        // '() or '(a, b) or '(:)
                        let s = self.snapshot();
                        self.advance()?;
                        if *self.t() == Tok::CParen {
                            self.advance()?;
                            return Ok(Located::new(self.span_from(start), Type::ExplicitTuple(Promoted::IsPromoted, vec![])));
                        }
                        if *self.t() == Tok::Comma {
                            // '(,)
                            let mut n = 0;
                            while *self.t() == Tok::Comma {
                                self.advance()?;
                                n += 1;
                            }
                            self.expect(Tok::CParen)?;
                            let span = self.span_from(start);
                            let name = RdrName::exact(&format!("({})", ",".repeat(n)), NameSpace::Data);
                            return Ok(Located::new(span, Type::TyVar(Promoted::IsPromoted, Located::new(span, name))));
                        }
                        if matches!(self.t(), Tok::ConSym(_) | Tok::QConSym(..) | Tok::Colon) {
                            self.restore(s);
                            let n = self.qcon()?;
                            let span = self.span_from(start);
                            return Ok(Located::new(span, Type::TyVar(Promoted::IsPromoted, n)));
                        }
                        // `'(' ktype ',' comma_types1 ')'`: at least two
                        let t1 = self.ktype()?;
                        let mut ts = vec![t1];
                        self.expect(Tok::Comma)?;
                        ts.push(self.ktype()?);
                        while *self.t() == Tok::Comma {
                            self.advance()?;
                            ts.push(self.ktype()?);
                        }
                        self.expect(Tok::CParen)?;
                        Ok(Located::new(self.span_from(start), Type::ExplicitTuple(Promoted::IsPromoted, ts)))
                    }
                    Tok::OBrack => {
                        self.advance()?;
                        let mut ts = Vec::new();
                        if *self.t() != Tok::CBrack {
                            ts.push(self.ktype()?);
                            while *self.t() == Tok::Comma {
                                self.advance()?;
                                ts.push(self.ktype()?);
                            }
                        }
                        self.expect(Tok::CBrack)?;
                        Ok(Located::new(self.span_from(start), Type::ExplicitList(Promoted::IsPromoted, ts)))
                    }
                    Tok::OUbxParen => {
                        let n = self.qcon()?;
                        Ok(Located::new(self.span_from(start), Type::TyVar(Promoted::IsPromoted, n)))
                    }
                    Tok::ConId(_) | Tok::QConId(..) => {
                        let mut n = self.qcon()?;
                        n.node.ns = NameSpace::Data;
                        Ok(Located::new(self.span_from(start), Type::TyVar(Promoted::IsPromoted, n)))
                    }
                    _ => {
                        let n = self.var()?;
                        Ok(Located::new(self.span_from(start), Type::TyVar(Promoted::IsPromoted, n)))
                    }
                }
            }
            Tok::Integer(..) => {
                let t = self.advance()?;
                let Tok::Integer(src, v) = t.tok else { unreachable!() };
                Ok(Located::new(t.span, Type::Lit(TyLit::Num(src, v))))
            }
            Tok::Char(..) => {
                let t = self.advance()?;
                let Tok::Char(src, c) = t.tok else { unreachable!() };
                Ok(Located::new(t.span, Type::Lit(TyLit::Char(src, c))))
            }
            Tok::String(..) | Tok::StringMulti(..) => {
                let t = self.advance()?;
                let (Tok::String(src, s) | Tok::StringMulti(src, s)) = t.tok else { unreachable!() };
                Ok(Located::new(t.span, Type::Lit(TyLit::Str(src, s))))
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
                Ok(Located::new(tspan, Type::Splice(Splice::QuasiQuote(bx((qn, Located::new(bspan, body)))))))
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
                Ok(Located::new(tspan, Type::Splice(Splice::QuasiQuote(bx((qn, Located::new(bspan, body)))))))
            }
            Tok::Dollar => {
                self.advance()?;
                let e = self.aexp2()?;
                Ok(Located::new(self.span_from(start), Type::Splice(Splice::Expr(bx(e)))))
            }
            t => {
                if let Some(s) = Self::tyvarid_text(t) {
                    let s = Str::from(s);
                    let tk = self.advance()?;
                    return Ok(Located::new(tk.span, Type::TyVar(Promoted::NotPromoted, Located::new(tk.span, RdrName::unqual(&s, NameSpace::TvName)))));
                }
                self.parse_error_here()
            }
        }
    }

    fn paren_type(&mut self, start: Span, _prom: Promoted) -> PResult<LType> {
        self.expect(Tok::OParen)?;
        match self.t() {
            Tok::CParen => {
                self.advance()?;
                return Ok(Located::new(self.span_from(start), Type::Tuple(TupleSort::BoxedOrConstraint, vec![])));
            }
            Tok::Comma => {
                let mut n = 0;
                while *self.t() == Tok::Comma {
                    self.advance()?;
                    n += 1;
                }
                self.expect(Tok::CParen)?;
                let span = self.span_from(start);
                let name = RdrName::exact(&format!("({})", ",".repeat(n)), NameSpace::TcClsName);
                return Ok(Located::new(span, Type::TyVar(Promoted::NotPromoted, Located::new(span, name))));
            }
            Tok::RArrow => {
                // `(->)`: no type starts with an arrow
                self.advance()?;
                self.expect(Tok::CParen)?;
                let span = self.span_from(start);
                return Ok(Located::new(span, Type::TyVar(Promoted::NotPromoted, Located::new(span, RdrName::exact("->", NameSpace::TcClsName)))));
            }
            _ => {}
        }
        // ( qtyconsym )
        if matches!(self.t(), Tok::ConSym(_) | Tok::QConSym(..) | Tok::VarSym(_) | Tok::QVarSym(..) | Tok::Colon | Tok::Minus | Tok::Dot | Tok::Tilde)
            || matches!(self.t(), Tok::Star(_))
        {
            let nx = self.peek2()?;
            if nx.tok == Tok::CParen {
                let n = self.qtyconsym()?;
                self.expect(Tok::CParen)?;
                let span = self.span_from(start);
                return Ok(Located::new(span, Type::TyVar(Promoted::NotPromoted, Located::new(span, n.node))));
            }
        }
        let t1 = self.ktype()?;
        if *self.t() == Tok::Comma {
            let mut ts = vec![t1];
            while *self.t() == Tok::Comma {
                self.advance()?;
                ts.push(self.ktype()?);
            }
            self.expect(Tok::CParen)?;
            return Ok(Located::new(self.span_from(start), Type::Tuple(TupleSort::BoxedOrConstraint, ts)));
        }
        self.expect(Tok::CParen)?;
        Ok(Located::new(self.span_from(start), Type::Par(bx(t1))))
    }

    /// `fielddecl`: sig_vars :: ctype
    pub fn fielddecl(&mut self) -> PResult<LConDeclField> {
        let start = self.start();
        let mut names = vec![self.var()?];
        while *self.t() == Tok::Comma {
            self.advance()?;
            names.push(self.var()?);
        }
        // `sig_vars PREFIX_PERCENT atype '::' ctype` (GHC 9.14)
        let mut mult = None;
        if *self.t() == Tok::Percent && crate::ghc::is_914() {
            self.advance()?;
            let m = self.atype()?;
            mult = Some(match &m.node {
                Type::Lit(TyLit::Num(src, 1)) if &**src == "1" => Arrow::Linear,
                _ => Arrow::Explicit(Box::new(m)),
            });
        }
        self.expect(Tok::DColon)?;
        let ty = self.ctype()?;
        Ok(Located::new(self.span_from(start), ConDeclField { names, mult, ty }))
    }

    /// `tv_bndrs`
    pub fn tv_bndrs(&mut self) -> PResult<Vec<LTyVarBndr>> {
        let mut v = Vec::new();
        loop {
            let start = self.start();
            match self.t().clone() {
                Tok::Underscore => {
                    self.advance()?;
                    v.push(Located::new(self.span_from(start), TyVarBndr { flag: BndrFlag::Specified, name: None, kind: None }));
                }
                Tok::OParen => {
                    // binders follow `forall`, so `(' starts one
                    self.advance()?;
                    let name = if *self.t() == Tok::Underscore {
                        self.advance()?;
                        None
                    } else {
                        Some(self.varid(NameSpace::TvName)?)
                    };
                    self.expect(Tok::DColon)?;
                    let k = self.ctype()?;
                    self.expect(Tok::CParen)?;
                    v.push(Located::new(self.span_from(start), TyVarBndr { flag: BndrFlag::Specified, name, kind: Some(k) }));
                }
                Tok::OCurly => {
                    self.advance()?;
                    let name = self.varid(NameSpace::TvName)?;
                    let kind = if *self.t() == Tok::DColon {
                        self.advance()?;
                        Some(self.ctype()?)
                    } else {
                        None
                    };
                    self.expect(Tok::CCurly)?;
                    v.push(Located::new(self.span_from(start), TyVarBndr { flag: BndrFlag::Inferred, name: Some(name), kind }));
                }
                t if Self::tyvarid_text(&t).is_some() => {
                    let name = self.varid(NameSpace::TvName)?;
                    v.push(Located::new(name.span, TyVarBndr { flag: BndrFlag::Specified, name: Some(name), kind: None }));
                }
                _ => break,
            }
        }
        Ok(v)
    }
}

/// GHC's `checkContext`: a tuple type (possibly parenthesised) is a list of
/// constraints; anything else is a single constraint.
pub fn check_context(t: LType) -> Located<Vec<LType>> {
    let span = t.span;
    fn go(t: &LType) -> Option<Vec<LType>> {
        match &t.node {
            Type::Tuple(TupleSort::BoxedOrConstraint, ts) => Some(ts.clone()),
            Type::Par(inner) => go(inner),
            _ => None,
        }
    }
    match go(&t) {
        Some(ts) => Located::new(span, ts),
        None => Located::new(span, vec![t]),
    }
}

/// GHC's `addUnpackednessP`.
pub fn add_unpackedness(unpack: (Span, Str, bool), t: LType, span: Span) -> LType {
    let (_, src, is_unpack) = unpack;
    match t.node {
        Type::Bang(SrcBang { unpack: None, strict }, inner) => {
            Located::new(span, Type::Bang(SrcBang { unpack: Some((src, is_unpack)), strict }, inner))
        }
        node => Located::new(span, Type::Bang(SrcBang { unpack: Some((src, is_unpack)), strict: None }, bx(Located::new(t.span, node)))),
    }
}
