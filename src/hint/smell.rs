//! `Hint.Smell`: long functions, long type lists, many arguments and many
//! imports, when the configuration sets limits.

use super::Ctx;
use crate::ast::*;
use crate::config::{Setting, Severity, SmellType};
use crate::hs::universe_type;
use crate::idea::Idea;
use crate::pretty::ppr::{ctx_of, ppr_grhs, ppr_import, show, show_decl};
use crate::span::Span;
use rustc_hash::FxHashMap;

pub fn smells(settings: &[Setting]) -> FxHashMap<SmellType, i64> {
    let mut m = FxHashMap::default();
    for s in settings {
        if let Setting::Smell(t, n) = s {
            m.insert(*t, *n);
        }
    }
    m
}

fn span_length(s: Span) -> i64 {
    if s.is_real() { s.el as i64 - s.sl as i64 + 1 } else { -1 }
}

fn decl_spans(ctx: &Ctx, d_span: Span, b: &Bind, whole: &dyn Fn() -> String, out: &mut Vec<(Span, Idea)>) {
    let Bind::Fun { matches, .. } = b else { return };
    if matches.origin == Origin::FromSource && matches.alts.node.len() == 1 && matches.alts.node[0].node.grhss.grhss.len() == 1 {
        let m = &matches.alts.node[0].node;
        let g = &m.grhss.grhss[0];
        if !matches!(g.node.body.node, Expr::RecordCon(..)) {
            let l = g.node.body.span;
            let from = show(&ppr_grhs(ctx_of(&m.ctxt), &g.node));
            out.push((l, ctx.raw_idea(Severity::Warning, "Long function", l, from, None, vec![], vec![])));
        }
        if let LocalBinds::Val(_, bs, _) = &m.grhss.binds {
            for x in bs {
                let text = || show(&crate::pretty::ppr::ppr_bind(&x.node));
                decl_spans(ctx, x.span, &x.node, &text, out);
            }
        }
        return;
    }
    let text = whole();
    out.push((d_span, ctx.raw_idea(Severity::Warning, "Long function", d_span, text.clone(), Some(text), vec![], vec![])));
}

fn count_function_args(t: &Type) -> i64 {
    match t {
        Type::Fun(_, _, r) => 1 + count_function_args(&r.node),
        Type::Par(x) => count_function_args(&x.node),
        _ => 0,
    }
}

pub fn smell_hint(ctx: &Ctx, sm: &FxHashMap<SmellType, i64>, d: &LDecl) -> Vec<Idea> {
    let mut out = Vec::new();
    if let Some(n) = sm.get(&SmellType::LongFunctions) {
        if let Decl::Val(b) = &d.node {
            let mut spans = Vec::new();
            let whole = || show_decl(d);
            decl_spans(ctx, d.span, b, &whole, &mut spans);
            if let Some((_, mut i)) = spans.into_iter().find(|(s, _)| span_length(*s) >= *n) {
                i.to = None;
                out.push(i);
            }
        }
    }
    let sig_ty = |d: &LDecl| -> Option<LType> {
        match &d.node {
            Decl::Sig(Sig::TypeSig(_, t)) => Some(t.node.body.clone()),
            _ => None,
        }
    };
    if let Some(n) = sm.get(&SmellType::LongTypeLists) {
        if let Some(t) = sig_ty(d) {
            let long = universe_type(&t).into_iter().any(|x| matches!(&x.node, Type::ExplicitList(Promoted::IsPromoted, xs) if xs.len() as i64 >= *n));
            if long {
                out.push(ctx.raw_idea(Severity::Warning, "Long type list", d.span, show_decl(d), None, vec![], vec![]));
            }
        }
    }
    if let Some(n) = sm.get(&SmellType::ManyArgFunctions) {
        if let Some(t) = sig_ty(d) {
            if universe_type(&t).into_iter().any(|x| count_function_args(&x.node) >= *n) {
                out.push(ctx.raw_idea(Severity::Warning, "Many arg function", d.span, show_decl(d), None, vec![], vec![]));
            }
        }
    }
    out
}

pub fn smell_module_hint(ctx: &Ctx, sm: &FxHashMap<SmellType, i64>) -> Vec<Idea> {
    let mut out = Vec::new();
    let imports = &ctx.m.module.imports;
    if let Some(n) = sm.get(&SmellType::ManyImports) {
        if imports.len() as i64 >= *n && !imports.is_empty() {
            let span = imports.iter().skip(1).fold(imports[0].span, |a, b| a.combine(b.span));
            let text: String = imports.iter().map(|i| format!("{}\n", show(&ppr_import(&i.node)).trim_start())).collect();
            out.push(ctx.raw_idea(Severity::Warning, "Many imports", span, text, None, vec![], vec![]));
        }
    }
    if let Some(limit) = sm.get(&SmellType::ManyExplicitImports) {
        for i in imports {
            if let Some((ImportListKind::Exactly, names)) = &i.node.list {
                if names.node.len() as i64 >= *limit {
                    let text = show(&ppr_import(&i.node)).trim_start().to_string();
                    out.push(ctx.raw_idea(Severity::Warning, "Too many explicit imports", i.span, text, None, vec![], vec![]));
                }
            }
        }
    }
    out
}
