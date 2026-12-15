//! `Hint.Pattern`: guards, redundant patterns and cases.

use super::{rspan, want, Ctx};
use crate::ast::*;
use crate::config::Severity;
use crate::hs::*;
use crate::idea::{Idea, RSpan, RType, Refactoring};
use crate::pretty::ppr::{ppr_bind, ppr_match, show, show_expr, show_pat};
use crate::span::{Span, NO_SPAN};
use crate::visit::{walk_bind, Visitor};
use rustc_hash::FxHashSet;

/// A binding or match with its patterns and right-hand sides (borrowed, zero AST cloning).
enum Kind<'a> {
    /// A pattern binding: the binding, for printing.
    PatBind(&'a MultAnn),
    /// A match of a function binding.
    Match(&'a Match),
}

struct Pattern<'a> {
    span: Span,
    rtype: RType,
    pats: &'a [LPat],
    grhss: &'a GRHSs,
    kind: Kind<'a>,
}

/// Fast check matching `show(&ppr_stmt(s)) == target` for `"otherwise"` and `"True"`.
#[inline]
fn stmt_is_plain_var(s: &LStmt, target: &str) -> bool {
    matches!(&s.node, Stmt::Body(e) if matches!(&e.node, Expr::Var(n) if n.node.qual.is_none() && n.node.occ == target))
}

impl<'a> Pattern<'a> {
    /// The printed binding or match with new patterns and right-hand sides.
    fn render(&self, pats: Vec<LPat>, grhss: GRHSs) -> String {
        match &self.kind {
            Kind::PatBind(m) => show(&ppr_bind(&Bind::Pat { lhs: pats.into_iter().next().unwrap(), mult: (*m).clone(), rhs: grhss })),
            Kind::Match(m) => show(&ppr_match(&Match { ctxt: m.ctxt.clone(), pats: Located::new(m.pats.span, pats), grhss })),
        }
    }
    fn original(&self) -> String {
        match &self.kind {
            Kind::PatBind(m) => show(&ppr_bind(&Bind::Pat { lhs: self.pats[0].clone(), mult: (*m).clone(), rhs: self.grhss.clone() })),
            Kind::Match(m) => show(&ppr_match(m)),
        }
    }
    /// The span of the idea: no location for pattern bindings.
    fn idea_span(&self) -> Span {
        match self.kind {
            Kind::PatBind(_) => NO_SPAN,
            Kind::Match(_) => self.span,
        }
    }
    fn gen_(&self, ctx: &Ctx, msg: &str, pats: Vec<LPat>, grhss: GRHSs, rs: Vec<Refactoring>) -> Option<Idea> {
        if !ctx.wanted(Severity::Suggestion, msg) {
            return None;
        }
        Some(ctx.raw_idea(Severity::Suggestion, msg, self.idea_span(), self.original(), Some(self.render(pats, grhss)), vec![], rs))
    }
}

/// Single pass collecting both `asPattern` bindings and nested `Bind::Pat` LHS
/// pointers (which `noPatBind` replaces with `_` before walking patterns).
fn as_pattern_and_nested_lhs(d: &LDecl) -> (Vec<Pattern<'_>>, FxHashSet<*const LPat>) {
    let mut binds: Vec<&Bind> = Vec::new();
    if let Decl::Val(b) = &d.node {
        binds.push(b);
    }
    struct C<'a> {
        binds: Vec<&'a Bind>,
        nested_pat_lhs: FxHashSet<*const LPat>,
    }
    impl<'a> Visitor<'a> for C<'a> {
        fn visit_bind(&mut self, b: &'a LBind) {
            if let Bind::Pat { lhs, .. } = &b.node {
                self.nested_pat_lhs.insert(lhs as *const LPat);
            }
            self.binds.push(&b.node);
            walk_bind(self, b)
        }
        // declarations in quotes
        fn visit_decl(&mut self, d: &'a LDecl) {
            if let Decl::Val(b) = &d.node {
                self.binds.push(b);
            }
            crate::visit::walk_decl(self, d)
        }
    }
    let mut c = C { binds: Vec::new(), nested_pat_lhs: FxHashSet::default() };
    crate::visit::walk_decl(&mut c, d);
    binds.extend(c.binds);
    let mut out = Vec::new();
    for b in binds {
        match b {
            Bind::Pat { lhs, mult, rhs } => {
                out.push(Pattern { span: d.span, rtype: RType::Bind, pats: std::slice::from_ref(lhs), grhss: rhs, kind: Kind::PatBind(mult) })
            }
            Bind::Fun { matches, .. } => {
                for m in &matches.alts.node {
                    out.push(Pattern { span: m.span, rtype: RType::Match, pats: &m.node.pats.node, grhss: &m.node.grhss, kind: Kind::Match(&m.node) });
                }
            }
            _ => {}
        }
    }
    (out, c.nested_pat_lhs)
}

/// Count how many guards `as_guards(e)` would produce without cloning.
#[inline]
fn as_guards_len(mut e: &LExpr) -> usize {
    let mut n = 1;
    loop {
        match &e.node {
            Expr::Par(x) => e = x,
            Expr::If(_, _, c) => {
                n += 1;
                e = c;
            }
            _ => return n,
        }
    }
}

fn as_guards(e: &LExpr) -> Vec<(LExpr, LExpr)> {
    match &e.node {
        Expr::Par(x) => as_guards(x),
        Expr::If(a, b, c) => {
            let mut v = vec![((**a).clone(), (**b).clone())];
            v.extend(as_guards(c));
            v
        }
        _ => vec![(str_to_var("otherwise"), e.clone())],
    }
}

fn mk_guard(a: LExpr, b: LExpr) -> LGRHS {
    let g = noloc(Stmt::Body(a));
    noloc(GRHS { guards: vec![g], body: b })
}

/// `mkTemplate`
fn mk_template<T>(c: &str, ps: &[Located<T>]) -> Vec<Result<(String, RSpan), usize>> {
    ps.iter()
        .zip('1'..='9')
        .enumerate()
        .map(|(i, (p, v))| if !p.span.is_real() { Err(i) } else { Ok((format!("{}{}", c, v), rspan(p.span))) })
        .collect()
}

fn hints(ctx: &Ctx, p: &Pattern, out: &mut Vec<Idea>) {
    let g = p.grhss;
    // Use guards
    if g.grhss.len() == 1 && g.grhss[0].node.guards.is_empty() {
        let bod = &g.grhss[0].node.body;
        if as_guards_len(bod) > 2 {
            if ctx.wanted(Severity::Suggestion, "Use guards") {
                let raw = as_guards(bod);
                let guards: Vec<LGRHS> = raw.iter().map(|(a, b)| mk_guard(a.clone(), b.clone())).collect();
                let lhs: Vec<LExpr> = raw.iter().map(|x| x.0.clone()).collect();
                let rhs: Vec<LExpr> = raw.iter().map(|x| x.1.clone()).collect();
                let pat_subts: Vec<Result<(String, RSpan), usize>> = if p.pats.len() == 1 { vec![Err(0)] } else { mk_template("p100", p.pats) };
                let guard_subts = mk_template("g100", &lhs);
                let expr_subts = mk_template("e100", &rhs);
                let to_e = |r: &Result<(String, RSpan), usize>, xs: &[LExpr]| match r {
                    Ok((v, _)) => str_to_var(v),
                    Err(i) => xs[*i].clone(),
                };
                let template_guards: Vec<LGRHS> =
                    guard_subts.iter().zip(expr_subts.iter()).map(|(a, b)| mk_guard(to_e(a, &lhs), to_e(b, &rhs))).collect();
                let tpats: Vec<LPat> = pat_subts
                    .iter()
                    .map(|r| match r {
                        Ok((v, _)) => str_to_pat(v),
                        Err(i) => p.pats[*i].clone(),
                    })
                    .collect();
                let template = p.render(tpats, GRHSs { grhss: template_guards, binds: g.binds.clone(), ann: ListAnn::default() });
                let mut subts = Vec::new();
                for r in pat_subts.iter().chain(guard_subts.iter()).chain(expr_subts.iter()) {
                    if let Ok(x) = r {
                        subts.push(x.clone());
                    }
                }
                let r = Refactoring::Replace { rtype: p.rtype, pos: rspan(p.span), subts, orig: template };
                let new = GRHSs { grhss: guards, binds: g.binds.clone(), ann: ListAnn::default() };
                out.extend(p.gen_(ctx, "Use guards", p.pats.to_vec(), new, vec![r]));
            }
            return;
        }
    }
    // Redundant guard
    if g.grhss.len() == 1 && g.grhss[0].node.guards.len() == 1 {
        let test = &g.grhss[0].node.guards[0];
        if stmt_is_plain_var(test, "otherwise") || stmt_is_plain_var(test, "True") {
            if ctx.wanted(Severity::Suggestion, "Redundant guard") {
                let new = GRHSs {
                    grhss: vec![noloc(GRHS { guards: vec![], body: g.grhss[0].node.body.clone() })],
                    binds: g.binds.clone(),
                    ann: g.ann,
                };
                let r = Refactoring::Delete { rtype: RType::Stmt, pos: rspan(test.span) };
                out.extend(p.gen_(ctx, "Redundant guard", p.pats.to_vec(), new, vec![r]));
            }
            return;
        }
    }
    // Redundant where
    let empty_where = match &g.binds {
        LocalBinds::Val(_, bs, _) => bs.is_empty(),
        LocalBinds::IP(_, bs) => bs.is_empty(),
        LocalBinds::Empty => false,
    };
    if empty_where {
        if ctx.wanted(Severity::Suggestion, "Redundant where") {
            let sp = if p.span.is_real() {
                let mut s = p.span;
                s.sl = s.el;
                s.sc = s.ec.saturating_sub(5);
                s
            } else {
                NO_SPAN
            };
            out.push(ctx.raw_idea(Severity::Suggestion, "Redundant where", sp, "where".to_string(), Some(String::new()), vec![], vec![]));
        }
        return;
    }
    // Use otherwise
    if let Some(last) = g.grhss.last() {
        if last.node.guards.len() == 1 {
            let test = &last.node.guards[0];
            if stmt_is_plain_var(test, "True") && ctx.wanted(Severity::Suggestion, "Use otherwise") {
                let mut gs: Vec<LGRHS> = g.grhss[..g.grhss.len() - 1].to_vec();
                gs.push(noloc(GRHS { guards: vec![noloc(Stmt::Body(str_to_var("otherwise")))], body: last.node.body.clone() }));
                let new = GRHSs { grhss: gs, binds: g.binds.clone(), ann: g.ann };
                let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(test.span), subts: vec![], orig: "otherwise".into() };
                out.extend(p.gen_(ctx, "Use otherwise", p.pats.to_vec(), new, vec![r]));
            }
        }
    }
}

fn warn_p(ctx: &Ctx, hint: &str, o: &LPat, to: &LPat, rs: Vec<Refactoring>) -> Option<Idea> {
    if !ctx.wanted(Severity::Warning, hint) {
        return None;
    }
    Some(ctx.raw_idea(Severity::Warning, hint, o.span, show_pat(o), Some(show_pat(to)), vec![], rs))
}

/// `patHint lang strict`
fn pat_hint(ctx: &Ctx, lang: bool, strict: bool, o: &LPat, out: &mut Vec<Idea>) {
    match &o.node {
        Pat::Con(name, ConPatDetails::Prefix(_, args))
            if con_pat_value_args(args).count() >= 3 && con_pat_value_args(args).all(|a| matches!(a.node, Pat::Wild)) =>
        {
            if ctx.wanted(Severity::Suggestion, "Use record patterns") {
                let new = noloc(Pat::Con(name.clone(), ConPatDetails::Rec(RecFields { fields: vec![], dotdot: None })));
                let shown = show_pat(&new);
                let r = Refactoring::Replace { rtype: RType::Pattern, pos: rspan(o.span), subts: vec![], orig: shown.clone() };
                out.push(ctx.raw_idea(Severity::Suggestion, "Use record patterns", o.span, show_pat(o), Some(shown), vec![], vec![r]));
            }
        }
        Pat::Var(n) if n.node.occ == "otherwise" => {
            out.extend(warn_p(ctx, "Used otherwise as a pattern", o, &noloc(Pat::Wild), vec![]));
        }
        Pat::Bang(pat) if strict && redundant_bang(&pat.node) => {
            if ctx.wanted(Severity::Warning, "Redundant bang pattern") {
                let r = Refactoring::Replace { rtype: RType::Pattern, pos: rspan(o.span), subts: vec![("x".into(), rspan(pat.span))], orig: "x".into() };
                out.extend(warn_p(ctx, "Redundant bang pattern", o, &noloc(pat.node.clone()), vec![r]));
            }
        }
        Pat::Lazy(pat) if !lang && redundant_lazy(&pat.node) => {
            if ctx.wanted(Severity::Warning, "Redundant irrefutable pattern") {
                let r = Refactoring::Replace { rtype: RType::Pattern, pos: rspan(o.span), subts: vec![("x".into(), rspan(pat.span))], orig: "x".into() };
                out.extend(warn_p(ctx, "Redundant irrefutable pattern", o, &noloc(pat.node.clone()), vec![r]));
            }
        }
        Pat::As(v, inner) if matches!(inner.node, Pat::Wild) => {
            if ctx.wanted(Severity::Warning, "Redundant as-pattern") {
                let r = Refactoring::Replace { rtype: RType::Pattern, pos: rspan(o.span), subts: vec![], orig: v.node.occ.to_string() };
                let i = ctx.raw_idea(
                    Severity::Warning,
                    "Redundant as-pattern",
                    o.span,
                    show_pat(o),
                    Some(crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(&v.node))),
                    vec![],
                    vec![r],
                );
                out.push(i);
            }
        }
        _ => {}
    }
}

fn redundant_bang(p: &Pat) -> bool {
    match p {
        Pat::Par(x) | Pat::As(_, x) => redundant_bang(&x.node),
        Pat::Lit(_) | Pat::NPat(..) | Pat::Con(..) | Pat::Tuple(..) | Pat::List(_) => true,
        Pat::Sig(x, _) => redundant_bang(&x.node),
        _ => false,
    }
}

fn redundant_lazy(p: &Pat) -> bool {
    match p {
        Pat::Par(x) | Pat::As(_, x) => redundant_lazy(&x.node),
        Pat::Wild | Pat::Var(_) => true,
        _ => false,
    }
}

/// `expHint`: `case x of _ -> e` and `case x of y -> e`.
pub(super) fn exp_hint(ctx: &Ctx, o: &LExpr, out: &mut Vec<Idea>) {
    let Expr::Case(scrut, mg) = &o.node else { return };
    if mg.origin != Origin::FromSource || mg.alts.node.len() != 1 {
        return;
    }
    let m = &mg.alts.node[0].node;
    if m.ctxt != MatchContext::CaseAlt || m.pats.node.len() != 1 || m.grhss.grhss.len() != 1 || !m.grhss.grhss[0].node.guards.is_empty() {
        return;
    }
    if !matches!(m.grhss.binds, LocalBinds::Empty) {
        return;
    }
    let e = &m.grhss.grhss[0].node.body;
    let ok = match &m.pats.node[0].node {
        Pat::Wild => true,
        Pat::Var(y) => matches!(&scrut.node, Expr::Var(x) if x.node.occ == y.node.occ),
        _ => false,
    };
    if ok && ctx.wanted(Severity::Suggestion, "Redundant case") {
        let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(o.span), subts: vec![("x".into(), rspan(e.span))], orig: "x".into() };
        out.push(ctx.raw_idea(Severity::Suggestion, "Redundant case", o.span, show_expr(o), Some(show_expr(e)), vec![], vec![r]));
    }
}

fn visit_pat_skipping<'a>(p: &'a LPat, skip: &FxHashSet<*const LPat>, f: &mut impl FnMut(&'a LPat)) {
    if !skip.is_empty() && skip.contains(&(p as *const LPat)) {
        return;
    }
    f(p);
    for_each_pat_child(p, |c| visit_pat_skipping(c, skip, f));
}

pub(super) fn pattern_hint_no_exp(ctx: &Ctx, env: &super::ModEnv, d: &LDecl, out: &mut Vec<Idea>) {
    let strict = env.strict;
    let (pats, skip) = as_pattern_and_nested_lhs(d);
    for p in &pats {
        hints(ctx, p, out);
    }
    if ctx.want_any(want::USE_RECORD_PATS | want::USED_OTHERWISE_PAT | want::REDUNDANT_BANG_PAT | want::REDUNDANT_LAZY_PAT | want::REDUNDANT_AS_PAT) {
        for p in &pats {
            if let Kind::PatBind(_) = p.kind {
                pat_hint(ctx, strict, false, &p.pats[0], out);
            }
        }
        for_each_decl_pat(d, |top| {
            visit_pat_skipping(top, &skip, &mut |p| {
                pat_hint(ctx, strict, true, p, out);
            });
        });
    }
}

pub fn pattern_hint(ctx: &Ctx, env: &super::ModEnv, d: &LDecl) -> Vec<Idea> {
    let mut out = Vec::new();
    let strict = env.strict;
    let (pats, skip) = as_pattern_and_nested_lhs(d);
    for p in &pats {
        hints(ctx, p, &mut out);
    }
    if ctx.want_any(want::USE_RECORD_PATS | want::USED_OTHERWISE_PAT | want::REDUNDANT_BANG_PAT | want::REDUNDANT_LAZY_PAT | want::REDUNDANT_AS_PAT) {
        for p in &pats {
            if let Kind::PatBind(_) = p.kind {
                pat_hint(ctx, strict, false, &p.pats[0], &mut out);
            }
        }
        for_each_decl_pat(d, |top| {
            visit_pat_skipping(top, &skip, &mut |p| {
                pat_hint(ctx, strict, true, p, &mut out);
            });
        });
    }
    if ctx.want(want::REDUNDANT_CASE) {
        for_each_decl_expr(d, |e| {
            visit_universe_expr(e, |x| exp_hint(ctx, x, &mut out));
        });
    }
    out
}
