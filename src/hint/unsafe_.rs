//! `Hint.Unsafe`: `unsafePerformIO` globals without NOINLINE.

use super::{rspan, Ctx};
use crate::ast::*;
use crate::config::Severity;
use crate::hs::{is_dol, is_dot};
use crate::idea::{Idea, Refactoring};
use crate::pretty::ppr::{ppr_prefix_occ, show, show_decl};

fn is_unsafe_fun(e: &LExpr) -> bool {
    match &e.node {
        Expr::Var(n) => n.node.qual.is_none() && !n.node.exact && n.node.occ == "unsafePerformIO",
        Expr::OpApp(l, op, _) if is_dot(op) => is_unsafe_fun(l),
        _ => false,
    }
}

fn is_unsafe_app(e: &LExpr) -> bool {
    match &e.node {
        Expr::OpApp(l, op, _) if is_dol(op) => is_unsafe_fun(l),
        Expr::App(x, _) => is_unsafe_fun(x),
        _ => false,
    }
}

fn prevents_inlining(p: &InlinePragma) -> bool {
    (p.kind == InlineSpec::NoInline && !p.conlike && matches!(p.activation, Activation::Always | Activation::Never)) || p.kind == InlineSpec::Opaque
}

pub fn no_inline_names(m: &Module) -> Vec<String> {
    m.decls
        .iter()
        .filter_map(|d| match &d.node {
            Decl::Sig(Sig::InlineSig(n, p)) if n.node.qual.is_none() && !n.node.exact && prevents_inlining(p) => Some(n.node.occ.to_string()),
            _ => None,
        })
        .collect()
}

pub fn unsafe_hint(ctx: &Ctx, noinline: &[String], d: &LDecl) -> Vec<Idea> {
    let Decl::Val(Bind::Fun { id, matches }) = &d.node else { return vec![] };
    if id.node.qual.is_some() || id.node.exact || matches.origin != Origin::FromSource || matches.alts.node.len() != 1 {
        return vec![];
    }
    if !matches.alts.node[0].node.pats.node.is_empty() {
        return vec![];
    }
    let mut found = false;
    struct V<'b>(&'b mut bool);
    impl<'a> crate::visit::Visitor<'a> for V<'_> {
        fn visit_expr(&mut self, e: &'a LExpr) {
            if is_unsafe_app(e) {
                *self.0 = true;
            }
        }
    }
    crate::visit::walk_mg(&mut V(&mut found), matches);
    if !found || noinline.iter().any(|n| n == id.node.occ.as_str()) {
        return vec![];
    }
    if !ctx.wanted(Severity::Warning, "Missing NOINLINE pragma") {
        return vec![];
    }
    let pragma = format!("{{-# NOINLINE {} #-}}", show(&ppr_prefix_occ(&id.node)));
    let text = show_decl(d);
    let r = Refactoring::InsertComment { pos: rspan(d.span), new: pragma.clone() };
    vec![ctx.raw_idea(Severity::Warning, "Missing NOINLINE pragma", d.span, text.clone(), Some(format!("{}\n{}", pragma, text)), vec![], vec![r])]
}
