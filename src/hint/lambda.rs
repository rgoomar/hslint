//! `Hint.Lambda`: eta reduction, redundant and avoidable lambdas, sections.

use super::{rspan, want, Ctx};
use crate::ast::*;
use crate::config::{Note, Severity};
use crate::freevars::{all_vars_mg, expr_has_free_var, pvars_list, vars};
use crate::hs::*;
use crate::idea::{Idea, RSpan, RType, Refactoring};
use crate::pretty::ppr::{is_sym_rdr, ppr_bind, show, show_expr};
use crate::span::Span;
use crate::visit::{walk_bind, walk_expr, MutVisitor, Visitor};

/// `substVars`: a, b, ..., z, a0, b0, ... (zero setup allocation)
pub fn subst_vars() -> impl Iterator<Item = String> {
    (0u64..).map(|k| {
        let ch = (b'a' + (k % 26) as u8) as char;
        if k < 26 {
            let mut s = String::with_capacity(1);
            s.push(ch);
            s
        } else {
            format!("{}{}", ch, k / 26 - 1)
        }
    })
}

fn show_bind(b: &Bind) -> String {
    show(&ppr_bind(b))
}

fn has_quasi_quote(e: &LExpr) -> bool {
    universe_expr(e).into_iter().any(is_quasi_quote_expr)
}

/// Does a pattern contain an expression (a view pattern)?
fn pats_have_exprs(ps: &[LPat]) -> bool {
    struct V(bool);
    impl<'a> Visitor<'a> for V {
        fn visit_expr(&mut self, _: &'a LExpr) {
            self.0 = true;
        }
    }
    let mut v = V(false);
    for p in ps {
        v.visit_pat(p);
    }
    v.0
}

/// `etaReduce` by reference: returns `(remaining_pats_len, remaining_body, changed_dol_root)`.
/// Only clones when reduction actually happened!
fn eta_reduce_ref<'a>(mut ps: &'a [LPat], mut body: &'a LExpr) -> (usize, &'a LExpr) {
    loop {
        if let Some((last, init)) = ps.split_last() {
            if let Some(p) = view_pvar(last) {
                match &body.node {
                    Expr::App(x, y) if view_var(y) == Some(p) && !expr_has_free_var(x, p) && !has_quasi_quote(x) => {
                        ps = init;
                        body = x;
                        continue;
                    }
                    Expr::OpApp(x, op, y) if is_dol(op) && view_var(y) == Some(p) && !expr_has_free_var(x, p) && !has_quasi_quote(x) => {
                        ps = init;
                        body = x;
                        continue;
                    }
                    _ => {}
                }
            }
        }
        return (ps.len(), body);
    }
}

/// Convert `OpApp(x, $, y)` at the root (if any) to `App(x, y)` just as the
/// original `eta_reduce` did when reducing through `$`.
fn normalize_dol_root(body: &LExpr) -> LExpr {
    if let Expr::OpApp(x, op, y) = &body.node {
        if is_dol(op) {
            return Located::new(body.span, Expr::App(x.clone(), y.clone()));
        }
    }
    body.clone()
}

/// `mkOrigPats`
fn mk_orig_pats(fun_name: Option<&str>, pats: &[LPat]) -> (Vec<LPat>, Vec<String>) {
    let mut used = rustc_hash::FxHashSet::default();
    let mut flags = Vec::new();
    for p in pats {
        let ps = universe_pat(p);
        if ps.iter().any(|x| matches!(x.node, Pat::Wild)) {
            for x in ps {
                if let Pat::Var(n) = &x.node {
                    used.insert(n.node.occ.to_string());
                }
            }
            flags.push(true);
        } else {
            flags.push(false);
        }
    }
    let vs: Vec<String> = subst_vars().filter(|s| !used.contains(s) && Some(s.as_str()) != fun_name).take(pats.len()).collect();
    let out = pats
        .iter()
        .zip(flags.iter())
        .zip(vs.iter())
        .map(|((p, wild), v)| if *wild { p.clone() } else { Located::new(p.span, Pat::Var(noloc(RdrName::var(v)))) })
        .collect();
    (out, vs)
}

/// `fromLambda`: squash lambdas, replacing shadowed variables with `_`.
fn from_lambda(e: &LExpr) -> (Vec<LPat>, LExpr) {
    if let Some((ps1, body)) = simple_lambda(e) {
        let (ps2, x) = from_lambda(from_paren(body));
        let bad = pvars_list(&ps2);
        struct W<'b>(&'b crate::freevars::VarSet);
        impl<'b> MutVisitor for W<'b> {
            fn visit_pat(&mut self, p: &mut LPat) {
                crate::visit::walk_pat_mut(self, p);
                if let Pat::Var(n) = &p.node {
                    if self.0.contains(n.node.occ.as_str()) {
                        p.node = Pat::Wild;
                    }
                }
            }
        }
        let mut out: Vec<LPat> = ps1.clone();
        for p in out.iter_mut() {
            W(&bad).visit_pat(p);
        }
        out.extend(ps2);
        return (out, x);
    }
    (vec![], e.clone())
}

fn var_body() -> LExpr {
    str_to_var("body")
}

/// The binding with a single match of the given patterns and body.
fn reform(orig: &Bind, ctxt: &MatchContext, ps: Vec<LPat>, b: LExpr) -> Bind {
    match orig {
        Bind::Fun { id, .. } => {
            let m = Match {
                ctxt: ctxt.clone(),
                pats: noloc(ps),
                grhss: GRHSs { grhss: vec![noloc(GRHS { guards: vec![], body: b })], binds: LocalBinds::Empty, ann: ListAnn::default() },
            };
            Bind::Fun { id: id.clone(), matches: MatchGroup { origin: Origin::Generated, alts: noloc(vec![noloc(m)]), ann: ListAnn::default() } }
        }
        _ => orig.clone(),
    }
}

/// `lambdaBind`
fn lambda_bind(ctx: &Ctx, b: &Bind, span: Span, rtype: RType, out: &mut Vec<Idea>) {
    let Bind::Fun { id, matches } = b else { return };
    if matches.alts.node.len() != 1 {
        return;
    }
    let m = &matches.alts.node[0].node;
    let MatchContext::FunRhs { infix: false, .. } = &m.ctxt else { return };
    if m.grhss.grhss.len() != 1 || !m.grhss.grhss[0].node.guards.is_empty() {
        return;
    }
    let pats = &m.pats.node;
    let orig_body = &m.grhss.grhss[0].node.body;
    let fun_name = id.node.occ.as_str();
    let mk_subts_and_tpl = |new_pats: &[LPat], new_body: &LExpr| -> (Vec<(String, RSpan)>, String) {
        let (orig_pats, vs) = mk_orig_pats(Some(fun_name), new_pats);
        let mut sub = vec![("body".to_string(), rspan(new_body.span))];
        sub.extend(vs.iter().zip(new_pats.iter()).map(|(v, p)| (v.clone(), rspan(p.span))));
        let tpl = show_bind(&reform(b, &m.ctxt, orig_pats, var_body()));
        (sub, tpl)
    };
    if matches!(m.grhss.binds, LocalBinds::Empty) && is_lambda(from_paren(orig_body)) && !pats_have_exprs(pats) {
        if !ctx.want(want::REDUNDANT_LAMBDA) {
            return;
        }
        let (new_pats, new_body) = from_lambda(&lambda(pats.clone(), orig_body.clone()));
        let (sub, tpl) = mk_subts_and_tpl(&new_pats, &new_body);
        let gen_ = |ps: Vec<LPat>| {
            let (p2, b2) = from_lambda(&lambda(ps, orig_body.clone()));
            reform(b, &m.ctxt, p2, b2)
        };
        let refacts = if matches!(new_body.node, Expr::Case(..)) { vec![] } else { vec![Refactoring::Replace { rtype, pos: rspan(span), subts: sub, orig: tpl }] };
        out.push(ctx.raw_idea(Severity::Warning, "Redundant lambda", span, show_bind(b), Some(show_bind(&gen_(pats.clone()))), vec![], refacts));
        return;
    }
    if !ctx.want(want::ETA_REDUCE) {
        return;
    }
    let (new_len, new_body_ref) = eta_reduce_ref(pats, orig_body);
    if new_len < pats.len() {
        let dropped = pvars_list(&pats[new_len..]);
        // `varss bind`: the free variables of the local bindings
        let used = crate::freevars::all_vars_local_binds(&m.grhss.binds).free;
        if !dropped.iter().any(|v| used.contains(v)) {
            let new_pats = pats[..new_len].to_vec();
            let new_body = normalize_dol_root(new_body_ref);
            let (sub, tpl) = mk_subts_and_tpl(&new_pats, &new_body);
            let rspan_ = span_of_reform(id.span, orig_body.span);
            let from = show_bind(&reform(b, &m.ctxt, pats.clone(), orig_body.clone()));
            let to = show_bind(&reform(b, &m.ctxt, new_pats, new_body));
            let r = Refactoring::Replace { rtype, pos: rspan(rspan_), subts: sub, orig: tpl };
            out.push(ctx.raw_idea(Severity::Warning, "Eta reduce", rspan_, from, Some(to), vec![], vec![r]));
        }
    }
}

fn span_of_reform(a: Span, b: Span) -> Span {
    a.combine(b)
}

/// Zero-allocation version of `universe_parent_bi`.
fn visit_universe_parent_bi<'a>(d: &'a LDecl, mut f: impl FnMut(Option<&'a LExpr>, &'a LExpr)) {
    fn go<'a>(p: &'a LExpr, f: &mut impl FnMut(Option<&'a LExpr>, &'a LExpr)) {
        for_each_expr_child(p, |c| {
            f(Some(p), c);
            go(c, f);
        });
    }
    for_each_decl_expr(d, |e| {
        f(None, e);
        go(e, &mut f);
    });
}

/// Zero-allocation version of `decl_binds`.
fn for_each_decl_bind<'a>(d: &'a LDecl, mut f: impl FnMut(&'a LBind)) {
    struct C<F>(F);
    impl<'a, F: FnMut(&'a LBind)> Visitor<'a> for C<F> {
        fn visit_bind(&mut self, b: &'a LBind) {
            (self.0)(b);
            walk_bind(self, b)
        }
    }
    let mut c = C(&mut f);
    crate::visit::walk_decl(&mut c, d);
}

/// `universeParentBi decl :: [(Maybe LHsExpr, LHsExpr)]`
pub fn universe_parent_bi(d: &LDecl) -> Vec<(Option<&LExpr>, &LExpr)> {
    let mut out = Vec::new();
    visit_universe_parent_bi(d, |p, e| out.push((p, e)));
    out
}

type Refact = Box<dyn Fn(RSpan) -> Vec<Refactoring>>;

fn replace_tpl(subts: Vec<(String, RSpan)>, tpl: String) -> Refact {
    Box::new(move |s| vec![Refactoring::Replace { rtype: RType::Expr, pos: s, subts: subts.clone(), orig: tpl.clone() }])
}

fn nice_dot_app(a: &LExpr, b: LExpr) -> LExpr {
    if let Expr::Var(n) = &a.node {
        if n.node.occ == "$" {
            return b;
        }
    }
    dot_app(a.clone(), b)
}

/// `niceLambdaR`
pub fn nice_lambda_r(parent: Option<&LExpr>, xs: Vec<String>, e: &LExpr) -> (LExpr, Refact) {
    // \ -> e
    if let Some((ps, x)) = simple_lambda(e) {
        if ps.is_empty() {
            return nice_lambda_r(parent, xs, x);
        }
    }
    if let Expr::Par(x) = &e.node {
        return nice_lambda_r(parent, xs, x);
    }
    if let Some((v, vs)) = xs.split_last() {
        // \vs v -> ($) e v  ==> \vs -> e
        if let Some((f, ee, last)) = view_app2(e) {
            if is_dol(f) && view_var(last) == Some(v.as_str()) && !vars(ee).contains(v) {
                return nice_lambda_r(parent, vs.to_vec(), ee);
            }
        }
    }
    if xs.len() == 1 {
        let v = &xs[0];
        if let Expr::OpApp(ee, f, last) = &e.node {
            if is_lexeme(ee) && view_var(last) == Some(v.as_str()) && !vars(ee).contains(v) {
                if let Expr::Var(fname) = &f.node {
                    if is_sym_rdr(&fname.node) {
                        let res = add_paren(noloc(Expr::SectionL(ee.clone(), f.clone())));
                        let tpl = show_expr(&res);
                        return (res, replace_tpl(vec![], tpl));
                    }
                }
            }
        }
    }
    if let Some((v, vs)) = xs.split_last() {
        if let Expr::App(f, last) = &e.node {
            if view_var(last) == Some(v.as_str()) && !vars(f).contains(v) {
                return nice_lambda_r(parent, vs.to_vec(), f);
            }
        }
        if let Expr::SectionL(last, f) = &e.node {
            if view_var(last) == Some(v.as_str()) {
                return nice_lambda_r(parent, vs.to_vec(), f);
            }
        }
    }
    if let Some((ps, x)) = simple_lambda(e) {
        if let Some(first) = ps.first() {
            if let Some(v) = view_pvar(first) {
                if !xs.iter().any(|y| y == v) {
                    let mut xs2 = xs.clone();
                    xs2.push(v.to_string());
                    return nice_lambda_r(parent, xs2, &lambda(ps[1..].to_vec(), x.clone()));
                }
            }
        }
    }
    if xs.len() == 1 {
        let x = &xs[0];
        if let Some((op, l, r)) = view_app2(e) {
            if let Expr::Var(tag) = &op.node {
                if is_lexeme(r) && view_var(l) == Some(x.as_str()) && !vars(r).contains(x) && !["-", "#"].contains(&tag.node.occ.as_str()) {
                    let ee = rebracket1(add_paren(noloc(Expr::SectionR(bx(op.clone()), bx(r.clone())))));
                    let tpl = show_expr(&ee);
                    return (ee, replace_tpl(vec![], tpl));
                }
            }
        }
        if let Some((z, subts)) = factor(x, e) {
            if !vars(&z).contains(x) {
                let temp: Vec<(String, RSpan)> = subst_vars().zip(subts.iter()).map(|(a, b)| (a, rspan(b.span))).collect();
                let template = dot_apps(temp.iter().map(|(a, _)| str_to_var(a)).collect());
                let tpl = show_expr(&template);
                return (z, replace_tpl(temp, tpl));
            }
        }
    }
    if xs.len() == 2 {
        let (x, y) = (&xs[0], &xs[1]);
        if let Expr::OpApp(x1, op, y1) = &e.node {
            if matches!(op.node, Expr::Var(_)) && view_var(x1) == Some(x.as_str()) && view_var(y1) == Some(y.as_str()) {
                let fv = vars(op);
                if !fv.contains(x) && !fv.contains(y) {
                    let tpl = show_expr(op);
                    return ((**op).clone(), replace_tpl(vec![], tpl));
                }
            }
        }
        if let Some((op, y1, x1)) = view_app2(e) {
            if view_var(x1) == Some(x.as_str()) && view_var(y1) == Some(y.as_str()) {
                let fv = vars(op);
                if !fv.contains(x) && !fv.contains(y) {
                    let op_atom = is_atom(op);
                    let gen_ = |o: LExpr| app(str_to_var("flip"), if op_atom { o } else { add_paren(o) });
                    let res = gen_(op.clone());
                    let tpl = show_expr(&gen_(str_to_var("x")));
                    return (res, replace_tpl(vec![("x".to_string(), rspan(op.span))], tpl));
                }
            }
        }
    }
    if xs.is_empty() {
        let add = match parent {
            Some(p) => is_app(p) && !is_var(e) && !is_lambda(e),
            None => false,
        };
        let e2 = if add { add_paren(e.clone()) } else { e.clone() };
        let tpl = if add { "(a)" } else { "a" };
        return (e2, replace_tpl(vec![("a".to_string(), rspan(e.span))], tpl.to_string()));
    }
    let mut l = lambda(xs.iter().map(|s| str_to_pat(s)).collect(), e.clone());
    if let Expr::Lam(_, mg) = &mut l.node {
        mg.origin = Origin::Generated;
    }
    (l, Box::new(|_| vec![]))
}

/// `factor` in `niceLambdaR`.
fn factor(x: &str, e: &LExpr) -> Option<(LExpr, Vec<LExpr>)> {
    match &e.node {
        Expr::App(ini, lst) => {
            if view_var(lst) == Some(x) {
                return Some(((**ini).clone(), vec![(**ini).clone()]));
            }
            let (z, ss) = factor(x, lst)?;
            let r = nice_dot_app(ini, z.clone());
            if r == z {
                Some((r, ss))
            } else {
                let mut v = vec![(**ini).clone()];
                v.extend(ss);
                Some((r, v))
            }
        }
        Expr::OpApp(y, op, rhs) if is_dol(op) => {
            let (z, ss) = factor(x, rhs)?;
            let r = nice_dot_app(y, z.clone());
            if r == z {
                Some((r, ss))
            } else {
                let mut v = vec![(**y).clone()];
                v.extend(ss);
                Some((r, v))
            }
        }
        Expr::Par(y) if matches!(y.node, Expr::App(..)) => factor(x, y),
        _ => None,
    }
}

fn count_right_sections(e: &LExpr) -> usize {
    universe_expr(e).into_iter().filter(|x| matches!(&x.node, Expr::SectionR(op, _) if view_var(op).is_some())).count()
}

fn is_dollar_app(e: &LExpr) -> bool {
    matches!(&e.node, Expr::OpApp(_, op, _) if is_dol(op))
}

fn idea(ctx: &Ctx, sev: Severity, hint: &str, from: &LExpr, to: &LExpr, r: Vec<Refactoring>) -> Option<Idea> {
    if !ctx.wanted(sev, hint) {
        return None;
    }
    Some(ctx.raw_idea(sev, hint, from.span, show_expr(from), Some(show_expr(to)), vec![], r))
}

/// `lambdaExp`
pub(super) fn lambda_exp(ctx: &Ctx, p: Option<&LExpr>, o: &LExpr, out: &mut Vec<Idea>) {
    // ((+) x) ==> (x +)
    if let Expr::Par(inner) = &o.node {
        if let Expr::App(oper, y) = &inner.node {
            if let Expr::Var(f) = &oper.node {
                if is_sym_rdr(&f.node) && is_atom(y) && f.node.occ != "#" && !is_type_app(y) {
                    let to = add_paren(noloc(Expr::SectionL(y.clone(), oper.clone())));
                    let r = Refactoring::Replace {
                        rtype: RType::Expr,
                        pos: rspan(o.span),
                        subts: vec![("x".to_string(), rspan(y.span))],
                        orig: format!("(x {})", show(&crate::pretty::ppr::ppr_rdr(&f.node))),
                    };
                    out.extend(idea(ctx, Severity::Suggestion, "Use section", o, &to, vec![r]));
                    return;
                }
            }
        }
        // (flip f y) ==> (`f` y)
        if let Some((fl, origf, y)) = view_app2(inner) {
            if view_var(fl) == Some("flip") {
                if let Some(f) = view_rdr(origf) {
                    let fs = f.node.occ.as_str();
                    if fs != "-" && fs != "#" && !fs.starts_with('(') {
                        let to = add_paren(noloc(Expr::SectionR(bx(origf.clone()), bx(y.clone()))));
                        let fp = show(&crate::pretty::ppr::ppr_rdr(&f.node));
                        let op = if is_sym_rdr(&f.node) { fp } else { format!("`{}`", fp) };
                        let var = if fs == "x" { "y" } else { "x" };
                        let r = Refactoring::Replace {
                            rtype: RType::Expr,
                            pos: rspan(o.span),
                            subts: vec![(var.to_string(), rspan(y.span))],
                            orig: format!("({} {})", op, var),
                        };
                        out.extend(idea(ctx, Severity::Suggestion, "Use section", o, &to, vec![r]));
                        return;
                    }
                }
            }
        }
    }
    if !matches!(o.node, Expr::Lam(LamVariant::Single, _)) {
        return;
    }
    // Avoid lambda
    if ctx.want_any(want::AVOID_LAMBDA_SUGG | want::AVOID_LAMBDA_WARN | want::AVOID_LAMBDA_INFIX_SUGG | want::AVOID_LAMBDA_INFIX_WARN) {
        let (res, refact) = nice_lambda_r(p, vec![], o);
        let ok = !is_lambda(&res)
            && (!p.is_some_and(is_op_app) || !is_op_app(&res) || p.is_some_and(is_dollar_app))
            && !has_quasi_quote(&res)
            && !expr_has_free_var(o, "runST");
        if ok {
            let name =
                if count_right_sections(&res) > count_right_sections(o) { "Avoid lambda using `infix`" } else { "Avoid lambda" };
            let from = match p {
                Some(pp) if matches!(&pp.node, Expr::Par(x) if matches!(x.node, Expr::Lam(..))) => {
                    let use_parent = match &res.node {
                        Expr::Par(_) => true,
                        Expr::Var(n) => !is_sym_rdr(&n.node),
                        _ => false,
                    };
                    if use_parent { pp } else { o }
                }
                _ => o,
            };
            let sev = if is_var(&res) { Severity::Warning } else { Severity::Suggestion };
            out.extend(idea(ctx, sev, name, from, &res, refact(rspan(from.span))));
            return;
        }
    }
    // Collapse lambdas
    if ctx.want(want::COLLAPSE_LAMBDAS) {
        if let Some((orig_pats, orig_body)) = simple_lambda(o) {
            if is_lambda(from_paren(orig_body)) && !pats_have_exprs(orig_pats) && !p.is_some_and(is_lambda) {
                let (pats, body) = from_lambda(o);
                let (opats, vs) = mk_orig_pats(None, &pats);
                let mut subts = vec![("body".to_string(), rspan(body.span))];
                subts.extend(vs.iter().zip(pats.iter()).map(|(v, p)| (v.clone(), rspan(p.span))));
                let template = show_expr(&lambda(opats, var_body()));
                let to = lambda(pats, body);
                let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(o.span), subts, orig: template };
                out.extend(idea(ctx, Severity::Suggestion, "Collapse lambdas", o, &to, vec![r]));
                return;
            }
        }
    }
    // \x -> (x, y) and \x -> case x of ...
    if let Some((ps, body)) = simple_lambda(o) {
        if ps.len() != 1 {
            return;
        }
        let Some(x) = view_pvar(&ps[0]) else { return };
        match &body.node {
            Expr::ExplicitTuple(args, boxity) if ctx.want(want::USE_TUPLE_SECTION) => {
                let is_x = |a: &Located<TupArg>| matches!(&a.node, TupArg::Present(e) if view_var(e) == Some(x));
                let n = args.iter().filter(|a| is_x(a)).count();
                if n == 1 {
                    let others_use_x = args.iter().filter(|a| !is_x(a)).any(|a| match &a.node {
                        TupArg::Present(e) => expr_has_free_var(e, x),
                        TupArg::Missing => false,
                    });
                    if !others_use_x {
                        let new_args: Vec<Located<TupArg>> =
                            args.iter().map(|a| if is_x(a) { Located::new(a.span, TupArg::Missing) } else { a.clone() }).collect();
                        let to = noloc(Expr::ExplicitTuple(new_args, *boxity));
                        if let Some(mut i) = idea(ctx, Severity::Suggestion, "Use tuple-section", o, &to, vec![]) {
                            i.notes = vec![Note::RequiresExtension("TupleSections".to_string())];
                            out.push(i);
                        }
                    }
                }
            }
            Expr::Case(scrut, mg) => {
                if view_var(scrut) != Some(x) {
                    return;
                }
                if all_vars_mg(mg).free.contains(x) {
                    return;
                }
                if mg.alts.node.len() == 1 && mg.alts.node[0].node.grhss.grhss.iter().all(|g| g.node.guards.is_empty()) {
                    let oldmatch = &mg.alts.node[0].node;
                    let pat_locs: Vec<Span> = oldmatch.pats.node.iter().map(|p| p.span).collect();
                    let body_locs: Vec<Span> = oldmatch.grhss.grhss.iter().map(|g| g.node.body.span).collect();
                    let need_parens = oldmatch.pats.node.iter().any(|p| crate::pretty::ppr::pat_needs_parens(4, &p.node));
                    let r = if !pat_locs.is_empty() && !body_locs.is_empty() {
                        let xloc = pat_locs.iter().skip(1).fold(pat_locs[0], |a, b| a.combine(*b));
                        let yloc = body_locs.iter().skip(1).fold(body_locs[0], |a, b| a.combine(*b));
                        vec![Refactoring::Replace {
                            rtype: RType::Expr,
                            pos: rspan(o.span),
                            subts: vec![("x".into(), rspan(xloc)), ("y".into(), rspan(yloc))],
                            orig: format!("{} -> y", if need_parens { "\\(x)" } else { "\\x" }),
                        }]
                    } else {
                        vec![]
                    };
                    let new_pats: Vec<LPat> = oldmatch
                        .pats
                        .node
                        .iter()
                        .map(|p| {
                            if crate::pretty::ppr::pat_needs_parens(4, &p.node) {
                                Located::new(p.span, Pat::Par(bx(p.clone())))
                            } else {
                                p.clone()
                            }
                        })
                        .collect();
                    let m = Match { ctxt: MatchContext::LamAlt(LamVariant::Single), pats: noloc(new_pats), grhss: oldmatch.grhss.clone() };
                    let mg2 = MatchGroup { origin: mg.origin, alts: noloc(vec![noloc(m)]), ann: mg.ann };
                    let to = noloc(Expr::Lam(LamVariant::Single, mg2));
                    out.extend(idea(ctx, Severity::Suggestion, "Use lambda", o, &to, r));
                } else {
                    let to = noloc(Expr::Lam(LamVariant::Case, mg.clone()));
                    if let Some(mut i) = idea(ctx, Severity::Suggestion, "Use lambda-case", o, &to, vec![]) {
                        i.notes = vec![Note::RequiresExtension("LambdaCase".to_string())];
                        out.push(i);
                    }
                }
            }
            _ => {}
        }
    }
}

pub(super) fn lambda_hint_binds_only(ctx: &Ctx, d: &LDecl, out: &mut Vec<Idea>) {
    if ctx.want_any(want::REDUNDANT_LAMBDA | want::ETA_REDUCE) {
        if let Decl::Val(b) = &d.node {
            lambda_bind(ctx, b, d.span, RType::Decl, out);
        }
        for_each_decl_bind(d, |b| {
            lambda_bind(ctx, &b.node, b.span, RType::Bind, out);
        });
    }
}

pub fn lambda_hint(ctx: &Ctx, d: &LDecl) -> Vec<Idea> {
    let mut out = Vec::new();
    const EXP_MASK: u64 = want::USE_SECTION
        | want::AVOID_LAMBDA_SUGG
        | want::AVOID_LAMBDA_WARN
        | want::AVOID_LAMBDA_INFIX_SUGG
        | want::AVOID_LAMBDA_INFIX_WARN
        | want::COLLAPSE_LAMBDAS
        | want::USE_TUPLE_SECTION
        | want::USE_LAMBDA
        | want::USE_LAMBDA_CASE;
    if ctx.want_any(EXP_MASK) {
        visit_universe_parent_bi(d, |p, o| {
            lambda_exp(ctx, p, o, &mut out);
        });
    }
    if ctx.want_any(want::REDUNDANT_LAMBDA | want::ETA_REDUCE) {
        if let Decl::Val(b) = &d.node {
            lambda_bind(ctx, b, d.span, RType::Decl, &mut out);
        }
        for_each_decl_bind(d, |b| {
            lambda_bind(ctx, &b.node, b.span, RType::Bind, &mut out);
        });
    }
    out
}

#[allow(dead_code)]
fn unused(e: &LExpr) {
    struct V;
    impl<'a> Visitor<'a> for V {}
    walk_expr(&mut V, e);
}
