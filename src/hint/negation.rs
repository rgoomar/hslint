//! `Hint.Negation`: `- x + y` is `(- x) + y`, so bracket the operand.

use super::{rspan, Ctx};
use crate::ast::*;
use crate::config::Severity;
use crate::hs::{add_paren, decl_exprs, universe_expr};
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::ppr::show_expr;

pub fn negation_hint(ctx: &Ctx, d: &LDecl) -> Vec<Idea> {
    let mut out = Vec::new();
    for top in decl_exprs(d) {
        for e in universe_expr(top) {
            if let Expr::NegApp(inner) = &e.node {
                if matches!(inner.node, Expr::OpApp(..)) {
                    let new = Located::new(e.span, Expr::NegApp(Box::new(add_paren((**inner).clone()))));
                    let rendered = show_expr(&new);
                    let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(e.span), subts: vec![], orig: rendered.clone() };
                    out.push(ctx.raw_idea(Severity::Suggestion, "Parenthesize unary negation", e.span, show_expr(e), Some(rendered), vec![], vec![r]));
                }
            }
        }
    }
    out
}
