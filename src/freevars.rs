//! Free and bound variables, a port of HLint's `GHC.Util.FreeVars`.

use crate::ast::*;
use crate::hs::{expr_children, pat_children};
use std::collections::HashSet;

pub type VarSet = HashSet<String>;

#[derive(Default, Clone, Debug)]
pub struct Vars {
    pub bound: VarSet,
    pub free: VarSet,
}

impl Vars {
    fn union(mut self, o: Vars) -> Vars {
        self.bound.extend(o.bound);
        self.free.extend(o.free);
        self
    }
    fn free_only(free: VarSet) -> Vars {
        Vars { bound: VarSet::new(), free }
    }
    fn bound_one(n: &RdrName) -> Vars {
        let mut b = VarSet::new();
        b.insert(n.occ.to_string());
        Vars { bound: b, free: VarSet::new() }
    }
}

fn minus(a: &VarSet, b: &VarSet) -> VarSet {
    a.iter().filter(|x| !b.contains(*x)).cloned().collect()
}

fn plus(mut a: VarSet, b: VarSet) -> VarSet {
    a.extend(b);
    a
}

/// `inFree a b`
fn in_free(a: Vars, b: VarSet) -> VarSet {
    plus(a.free, minus(&b, &a.bound))
}

/// `inVars a b`
fn in_vars(a: Vars, b: Vars) -> Vars {
    let free = plus(a.free.clone(), minus(&b.free, &a.bound));
    Vars { bound: plus(a.bound, b.bound), free }
}

fn unqual_names(n: &RdrName) -> Option<String> {
    if n.qual.is_none() { Some(n.occ.to_string()) } else { None }
}

pub fn free_vars_expr(e: &LExpr) -> VarSet {
    match &e.node {
        Expr::Var(x) => unqual_names(&x.node).into_iter().collect(),
        Expr::UnboundVar(x) => [x.occ.to_string()].into_iter().collect(),
        Expr::Lam(LamVariant::Single, mg) => all_vars_mg(mg).free,
        Expr::Lam(_, mg) => all_vars_matches(&mg.alts.node).free,
        Expr::Case(of_, mg) => plus(free_vars_expr(of_), all_vars_matches(&mg.alts.node).free),
        Expr::Let(binds, body) => in_free(all_vars_local_binds(binds), free_vars_expr(body)),
        Expr::Do(_, stmts, _) => {
            let mut acc_bound = VarSet::new();
            let mut acc_free = VarSet::new();
            for s in &stmts.node {
                let new_bound = match &s.node {
                    Stmt::Bind(p, _) => all_vars_pat(p).bound,
                    Stmt::Let(b) => all_vars_local_binds(b).bound,
                    _ => VarSet::new(),
                };
                let f = minus(&all_vars_stmt(s).free, &acc_bound);
                acc_free.extend(f);
                acc_bound.extend(new_bound);
            }
            acc_free
        }
        Expr::RecordCon(_, flds) => {
            let mut s = VarSet::new();
            for f in &flds.fields {
                s.extend(free_vars_field(&f.node));
            }
            s
        }
        Expr::RecordUpd(x, flds) => {
            let mut s = free_vars_expr(x);
            match flds {
                RecUpdFields::Regular(fs) => {
                    for f in fs {
                        s.extend(free_vars_field(&f.node));
                    }
                }
                RecUpdFields::Overloaded(fs) => {
                    for f in fs {
                        s.extend(free_vars_expr(&f.node.rhs));
                    }
                }
            }
            s
        }
        Expr::MultiIf(grhss) => {
            let mut v = Vars::default();
            for g in grhss {
                v = v.union(all_vars_grhs(g));
            }
            v.free
        }
        Expr::TypedBracket(x) => free_vars_expr(x),
        Expr::UntypedBracket(Quote::ExpBr(x, _)) => free_vars_expr(x),
        Expr::UntypedBracket(Quote::VarBr(_, n)) => [n.node.occ.to_string()].into_iter().collect(),
        Expr::OverLabel(..) | Expr::IPVar(_) | Expr::OverLit(_) | Expr::Lit(_) => VarSet::new(),
        _ => {
            let mut s = VarSet::new();
            for c in expr_children(e) {
                s.extend(free_vars_expr(c));
            }
            s
        }
    }
}

fn free_vars_field(f: &RecField<LExpr>) -> VarSet {
    if f.pun {
        [f.lhs.node.occ.to_string()].into_iter().collect()
    } else {
        free_vars_expr(&f.rhs)
    }
}

pub fn all_vars_pat(p: &LPat) -> Vars {
    match &p.node {
        Pat::Var(n) => Vars::bound_one(&n.node),
        Pat::As(n, x) => Vars::bound_one(&n.node).union(all_vars_pat(x)),
        Pat::Con(_, ConPatDetails::Rec(f)) => {
            let mut v = Vars::default();
            for x in &f.fields {
                v = v.union(all_vars_pat(&x.node.rhs));
            }
            v
        }
        Pat::NPlusK(n, _) => Vars::bound_one(&n.node),
        Pat::View(e, x) => Vars::free_only(free_vars_expr(e)).union(all_vars_pat(x)),
        Pat::Wild | Pat::Lit(_) | Pat::NPat(..) | Pat::Invis(_) => Vars::default(),
        _ => {
            let mut v = Vars::default();
            for c in pat_children(p) {
                v = v.union(all_vars_pat(c));
            }
            v
        }
    }
}

pub fn all_vars_pats(ps: &[LPat]) -> Vars {
    let mut v = Vars::default();
    for p in ps {
        v = v.union(all_vars_pat(p));
    }
    v
}

pub fn all_vars_stmt(s: &LStmt) -> Vars {
    match &s.node {
        Stmt::Last(e) | Stmt::Body(e) => Vars::free_only(free_vars_expr(e)),
        Stmt::Bind(p, e) => all_vars_pat(p).union(Vars::free_only(free_vars_expr(e))),
        Stmt::Let(b) => all_vars_local_binds(b),
        Stmt::Trans { stmts, using, by, .. } => {
            let mut v = all_vars_stmts(stmts);
            v = v.union(Vars::free_only(free_vars_expr(using)));
            if let Some(b) = by {
                v = v.union(Vars::free_only(free_vars_expr(b)));
            }
            v
        }
        Stmt::Rec(stmts) => all_vars_stmts(&stmts.node),
        Stmt::Par(_) => Vars::default(),
    }
}

pub fn all_vars_stmts(ss: &[LStmt]) -> Vars {
    let mut v = Vars::default();
    for s in ss {
        v = v.union(all_vars_stmt(s));
    }
    v
}

pub fn all_vars_local_binds(b: &LocalBinds) -> Vars {
    match b {
        LocalBinds::Empty => Vars::default(),
        LocalBinds::Val(_, binds, _) => {
            let mut v = Vars::default();
            for x in binds {
                v = v.union(all_vars_bind(&x.node));
            }
            v
        }
        LocalBinds::IP(_, binds) => {
            let mut v = Vars::default();
            for x in binds {
                v = v.union(Vars::free_only(free_vars_expr(&x.node.expr)));
            }
            v
        }
    }
}

pub fn all_vars_bind(b: &Bind) -> Vars {
    match b {
        Bind::Fun { id, matches } => Vars::bound_one(&id.node).union(all_vars_matches(&matches.alts.node)),
        Bind::Pat { lhs, rhs } => all_vars_pat(lhs).union(all_vars_grhss(rhs)),
        Bind::PatSyn(_) => Vars::default(),
    }
}

/// `allVars` of a MatchGroup (the lambda instance).
pub fn all_vars_mg(mg: &MatchGroup) -> Vars {
    let mut v = Vars::default();
    for m in &mg.alts.node {
        v = v.union(in_vars(all_vars_pats(&m.node.pats.node), all_vars_grhss(&m.node.grhss)));
    }
    v
}

/// `allVars` of a list of matches.
pub fn all_vars_matches(ms: &[LMatch]) -> Vars {
    let mut v = Vars::default();
    for m in ms {
        v = v.union(all_vars_match(m));
    }
    v
}

pub fn all_vars_match(m: &LMatch) -> Vars {
    match &m.node.ctxt {
        MatchContext::FunRhs { fun, .. } => {
            Vars::bound_one(&fun.node).union(all_vars_pats(&m.node.pats.node)).union(all_vars_grhss(&m.node.grhss))
        }
        MatchContext::StmtCtxt => all_vars_pats(&m.node.pats.node).union(all_vars_grhss(&m.node.grhss)),
        _ => in_vars(all_vars_pats(&m.node.pats.node), all_vars_grhss(&m.node.grhss)),
    }
}

pub fn all_vars_grhss(g: &GRHSs) -> Vars {
    let mut gs = Vars::default();
    for x in &g.grhss {
        gs = gs.union(all_vars_grhs(x));
    }
    in_vars(all_vars_local_binds(&g.binds), gs)
}

pub fn all_vars_grhs(g: &LGRHS) -> Vars {
    let gs = all_vars_stmts(&g.node.guards);
    let free = plus(gs.free.clone(), minus(&free_vars_expr(&g.node.body), &gs.bound));
    Vars { bound: gs.bound, free }
}

/// `vars`: the free variables of an expression.
pub fn vars(e: &LExpr) -> VarSet {
    free_vars_expr(e)
}

/// `vars` of a list of expressions.
pub fn vars_list(es: &[&LExpr]) -> VarSet {
    let mut s = VarSet::new();
    for e in es {
        s.extend(free_vars_expr(e));
    }
    s
}

/// `pvars`: the variables bound by patterns.
pub fn pvars(p: &LPat) -> VarSet {
    all_vars_pat(p).bound
}

pub fn pvars_list(ps: &[LPat]) -> VarSet {
    all_vars_pats(ps).bound
}
