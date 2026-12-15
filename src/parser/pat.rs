//! Converting expressions to patterns, as GHC's `checkPattern` does, and
//! recognising function left-hand sides (`isFunLhs`).

use super::expr::bx;
use super::{ParseError, PResult, Parser};
use crate::ast::*;
use crate::exts::Ext;
use crate::span::Span;

/// GHC's `cmdFail`.
fn cmd_fail<T>(span: Span, d: crate::pretty::doc::Doc) -> PResult<T> {
    let d = crate::pretty::doc::hang(crate::pretty::doc::text("Parse error in command:"), 2, d);
    Err(ParseError { span, msg: crate::pretty::ppr::show_msg(d), code: 3790 })
}

/// GHC's `PsErrParseErrorInCmd`.
fn cmd_err<T>(e: &LExpr) -> PResult<T> {
    use crate::pretty::doc::{beside, hang, text, vcat};
    use crate::pretty::ppr::{ppr_infix_occ, ppr_lexpr, show_expr};
    let fail = |span: Span, d: crate::pretty::doc::Doc| -> PResult<T> {
        let d = hang(text("Parse error in command:"), 2, d);
        Err(ParseError { span, msg: crate::pretty::ppr::show_msg(d), code: 3790 })
    };
    // the `cmdFail` messages of GHC's `DisambECP HsCmd` instance
    match &e.node {
        Expr::SectionR(op, c) => {
            let o = match &op.node {
                Expr::Var(n) => ppr_infix_occ(&n.node),
                _ => ppr_lexpr(op),
            };
            fail(e.span, beside(o, ppr_lexpr(c)))
        }
        Expr::ExplicitTuple(args, boxity) => {
            let xs: Vec<String> = args
                .iter()
                .map(|a| match &a.node {
                    TupArg::Present(x) => show_expr(x),
                    TupArg::Missing => String::new(),
                })
                .collect();
            let (o, c) = if *boxity == Boxity::Unboxed { ("(#", "#)") } else { ("(", ")") };
            fail(e.span, text(&format!("{}{}{}", o, xs.join(","), c)))
        }
        Expr::FunArr(m, _, _) => {
            // `mkHsMultPV` comes before the arrow
            let (mspan, md) = match m {
                Some(m) => (m.span, show_expr(m)),
                None => return fail(e.span, ppr_lexpr(e)),
            };
            let span = Span { sc: mspan.sc - 1, ..mspan };
            fail(span, text(&format!("%{}", md)))
        }
        Expr::Do(DoFlavour::DoExpr(Some(m)), ..) => {
            // `PsErrQualifiedDoInCmd`
            let d = hang(
                text("Parse error in command:"),
                2,
                vcat(vec![
                    text(&format!("Found a qualified {}.do block in a command, but", m)),
                    text("qualified 'do' is not supported in commands."),
                ]),
            );
            Err(ParseError { span: e.span, msg: crate::pretty::ppr::show_msg(d), code: 54089 })
        }
        _ => fail(e.span, ppr_lexpr(e)),
    }
}

pub fn is_data_con(n: &RdrName) -> bool {
    match n.ns {
        NameSpace::Data | NameSpace::TcClsName => true,
        _ => {
            if n.exact {
                return true;
            }
            n.occ.starts_with(':') || n.occ.chars().next().map(crate::lexer::is_large).unwrap_or(false)
        }
    }
}

impl<'a> Parser<'a> {
    pub fn expr_to_pat(&mut self, e: LExpr) -> PResult<LPat> {
        self.arg_to_pat(e, None)
    }

    /// `checkLArgPat` for the arguments of a function binding.
    pub fn arg_to_pat(&mut self, e: LExpr, infix_fun: Option<&RdrName>) -> PResult<LPat> {
        self.build_pat(&e)?;
        self.check_built_pat(e, infix_fun)
    }

    /// Build an expression as a pattern (GHC's `DisambECP PatBuilder`),
    /// reporting the errors found while building it.
    pub fn build_pat(&mut self, e: &LExpr) -> PResult<()> {
        let s = e.span;
        self.lex.pending.retain(|p| !(p.file == s.file && p.loc >= s.start() && p.end <= s.end()));
        let mut nonfatal = Vec::new();
        let bang = self.lex.exts.has(Ext::BangPatterns);
        let nplusk = self.lex.exts.has(Ext::NPlusKPatterns);
        let fun_arrow = !self.lex.exts.has(Ext::ViewPatterns) && self.lex.exts.has(Ext::RequiredTypeArguments);
        let r = pat_build(e, &mut B { bang, nplusk, fun_arrow, nonfatal: &mut nonfatal });
        for e in nonfatal {
            self.lex.nonfatal.push(crate::lexer::LexError { loc: e.span.start(), end: e.span.end(), file: e.span.file, msg: e.msg, code: e.code });
        }
        r
    }

    /// `checkLArgPat` on an expression already built with `build_pat`.
    pub fn check_built_pat(&mut self, e: LExpr, infix_fun: Option<&RdrName>) -> PResult<LPat> {
        check_lpat(e, &Cx { nplusk: self.lex.exts.has(Ext::NPlusKPatterns), fun: infix_fun })
    }

    pub fn expr_to_cmd(&mut self, e: LExpr) -> PResult<LCmd> {
        let c = expr_to_cmd(e)?;
        // Errors raised while the commands were read as expressions are
        // the command forms of those errors.
        fn ifs(c: &LCmd, out: &mut Vec<Span>) {
            match &c.node {
                Cmd::If(e, a, b) => {
                    out.push(e.span.combine(b.span));
                    ifs(a, out);
                    ifs(b, out);
                }
                Cmd::Par(x) | Cmd::App(x, _) | Cmd::Let(_, x) => ifs(x, out),
                Cmd::Do(ss) => {
                    for s in &ss.node {
                        match &s.node {
                            CmdStmt::Body(x) | CmdStmt::Bind(_, x) => ifs(x, out),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        let mut spans = Vec::new();
        ifs(&c, &mut spans);
        for e in self.lex.nonfatal.iter_mut() {
            if e.code == 75254 && spans.iter().any(|s| s.start() == e.loc && s.end() == e.end) {
                e.code = 18910;
            }
        }
        Ok(c)
    }
}

/// `checkPattern`, after the errors GHC raises while building the pattern.
/// `fun` is the operator of an infix function binding whose arguments are
/// being checked (GHC's `ParseContext`).
pub fn expr_to_pat_ctx(e: LExpr, nplusk: bool, fun: Option<&RdrName>, bang: bool, nonfatal: &mut Vec<ParseError>) -> PResult<LPat> {
    pat_build(&e, &mut B { bang, nplusk, fun_arrow: false, nonfatal })?;
    check_lpat(e, &Cx { nplusk, fun })
}

/// The state of `pat_build`: whether `BangPatterns` and `NPlusKPatterns`
/// are on, and the non-fatal errors found.
struct B<'a> {
    bang: bool,
    nplusk: bool,
    /// `withArrowParsingMode`: `a -> b` is a function type, not a view
    /// pattern
    fun_arrow: bool,
    nonfatal: &'a mut Vec<ParseError>,
}

/// `checkLPat` while building: the parse context has no function name.
fn build_check(e: &LExpr, b: &B) -> PResult<()> {
    check_lpat(e.clone(), &Cx { nplusk: b.nplusk, fun: None }).map(|_| ())
}

struct Cx<'a> {
    nplusk: bool,
    fun: Option<&'a RdrName>,
}

fn err<T>(span: Span, code: u32, msg: impl Into<String>) -> PResult<T> {
    Err(ParseError { span, msg: msg.into(), code })
}

/// The errors of GHC's `DisambECP PatBuilder` instance, raised while the
/// parser builds a pattern (children first).
fn pat_build(e: &LExpr, b: &mut B) -> PResult<()> {
    use crate::pretty::ppr::{show, show_expr};
    let span = e.span;
    match &e.node {
        Expr::Var(_) | Expr::UnboundVar(_) | Expr::OverLit(_) | Expr::UntypedSplice(_) | Expr::EmbTy(_) | Expr::PTypeAbs(_) => Ok(()),
        // `checkUnboxedLitPat` (a non-fatal error)
        Expr::Lit(l) => {
            let e = match l {
                Lit::StringPrim(..) => Some((69925, format!("Illegal unboxed string literal in pattern:\n{}", show(&crate::pretty::ppr::ppr_lit(l))))),
                Lit::FloatPrim(_) | Lit::DoublePrim(_) => {
                    Some((76595, format!("Illegal unboxed floating point literal in pattern:\n{}", show(&crate::pretty::ppr::ppr_lit(l)))))
                }
                _ => None,
            };
            if let Some((code, msg)) = e {
                b.nonfatal.push(ParseError { span, msg, code });
            }
            Ok(())
        }
        Expr::App(f, a) => {
            pat_build(f, b)?;
            pat_build(a, b)
        }
        Expr::AppType(f, _) => pat_build(f, b),
        Expr::OpApp(l, op, r) => {
            pat_build(l, b)?;
            if matches!(&op.node, Expr::UnboundVar(n) if n.occ == "_") {
                return err(op.span, 45106, "Invalid infix hole, expected an infix operator");
            }
            pat_build(r, b)
        }
        Expr::Par(x) => pat_build(x, b),
        Expr::NegApp(x) => {
            pat_build(x, b)?;
            if matches!(x.node, Expr::OverLit(_)) {
                Ok(())
            } else {
                err(span, 7626, crate::pretty::ppr::msg_with("Parse error in pattern:", crate::pretty::doc::beside(crate::pretty::doc::text("-"), ppr_pat_builder(x))))
            }
        }
        Expr::SectionR(op, p) => {
            pat_build(p, b)?;
            let opd = match &op.node {
                Expr::Var(n) => show(&crate::pretty::ppr::ppr_infix_occ(&n.node)),
                _ => show_expr(op),
            };
            let _ = opd;
            let o = match &op.node {
                Expr::Var(n) => crate::pretty::ppr::ppr_infix_occ(&n.node),
                _ => crate::pretty::ppr::ppr_lexpr(op),
            };
            err(span, 72516, crate::pretty::ppr::msg_with("Parse error in pattern:", crate::pretty::doc::beside(o, ppr_pat_builder(p))))
        }
        Expr::ExplicitTuple(args, _) => {
            for a in args {
                if let TupArg::Present(x) = &a.node {
                    pat_build(x, b)?;
                }
            }
            // `mkSumOrTuplePat` checks the elements in order
            for a in args {
                match &a.node {
                    TupArg::Present(x) => build_check(x, b)?,
                    TupArg::Missing => return err(span, 9646, "Tuple section in pattern context"),
                }
            }
            Ok(())
        }
        Expr::ExplicitSum(_, _, x) => {
            pat_build(x, b)?;
            build_check(x, b)
        }
        Expr::ExplicitList(xs) => {
            xs.iter().try_for_each(|x| pat_build(x, b))?;
            xs.iter().try_for_each(|x| build_check(x, b))
        }
        Expr::RecordCon(_, fs) => {
            fs.fields.iter().filter(|f| !f.node.pun).try_for_each(|f| pat_build(&f.node.rhs, b))?;
            fs.fields.iter().filter(|f| !f.node.pun).try_for_each(|f| build_check(&f.node.rhs, b))
        }
        Expr::RecordUpd(base, fs) => {
            pat_build(base, b)?;
            match fs {
                RecUpdFields::Regular(fs) => fs.iter().filter(|f| !f.node.pun).try_for_each(|f| pat_build(&f.node.rhs, b))?,
                RecUpdFields::Overloaded(fs) => {
                    for f in fs {
                        pat_build(&f.node.rhs, b)?;
                        // `mkHsProjUpdatePV`
                        if f.node.lhs.node.len() > 1 {
                            return err(
                                f.span,
                                26832,
                                "Use of OverloadedRecordDot '.' not valid ('.' isn't allowed when constructing records or in record patterns)",
                            );
                        }
                    }
                }
            }
            err(base.span, 8195, crate::pretty::ppr::msg_with("Not a record constructor:", ppr_pat_builder(base)))
        }
        Expr::ExprWithTySig(x, _) => {
            pat_build(x, b)?;
            build_check(x, b)
        }
        Expr::PBang(x) => {
            pat_build(x, b)?;
            build_check(x, b)?;
            // `hintBangPat` (a non-fatal error)
            if !b.bang {
                use crate::pretty::doc::{beside, text, vcat};
                let d = vcat(vec![text("Illegal bang-pattern or strict binding"), beside(text("!"), ppr_pat_builder(x))]);
                b.nonfatal.push(ParseError { span, msg: crate::pretty::ppr::show_msg(d), code: 79767 });
            }
            Ok(())
        }
        Expr::PAs(_, x) | Expr::PLazy(x) => {
            pat_build(x, b)?;
            build_check(x, b)
        }
        Expr::PView(a, p) if b.fun_arrow => {
            pat_build(a, b)?;
            pat_build(p, b)?;
            let d = crate::pretty::doc::beside_sp(crate::pretty::doc::beside_sp(ppr_pat_builder(a), crate::pretty::doc::text("->")), ppr_pat_builder(p));
            err(span, 32181, type_syntax_in_pat("function arrow", d))
        }
        Expr::PView(_, p) => {
            pat_build(p, b)?;
            build_check(p, b)
        }
        Expr::POr(ps) => ps.iter().try_for_each(|x| pat_build(x, b)),
        Expr::PBoxedSum(..) => {
            let d = crate::pretty::doc::hang(crate::pretty::doc::text("Boxed sums not supported:"), 2, crate::pretty::ppr::ppr_lexpr(e));
            err(span, 16863, crate::pretty::ppr::show_msg(d))
        }
        // the bodies are built as patterns before the construct is rejected
        Expr::Lam(v, mg) => {
            pat_build_mg(mg, b)?;
            let kw = match v {
                LamVariant::Single => "lambda",
                LamVariant::Case => "\\case",
                LamVariant::Cases => "\\cases",
            };
            err(span, 482, format!("Illegal {}-syntax in pattern", kw))
        }
        Expr::Let(_, body) => {
            pat_build(body, b)?;
            err(span, 78892, "(let ... in ...)-syntax in pattern")
        }
        Expr::Case(_, mg) => {
            pat_build_mg(mg, b)?;
            err(span, 53786, "(case ... of ...)-syntax in pattern")
        }
        Expr::If(_, t, f) => {
            pat_build(t, b)?;
            pat_build(f, b)?;
            err(span, 45696, "(if ... then ... else ...)-syntax in pattern")
        }
        Expr::Do(DoFlavour::DoExpr(_), stmts, _) => {
            pat_build_stmts(&stmts.node, b)?;
            err(span, 6446, "do-notation in pattern")
        }
        Expr::PArrApp(..) | Expr::PArrForm(..) => err(span, 98980, crate::pretty::ppr::msg_with("Command syntax in pattern:", crate::pretty::ppr::ppr_lexpr(e))),
        Expr::FunArr(Some(m), ..) => {
            // `mkHsMultPV` comes before the arrow
            let at = Span { sc: m.span.sc - 1, ..m.span };
            err(at, 32181, type_syntax_in_pat("multiplicity annotation", crate::pretty::doc::beside(crate::pretty::doc::text("%"), crate::pretty::ppr::ppr_lexpr(m))))
        }
        Expr::FunArr(m, a, b) => {
            // `ppr arg <+> pprHsArrow arr <+> ppr res`
            use crate::pretty::doc::{beside, beside_sp, text};
            use crate::pretty::ppr::ppr_lexpr;
            let arr = match m {
                None => text("%1 ->"),
                Some(m) => beside_sp(beside(text("%"), ppr_lexpr(m)), text("->")),
            };
            err(span, 32181, type_syntax_in_pat("function arrow", beside_sp(beside_sp(ppr_pat_builder(a), arr), ppr_pat_builder(b))))
        }
        Expr::ForAll(tele, body) => {
            let d = crate::pretty::doc::beside_sp(crate::pretty::ppr::ppr_forall_tele(tele), crate::pretty::ppr::ppr_lexpr(body));
            err(span, 32181, type_syntax_in_pat("forall telescope", d))
        }
        Expr::Qual(ctx, _) => {
            let c = match ctx.node.as_slice() {
                [x] => show_expr(x),
                xs => format!("({})", xs.iter().map(show_expr).collect::<Vec<_>>().join(", ")),
            };
            err(ctx.span, 32181, type_syntax_in_pat("constraint context", crate::pretty::doc::text(&c)))
        }
        _ => err(span, 4584, crate::pretty::ppr::msg_with("Expression syntax in pattern:", crate::pretty::ppr::ppr_lexpr(e))),
    }
}

/// GHC's `PsErrTypeSyntaxInPat`.
fn type_syntax_in_pat(what: &str, d: crate::pretty::doc::Doc) -> String {
    use crate::pretty::doc::{text, vcat};
    let first = crate::pretty::doc::beside_sp(text(&format!("Illegal {} in pattern:", what)), crate::pretty::ppr::ghc_quotes(d));
    crate::pretty::ppr::show_msg(vcat(vec![first, text("Type syntax in patterns isn't supported at the time")]))
}

/// The right-hand sides of alternatives, built as patterns in order.
fn pat_build_mg(mg: &MatchGroup, b: &mut B) -> PResult<()> {
    for m in mg.alts.node.iter() {
        for g in m.node.grhss.grhss.iter() {
            pat_build(&g.node.body, b)?;
        }
    }
    Ok(())
}

/// The expressions of `do` statements, built as patterns in order.
fn pat_build_stmts(stmts: &[LStmt], b: &mut B) -> PResult<()> {
    for s in stmts {
        match &s.node {
            Stmt::Last(e) | Stmt::Bind(_, e) | Stmt::Body(e) => pat_build(e, b)?,
            Stmt::Rec(ss) => pat_build_stmts(&ss.node, b)?,
            Stmt::Let(_) | Stmt::Par(_) | Stmt::Trans { .. } => {}
        }
    }
    Ok(())
}

/// The `Outputable` instance of GHC's `PatBuilder`: applications and
/// operators are joined with spaces, without line breaks.
fn ppr_pat_builder(e: &LExpr) -> crate::pretty::doc::Doc {
    use crate::pretty::doc::{beside, beside_sp, text};
    use crate::pretty::ppr::{ppr_lexpr, ppr_ltype, ppr_rdr};
    match &e.node {
        Expr::App(f, a) => beside_sp(ppr_pat_builder(f), ppr_pat_builder(a)),
        Expr::AppType(f, t) => beside_sp(ppr_pat_builder(f), beside(text("@"), ppr_ltype(t))),
        Expr::OpApp(l, op, r) => {
            let o = match &op.node {
                Expr::Var(n) => ppr_rdr(&n.node),
                _ => ppr_lexpr(op),
            };
            beside_sp(beside_sp(ppr_pat_builder(l), o), ppr_pat_builder(r))
        }
        Expr::Par(x) => beside(beside(text("("), ppr_pat_builder(x)), text(")")),
        Expr::Var(n) => ppr_rdr(&n.node),
        // anything else was built as a pattern already
        _ => match expr_to_pat_ctx(resolve_in_quotes(e), false, None, true, &mut Vec::new()) {
            Ok(p) => crate::pretty::ppr::ppr_lpat(&p),
            Err(_) => ppr_lexpr(e),
        },
    }
}

/// GHC builds the bodies of splices and quotes as expressions, so by the
/// time a pattern error prints them, a lazy, bang or as-pattern, an
/// or-pattern or an arrow command inside them is a `_` hole.
fn resolve_in_quotes(e: &LExpr) -> LExpr {
    use crate::visit::{walk_expr_mut, MutVisitor};
    struct V(usize);
    impl MutVisitor for V {
        fn visit_expr(&mut self, e: &mut LExpr) {
            let quote = matches!(e.node, Expr::UntypedSplice(_) | Expr::TypedSplice(_) | Expr::UntypedBracket(_) | Expr::TypedBracket(_));
            self.0 += quote as usize;
            walk_expr_mut(self, e);
            self.0 -= quote as usize;
            let placeholder = match &e.node {
                Expr::PLazy(_) | Expr::PBang(_) | Expr::PAs(..) | Expr::PArrApp(..) | Expr::PArrForm(..) => true,
                Expr::Par(x) => matches!(x.node, Expr::POr(_)),
                _ => false,
            };
            if self.0 > 0 && placeholder {
                e.node = Expr::UnboundVar(RdrName::var("_"));
            }
        }
    }
    let mut e = e.clone();
    V(0).visit_expr(&mut e);
    e
}

/// GHC's `PsErrInPat` with its parse context.
fn in_pat_error<T>(span: Span, e: &LExpr, cx: &Cx) -> PResult<T> {
    use crate::pretty::doc::{beside_sp, text, vcat};
    let mut body = ppr_pat_builder(e);
    if let Some(fun) = cx.fun {
        let name = crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(fun));
        body = beside_sp(body, text(&format!("In a function binding for the {} operator.", crate::parser::ascii_quotes(&name))));
        if fun.occ == "@" && fun.qual.is_none() {
            body = vcat(vec![body, text("Perhaps you meant an as-pattern, which must not be surrounded by whitespace")]);
        }
    }
    err(span, 7626, crate::pretty::ppr::msg_with("Parse error in pattern:", body))
}

fn check_lpat(e: LExpr, cx: &Cx) -> PResult<LPat> {
    let loc = e.span;
    check_pat(loc, e, Vec::new(), Vec::new(), cx)
}

/// GHC's `checkPat`: the head of an application must be a constructor.
fn check_pat(loc: Span, e: LExpr, tyargs: Vec<LType>, args: Vec<LPat>, cx: &Cx) -> PResult<LPat> {
    match e.node {
        Expr::Var(c) if is_data_con(&c.node) => Ok(Located::new(loc, Pat::Con(c, ConPatDetails::Prefix(tyargs, args)))),
        Expr::Var(c) if !args.is_empty() && c.node.occ == "rec" && c.node.qual.is_none() => {
            let span = c.span;
            in_pat_error(span, &Located::new(e.span, Expr::Var(c)), &Cx { nplusk: cx.nplusk, fun: None })
        }
        Expr::AppType(f, t) => {
            let mut ts = vec![*t];
            ts.extend(tyargs);
            check_pat(loc, *f, ts, args, cx)
        }
        // GHC 9.14 keeps type arguments in the argument list, so they may
        // follow value arguments: those become invisible patterns, which
        // start at the `@` just before the type
        Expr::App(f, a) if tyargs.is_empty() || crate::ghc::is_914() => {
            let p = check_lpat(*a, cx)?;
            let mut ps = vec![p];
            ps.extend(tyargs.into_iter().map(|t| Located::new(Span { sc: t.span.sc - 1, ..t.span }, Pat::Invis(bx(t)))));
            ps.extend(args);
            check_pat(loc, *f, Vec::new(), ps, cx)
        }
        node if tyargs.is_empty() && args.is_empty() => check_apat(Located::new(e.span, node), cx),
        node => in_pat_error(loc, &Located::new(e.span, node), cx),
    }
}

/// GHC's `checkAPat`.
fn check_apat(e: LExpr, cx: &Cx) -> PResult<LPat> {
    let span = e.span;
    let node = match e.node {
        Expr::Var(n) => Pat::Var(n),
        Expr::UnboundVar(n) if n.occ == "_" => Pat::Wild,
        Expr::Par(inner) => Pat::Par(bx(check_lpat(*inner, cx)?)),
        Expr::PAs(n, inner) => Pat::As(n, bx(check_lpat(*inner, cx)?)),
        Expr::PLazy(inner) => Pat::Lazy(bx(check_lpat(*inner, cx)?)),
        Expr::PBang(inner) => Pat::Bang(bx(check_lpat(*inner, cx)?)),
        Expr::PView(f, p) => Pat::View(f, bx(check_lpat(*p, cx)?)),
        Expr::POr(ps) => {
            let mut v = Vec::new();
            for p in ps {
                v.push(check_lpat(p, cx)?);
            }
            Pat::Or(v)
        }
        Expr::Lit(l) => Pat::Lit(l),
        Expr::OverLit(l) => Pat::NPat(bx(Located::new(span, l)), false),
        Expr::NegApp(inner) => match inner.node {
            Expr::OverLit(l) => Pat::NPat(bx(Located::new(inner.span, l)), true),
            other => {
                let inner = Located::new(inner.span, other);
                let d = crate::pretty::doc::beside(crate::pretty::doc::text("-"), ppr_pat_builder(&inner));
                return err(span, 7626, crate::pretty::ppr::msg_with("Parse error in pattern:", d));
            }
        },
        Expr::ExplicitTuple(args, boxity) => {
            let mut ps = Vec::new();
            for a in args {
                match a.node {
                    TupArg::Present(x) => ps.push(check_lpat(x, cx)?),
                    TupArg::Missing => return err(span, 9646, "Tuple section in pattern context"),
                }
            }
            Pat::Tuple(ps, boxity)
        }
        Expr::ExplicitSum(alt, arity, inner) => Pat::Sum(bx(check_lpat(*inner, cx)?), alt, arity),
        Expr::ExplicitList(es) => {
            let mut ps = Vec::new();
            for x in es {
                ps.push(check_lpat(x, cx)?);
            }
            Pat::List(ps)
        }
        Expr::RecordCon(con, fields) => {
            let mut fs = Vec::new();
            for f in fields.fields {
                let fspan = f.span;
                // A punned field's right-hand side is GHC's placeholder
                // variable "pun-right-hand-side", which converts too.
                let rhs = check_lpat(f.node.rhs, cx)?;
                fs.push(Located::new(fspan, RecField { lhs: f.node.lhs, rhs, pun: f.node.pun }));
            }
            Pat::Con(con, ConPatDetails::Rec(RecFields { fields: fs, dotdot: fields.dotdot }))
        }
        Expr::OpApp(l, op, r) => {
            let opn = match op.node {
                Expr::Var(n) => n,
                other => return in_pat_error(span, &Located::new(span, Expr::OpApp(l, bx(Located::new(op.span, other)), r)), cx),
            };
            // n+k patterns
            if cx.nplusk && opn.node.occ == "+" && opn.node.qual.is_none() {
                if let (Expr::Var(n), Expr::OverLit(lit)) = (&l.node, &r.node) {
                    if matches!(lit.val, OverLitVal::Integral(_)) && !is_data_con(&n.node) {
                        return Ok(Located::new(span, Pat::NPlusK(n.clone(), bx(Located::new(r.span, lit.clone())))));
                    }
                }
            }
            if opn.node.occ == "@" && opn.node.qual.is_none() {
                return err(
                    opn.span,
                    8382,
                    "Found a binding for the `@' operator in a pattern position.\nPerhaps you meant an as-pattern, which must not be surrounded by whitespace",
                );
            }
            if is_data_con(&opn.node) {
                let lp = check_lpat(*l, cx)?;
                let rp = check_lpat(*r, cx)?;
                Pat::Con(opn, ConPatDetails::Infix(bx(lp), bx(rp)))
            } else {
                // GHC prints the operator of a pattern builder by name
                use crate::pretty::doc::{beside_sp, hsep, text};
                use crate::pretty::ppr::ppr_rdr;
                let mut body = hsep(vec![ppr_pat_builder(&l), ppr_rdr(&opn.node), ppr_pat_builder(&r)]);
                if let Some(fun) = cx.fun {
                    let name = crate::pretty::ppr::show(&ppr_rdr(fun));
                    body = beside_sp(body, text(&format!("In a function binding for the {} operator.", crate::parser::ascii_quotes(&name))));
                }
                return err(span, 7626, crate::pretty::ppr::msg_with("Parse error in pattern:", body));
            }
        }
        Expr::ExprWithTySig(inner, sig) => {
            let p = check_lpat(*inner, cx)?;
            // The signature of a pattern is the type as written.
            let ty = match sig.node.bndrs {
                None => sig.node.body,
                Some(bndrs) => Located::new(sig.span, Type::ForAll(bx(ForAllTelescope::Invis(bndrs)), bx(sig.node.body))),
            };
            Pat::Sig(bx(p), bx(ty))
        }
        Expr::UntypedSplice(s) => Pat::Splice(s),
        Expr::EmbTy(t) => Pat::EmbTy(t),
        Expr::PTypeAbs(t) => Pat::Invis(t),
        other => return in_pat_error(span, &Located::new(span, other), cx),
    };
    Ok(Located::new(span, node))
}

/// The result of `isFunLhs`: the function name, whether it was written
/// infix, and its argument patterns (as expressions).
pub struct FunLhs {
    pub fun: LName,
    pub infix: bool,
    pub args: Vec<LExpr>,
}

/// GHC's `isFunLhs`.
pub fn is_fun_lhs(e: &LExpr) -> Option<FunLhs> {
    fn go(e: &LExpr, es: Vec<LExpr>) -> Option<FunLhs> {
        match &e.node {
            Expr::Var(n) if !is_data_con(&n.node) => Some(FunLhs { fun: n.clone(), infix: false, args: es }),
            Expr::App(f, a) => {
                let mut es2 = vec![(**a).clone()];
                es2.extend(es);
                go(f, es2)
            }
            Expr::AppType(f, t) => {
                let mut es2 = vec![Located::new(t.span, Expr::PTypeAbs(t.clone()))];
                es2.extend(es);
                go(f, es2)
            }
            Expr::Par(inner) if !es.is_empty() => go(inner, es),
            Expr::OpApp(l, op, r) => {
                if let Expr::Var(n) = &op.node {
                    if !is_data_con(&n.node) {
                        let mut args = vec![(**l).clone(), (**r).clone()];
                        args.extend(es);
                        return Some(FunLhs { fun: n.clone(), infix: true, args });
                    }
                    // Infix data constructor: keep going on the left
                    let mb = go(l, es)?;
                    if mb.infix && mb.args.len() >= 2 {
                        let mut args = mb.args;
                        let k = args.remove(1);
                        let span = k.span.combine(r.span);
                        let new_k = Located::new(span, Expr::OpApp(bx(k), op.clone(), r.clone()));
                        args.insert(1, new_k);
                        return Some(FunLhs { fun: mb.fun, infix: true, args });
                    }
                    None
                } else {
                    None
                }
            }
            _ => None,
        }
    }
    go(e, Vec::new())
}

pub fn expr_to_cmd(e: LExpr) -> PResult<LCmd> {
    use crate::pretty::doc::{beside, beside_sp as sp, text};
    use crate::pretty::ppr::ppr_cmd;
    let span = e.span;
    let top = |c: LExpr| -> PResult<LCmdTop> {
        let s = c.span;
        Ok(Located::new(s, bx(expr_to_cmd(c)?)))
    };
    let node = match e.node {
        Expr::PArrApp(f, a, ho, ltr) => Cmd::ArrApp(f, a, ho, ltr),
        Expr::PArrForm(op, args) => {
            let mut cs = Vec::new();
            for a in args {
                cs.push(top(a)?);
            }
            Cmd::ArrForm(op, false, cs)
        }
        Expr::OpApp(l, op, r) => Cmd::ArrForm(op, true, vec![top(*l)?, top(*r)?]),
        Expr::App(f, a) => Cmd::App(bx(expr_to_cmd(*f)?), a),
        Expr::Par(inner) => Cmd::Par(bx(expr_to_cmd(*inner)?)),
        Expr::If(c, t, f) => Cmd::If(c, bx(expr_to_cmd(*t)?), bx(expr_to_cmd(*f)?)),
        Expr::Let(b, body) => Cmd::Let(b, bx(expr_to_cmd(*body)?)),
        Expr::Lam(v, mg) => Cmd::Lam(v, cmd_mg(mg)?),
        Expr::Case(scrut, mg) => Cmd::Case(scrut, cmd_mg(mg)?),
        Expr::Do(DoFlavour::DoExpr(None), stmts, _) => Cmd::Do(Located::new(stmts.span, cmd_stmts(stmts.node)?)),
        // `cmdFail` after the operand is built as a command
        Expr::ExprWithTySig(x, sig) => {
            let c = expr_to_cmd(*x)?;
            return cmd_fail(span, sp(sp(ppr_cmd(&c), text("::")), crate::pretty::ppr::ppr_sig_type(&sig)));
        }
        Expr::AppType(x, ty) => {
            let c = expr_to_cmd(*x)?;
            return cmd_fail(span, beside(sp(ppr_cmd(&c), text("@")), crate::pretty::ppr::ppr_ltype(&ty)));
        }
        Expr::NegApp(x) => {
            let c = expr_to_cmd(*x)?;
            return cmd_fail(span, beside(text("-"), ppr_cmd(&c)));
        }
        Expr::PBang(x) => {
            let c = expr_to_cmd(*x)?;
            return cmd_fail(span, beside(text("!"), ppr_cmd(&c)));
        }
        Expr::PLazy(x) => {
            let c = expr_to_cmd(*x)?;
            return cmd_fail(span, beside(text("~"), ppr_cmd(&c)));
        }
        Expr::PAs(n, x) => {
            let c = expr_to_cmd(*x)?;
            return cmd_fail(span, beside(beside(crate::pretty::ppr::ppr_prefix_occ(&n.node), text("@")), ppr_cmd(&c)));
        }
        // the elements are built as commands first
        Expr::ExplicitTuple(ref args, _) => {
            for a in args {
                if let TupArg::Present(x) = &a.node {
                    expr_to_cmd(x.clone())?;
                }
            }
            return cmd_err(&Located::new(span, e.node));
        }
        Expr::ExplicitList(ref xs) => {
            for x in xs {
                expr_to_cmd(x.clone())?;
            }
            return cmd_err(&Located::new(span, e.node));
        }
        Expr::ExplicitSum(_, _, ref x) => {
            expr_to_cmd((**x).clone())?;
            return cmd_err(&Located::new(span, e.node));
        }
        other => return cmd_err(&Located::new(span, other)),
    };
    Ok(Located::new(span, node))
}

fn cmd_stmts(stmts: Vec<LStmt>) -> PResult<Vec<LCmdStmt>> {
    let mut v = Vec::new();
    for s in stmts {
        let sspan = s.span;
        let c = match s.node {
            Stmt::Body(e) | Stmt::Last(e) => CmdStmt::Body(expr_to_cmd(e)?),
            Stmt::Bind(p, e) => CmdStmt::Bind(p, expr_to_cmd(e)?),
            Stmt::Let(b) => CmdStmt::Let(b),
            Stmt::Rec(ss) => CmdStmt::Rec(cmd_stmts(ss.node)?),
            _ => return err(sspan, 3790, "Parse error in command:"),
        };
        v.push(Located::new(sspan, c));
    }
    Ok(v)
}

fn cmd_mg(mg: MatchGroup) -> PResult<CmdMatchGroup> {
    let mut alts = Vec::new();
    for m in mg.alts.node {
        let mspan = m.span;
        let mut grhss = Vec::new();
        for g in m.node.grhss.grhss {
            let gspan = g.span;
            grhss.push(Located::new(gspan, (g.node.guards, expr_to_cmd(g.node.body)?)));
        }
        alts.push(Located::new(mspan, CmdMatch { pats: m.node.pats.node, grhss, binds: m.node.grhss.binds }));
    }
    Ok(CmdMatchGroup { alts: Located::new(mg.alts.span, alts) })
}
