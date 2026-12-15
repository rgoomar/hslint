//! Free and bound variables, a port of HLint's `GHC.Util.FreeVars`.
//!
//! Uses a borrowed `&str` accumulator and a single reusable bound-variable
//! stack instead of allocating intermediate `FxHashSet<String>`s at every AST
//! node.

use crate::ast::*;
use crate::hs::{for_each_expr_child, for_each_pat_child};
use rustc_hash::FxHashSet;

pub type VarSet = FxHashSet<String>;

#[derive(Default, Clone, Debug)]
pub struct Vars {
    pub bound: VarSet,
    pub free: VarSet,
}

#[inline]
fn is_bound(bound: &[&str], name: &str) -> bool {
    bound.contains(&name)
}

#[inline]
fn emit_free<'a, F: FnMut(&'a str)>(bound: &[&'a str], name: &'a str, out: &mut F) {
    if !is_bound(bound, name) {
        out(name);
    }
}

fn push_pat_bound<'a>(p: &'a LPat, bound: &mut Vec<&'a str>) {
    match &p.node {
        Pat::Var(n) => bound.push(n.node.occ.as_str()),
        Pat::As(n, x) => {
            bound.push(n.node.occ.as_str());
            push_pat_bound(x, bound);
        }
        Pat::Con(_, ConPatDetails::Rec(f)) => {
            for x in &f.fields {
                push_pat_bound(&x.node.rhs, bound);
            }
        }
        Pat::NPlusK(n, _) => bound.push(n.node.occ.as_str()),
        Pat::View(_, x) => push_pat_bound(x, bound),
        Pat::Wild | Pat::Lit(_) | Pat::NPat(..) | Pat::Invis(_) => {}
        _ => for_each_pat_child(p, |c| push_pat_bound(c, bound)),
    }
}

fn push_pats_bound<'a>(ps: &'a [LPat], bound: &mut Vec<&'a str>) {
    for p in ps {
        push_pat_bound(p, bound);
    }
}

fn push_stmt_bound<'a>(s: &'a LStmt, bound: &mut Vec<&'a str>) {
    match &s.node {
        Stmt::Last(_) | Stmt::Body(_) | Stmt::Par(_) => {}
        Stmt::Bind(p, _) => push_pat_bound(p, bound),
        Stmt::Let(b) => push_local_binds_bound(b, bound),
        Stmt::Trans(ts) => push_stmts_bound(&ts.stmts, bound),
        Stmt::Rec(stmts) => push_stmts_bound(&stmts.node, bound),
    }
}

fn push_stmts_bound<'a>(ss: &'a [LStmt], bound: &mut Vec<&'a str>) {
    for s in ss {
        push_stmt_bound(s, bound);
    }
}

fn push_local_binds_bound<'a>(b: &'a LocalBinds, bound: &mut Vec<&'a str>) {
    if let LocalBinds::Val(_, binds, _) = b {
        for x in binds {
            push_bind_bound(&x.node, bound);
        }
    }
}

fn push_bind_bound<'a>(b: &'a Bind, bound: &mut Vec<&'a str>) {
    match b {
        Bind::Fun { id, matches } => {
            bound.push(id.node.occ.as_str());
            for m in &matches.alts.node {
                push_match_bound(m, bound);
            }
        }
        Bind::Pat { lhs, rhs, .. } => {
            push_pat_bound(lhs, bound);
            push_grhss_bound(rhs, bound);
        }
        Bind::PatSyn(_) => {}
    }
}

fn push_match_bound<'a>(m: &'a LMatch, bound: &mut Vec<&'a str>) {
    if let MatchContext::FunRhs { fun, .. } = &m.node.ctxt {
        bound.push(fun.node.occ.as_str());
    }
    push_pats_bound(&m.node.pats.node, bound);
    push_grhss_bound(&m.node.grhss, bound);
}

fn push_grhss_bound<'a>(g: &'a GRHSs, bound: &mut Vec<&'a str>) {
    push_local_binds_bound(&g.binds, bound);
    for x in &g.grhss {
        push_stmts_bound(&x.node.guards, bound);
    }
}

fn walk_pat_free<'a, F: FnMut(&'a str)>(p: &'a LPat, bound: &mut Vec<&'a str>, out: &mut F) {
    match &p.node {
        Pat::Var(_) | Pat::NPlusK(..) | Pat::Wild | Pat::Lit(_) | Pat::NPat(..) | Pat::Invis(_) => {}
        Pat::As(_, x) => walk_pat_free(x, bound, out),
        Pat::Con(_, ConPatDetails::Rec(f)) => {
            for x in &f.fields {
                walk_pat_free(&x.node.rhs, bound, out);
            }
        }
        Pat::View(e, x) => {
            walk_expr_free(e, bound, out);
            walk_pat_free(x, bound, out);
        }
        _ => for_each_pat_child(p, |c| walk_pat_free(c, bound, out)),
    }
}

fn walk_pats_free<'a, F: FnMut(&'a str)>(ps: &'a [LPat], bound: &mut Vec<&'a str>, out: &mut F) {
    for p in ps {
        walk_pat_free(p, bound, out);
    }
}

fn walk_stmt_free<'a, F: FnMut(&'a str)>(s: &'a LStmt, bound: &mut Vec<&'a str>, out: &mut F) {
    match &s.node {
        Stmt::Last(e) | Stmt::Body(e) => walk_expr_free(e, bound, out),
        Stmt::Bind(p, e) => {
            walk_pat_free(p, bound, out);
            walk_expr_free(e, bound, out);
        }
        Stmt::Let(b) => walk_local_binds_free(b, bound, out),
        Stmt::Trans(ts) => {
            walk_stmts_free(&ts.stmts, bound, out);
            walk_expr_free(&ts.using, bound, out);
            if let Some(b) = &ts.by {
                walk_expr_free(b, bound, out);
            }
        }
        Stmt::Rec(stmts) => walk_stmts_free(&stmts.node, bound, out),
        Stmt::Par(_) => {}
    }
}

fn walk_stmts_free<'a, F: FnMut(&'a str)>(ss: &'a [LStmt], bound: &mut Vec<&'a str>, out: &mut F) {
    for s in ss {
        walk_stmt_free(s, bound, out);
    }
}

fn walk_local_binds_free<'a, F: FnMut(&'a str)>(b: &'a LocalBinds, bound: &mut Vec<&'a str>, out: &mut F) {
    match b {
        LocalBinds::Empty => {}
        LocalBinds::Val(_, binds, _) => {
            for x in binds {
                walk_bind_free(&x.node, bound, out);
            }
        }
        LocalBinds::IP(_, binds) => {
            for x in binds {
                walk_expr_free(&x.node.expr, bound, out);
            }
        }
    }
}

fn walk_bind_free<'a, F: FnMut(&'a str)>(b: &'a Bind, bound: &mut Vec<&'a str>, out: &mut F) {
    match b {
        Bind::Fun { matches, .. } => {
            for m in &matches.alts.node {
                walk_match_free(m, bound, out);
            }
        }
        Bind::Pat { lhs, rhs, .. } => {
            walk_pat_free(lhs, bound, out);
            walk_grhss_free(rhs, bound, out);
        }
        Bind::PatSyn(_) => {}
    }
}

fn walk_mg_free<'a, F: FnMut(&'a str)>(mg: &'a MatchGroup, bound: &mut Vec<&'a str>, out: &mut F) {
    for m in &mg.alts.node {
        walk_pats_free(&m.node.pats.node, bound, out);
        let mark = bound.len();
        push_pats_bound(&m.node.pats.node, bound);
        walk_grhss_free(&m.node.grhss, bound, out);
        bound.truncate(mark);
    }
}

fn walk_match_free<'a, F: FnMut(&'a str)>(m: &'a LMatch, bound: &mut Vec<&'a str>, out: &mut F) {
    match &m.node.ctxt {
        MatchContext::FunRhs { .. } | MatchContext::StmtCtxt => {
            walk_pats_free(&m.node.pats.node, bound, out);
            walk_grhss_free(&m.node.grhss, bound, out);
        }
        _ => {
            walk_pats_free(&m.node.pats.node, bound, out);
            let mark = bound.len();
            push_pats_bound(&m.node.pats.node, bound);
            walk_grhss_free(&m.node.grhss, bound, out);
            bound.truncate(mark);
        }
    }
}

fn walk_grhss_free<'a, F: FnMut(&'a str)>(g: &'a GRHSs, bound: &mut Vec<&'a str>, out: &mut F) {
    walk_local_binds_free(&g.binds, bound, out);
    let mark = bound.len();
    push_local_binds_bound(&g.binds, bound);
    for x in &g.grhss {
        walk_grhs_free(x, bound, out);
    }
    bound.truncate(mark);
}

fn walk_grhs_free<'a, F: FnMut(&'a str)>(g: &'a LGRHS, bound: &mut Vec<&'a str>, out: &mut F) {
    walk_stmts_free(&g.node.guards, bound, out);
    let mark = bound.len();
    push_stmts_bound(&g.node.guards, bound);
    walk_expr_free(&g.node.body, bound, out);
    bound.truncate(mark);
}

fn walk_field_free<'a, F: FnMut(&'a str)>(f: &'a RecField<LExpr>, bound: &mut Vec<&'a str>, out: &mut F) {
    if f.pun {
        emit_free(bound, f.lhs.node.occ.as_str(), out);
    } else {
        walk_expr_free(&f.rhs, bound, out);
    }
}

fn walk_expr_free<'a, F: FnMut(&'a str)>(e: &'a LExpr, bound: &mut Vec<&'a str>, out: &mut F) {
    match &e.node {
        Expr::Var(x) => {
            if x.node.qual.is_none() {
                emit_free(bound, x.node.occ.as_str(), out);
            }
        }
        Expr::UnboundVar(x) => emit_free(bound, x.occ.as_str(), out),
        Expr::Lam(LamVariant::Single, mg) => walk_mg_free(mg, bound, out),
        Expr::Lam(_, mg) => {
            for m in &mg.alts.node {
                walk_match_free(m, bound, out);
            }
        }
        Expr::Case(of_, mg) => {
            walk_expr_free(of_, bound, out);
            for m in &mg.alts.node {
                walk_match_free(m, bound, out);
            }
        }
        Expr::Let(binds, body) => {
            walk_local_binds_free(binds, bound, out);
            let mark = bound.len();
            push_local_binds_bound(binds, bound);
            walk_expr_free(body, bound, out);
            bound.truncate(mark);
        }
        Expr::Do(_, stmts, _) => {
            let mark = bound.len();
            for s in &stmts.node {
                walk_stmt_free(s, bound, out);
                push_stmt_bound(s, bound);
            }
            bound.truncate(mark);
        }
        Expr::RecordCon(_, flds) => {
            for f in &flds.fields {
                walk_field_free(&f.node, bound, out);
            }
        }
        Expr::RecordUpd(x, flds) => {
            walk_expr_free(x, bound, out);
            match flds {
                RecUpdFields::Regular(fs) => {
                    for f in fs {
                        walk_field_free(&f.node, bound, out);
                    }
                }
                RecUpdFields::Overloaded(fs) => {
                    for f in fs {
                        walk_expr_free(&f.node.rhs, bound, out);
                    }
                }
            }
        }
        Expr::MultiIf(grhss) => {
            for g in grhss {
                walk_grhs_free(g, bound, out);
            }
        }
        Expr::TypedBracket(x) => walk_expr_free(x, bound, out),
        Expr::UntypedBracket(q) => match &**q {
            Quote::ExpBr(x, _) => walk_expr_free(x, bound, out),
            Quote::VarBr(_, n) => emit_free(bound, n.node.occ.as_str(), out),
            _ => for_each_expr_child(e, |c| walk_expr_free(c, bound, out)),
        },
        Expr::OverLabel(..) | Expr::IPVar(_) | Expr::OverLit(_) | Expr::Lit(_) => {}
        _ => for_each_expr_child(e, |c| walk_expr_free(c, bound, out)),
    }
}

/// Visit every free variable occurrence in `e` without allocating strings or sets.
pub fn for_each_free_var_expr<'a>(e: &'a LExpr, mut f: impl FnMut(&'a str)) {
    let mut bound = Vec::new();
    walk_expr_free(e, &mut bound, &mut f);
}

/// Collect borrowed free variable names of `e` into `out` (reusing `bound`).
pub fn collect_free_vars_expr<'a>(e: &'a LExpr, bound: &mut Vec<&'a str>, out: &mut FxHashSet<&'a str>) {
    bound.clear();
    walk_expr_free(e, bound, &mut |v| {
        out.insert(v);
    });
}

/// Check whether `target` occurs free in `e`, without allocating any `HashSet`.
pub fn expr_has_free_var(e: &LExpr, target: &str) -> bool {
    let mut found = false;
    let mut bound = Vec::new();
    walk_expr_free(e, &mut bound, &mut |v| {
        if v == target {
            found = true;
        }
    });
    found
}

pub fn free_vars_expr(e: &LExpr) -> VarSet {
    let mut bound = Vec::new();
    let mut refs = FxHashSet::default();
    walk_expr_free(e, &mut bound, &mut |v| {
        refs.insert(v);
    });
    refs.into_iter().map(|s| s.to_string()).collect()
}

pub fn all_vars_local_binds(b: &LocalBinds) -> Vars {
    let mut bound_refs = Vec::new();
    let mut free_refs = FxHashSet::default();
    push_local_binds_bound(b, &mut bound_refs);
    let mut stack = Vec::new();
    walk_local_binds_free(b, &mut stack, &mut |v| {
        free_refs.insert(v);
    });
    Vars {
        bound: bound_refs.into_iter().map(|s| s.to_string()).collect(),
        free: free_refs.into_iter().map(|s| s.to_string()).collect(),
    }
}

pub fn all_vars_bind(b: &Bind) -> Vars {
    let mut bound_refs = Vec::new();
    let mut free_refs = FxHashSet::default();
    push_bind_bound(b, &mut bound_refs);
    let mut stack = Vec::new();
    walk_bind_free(b, &mut stack, &mut |v| {
        free_refs.insert(v);
    });
    Vars {
        bound: bound_refs.into_iter().map(|s| s.to_string()).collect(),
        free: free_refs.into_iter().map(|s| s.to_string()).collect(),
    }
}

/// `allVars` of a MatchGroup (the lambda instance).
pub fn all_vars_mg(mg: &MatchGroup) -> Vars {
    let mut bound_refs = Vec::new();
    let mut free_refs = FxHashSet::default();
    for m in &mg.alts.node {
        push_pats_bound(&m.node.pats.node, &mut bound_refs);
        push_grhss_bound(&m.node.grhss, &mut bound_refs);
    }
    let mut stack = Vec::new();
    walk_mg_free(mg, &mut stack, &mut |v| {
        free_refs.insert(v);
    });
    Vars {
        bound: bound_refs.into_iter().map(|s| s.to_string()).collect(),
        free: free_refs.into_iter().map(|s| s.to_string()).collect(),
    }
}

pub fn all_vars_stmt(s: &LStmt) -> Vars {
    let mut bound_refs = Vec::new();
    let mut free_refs = FxHashSet::default();
    push_stmt_bound(s, &mut bound_refs);
    let mut stack = Vec::new();
    walk_stmt_free(s, &mut stack, &mut |v| {
        free_refs.insert(v);
    });
    Vars {
        bound: bound_refs.into_iter().map(|s| s.to_string()).collect(),
        free: free_refs.into_iter().map(|s| s.to_string()).collect(),
    }
}

pub fn all_vars_stmts(ss: &[LStmt]) -> Vars {
    let mut bound_refs = Vec::new();
    let mut free_refs = FxHashSet::default();
    push_stmts_bound(ss, &mut bound_refs);
    let mut stack = Vec::new();
    walk_stmts_free(ss, &mut stack, &mut |v| {
        free_refs.insert(v);
    });
    Vars {
        bound: bound_refs.into_iter().map(|s| s.to_string()).collect(),
        free: free_refs.into_iter().map(|s| s.to_string()).collect(),
    }
}

/// `vars`: the free variables of an expression.
pub fn vars(e: &LExpr) -> VarSet {
    free_vars_expr(e)
}

/// `vars` of a list of expressions.
pub fn vars_list(es: &[&LExpr]) -> VarSet {
    let mut bound = Vec::new();
    let mut refs = FxHashSet::default();
    for e in es {
        walk_expr_free(e, &mut bound, &mut |v| {
            refs.insert(v);
        });
    }
    refs.into_iter().map(|s| s.to_string()).collect()
}

/// `pvars`: the variables bound by patterns.
pub fn pvars(p: &LPat) -> VarSet {
    let mut b = Vec::new();
    push_pat_bound(p, &mut b);
    b.into_iter().map(|s| s.to_string()).collect()
}

pub fn pvars_list(ps: &[LPat]) -> VarSet {
    let mut b = Vec::new();
    push_pats_bound(ps, &mut b);
    b.into_iter().map(|s| s.to_string()).collect()
}
