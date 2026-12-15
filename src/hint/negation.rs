//! `Hint.Negation`: `- x + y` is `(- x) + y`, so bracket the operand.

use super::{rspan, want, Ctx};
use crate::ast::*;
use crate::config::Severity;
use crate::hs::{add_paren, for_each_decl_expr, visit_universe_expr};
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::ppr::show_expr;

#[inline]
pub(super) fn negation_node(ctx: &Ctx, e: &LExpr, out: &mut Vec<Idea>) {
    if let Expr::NegApp(inner) = &e.node {
        if matches!(inner.node, Expr::OpApp(..)) {
            let new = Located::new(e.span, Expr::NegApp(Box::new(add_paren((**inner).clone()))));
            let rendered = show_expr(&new);
            let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(e.span), subts: vec![], orig: rendered.clone() };
            out.push(ctx.raw_idea(Severity::Suggestion, "Parenthesize unary negation", e.span, show_expr(e), Some(rendered), vec![], vec![r]));
        }
    }
}

pub fn negation_hint(ctx: &Ctx, d: &LDecl) -> Vec<Idea> {
    if !ctx.want(want::NEGATION) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for_each_decl_expr(d, |top| {
        visit_universe_expr(top, |e| negation_node(ctx, e, &mut out));
    });
    out
}
