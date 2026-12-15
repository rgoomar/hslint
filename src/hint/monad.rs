//! `Hint.Monad`: redundant `return`, `do` and `void`, and the `_`
//! versions of monadic functions.

use super::{rspan, Ctx};
use crate::ast::*;
use crate::config::{Note, Severity};
use crate::freevars::{all_vars_stmts, pvars, vars};
use crate::hs::*;
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::ppr::{ppr_stmt, show, show_expr};
use crate::span::{Span, NO_SPAN};

const BAD_FUNCS: [&str; 9] = ["mapM", "foldM", "forM", "replicateM", "sequence", "zipWithM", "traverse", "for", "sequenceA"];
const UNIT_FUNCS: [&str; 3] = ["when", "unless", "void"];

/// A way to rebuild an expression around a sub-expression (borrowed, zero cloning during descent).
#[derive(Clone, Copy)]
enum Frame<'a> {
    /// `nlHsPar`: brackets with no location
    NoLocPar,
    /// `\x -> L l (HsApp x y)`
    AppFun(Span, &'a LExpr),
    /// `\x -> L l (OpApp x op y)`
    OpLeft(Span, &'a LExpr, &'a LExpr),
    /// `\y -> L l (OpApp x op y)`
    OpRight(Span, &'a LExpr, &'a LExpr),
}

/// Frames are outermost first (stack), so rewrap iterates in reverse (innermost first).
fn rewrap(frames: &[Frame<'_>], x: LExpr) -> LExpr {
    let mut cur = x;
    for f in frames.iter().rev() {
        cur = match f {
            Frame::NoLocPar => add_paren(cur),
            Frame::AppFun(l, y) => Located::new(*l, Expr::App(bx(cur), bx((*y).clone()))),
            Frame::OpLeft(l, op, y) => Located::new(*l, Expr::OpApp(bx(cur), bx((*op).clone()), bx((*y).clone()))),
            Frame::OpRight(l, x, op) => Located::new(*l, Expr::OpApp(bx((*x).clone()), bx((*op).clone()), bx(cur))),
        };
    }
    cur
}

fn warn(ctx: &Ctx, hint: &str, from: &LExpr, to: &LExpr, rs: Vec<Refactoring>) -> Option<Idea> {
    if !ctx.wanted(Severity::Warning, hint) {
        return None;
    }
    Some(ctx.raw_idea(Severity::Warning, hint, from.span, show_expr(from), Some(show_expr(to)), vec![], rs))
}

/// `modifyAppHead`: the head of an application, through brackets and `$`.
fn modify_app_head(x: &LExpr, f: &dyn Fn(&LName) -> LName) -> (LExpr, Option<LName>) {
    match &x.node {
        Expr::Par(y) => {
            let (r, a) = modify_app_head(y, f);
            (Located::new(x.span, Expr::Par(bx(r))), a)
        }
        Expr::App(a, b) => {
            let (r, n) = modify_app_head(a, f);
            (Located::new(x.span, Expr::App(bx(r), b.clone())), n)
        }
        Expr::OpApp(a, op, b) if is_dol(op) => {
            let (r, n) = modify_app_head(a, f);
            (Located::new(x.span, Expr::OpApp(bx(r), op.clone(), b.clone())), n)
        }
        Expr::Var(n) => (Located::new(x.span, Expr::Var(f(n))), Some(n.clone())),
        _ => (x.clone(), None),
    }
}

fn app_head(x: &LExpr) -> Option<&LName> {
    match &x.node {
        Expr::Par(y) => app_head(y),
        Expr::App(a, _) => app_head(a),
        Expr::OpApp(a, op, _) if is_dol(op) => app_head(a),
        Expr::Var(n) => Some(n),
        _ => None,
    }
}

/// `returnsUnit`
fn returns_unit(x: &LExpr) -> bool {
    match app_head(x) {
        Some(n) => {
            let s = n.node.occ.as_str();
            BAD_FUNCS.iter().any(|b| s.strip_suffix('_') == Some(b)) || UNIT_FUNCS.contains(&s)
        }
        None => false,
    }
}

#[inline]
fn ret_name(x: &LExpr) -> Option<String> {
    if let Expr::Var(n) = &x.node {
        let occ = n.node.occ.as_str();
        if occ == "return" || occ == "pure" {
            return Some(match &n.node.qual {
                None => occ.to_string(),
                Some(q) => format!("{}.{}", q, occ),
            });
        }
    }
    None
}

/// `fromRet` without cloning `x` or `y` or running the pretty-printer.
#[inline]
fn from_ret(e: &LExpr) -> Option<(String, &LExpr)> {
    let mut cur = e;
    loop {
        match &cur.node {
            Expr::Par(x) => cur = x,
            Expr::OpApp(x, op, z) if matches!(&op.node, Expr::Var(n) if n.node.occ == "$") => {
                return ret_name(x).map(|r| (r, &**z));
            }
            Expr::App(x, y) => {
                return ret_name(x).map(|r| (r, &**y));
            }
            _ => return None,
        }
    }
}

/// Fast check without allocating a `String` for `monad_let`'s candidate scan.
#[inline]
fn is_from_ret(e: &LExpr) -> bool {
    let mut cur = e;
    loop {
        match &cur.node {
            Expr::Par(x) => cur = x,
            Expr::OpApp(x, op, _) if matches!(&op.node, Expr::Var(n) if n.node.occ == "$") => return is_return(x),
            Expr::App(x, _) => return is_return(x),
            _ => return false,
        }
    }
}

/// `fromApplies`
fn from_applies(e: &LExpr) -> (Vec<&LExpr>, &LExpr) {
    match &e.node {
        Expr::App(f, x) => {
            let (mut fs, r) = from_applies(from_paren(x));
            fs.insert(0, f);
            (fs, r)
        }
        Expr::OpApp(f, op, x) if is_dol(op) => {
            let (mut fs, r) = from_applies(x);
            fs.insert(0, f);
            (fs, r)
        }
        _ => (vec![], e),
    }
}

/// `replaceBranches`: the branches of an `if` or `case`.
fn branches(e: &LExpr) -> Vec<&LExpr> {
    match &e.node {
        Expr::If(_, b, c) => vec![b, c],
        Expr::Case(_, mg) if mg.origin == Origin::FromSource => {
            let mut out = Vec::new();
            for m in &mg.alts.node {
                for g in &m.node.grhss.grhss {
                    out.push(&g.node.body);
                }
            }
            out
        }
        _ => vec![],
    }
}

/// `monadNoResult`
fn monad_no_result<'a>(ctx: &Ctx, inside: &str, frames: &mut Vec<Frame<'a>>, x: &'a LExpr, out: &mut Vec<Idea>) {
    match &x.node {
        Expr::Par(y) => {
            frames.push(Frame::NoLocPar);
            monad_no_result(ctx, inside, frames, y, out);
            frames.pop();
            return;
        }
        Expr::App(f, y) => {
            frames.push(Frame::AppFun(x.span, y));
            monad_no_result(ctx, inside, frames, f, out);
            frames.pop();
            return;
        }
        Expr::OpApp(a, tag, b) => {
            if let Expr::Var(op) = &tag.node {
                if is_dol(tag) {
                    frames.push(Frame::OpLeft(x.span, tag, b));
                    monad_no_result(ctx, inside, frames, a, out);
                    frames.pop();
                    return;
                }
                if op.node.occ == ">>=" {
                    frames.push(Frame::OpRight(x.span, a, tag));
                    monad_no_result(ctx, inside, frames, b, out);
                    frames.pop();
                    return;
                }
            }
        }
        _ => {}
    }
    if let Some(x2) = BAD_FUNCS.iter().find(|b| is_tag(b, x)) {
        let x3 = format!("{}_", x2);
        if inside != x3 {
            let hint = format!("Use {}", x3);
            if ctx.wanted(Severity::Warning, &hint) {
                let from = rewrap(frames, x.clone());
                let to = rewrap(frames, str_to_var(&x3));
                let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(x.span), subts: vec![], orig: x3 };
                out.extend(warn(ctx, &hint, &from, &to, vec![r]));
            }
        }
        return;
    }
    let bs = branches(x);
    if bs.is_empty() {
        return;
    }
    let mut sub_frames = Vec::new();
    for b in bs {
        let mut sub = Vec::new();
        monad_no_result(ctx, inside, &mut sub_frames, b, &mut sub);
        for mut i in sub {
            let mut notes = vec![Note::Note("May require adding void to other branches".to_string())];
            notes.extend(i.notes.drain(..));
            let mut uniq: Vec<Note> = Vec::new();
            for n in notes {
                if !uniq.contains(&n) {
                    uniq.push(n);
                }
            }
            uniq.sort();
            i.notes = uniq;
            out.push(i);
        }
    }
}

fn body_stmt(e: LExpr) -> LStmt {
    noloc(Stmt::Body(e))
}

fn do_expr(span: Span, flavour: &DoFlavour, stmts: Vec<LStmt>) -> LExpr {
    Located::new(span, Expr::Do(flavour.clone(), noloc(stmts), ListAnn::default()))
}

/// `monadStep`
fn monad_step(ctx: &Ctx, wrap: &dyn Fn(Vec<LStmt>) -> LExpr, o: &[LStmt], out: &mut Vec<Idea>) {
    // do return x; $2  ==>  do $2
    if o.len() >= 2 {
        if let Stmt::Body(e) = &o[0].node {
            if let Some((ret, _)) = from_ret(e) {
                let r = Refactoring::Delete { rtype: RType::Stmt, pos: rspan(o[0].span) };
                out.push(ctx.raw_idea(Severity::Warning, &format!("Redundant {}", ret), o[0].span, show(&ppr_stmt(&o[0])), Some(String::new()), vec![], vec![r]));
                return;
            }
        }
    }
    // do a <- $1; return a  ==>  do $1
    if o.len() == 2 {
        if let (Stmt::Bind(p, x), Stmt::Body(e)) = (&o[0].node, &o[1].node) {
            if let Pat::Var(pn) = &p.node {
                if let Some((ret, v)) = from_ret(e) {
                    if let Expr::Var(vn) = &v.node {
                        if pn.node.occ == vn.node.occ {
                            let from = wrap(o.to_vec());
                            let to = wrap(vec![body_stmt(x.clone())]);
                            let rs = vec![
                                Refactoring::Replace { rtype: RType::Stmt, pos: rspan(o[0].span), subts: vec![("x".into(), rspan(x.span))], orig: "x".into() },
                                Refactoring::Delete { rtype: RType::Stmt, pos: rspan(o[1].span) },
                            ];
                            out.extend(warn(ctx, &format!("Redundant {}", ret), &from, &to, rs));
                            return;
                        }
                    }
                }
            }
        }
    }
    // do x <- $1; x; $2  ==>  do join $1; $2
    if o.len() >= 2 {
        if let (Stmt::Bind(p, x), Stmt::Body(e)) = (&o[0].node, &o[1].node) {
            if let (Some(pv), Some(v)) = (view_pvar(p), view_var(e)) {
                if pv == v && !all_vars_stmts(&o[2..]).free.contains(v) {
                    let a = app(str_to_var("join"), x.clone());
                    let mut stmts = vec![body_stmt(rebracket1(a))];
                    stmts.extend(o[2..].iter().cloned());
                    let rs = vec![
                        Refactoring::Replace { rtype: RType::Stmt, pos: rspan(o[0].span), subts: vec![("x".into(), rspan(x.span))], orig: "join x".into() },
                        Refactoring::Delete { rtype: RType::Stmt, pos: rspan(o[1].span) },
                    ];
                    out.extend(warn(ctx, "Use join", &wrap(o.to_vec()), &wrap(stmts), rs));
                    return;
                }
            }
        }
    }
    // do _ <- <return ()>; $1  ==>  do <return ()>; $1
    if let Some(first) = o.first() {
        if let Stmt::Bind(p, x) = &first.node {
            if matches!(p.node, Pat::Wild) && returns_unit(x) {
                let body = Located::new(first.span, Stmt::Body(x.clone()));
                let r = Refactoring::Replace { rtype: RType::Stmt, pos: rspan(first.span), subts: vec![("x".into(), rspan(x.span))], orig: "x".into() };
                let i = ctx.raw_idea(Severity::Warning, "Redundant variable capture", first.span, show(&ppr_stmt(first)), Some(show(&ppr_stmt(&body))), vec![], vec![r]);
                out.push(i);
                return;
            }
        }
    }
    // do <return ()>; return ()
    if o.len() == 2 {
        if let (Stmt::Body(x), Stmt::Body(e)) = (&o[0].node, &o[1].node) {
            if let Some((ret, v)) = from_ret(e) {
                if let Expr::Var(u) = &v.node {
                    if returns_unit(x) && u.node.occ == "()" {
                        let r = Refactoring::Delete { rtype: RType::Stmt, pos: rspan(o[1].span) };
                        out.extend(warn(ctx, &format!("Redundant {}", ret), &wrap(o.to_vec()), &wrap(o[..1].to_vec()), vec![r]));
                        return;
                    }
                }
            }
        }
    }
    // do x <- $1; return $ f $ g x  ==>  f . g <$> x
    if o.len() == 2 {
        if let (Stmt::Bind(p, x), Stmt::Body(e)) = (&o[0].node, &o[1].node) {
            if let Some(u) = view_pvar(p) {
                let (apps_, last) = from_applies(e);
                if apps_.len() >= 2 {
                    let ret = apps_[0];
                    let f = apps_[1];
                    let fs = &apps_[2..];
                    let not_dol = !matches!(&x.node, Expr::OpApp(_, op, _) if is_dol(op));
                    let is_simple = |e: &LExpr| is_atom(x) && from_apps(e).into_iter().all(is_atom);
                    let mut ffs: Vec<&LExpr> = vec![f];
                    ffs.extend(fs.iter().copied());
                    if let Some(v) = view_var(last) {
                        if is_return(ret)
                            && not_dol
                            && u == v
                            && fs.len() < 3
                            && ffs.iter().all(|e| is_simple(e))
                            && !ffs.iter().any(|e| vars(e).contains(v))
                        {
                            let mut acc = f.clone();
                            for e in fs {
                                acc = op_app(acc, str_to_var("."), (*e).clone());
                            }
                            let body = op_app(acc, str_to_var("<$>"), x.clone());
                            let vs: Vec<String> = (0..).map(|i| format!("f{}", i)).take(ffs.len()).collect();
                            let mut subts = vec![("x".to_string(), rspan(x.span))];
                            subts.extend(vs.iter().cloned().zip(ffs.iter().map(|e| rspan(e.span))));
                            let tpl = format!("{} <$> x", vs[..fs.len() + 1].join(" . "));
                            let rs = vec![
                                Refactoring::Replace { rtype: RType::Stmt, pos: rspan(o[0].span), subts, orig: tpl },
                                Refactoring::Delete { rtype: RType::Stmt, pos: rspan(o[1].span) },
                            ];
                            out.extend(warn(ctx, "Use <$>", &wrap(o.to_vec()), &wrap(vec![body_stmt(body)]), rs));
                        }
                    }
                }
            }
        }
    }
}

/// `monadLet`
fn monad_let(ctx: &Ctx, xs: &[LStmt], out: &mut Vec<Idea>) {
    let has_candidate = xs.iter().any(|x| match &x.node {
        Stmt::Bind(v, e) => view_pvar(v).is_some() && is_from_ret(e),
        _ => false,
    });
    if !has_candidate || !ctx.wanted(Severity::Suggestion, "Use let") {
        return;
    }
    let mut vs: Vec<String> = Vec::new();
    for x in xs {
        if let Stmt::Bind(p, _) = &x.node {
            let mut b: Vec<String> = pvars(p).into_iter().collect();
            b.sort();
            vs.extend(b);
        }
    }
    let mut counts: rustc_hash::FxHashMap<&str, usize> = rustc_hash::FxHashMap::default();
    for v in &vs {
        *counts.entry(v.as_str()).or_default() += 1;
    }
    let template = |lhs: &str, rhs: LExpr| -> LStmt {
        let name = noloc(RdrName::var(lhs));
        let m = Match {
            ctxt: MatchContext::FunRhs { fun: name.clone(), infix: false, strict: false },
            pats: noloc(vec![]),
            grhss: GRHSs { grhss: vec![noloc(GRHS { guards: vec![], body: rhs })], binds: LocalBinds::Empty, ann: ListAnn::default() },
        };
        let fb = noloc(Bind::Fun { id: name, matches: MatchGroup { origin: Origin::Generated, alts: noloc(vec![noloc(m)]), ann: ListAnn::default() } });
        noloc(Stmt::Let(LocalBinds::Val(noloc(()), vec![fb], vec![])))
    };
    for x in xs {
        if let Stmt::Bind(v, e) = &x.node {
            if let Some(p) = view_pvar(v) {
                if let Some((_, y)) = from_ret(e) {
                    // `p notElem delete p vs`: p is bound at most once
                    if !vars(y).contains(p) && counts.get(p).copied().unwrap_or(0) < 2 {
                        let to = template(p, y.clone());
                        let r = Refactoring::Replace {
                            rtype: RType::Stmt,
                            pos: rspan(x.span),
                            subts: vec![("lhs".into(), rspan(v.span)), ("rhs".into(), rspan(y.span))],
                            orig: show(&ppr_stmt(&template("lhs", str_to_var("rhs")))),
                        };
                        out.push(ctx.raw_idea(Severity::Suggestion, "Use let", x.span, show(&ppr_stmt(x)), Some(show(&ppr_stmt(&to))), vec![], vec![r]));
                    }
                }
            }
        }
    }
}

fn do_as_brackets(parent: Option<(usize, &LExpr)>, y: &LExpr) -> bool {
    match parent {
        Some((2, p)) if matches!(&p.node, Expr::OpApp(_, op, _) if is_dol(op)) => false,
        Some((i, o)) => need_bracket(i, o, y),
        None => false,
    }
}

fn do_as_avoiding_indentation(parent_do: Option<&LExpr>, x: &LExpr) -> bool {
    if let (Some(Located { node: Expr::Do(_, a, _), .. }), Expr::Do(_, b, _)) = (parent_do, &x.node) {
        if a.span.is_real() && b.span.is_real() {
            return a.span.sc == b.span.sc;
        }
    }
    false
}

/// `monadExp`
pub(super) fn monad_exp(ctx: &Ctx, decl: &str, parent_do: Option<&LExpr>, parent: Option<(usize, &LExpr)>, x: &LExpr, out: &mut Vec<Idea>) {
    let f = |e: &LExpr, out: &mut Vec<Idea>| {
        let mut frames = Vec::new();
        monad_no_result(ctx, decl, &mut frames, e, out);
    };
    if let Some((op, x1, x2)) = view_app2(x) {
        if is_tag(">>", op) {
            return f(x1, out);
        }
        if is_tag(">>=", op) && view_lam_const1(x2).is_some() {
            return f(x1, out);
        }
    }
    match &x.node {
        Expr::App(op, y) if is_tag("void", op) => {
            let frames = vec![FrameArg::App(x.span, op)];
            return seen_void_arg(ctx, &frames, y, out);
        }
        Expr::OpApp(op, dol, y) if is_tag("void", op) && is_dol(dol) => {
            let frames = vec![FrameArg::OpArg(x.span, op, dol)];
            return seen_void_arg(ctx, &frames, y, out);
        }
        Expr::Do(flavour, stmts, _) if stmts.node.len() == 1 && matches!(stmts.node[0].node, Stmt::Body(_)) => {
            let Stmt::Body(y) = &stmts.node[0].node else { unreachable!() };
            let kw = if matches!(flavour, DoFlavour::MDoExpr(_)) { "mdo" } else { "do" };
            if ctx.wanted(Severity::Ignore, &format!("Redundant {}", kw)) && !do_as_brackets(parent, y) && !do_as_avoiding_indentation(parent_do, x) {
                let sp = if x.span.is_real() {
                    let mut s = x.span;
                    s.el = s.sl;
                    s.ec = s.sc + kw.len() as u32;
                    s
                } else {
                    NO_SPAN
                };
                let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(x.span), subts: vec![("y".into(), rspan(y.span))], orig: "y".into() };
                out.push(ctx.raw_idea(Severity::Ignore, &format!("Redundant {}", kw), sp, kw.to_string(), Some(String::new()), vec![], vec![r]));
            }
        }
        Expr::Do(flavour @ DoFlavour::DoExpr(_), stmts, _) => {
            let xs = &stmts.node;
            let span = x.span;
            for k in 0..xs.len() {
                let prefix: &[LStmt] = &xs[..k];
                let wrap = |rest: Vec<LStmt>| {
                    let mut all = prefix.to_vec();
                    all.extend(rest);
                    do_expr(span, flavour, all)
                };
                monad_step(ctx, &wrap, &xs[k..], out);
            }
            monad_let(ctx, xs, out);
            if !xs.is_empty() {
                for s in &xs[..xs.len() - 1] {
                    if let Stmt::Body(e) = &s.node {
                        f(e, out);
                    }
                }
                for s in &xs[..xs.len() - 1] {
                    if let Stmt::Bind(p, e) = &s.node {
                        if matches!(p.node, Pat::Wild) {
                            f(e, out);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

/// Frames for `seenVoid`, which rebuild around the argument of `void`.
#[derive(Clone, Copy)]
enum FrameArg<'a> {
    App(Span, &'a LExpr),
    OpArg(Span, &'a LExpr, &'a LExpr),
    Par(Span),
}

fn rewrap_arg(frames: &[FrameArg<'_>], x: LExpr) -> LExpr {
    let mut cur = x;
    for f in frames.iter().rev() {
        cur = match f {
            FrameArg::App(l, op) => Located::new(*l, Expr::App(bx((*op).clone()), bx(cur))),
            FrameArg::OpArg(l, op, dol) => Located::new(*l, Expr::OpApp(bx((*op).clone()), bx((*dol).clone()), bx(cur))),
            FrameArg::Par(l) => Located::new(*l, Expr::Par(bx(cur))),
        };
    }
    cur
}

fn seen_void_arg<'a>(ctx: &Ctx, frames: &[FrameArg<'a>], x: &'a LExpr, out: &mut Vec<Idea>) {
    if let Expr::Par(y) = &x.node {
        let mut fr: Vec<FrameArg<'a>> = frames.to_vec();
        fr.push(FrameArg::Par(x.span));
        return seen_void_arg(ctx, &fr, y, out);
    }
    let ru = returns_unit(x);
    let bad = app_head(x).is_some_and(|n| BAD_FUNCS.contains(&n.node.occ.as_str()));
    if !ru && !bad {
        return;
    }
    let wx = rewrap_arg(frames, x.clone());
    if ru {
        let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(wx.span), subts: vec![("a".into(), rspan(x.span))], orig: "a".into() };
        out.extend(warn(ctx, "Redundant void", &wx, x, vec![r]));
    }
    if bad {
        let rename = |n: &LName| -> LName {
            if BAD_FUNCS.contains(&n.node.occ.as_str()) {
                Located::new(n.span, RdrName::var(&format!("{}_", n.node.occ)))
            } else {
                n.clone()
            }
        };
        let (x2, fun) = modify_app_head(x, &rename);
        if let Some(fun) = fun {
            let fun_ = format!("{}_", fun.node.occ);
            let rs = vec![
                Refactoring::Replace { rtype: RType::Expr, pos: rspan(wx.span), subts: vec![("a".into(), rspan(x.span))], orig: "a".into() },
                Refactoring::Replace { rtype: RType::Expr, pos: rspan(fun.span), subts: vec![], orig: fun_.clone() },
            ];
            out.extend(warn(ctx, &format!("Use {}", fun_), &wx, &x2, rs));
        }
    }
}

pub fn monad_hint(ctx: &Ctx, d: &LDecl) -> Vec<Idea> {
    let mut out = Vec::new();
    let decl = decl_name(d).unwrap_or_default();
    fn go<'a>(ctx: &Ctx, decl: &str, parent_do: Option<&'a LExpr>, parent: Option<(usize, &'a LExpr)>, x: &'a LExpr, out: &mut Vec<Idea>) {
        monad_exp(ctx, decl, parent_do, parent, x, out);
        let pd = if matches!(x.node, Expr::Do(..)) { Some(x) } else { parent_do };
        let mut i = 0;
        for_each_expr_child(x, |c| {
            go(ctx, decl, pd, Some((i, x)), c, out);
            i += 1;
        });
    }
    for_each_decl_expr(d, |e| {
        go(ctx, &decl, None, None, e, &mut out);
    });
    out
}
