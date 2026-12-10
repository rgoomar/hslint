//! `Hint.Fixities`: brackets that operator fixities make redundant.

use super::{rspan, Ctx};
use crate::ast::*;
use crate::config::{Setting, Severity};
use crate::fixity::{default_fixities, fixity_info_to_fixity, Fixity};
use crate::hs::{decl_exprs, expr_children, rem_paren};
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::ppr::show_expr;
use rustc_hash::FxHashMap;

pub fn fixity_map(settings: &[Setting]) -> FxHashMap<String, Fixity> {
    let mut m: FxHashMap<String, Fixity> = FxHashMap::default();
    for s in settings {
        if let Setting::Infix(f) = s {
            let (n, fx) = fixity_info_to_fixity(f);
            m.entry(n).or_insert(fx);
        }
    }
    for (n, fx) in default_fixities() {
        m.entry(n).or_insert(fx);
    }
    m
}

/// `compareFixity`: (error, associate to the right)
fn compare_fixity(a: Fixity, b: Fixity) -> (bool, bool) {
    match a.prec.cmp(&b.prec) {
        std::cmp::Ordering::Greater => (false, false),
        std::cmp::Ordering::Less => (false, true),
        std::cmp::Ordering::Equal => match (a.dir, b.dir) {
            (FixityDir::InfixR, FixityDir::InfixR) => (false, true),
            (FixityDir::InfixL, FixityDir::InfixL) => (false, false),
            _ => (true, false),
        },
    }
}

fn unqual_op(e: &LExpr) -> Option<&str> {
    match &e.node {
        Expr::Var(n) if n.node.qual.is_none() && !n.node.exact => Some(&n.node.occ),
        _ => None,
    }
}

fn need_paren_as_child(e: &Expr) -> bool {
    matches!(e, Expr::Let(..) | Expr::Do(..) | Expr::Lam(..) | Expr::Case(..) | Expr::If(..))
}

fn redundant(fixities: &FxHashMap<String, Fixity>, i: usize, parent: &LExpr, child: &LExpr) -> bool {
    let (Expr::OpApp(_, pop, _), Expr::OpApp(_, cop, cr)) = (&parent.node, &child.node) else { return false };
    let (Some(p), Some(c)) = (unqual_op(pop), unqual_op(cop)) else { return false };
    let (lop, rop) = if i == 0 { (c, p) } else { (p, c) };
    match (fixities.get(lop), fixities.get(rop)) {
        (Some(a), Some(b)) => match compare_fixity(*a, *b) {
            (false, r) => {
                if i == 0 {
                    !(need_paren_as_child(&cr.node) || r)
                } else {
                    r
                }
            }
            _ => false,
        },
        _ => false,
    }
}

fn go(ctx: &Ctx, fx: &FxHashMap<String, Fixity>, p: Option<(usize, &LExpr)>, o: &LExpr, out: &mut Vec<Idea>) {
    if let Some((i, parent)) = p {
        if let Some(x) = rem_paren(o) {
            if redundant(fx, i, parent, x) {
                let mut gen_ = parent.clone();
                crate::hs::descend_index(&mut gen_, &mut |j, c| {
                    if j == i {
                        *c = x.clone();
                    }
                });
                let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(o.span), subts: vec![("x".into(), rspan(x.span))], orig: "x".into() };
                out.push(ctx.raw_idea(
                    Severity::Ignore,
                    "Redundant bracket due to operator fixities",
                    o.span,
                    show_expr(parent),
                    Some(show_expr(&gen_)),
                    vec![],
                    vec![r],
                ));
            }
        }
    }
    for (i, c) in expr_children(o).into_iter().enumerate() {
        go(ctx, fx, Some((i, o)), c, out);
    }
}

pub fn fixities_hint(ctx: &Ctx, fx: &FxHashMap<String, Fixity>, d: &LDecl) -> Vec<Idea> {
    if !ctx.wanted(Severity::Ignore, "Redundant bracket due to operator fixities") {
        return vec![];
    }
    let mut out = Vec::new();
    for e in decl_exprs(d) {
        go(ctx, fx, None, e, &mut out);
    }
    out
}
