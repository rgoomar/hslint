//! Converting expressions to patterns, as GHC's `checkPattern` does, and
//! recognising function left-hand sides (`isFunLhs`).

use super::expr::bx;
use super::{ParseError, PResult, Parser};
use crate::ast::*;
use crate::exts::Ext;
use crate::span::Span;

fn pat_err<T>(span: Span, msg: &str) -> PResult<T> {
    Err(ParseError { span, msg: msg.to_string(), code: 7626 })
}

/// GHC's `PsErrInPat`: the expression that is not a pattern.
fn not_pat<T>(e: &LExpr) -> PResult<T> {
    // A right section is reported with its operator: `PsErrParseRightOpSectionInPat`.
    if let Expr::SectionR(op, p) = &e.node {
        if let Expr::Var(n) = &op.node {
            let msg = format!(
                "Parse error in pattern: {}{}",
                crate::pretty::ppr::show(&crate::pretty::ppr::ppr_infix_occ(&n.node)),
                crate::pretty::ppr::show_expr(p)
            );
            return Err(ParseError { span: e.span, msg, code: 72516 });
        }
    }
    Err(ParseError { span: e.span, msg: format!("Parse error in pattern: {}", crate::pretty::ppr::show_expr(e)), code: 7626 })
}

pub fn is_data_con(n: &RdrName) -> bool {
    match n.ns {
        NameSpace::Data | NameSpace::TcClsName => true,
        _ => {
            if n.exact {
                return true;
            }
            n.occ.starts_with(':') || n.occ.chars().next().map(|c| c.is_uppercase()).unwrap_or(false)
        }
    }
}

impl<'a> Parser<'a> {
    pub fn expr_to_pat(&self, e: LExpr) -> PResult<LPat> {
        expr_to_pat(e, self.lex.exts.has(Ext::NPlusKPatterns))
    }

    pub fn expr_to_cmd(&self, e: LExpr) -> PResult<LCmd> {
        expr_to_cmd(e)
    }
}

pub fn expr_to_pat(e: LExpr, nplusk: bool) -> PResult<LPat> {
    let span = e.span;
    // Application chains: a constructor applied to arguments.
    if matches!(e.node, Expr::App(..) | Expr::AppType(..)) {
        let orig = e.clone();
        let mut args: Vec<LExpr> = Vec::new();
        let mut tyargs: Vec<LType> = Vec::new();
        let mut cur = e;
        loop {
            match cur.node {
                Expr::App(f, a) => {
                    if !tyargs.is_empty() {
                        return not_pat(&orig);
                    }
                    args.push(*a);
                    cur = *f;
                }
                Expr::AppType(f, t) => {
                    tyargs.push(t);
                    cur = *f;
                }
                _ => break,
            }
        }
        args.reverse();
        tyargs.reverse();
        match cur.node {
            Expr::Var(n) if is_data_con(&n.node) => {
                let mut ps = Vec::new();
                for a in args {
                    ps.push(expr_to_pat(a, nplusk)?);
                }
                return Ok(Located::new(span, Pat::Con(n, ConPatDetails::Prefix(tyargs, ps))));
            }
            _ => return not_pat(&orig),
        }
    }
    let node = match e.node {
        Expr::Var(n) => {
            if is_data_con(&n.node) {
                Pat::Con(n, ConPatDetails::Prefix(vec![], vec![]))
            } else {
                Pat::Var(n)
            }
        }
        Expr::UnboundVar(n) if n.occ == "_" => Pat::Wild,
        Expr::Par(inner) => Pat::Par(bx(expr_to_pat(*inner, nplusk)?)),
        Expr::PAs(n, inner) => Pat::As(n, bx(expr_to_pat(*inner, nplusk)?)),
        Expr::PLazy(inner) => Pat::Lazy(bx(expr_to_pat(*inner, nplusk)?)),
        Expr::PBang(inner) => Pat::Bang(bx(expr_to_pat(*inner, nplusk)?)),
        Expr::PView(f, p) => Pat::View(f, bx(expr_to_pat(*p, nplusk)?)),
        Expr::POr(ps) => {
            let mut v = Vec::new();
            for p in ps {
                v.push(expr_to_pat(p, nplusk)?);
            }
            Pat::Or(v)
        }
        Expr::Lit(l) => Pat::Lit(l),
        Expr::OverLit(l) => Pat::NPat(Located::new(span, l), false),
        Expr::NegApp(inner) => match inner.node {
            Expr::OverLit(l) => Pat::NPat(Located::new(inner.span, l), true),
            other => {
                let inner = Located::new(inner.span, other);
                let msg = format!("Parse error in pattern: -{}", crate::pretty::ppr::show_expr(&inner));
                return Err(ParseError { span, msg, code: 7626 });
            }
        },
        Expr::ExplicitTuple(args, boxity) => {
            let mut ps = Vec::new();
            for a in args {
                match a.node {
                    TupArg::Present(x) => ps.push(expr_to_pat(x, nplusk)?),
                    TupArg::Missing => return pat_err(span, "Tuple section in pattern context"),
                }
            }
            Pat::Tuple(ps, boxity)
        }
        Expr::ExplicitSum(alt, arity, inner) => Pat::Sum(bx(expr_to_pat(*inner, nplusk)?), alt, arity),
        Expr::ExplicitList(es) => {
            let mut ps = Vec::new();
            for x in es {
                ps.push(expr_to_pat(x, nplusk)?);
            }
            Pat::List(ps)
        }
        Expr::RecordCon(con, fields) => {
            let mut fs = Vec::new();
            for f in fields.fields {
                let fspan = f.span;
                // A punned field's right-hand side is GHC's placeholder
                // variable "pun-right-hand-side", which converts too.
                let rhs = expr_to_pat(f.node.rhs, nplusk)?;
                fs.push(Located::new(fspan, RecField { lhs: f.node.lhs, rhs, pun: f.node.pun }));
            }
            Pat::Con(con, ConPatDetails::Rec(RecFields { fields: fs, dotdot: fields.dotdot }))
        }
        Expr::OpApp(l, op, r) => {
            let opn = match op.node {
                Expr::Var(n) => n,
                other => return not_pat(&Located::new(span, Expr::OpApp(l, bx(Located::new(op.span, other)), r))),
            };
            // n+k patterns
            if nplusk && opn.node.occ == "+" && opn.node.qual.is_none() {
                if let (Expr::Var(n), Expr::OverLit(lit)) = (&l.node, &r.node) {
                    if matches!(lit.val, OverLitVal::Integral(_)) && !is_data_con(&n.node) {
                        return Ok(Located::new(span, Pat::NPlusK(n.clone(), Located::new(r.span, lit.clone()))));
                    }
                }
            }
            if is_data_con(&opn.node) {
                let lp = expr_to_pat(*l, nplusk)?;
                let rp = expr_to_pat(*r, nplusk)?;
                Pat::Con(opn, ConPatDetails::Infix(bx(lp), bx(rp)))
            } else {
                // GHC prints the operator of a pattern builder by name
                let msg = format!(
                    "Parse error in pattern: {} {} {}",
                    crate::pretty::ppr::show_expr(&l),
                    crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(&opn.node)),
                    crate::pretty::ppr::show_expr(&r)
                );
                return Err(ParseError { span, msg, code: 7626 });
            }
        }
        Expr::ExprWithTySig(inner, sig) => {
            let p = expr_to_pat(*inner, nplusk)?;
            // The signature of a pattern is the type as written.
            let ty = match sig.node.bndrs {
                None => sig.node.body,
                Some(bndrs) => Located::new(sig.span, Type::ForAll(bx(ForAllTelescope::Invis(bndrs)), bx(sig.node.body))),
            };
            Pat::Sig(bx(p), ty)
        }
        Expr::UntypedSplice(s) => Pat::Splice(s),
        Expr::EmbTy(t) => Pat::EmbTy(t),
        Expr::PTypeAbs(t) => Pat::Invis(t),
        other => return not_pat(&Located::new(span, other)),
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
        Expr::Do(_, stmts, _) => Cmd::Do(Located::new(stmts.span, cmd_stmts(stmts.node)?)),
        _ => return pat_err(span, "parse error in command"),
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
            _ => return pat_err(sspan, "parse error in command"),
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
