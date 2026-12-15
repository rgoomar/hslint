//! `Hint.List`: list literals, `:`, and list comprehensions.

use super::lambda::subst_vars;
use super::{rspan, want, Ctx};
use crate::ast::*;
use crate::config::Severity;
use crate::freevars::{all_vars_stmt, pvars};
use crate::hs::*;
use crate::idea::{Idea, RSpan, RType, Refactoring};
use crate::pretty::ppr::{show_expr, show_pat, show_type};
use crate::visit::{walk_type_mut, MutVisitor, Visitor};

fn is_append(e: &LExpr) -> bool {
    matches!(view_app2(e), Some((op, _, _)) if var_to_str(op) == "++")
}

type Check = (LExpr, Vec<(String, RSpan)>, String);

/// `useCons`
fn use_cons(b: bool, x: &LExpr) -> Option<Check> {
    if b {
        return None;
    }
    let (op, l, y) = view_app2(x)?;
    if var_to_str(op) != "++" || is_append(y) {
        return None;
    }
    let (new_x, tpl_x, span_x) = match &l.node {
        Expr::ExplicitList(xs) if xs.len() == 1 => {
            let e = &xs[0];
            if is_atom(e) || is_app(e) {
                (e.clone(), str_to_var("x"), rspan(e.span))
            } else {
                (add_paren(e.clone()), add_paren(str_to_var("x")), rspan(e.span))
            }
        }
        _ => return None,
    };
    let cons = || noloc(Expr::Var(noloc(RdrName::exact(":", NameSpace::Data))));
    let gen_ = |a: LExpr, b: LExpr| op_app(a, cons(), b);
    let res = gen_(new_x, y.clone());
    let tpl = show_expr(&gen_(tpl_x, str_to_var("xs")));
    Some((res, vec![("x".into(), span_x), ("xs".into(), rspan(y.span))], tpl))
}

/// `useList`
fn use_list(x: &LExpr) -> Option<Check> {
    // Fast bail-out: must start with `a : b`
    let (c, _, _) = view_app2(x)?;
    if var_to_str(c) != ":" {
        return None;
    }
    // Check chain ends in `[]` before allocating anything
    let mut cur = x;
    loop {
        if var_to_str(cur) == "[]" {
            break;
        }
        let (c, _, b) = view_app2(cur)?;
        if var_to_str(c) != ":" {
            return None;
        }
        cur = b;
    }
    fn f(first: bool, cs: &mut dyn Iterator<Item = String>, x: &LExpr) -> Option<Vec<(LExpr, (String, LExpr))>> {
        if var_to_str(x) == "[]" {
            return if first { None } else { Some(vec![]) };
        }
        if let Some((c, a, b)) = view_app2(x) {
            if var_to_str(c) == ":" {
                let ident = cs.next()?;
                let v = Located::new(a.span, str_to_var(&ident).node);
                let mut rest = f(false, cs, b)?;
                rest.insert(0, (a.clone(), (ident, v)));
                return Some(rest);
            }
        }
        None
    }
    let mut cs = subst_vars();
    let pairs = f(true, &mut cs, x)?;
    let e: Vec<LExpr> = pairs.iter().map(|p| p.0.clone()).collect();
    let subts: Vec<(String, RSpan)> = pairs.iter().map(|p| (p.1 .0.clone(), rspan(p.1 .1.span))).collect();
    let tpl = show_expr(&noloc(Expr::ExplicitList(pairs.iter().map(|p| p.1 .1.clone()).collect())));
    Some((noloc(Expr::ExplicitList(e)), subts, tpl))
}

/// `listExp`
fn list_exp(ctx: &Ctx, overloaded_lists: bool, b: bool, x: &LExpr, out: &mut Vec<Idea>) {
    let x = from_paren(x);
    let mut res: Option<(&str, Check)> = use_cons(b, x).map(|c| ("Use :", c));
    if res.is_none() && !overloaded_lists {
        res = use_list(x).map(|c| ("Use list literal", c));
    }
    match res {
        Some((name, (x2, subts, temp))) => {
            let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(x.span), subts, orig: temp };
            out.push(ctx.raw_idea(Severity::Suggestion, name, x.span, show_expr(x), Some(show_expr(&x2)), vec![], vec![r]));
        }
        None => {
            let ap = is_append(x);
            for_each_expr_child(x, |c| list_exp(ctx, overloaded_lists, ap, c, out));
        }
    }
}

fn pat_to_str(p: &LPat) -> &str {
    match &p.node {
        Pat::Con(n, ConPatDetails::Prefix(ts, args)) if ts.is_empty() && args.is_empty() => {
            let s = n.node.occ.as_str();
            if s == "True" || s == "False" || s == "[]" {
                s
            } else {
                ""
            }
        }
        _ => "",
    }
}

/// `usePList`
fn use_plist(x: &LPat) -> Option<(LPat, Vec<(String, RSpan)>, String)> {
    // Fast bail-out: must start with `a : b`
    let (":", args) = view_papp(x)? else { return None };
    if args.len() != 2 {
        return None;
    }
    let mut cur = args[1];
    loop {
        if pat_to_str(cur) == "[]" {
            break;
        }
        let (":", a) = view_papp(cur)? else { return None };
        if a.len() != 2 {
            return None;
        }
        cur = a[1];
    }
    fn f(first: bool, cs: &mut dyn Iterator<Item = String>, x: &LPat) -> Option<Vec<(LPat, (String, crate::span::Span), LPat)>> {
        if pat_to_str(x) == "[]" {
            return if first { None } else { Some(vec![]) };
        }
        if let Some((":", args)) = view_papp(x) {
            if args.len() == 2 {
                let ident = cs.next()?;
                let a = args[0];
                let v = noloc(Pat::Var(noloc(RdrName::var(&ident))));
                let mut rest = f(false, cs, args[1])?;
                rest.insert(0, (a.clone(), (ident, a.span), v));
                return Some(rest);
            }
        }
        None
    }
    let mut cs = subst_vars();
    let items = f(true, &mut cs, x)?;
    let e: Vec<LPat> = items.iter().map(|i| i.0.clone()).collect();
    let subts = items.iter().map(|i| (i.1 .0.clone(), rspan(i.1 .1))).collect();
    let tpl = show_pat(&noloc(Pat::List(items.iter().map(|i| i.2.clone()).collect())));
    Some((noloc(Pat::List(e)), subts, tpl))
}

/// `listPat`
fn list_pat(ctx: &Ctx, x: &LPat, out: &mut Vec<Idea>) {
    match use_plist(x) {
        Some((x2, subts, temp)) => {
            let r = Refactoring::Replace { rtype: RType::Pattern, pos: rspan(x.span), subts, orig: temp };
            out.push(ctx.raw_idea(Severity::Suggestion, "Use list literal pattern", x.span, show_pat(x), Some(show_pat(&x2)), vec![], vec![r]));
        }
        None => {
            for_each_pat_child(x, |c| list_pat(ctx, c, out));
        }
    }
}

fn is_list_char(t: &LType) -> bool {
    match &t.node {
        Type::List(inner) => {
            matches!(&inner.node, Type::TyVar(Promoted::NotPromoted, n) if n.node.qual.is_none() && !n.node.exact && n.node.occ == "Char")
        }
        _ => false,
    }
}

fn type_string() -> LType {
    noloc(Type::TyVar(Promoted::NotPromoted, noloc(RdrName::var("String"))))
}

/// `stringType`: `[Char]` as `String`.
fn string_type(ctx: &Ctx, d: &LDecl, out: &mut Vec<Idea>) {
    if !ctx.want(want::USE_STRING) {
        return;
    }
    let tys: Vec<&LType> = match &d.node {
        Decl::Inst(InstDecl::ClsInst(ci)) => {
            struct C<'a>(Vec<&'a LType>);
            impl<'a> Visitor<'a> for C<'a> {
                fn visit_type(&mut self, t: &'a LType) {
                    self.0.push(t);
                }
            }
            let mut c = C(Vec::new());
            for b in &ci.binds {
                c.visit_bind(b);
            }
            for t in &ci.tyfam_insts {
                crate::visit::walk_tyfam_eqn(&mut c, &t.node.eqn);
            }
            for t in &ci.datafam_insts {
                crate::visit::walk_datafam(&mut c, &t.node);
            }
            c.0
        }
        _ => decl_types(d),
    };
    for e in tys {
        let x = match &e.node {
            Type::Par(i) => &**i,
            _ => e,
        };
        let rs: Vec<Refactoring> = universe_type(x)
            .into_iter()
            .filter(|t| is_list_char(t))
            .map(|t| Refactoring::Replace { rtype: RType::Type, pos: rspan(t.span), subts: vec![], orig: show_type(&type_string()) })
            .collect();
        if rs.is_empty() {
            continue;
        }
        struct T;
        impl MutVisitor for T {
            fn visit_type(&mut self, t: &mut LType) {
                walk_type_mut(self, t);
                if is_list_char(t) {
                    *t = type_string();
                }
            }
        }
        let mut y = x.clone();
        T.visit_type(&mut y);
        out.push(ctx.raw_idea(Severity::Ignore, "Use String", x.span, show_type(x), Some(show_type(&y)), vec![], rs));
    }
}

fn suggest_expr(o: &LExpr, o2: &LExpr) -> Vec<Refactoring> {
    vec![Refactoring::Replace { rtype: RType::Expr, pos: rspan(o.span), subts: vec![], orig: show_expr(o2) }]
}

fn has_pfield_wild(s: &LStmt) -> bool {
    struct V(bool);
    impl<'a> Visitor<'a> for V {
        fn visit_pat(&mut self, p: &'a LPat) {
            if let Pat::Con(_, ConPatDetails::Rec(f)) = &p.node {
                if f.dotdot.is_some() || f.fields.iter().any(|x| x.node.pun || matches!(x.node.rhs.node, Pat::Wild)) {
                    self.0 = true;
                }
            }
            crate::visit::walk_pat(self, p)
        }
    }
    let mut v = V(false);
    v.visit_stmt(s);
    v.0
}

/// `moveGuardsForward`
fn move_guards_forward(xs: &[LStmt]) -> Vec<LStmt> {
    let rev: Vec<LStmt> = xs.iter().rev().cloned().collect();
    fn f(mut guards: Vec<LStmt>, xs: &[LStmt]) -> Vec<LStmt> {
        match xs.first() {
            Some(x) if matches!(x.node, Stmt::Bind(..)) => {
                let Stmt::Bind(p, _) = &x.node else { unreachable!() };
                let blocked = has_pfield_wild(x);
                let pvs = pvars(p);
                let ok = |g: &LStmt| -> bool {
                    if blocked {
                        return false;
                    }
                    let fv = all_vars_stmt(g).free;
                    !pvs.iter().any(|v| fv.contains(v)) && !pvs.contains("pun-right-hand-side")
                };
                let k = guards.iter().take_while(|g| ok(g)).count();
                let stop: Vec<LStmt> = guards.split_off(k);
                let mut out: Vec<LStmt> = stop.into_iter().rev().collect();
                out.push(x.clone());
                out.extend(f(guards, &xs[1..]));
                out
            }
            Some(x) if matches!(x.node, Stmt::Body(_) | Stmt::Let(_)) => {
                guards.insert(0, x.clone());
                f(guards, &xs[1..])
            }
            _ => {
                let mut out: Vec<LStmt> = guards.into_iter().rev().collect();
                out.extend(xs.iter().cloned());
                out
            }
        }
    }
    let mut r = f(vec![], &rev);
    r.reverse();
    r
}

fn list_comp_check_guards(ctx: &Ctx, o: &LExpr, flavour: &DoFlavour, stmts: &[LStmt], out: &mut Vec<Idea>) {
    let Some((e, xs)) = stmts.split_last() else { return };
    if !matches!(e.node, Stmt::Last(_)) {
        return;
    }
    let keep_qualifier = matches!(flavour, DoFlavour::MonadComp);
    let qual_con = |s: &LStmt| -> Option<String> {
        match &s.node {
            Stmt::Body(b) => match &b.node {
                Expr::Var(n) => Some(n.node.occ.to_string()),
                _ => None,
            },
            _ => None,
        }
    };
    let cons: Vec<String> = xs.iter().filter_map(qual_con).collect();
    let mk = |ss: Vec<LStmt>| noloc(Expr::Do(flavour.clone(), noloc(ss), ListAnn::default()));
    let sug = |hint: &str, to: &LExpr| ctx.raw_idea(Severity::Suggestion, hint, o.span, show_expr(o), Some(show_expr(to)), vec![], suggest_expr(o, to));
    if cons.iter().any(|c| c == "False") {
        if !keep_qualifier {
            let o2 = noloc(Expr::ExplicitList(vec![]));
            out.push(sug("Short-circuited list comprehension", &o2));
        }
        return;
    }
    if cons.iter().any(|c| c == "True") {
        let remaining: Vec<LStmt> = xs.iter().filter(|s| qual_con(s).as_deref() != Some("True")).cloned().collect();
        if !keep_qualifier || !remaining.is_empty() {
            let mut ss = remaining;
            ss.push(e.clone());
            out.push(sug("Redundant True guards", &mk(ss)));
        }
        return;
    }
    let ys = move_guards_forward(xs);
    if xs != ys.as_slice() {
        let mut ss = ys;
        ss.push(e.clone());
        out.push(sug("Move guards forward", &mk(ss)));
    }
}

pub(super) fn list_comp(ctx: &Ctx, o: &LExpr, out: &mut Vec<Idea>) {
    match &o.node {
        Expr::Do(fl @ (DoFlavour::ListComp | DoFlavour::MonadComp), stmts, _) => {
            return list_comp_check_guards(ctx, o, fl, &stmts.node, out);
        }
        Expr::Par(_) => return,
        _ => {}
    }
    if let Some((mp, f, x)) = view_app2(o) {
        if let Expr::Do(fl @ (DoFlavour::ListComp | DoFlavour::MonadComp), stmts, _) = &x.node {
            if var_to_str(mp) == "map" {
                let Some((last, init)) = stmts.node.split_last() else { return };
                let Stmt::Last(body) = &last.node else { return };
                let new_last = noloc(Stmt::Last(app(paren(f.clone()), paren(body.clone()))));
                let mut ss = init.to_vec();
                ss.push(new_last);
                let o2 = noloc(Expr::Do(fl.clone(), noloc(ss), ListAnn::default()));
                out.push(ctx.raw_idea(Severity::Suggestion, "Move map inside list comprehension", o.span, show_expr(o), Some(show_expr(&o2)), vec![], suggest_expr(o, &o2)));
            }
        }
    }
}

/// Run `list_exp`, `string_type`, and `list_pat` (skipping `list_comp` which
/// is handled by the fused expression pass).
pub(super) fn list_hint_no_comp(ctx: &Ctx, overloaded_lists: bool, d: &LDecl, out: &mut Vec<Idea>) {
    let want_cons = ctx.want(want::USE_CONS);
    let want_list = !overloaded_lists && ctx.want(want::USE_LIST_LITERAL);
    if want_cons || want_list {
        for_each_decl_expr(d, |e| list_exp(ctx, !want_list, !want_cons, e, out));
    }
    string_type(ctx, d, out);
    if ctx.want(want::USE_LIST_PAT) {
        for_each_decl_pat(d, |p| list_pat(ctx, p, out));
    }
}

pub fn list_hint(ctx: &Ctx, overloaded_lists: bool, d: &LDecl) -> Vec<Idea> {
    let mut out = Vec::new();
    let want_cons = ctx.want(want::USE_CONS);
    let want_list = !overloaded_lists && ctx.want(want::USE_LIST_LITERAL);
    if want_cons || want_list {
        for_each_decl_expr(d, |e| list_exp(ctx, !want_list, !want_cons, e, &mut out));
    }
    string_type(ctx, d, &mut out);
    if ctx.want(want::USE_LIST_PAT) {
        for_each_decl_pat(d, |p| list_pat(ctx, p, &mut out));
    }
    if ctx.want_any(want::SHORT_CIRCUIT_COMP | want::REDUNDANT_TRUE_GUARDS | want::MOVE_GUARDS_FORWARD | want::MOVE_MAP_COMP) {
        for_each_decl_expr(d, |top| {
            visit_universe_expr(top, |e| list_comp(ctx, e, &mut out));
        });
    }
    out
}
