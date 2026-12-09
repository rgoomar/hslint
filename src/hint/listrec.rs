//! `Hint.ListRec`: explicit list recursion that is a `map` or a fold.

use super::lambda::nice_lambda_r;
use super::{rspan, Ctx};
use crate::ast::*;
use crate::config::Severity;
use crate::freevars::{all_vars_bind, vars};
use crate::hs::*;
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::ppr::show_decl;

const RECURSIVE: &str = "_recursive_";

fn recursive() -> LExpr {
    str_to_var(RECURSIVE)
}

fn is_recursive(e: &LExpr) -> bool {
    *e == recursive()
}

struct ListCase {
    vs: Vec<String>,
    nil: LExpr,
    x: String,
    xs: String,
    cons: LExpr,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum BList {
    Nil,
    Cons(String, String),
}

struct Branch {
    name: String,
    params: Vec<String>,
    pos: usize,
    list: BList,
    body: LExpr,
}

fn nice_lambda(ss: Vec<String>, e: &LExpr) -> LExpr {
    nice_lambda_r(None, ss, e).0
}

/// `simplifyExp`
pub fn simplify_exp(e: &LExpr) -> LExpr {
    match &e.node {
        Expr::OpApp(x, op, y) if is_dol(op) => Located::new(e.span, Expr::App(x.clone(), bx(add_paren((**y).clone())))),
        Expr::Let(LocalBinds::Val(_, binds, sigs), z) if sigs.is_empty() && binds.len() == 1 => {
            if let Bind::Fun { id, matches } = &binds[0].node {
                if matches.alts.node.len() == 1 {
                    let m = &matches.alts.node[0].node;
                    if matches!(m.ctxt, MatchContext::FunRhs { .. })
                        && m.pats.node.is_empty()
                        && m.grhss.grhss.len() == 1
                        && m.grhss.grhss[0].node.guards.is_empty()
                        && matches!(m.grhss.binds, LocalBinds::Empty)
                    {
                        let x = id.node.occ.as_str();
                        let y = &m.grhss.grhss[0].node.body;
                        let uses = count_unqual_occ(z, x);
                        if !vars(y).contains(x) && uses <= 1 {
                            struct T<'a> {
                                x: &'a str,
                                y: &'a LExpr,
                            }
                            impl<'a> crate::visit::MutVisitor for T<'a> {
                                fn visit_expr(&mut self, e: &mut LExpr) {
                                    crate::visit::walk_expr_mut(self, e);
                                    if view_var(e) == Some(self.x) {
                                        *e = paren(self.y.clone());
                                    }
                                }
                            }
                            let mut z2 = (**z).clone();
                            crate::visit::MutVisitor::visit_expr(&mut T { x, y }, &mut z2);
                            return z2;
                        }
                    }
                }
            }
            e.clone()
        }
        _ => e.clone(),
    }
}

/// The number of unqualified names equal to `x` anywhere in an expression.
fn count_unqual_occ(e: &LExpr, x: &str) -> usize {
    struct C<'s>(&'s str, usize);
    impl<'a, 's> crate::visit::Visitor<'a> for C<'s> {
        fn visit_name(&mut self, n: &'a LName) {
            if n.node.qual.is_none() && !n.node.exact && n.node.occ == self.0 {
                self.1 += 1;
            }
        }
        fn visit_expr(&mut self, e: &'a LExpr) {
            if let Expr::Var(n) = &e.node {
                self.visit_name(n);
            }
            crate::visit::walk_expr(self, e)
        }
    }
    let mut c = C(x, 0);
    crate::visit::Visitor::visit_expr(&mut c, e);
    c.1
}

fn read_pat(p: &LPat) -> Option<Result<String, BList>> {
    if let Some(x) = view_pvar(p) {
        return Some(Ok(x.to_string()));
    }
    match &p.node {
        Pat::Par(inner) => {
            if let Pat::Con(n, ConPatDetails::Infix(a, b)) = &inner.node {
                if n.node.exact && n.node.occ == ":" {
                    if let (Some(x), Some(xs)) = (view_pvar(a), view_pvar(b)) {
                        return Some(Err(BList::Cons(x.to_string(), xs.to_string())));
                    }
                }
            }
            None
        }
        Pat::Con(n, ConPatDetails::Prefix(ts, args)) if ts.is_empty() && args.is_empty() && n.node.exact && n.node.occ == "[]" => Some(Err(BList::Nil)),
        _ => None,
    }
}

fn find_branch(m: &LMatch) -> Option<Branch> {
    let m = &m.node;
    let MatchContext::FunRhs { fun, .. } = &m.ctxt else { return None };
    if m.grhss.grhss.len() != 1 || !m.grhss.grhss[0].node.guards.is_empty() || !matches!(m.grhss.binds, LocalBinds::Empty) {
        return None;
    }
    let ps: Vec<Result<String, BList>> = m.pats.node.iter().map(read_pat).collect::<Option<Vec<_>>>()?;
    let rights: Vec<usize> = ps.iter().enumerate().filter(|(_, p)| p.is_err()).map(|(i, _)| i).collect();
    if rights.len() != 1 {
        return None;
    }
    let mut params = Vec::new();
    let mut list = BList::Nil;
    for p in ps {
        match p {
            Ok(s) => params.push(s),
            Err(b) => list = b,
        }
    }
    Some(Branch { name: fun.node.occ.to_string(), params, pos: rights[0], list, body: simplify_exp(&m.grhss.grhss[0].node.body) })
}

/// `childrenApps`
fn children_apps(e: &LExpr) -> Vec<&LExpr> {
    match &e.node {
        Expr::App(x, y) => {
            let mut v = children_apps(x);
            v.push(y);
            v
        }
        _ => expr_children(e),
    }
}

fn universe_apps(e: &LExpr) -> Vec<&LExpr> {
    let mut out = vec![e];
    for c in children_apps(e) {
        out.extend(universe_apps(c));
    }
    out
}

/// `transformAppsM (delCons func pos var)`
fn transform_apps_del_cons(func: &str, pos: usize, var: &str, e: &LExpr) -> Option<LExpr> {
    let d = descend_apps(func, pos, var, e)?;
    del_cons(func, pos, var, d)
}

fn descend_apps(func: &str, pos: usize, var: &str, e: &LExpr) -> Option<LExpr> {
    match &e.node {
        Expr::App(x, y) => {
            let x2 = descend_apps(func, pos, var, x)?;
            let y2 = transform_apps_del_cons(func, pos, var, y)?;
            Some(Located::new(e.span, Expr::App(bx(x2), bx(y2))))
        }
        _ => {
            let mut e2 = e.clone();
            let mut ok = true;
            descend_index(&mut e2, &mut |_, c| {
                if !ok {
                    return;
                }
                match transform_apps_del_cons(func, pos, var, c) {
                    Some(n) => *c = n,
                    None => ok = false,
                }
            });
            if ok { Some(e2) } else { None }
        }
    }
}

fn del_cons(func: &str, pos: usize, var: &str, e: LExpr) -> Option<LExpr> {
    let parts = from_apps(&e);
    if let Some(h) = parts.first() {
        if view_var(h) == Some(func) {
            let xs = &parts[1..];
            if xs.len() <= pos {
                return None;
            }
            let (pre, post) = xs.split_at(pos);
            if view_var(post[0]) != Some(var) {
                return None;
            }
            let mut v = vec![recursive()];
            v.extend(pre.iter().map(|x| (*x).clone()));
            v.extend(post[1..].iter().map(|x| (*x).clone()));
            return Some(apps(v));
        }
    }
    Some(e)
}

/// `eliminateArgs`
fn eliminate_args(ps: &[String], cons: &LExpr) -> (Vec<String>, LExpr) {
    let args: Vec<Vec<&LExpr>> = universe_apps(cons)
        .into_iter()
        .map(from_apps)
        .filter(|xs| xs.first().map(|z| is_recursive(z)).unwrap_or(false))
        .map(|xs| xs[1..].to_vec())
        .collect();
    let elim: Vec<bool> = ps.iter().enumerate().map(|(i, p)| args.iter().all(|xs| xs.len() > i && view_var(xs[i]) == Some(p.as_str()))).collect();
    let remove = |xs: Vec<LExpr>| -> Vec<LExpr> { xs.into_iter().enumerate().filter(|(i, _)| !elim.get(*i).copied().unwrap_or(false)).map(|x| x.1).collect() };
    let rps: Vec<String> = ps.iter().enumerate().filter(|(i, _)| !elim[*i]).map(|x| x.1.clone()).collect();
    struct T<'r> {
        remove: &'r dyn Fn(Vec<LExpr>) -> Vec<LExpr>,
    }
    impl<'r> crate::visit::MutVisitor for T<'r> {
        fn visit_expr(&mut self, e: &mut LExpr) {
            crate::visit::walk_expr_mut(self, e);
            let parts = from_apps(e);
            if is_recursive(parts[0]) {
                let rest: Vec<LExpr> = parts[1..].iter().map(|x| (*x).clone()).collect();
                let mut v = vec![parts[0].clone()];
                v.extend((self.remove)(rest));
                *e = apps(v);
            }
        }
    }
    let mut c2 = cons.clone();
    crate::visit::MutVisitor::visit_expr(&mut T { remove: &remove }, &mut c2);
    (rps, c2)
}

/// `findCase`
fn find_case(d: &LDecl) -> Option<(ListCase, Box<dyn Fn(LExpr) -> LDecl + '_>)> {
    let Decl::Val(Bind::Fun { id, matches }) = &d.node else { return None };
    if matches.origin != Origin::FromSource || matches.alts.node.len() != 2 {
        return None;
    }
    let x1 = &matches.alts.node[0];
    let x2 = &matches.alts.node[1];
    let b1 = find_branch(x1)?;
    let b2 = find_branch(x2)?;
    if !(b1.name == b2.name && b1.params == b2.params && b1.pos == b2.pos) {
        return None;
    }
    let (nil_b, cons_b) = if b1.list <= b2.list { (b1, b2) } else { (b2, b1) };
    if nil_b.list != BList::Nil {
        return None;
    }
    let BList::Cons(x, xs) = cons_b.list.clone() else { return None };
    let name1 = nil_b.name.clone();
    let p1 = nil_b.pos;
    let body2 = transform_apps_del_cons(&name1, p1, &xs, &cons_b.body)?;
    let (ps, body2) = eliminate_args(&nil_b.params, &body2);
    let mut args: Vec<String> = nil_b.params[..p1].to_vec();
    args.push(xs.clone());
    args.extend(nil_b.params[p1..].iter().cloned());
    let ctxt = x1.node.ctxt.clone();
    let id = id.clone();
    let mk = move |e: LExpr| -> LDecl {
        let m = Match {
            ctxt: ctxt.clone(),
            pats: noloc(args.iter().map(|s| str_to_pat(s)).collect()),
            grhss: GRHSs { grhss: vec![noloc(GRHS { guards: vec![], body: e })], binds: LocalBinds::Empty, ann: ListAnn::default() },
        };
        noloc(Decl::Val(Bind::Fun { id: id.clone(), matches: MatchGroup { origin: Origin::Generated, alts: noloc(vec![noloc(m)]), ann: ListAnn::default() } }))
    };
    Some((ListCase { vs: ps, nil: nil_b.body, x, xs, cons: body2 }, Box::new(mk)))
}

/// `asDo`
fn as_do(e: &LExpr) -> Vec<LStmt> {
    if let Some((bind, lhs, rhs)) = view_app2(e) {
        let _ = bind;
        if let Expr::Lam(LamVariant::Single, mg) = &rhs.node {
            if mg.origin == Origin::FromSource && mg.alts.node.len() == 1 {
                let m = &mg.alts.node[0].node;
                if m.ctxt == MatchContext::LamAlt(LamVariant::Single)
                    && m.pats.node.len() == 1
                    && matches!(m.pats.node[0].node, Pat::Var(_))
                    && m.grhss.grhss.len() == 1
                    && m.grhss.grhss[0].node.guards.is_empty()
                    && matches!(m.grhss.binds, LocalBinds::Empty)
                {
                    return vec![
                        noloc(Stmt::Bind(m.pats.node[0].clone(), lhs.clone())),
                        noloc(Stmt::Body(m.grhss.grhss[0].node.body.clone())),
                    ];
                }
            }
        }
    }
    if let Expr::Do(DoFlavour::DoExpr(_), stmts, _) = &e.node {
        return stmts.node.clone();
    }
    vec![noloc(Stmt::Body(e.clone()))]
}

/// `matchListRec`
fn match_list_rec(o: &ListCase) -> Option<(String, Severity, LExpr)> {
    let ListCase { vs, nil, x, xs, cons } = o;
    // map
    if vs.is_empty() && var_to_str(nil) == "[]" {
        if let Expr::OpApp(lhs, c, rhs) = &cons.node {
            if var_to_str(c) == ":" && is_recursive(from_paren(rhs)) && !vars(lhs).contains(xs) {
                return Some(("map".into(), Severity::Warning, apps_bracket(vec![str_to_var("map"), nice_lambda(vec![x.clone()], lhs), str_to_var(xs)])));
            }
        }
    }
    // foldr
    if vs.is_empty() {
        if let Some((op, lhs, rhs)) = view_app2(cons) {
            if !vars(op).contains(xs) && !vars(lhs).contains(xs) && is_recursive(from_paren(rhs)) {
                let f = nice_lambda(vec![x.clone()], &apps_bracket(vec![op.clone(), lhs.clone()]));
                return Some(("foldr".into(), Severity::Suggestion, apps_bracket(vec![str_to_var("foldr"), f, nil.clone(), str_to_var(xs)])));
            }
        }
    }
    if vs.len() == 1 {
        let v = &vs[0];
        // foldl
        if view_var(nil) == Some(v.as_str()) {
            if let Expr::App(r, lhs) = &cons.node {
                if is_recursive(from_paren(r)) && !vars(lhs).contains(xs) {
                    let f = nice_lambda(vec![v.clone(), x.clone()], lhs);
                    return Some(("foldl".into(), Severity::Suggestion, apps_bracket(vec![str_to_var("foldl"), f, str_to_var(v), str_to_var(xs)])));
                }
            }
        }
        // foldM
        if let Expr::App(ret, res) = &nil.node {
            if is_return(ret) && (var_to_str(res) == "()" || view_var(res) == Some(v.as_str())) {
                let stmts = as_do(cons);
                if stmts.len() == 2 {
                    if let (Stmt::Bind(p, e), Stmt::Body(b)) = (&stmts[0].node, &stmts[1].node) {
                        if let (Some(b1), Expr::App(r, last)) = (view_pvar(p), &from_paren(b).node) {
                            if view_var(last) == Some(b1) && is_recursive(r) && !vars(e).contains(xs) {
                                let name = if var_to_str(res) == "()" { "foldM_" } else { "foldM" };
                                let f = nice_lambda(vec![v.clone(), x.clone()], e);
                                return Some((name.into(), Severity::Suggestion, apps_bracket(vec![str_to_var(name), f, str_to_var(v), str_to_var(xs)])));
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn list_rec_hint(ctx: &Ctx, d: &LDecl) -> Vec<Idea> {
    let Some((case, add_case)) = find_case(d) else { return vec![] };
    let Some((use_, sev, x)) = match_list_rec(&case) else { return vec![] };
    let y = add_case(x);
    if let Decl::Val(b) = &y.node {
        if all_vars_bind(b).free.contains(RECURSIVE) {
            return vec![];
        }
    }
    let r = Refactoring::Replace { rtype: RType::Decl, pos: rspan(d.span), subts: vec![], orig: show_decl(&y) };
    vec![ctx.raw_idea(sev, &format!("Use {}", use_), d.span, show_decl(d), Some(show_decl(&y)), vec![], vec![r])]
}
