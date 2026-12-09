//! The rules from the configuration files: a port of HLint's `Hint.Match`
//! and `Hint.Match.Index`.

use super::{rspan, Ctx};
use crate::ast::*;
use crate::config::{is_unify_var, HintRule, Note};
use crate::freevars::vars;
use crate::hs::*;
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::ppr::show_expr;
use crate::scope::{scope_match, scope_move, Scope};
use crate::span::{Str, NO_SPAN};
use crate::unify::{substitute, unify_exp, valid_subst, Subst, E};
use crate::visit::{walk_expr_mut, walk_pat_mut, walk_type_mut, MutVisitor, Visitor};
use std::collections::{HashMap, HashSet};

/// Strip the locations of a rule, as `stripLocs` does.
struct StripLocs;
impl MutVisitor for StripLocs {
    fn visit_expr(&mut self, e: &mut LExpr) {
        e.span = NO_SPAN;
        if let Expr::Var(n) = &mut e.node {
            n.span = NO_SPAN;
        }
        walk_expr_mut(self, e)
    }
    fn visit_pat(&mut self, p: &mut LPat) {
        p.span = NO_SPAN;
        walk_pat_mut(self, p)
    }
    fn visit_type(&mut self, t: &mut LType) {
        t.span = NO_SPAN;
        walk_type_mut(self, t)
    }
}

fn strip(mut e: LExpr) -> LExpr {
    StripLocs.visit_expr(&mut e);
    e
}

/// The index of the constructor at the root of an expression.
pub fn ctor_index(e: &Expr) -> u8 {
    match e {
        Expr::Var(_) => 0,
        Expr::UnboundVar(_) => 1,
        Expr::OverLabel(..) => 2,
        Expr::IPVar(_) => 3,
        Expr::OverLit(_) => 4,
        Expr::Lit(_) => 5,
        Expr::Lam(..) => 6,
        Expr::App(..) => 7,
        Expr::AppType(..) => 8,
        Expr::OpApp(..) => 9,
        Expr::NegApp(_) => 10,
        Expr::Par(_) => 11,
        Expr::SectionL(..) => 12,
        Expr::SectionR(..) => 13,
        Expr::ExplicitTuple(..) => 14,
        Expr::ExplicitSum(..) => 15,
        Expr::Case(..) => 16,
        Expr::If(..) => 17,
        Expr::MultiIf(_) => 18,
        Expr::Let(..) => 19,
        Expr::Do(..) => 20,
        Expr::ExplicitList(_) => 21,
        Expr::RecordCon(..) => 22,
        Expr::RecordUpd(..) => 23,
        Expr::GetField(..) => 24,
        Expr::Projection(_) => 25,
        Expr::ExprWithTySig(..) => 26,
        Expr::ArithSeq(_) => 27,
        Expr::TypedBracket(_) => 28,
        Expr::UntypedBracket(_) => 29,
        Expr::TypedSplice(_) => 30,
        Expr::UntypedSplice(_) => 31,
        Expr::Proc(..) => 32,
        Expr::Static(_) => 33,
        Expr::PragE(..) => 34,
        Expr::EmbTy(_) => 35,
        Expr::ForAll(..) => 36,
        Expr::Qual(..) => 37,
        Expr::FunArr(..) => 38,
        Expr::PAs(..) => 39,
        Expr::PLazy(_) => 40,
        Expr::PBang(_) => 41,
        Expr::PView(..) => 38,
        Expr::POr(_) => 43,
        Expr::PTypeAbs(_) => 44,
        Expr::PArrApp(..) => 45,
        Expr::PArrForm(..) => 46,
        Expr::PBoxedSum(..) => 47,
    }
}

const NUM_TAGS: usize = 48;
const APP_TAG: u8 = 7;
const OP_TAG: u8 = 9;

pub static STATS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

pub struct Matcher {
    rules: Vec<HintRule>,
    name_ids: HashMap<Str, u32>,
    /// For each name id, the rules anchored on it with their required names.
    by_anchor: HashMap<u32, Vec<(usize, Vec<u32>)>>,
    root_of: Vec<Option<u8>>,
    /// For each root constructor, the rules that require no names and may
    /// match it.
    unanchored_by_root: Vec<Vec<usize>>,
}

/// `requiredNames`
fn required_names(lhs: &LExpr) -> Vec<Str> {
    universe_expr(lhs)
        .into_iter()
        .filter_map(|e| match &e.node {
            Expr::Var(n) if !is_unify_var(&n.node.occ) => Some(n.node.occ.clone()),
            _ => None,
        })
        .collect()
}

fn root_constructor(lhs: &LExpr) -> Option<u8> {
    match &lhs.node {
        Expr::Var(n) if is_unify_var(&n.node.occ) => None,
        e => Some(ctor_index(e)),
    }
}

impl Matcher {
    pub fn new(rules: &[HintRule]) -> Matcher {
        let rules: Vec<HintRule> = rules.iter().flat_map(read_rule).collect();
        let mut name_ids: HashMap<Str, u32> = HashMap::new();
        let mut required: Vec<Vec<u32>> = Vec::new();
        for r in &rules {
            let mut ids: Vec<u32> = required_names(&r.lhs)
                .into_iter()
                .map(|n| {
                    let k = name_ids.len() as u32;
                    *name_ids.entry(n).or_insert(k)
                })
                .collect();
            ids.sort();
            ids.dedup();
            required.push(ids);
        }
        let mut count: HashMap<u32, usize> = HashMap::new();
        for ns in &required {
            for n in ns {
                *count.entry(*n).or_default() += 1;
            }
        }
        let mut by_anchor: HashMap<u32, Vec<(usize, Vec<u32>)>> = HashMap::new();
        let mut unanchored = Vec::new();
        for (i, ns) in required.iter().enumerate() {
            if ns.is_empty() {
                unanchored.push(i);
            } else {
                let anchor = *ns.iter().min_by_key(|n| (count[*n], **n)).unwrap();
                by_anchor.entry(anchor).or_default().push((i, ns.clone()));
            }
        }
        let root_of: Vec<Option<u8>> = rules.iter().map(|r| root_constructor(&r.lhs)).collect();
        let fits = |i: usize, t: u8| match root_of[i] {
            None => true,
            Some(r) => r == t || (r == APP_TAG && t == OP_TAG),
        };
        let unanchored_by_root = (0..NUM_TAGS as u8).map(|t| unanchored.iter().copied().filter(|i| fits(*i, t)).collect()).collect();
        Matcher { rules, name_ids, by_anchor, root_of, unanchored_by_root }
    }

    fn fits(&self, i: usize, subject_root: u8) -> bool {
        match self.root_of[i] {
            None => true,
            Some(t) => t == subject_root || (t == APP_TAG && subject_root == OP_TAG),
        }
    }

    fn candidates(&self, present: &[u32], root: u8, hits: &mut Vec<usize>) {
        hits.clear();
        for n in present {
            if let Some(rs) = self.by_anchor.get(n) {
                for (i, ns) in rs {
                    if self.fits(*i, root) && ns.iter().all(|x| present.binary_search(x).is_ok()) {
                        hits.push(*i);
                    }
                }
            }
        }
        let un = &self.unanchored_by_root[root as usize];
        if hits.is_empty() {
            hits.extend_from_slice(un);
            return;
        }
        hits.extend_from_slice(un);
        hits.sort_unstable();
    }

    /// `findIdeas`
    pub fn find_ideas(&self, ctx: &Ctx, decl: &LDecl) -> Vec<Idea> {
        if self.rules.is_empty() {
            return vec![];
        }
        let mut out = Vec::new();
        // whether each rule's ideas are reported in this declaration
        let mut wanted: Vec<Option<bool>> = vec![None; self.rules.len()];
        for (name, root) in find_decls(decl) {
            let mut subjects: Vec<(Option<(usize, &LExpr)>, &LExpr, Vec<u32>)> = Vec::new();
            let t0 = std::time::Instant::now();
            self.subjects(None, root, &mut subjects);
            if super::hint_timing() {
                STATS[3].fetch_add(t0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
            }
            let mut cands: Vec<usize> = Vec::new();
            for (parent, x, names) in &subjects {
                let root_idx = ctor_index(&x.node);
                self.candidates(names, root_idx, &mut cands);
                if super::hint_timing() {
                    STATS[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    STATS[1].fetch_add(cands.len() as u64, std::sync::atomic::Ordering::Relaxed);
                    STATS[2].fetch_add(names.len() as u64, std::sync::atomic::Ordering::Relaxed);
                }
                for &i in cands.iter() {
                    let m = &self.rules[i];
                    let w = *wanted[i].get_or_insert_with(|| ctx.wanted(m.severity, &m.name));
                    if !w {
                        continue;
                    }
                    if let Some((y, tpl, notes, subst)) = match_idea(ctx.scope, &name, m, *parent, x) {
                        let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(x.span), subts: subst, orig: show_expr(&tpl) };
                        let mut idea = ctx.raw_idea(m.severity, &m.name, x.span, show_expr(x), Some(show_expr(&y)), vec![], vec![r]);
                        idea.notes = notes;
                        out.push(idea);
                    }
                }
            }
        }
        out
    }

    /// `subjects`: every subexpression in pre-order with the required names
    /// it contains.
    fn subjects<'a>(&self, parent: Option<(usize, &'a LExpr)>, x: &'a LExpr, out: &mut Vec<(Option<(usize, &'a LExpr)>, &'a LExpr, Vec<u32>)>) -> Vec<u32> {
        let pos = out.len();
        out.push((parent, x, Vec::new()));
        let mut names: Vec<u32> = Vec::new();
        if let Expr::Var(n) = &x.node {
            if let Some(id) = self.name_ids.get(&n.node.occ) {
                names.push(*id);
            }
        }
        for (i, c) in expr_children(x).into_iter().enumerate() {
            let cn = self.subjects(Some((i, x)), c, out);
            names.extend(cn);
        }
        names.sort();
        names.dedup();
        out[pos].2 = names.clone();
        names
    }
}

/// `findDecls`
fn find_decls(decl: &LDecl) -> Vec<(String, &LExpr)> {
    match &decl.node {
        Decl::Inst(InstDecl::ClsInst(c)) => {
            let mut out = Vec::new();
            for b in &c.binds {
                let n = bind_name(b).unwrap_or_default();
                for e in bind_exprs(b) {
                    out.push((n.clone(), e));
                }
            }
            out
        }
        Decl::Rule(_) => vec![],
        _ => {
            let n = decl_name(decl).unwrap_or_default();
            decl_exprs(decl).into_iter().map(|e| (n.clone(), e)).collect()
        }
    }
}

struct CollectExprs<'a> {
    out: Vec<&'a LExpr>,
}
impl<'a> Visitor<'a> for CollectExprs<'a> {
    fn visit_expr(&mut self, e: &'a LExpr) {
        self.out.push(e);
    }
}

/// `childrenBi` of a binding.
pub fn bind_exprs(b: &LBind) -> Vec<&LExpr> {
    let mut c = CollectExprs { out: Vec::new() };
    crate::visit::walk_bind(&mut c, b);
    c.out
}

// ---------------------------------------------------------------------
// Reading rules

/// `readRule`: a rule, and its versions in terms of `.`.
fn read_rule(m: &HintRule) -> Vec<HintRule> {
    let lhs = strip(m.lhs.clone());
    let rhs = strip(m.rhs.clone());
    let side = m.side.clone().map(strip);
    let mut out = vec![HintRule { lhs: lhs.clone(), rhs: rhs.clone(), side: side.clone(), ..m.clone() }];
    for (l, v1) in dot_version(&lhs) {
        for (r, v2) in dot_version(&rhs) {
            if v1 != v2 || l.is_empty() || !(l.len() > 1 || r.len() > 1) {
                continue;
            }
            let mut fv = std::collections::HashSet::new();
            if let Some(s) = &side {
                fv.extend(vars(s));
            }
            for e in l.iter().chain(r.iter()) {
                fv.extend(vars(e));
            }
            if fv.contains(&v1) {
                continue;
            }
            let mk = |lhs: LExpr, rhs: LExpr| HintRule { lhs, rhs, side: side.clone(), ..m.clone() };
            if !r.is_empty() {
                out.push(mk(dot_apps(l.clone()), dot_apps(r.clone())));
                let mut l2 = l.clone();
                l2.push(str_to_var(&v1));
                let mut r2 = r.clone();
                r2.push(str_to_var(&v1));
                out.push(mk(dot_apps(l2), dot_apps(r2)));
            } else if l.len() > 1 {
                out.push(mk(dot_apps(l.clone()), str_to_var("id")));
                let mut l2 = l.clone();
                l2.push(str_to_var(&v1));
                out.push(mk(dot_apps(l2), str_to_var(&v1)));
            }
        }
    }
    out
}

/// `dotVersion`
fn dot_version(e: &LExpr) -> Vec<(Vec<LExpr>, String)> {
    if let Some(v) = view_var(e) {
        if is_unify_var(v) {
            return vec![(vec![], v.to_string())];
        }
    }
    match &e.node {
        Expr::App(ls, rs) => dot_version(from_paren(rs))
            .into_iter()
            .map(|(mut xs, v)| {
                xs.insert(0, (**ls).clone());
                (xs, v)
            })
            .collect(),
        Expr::OpApp(x, op, y) => {
            let lsec = add_paren(Located::new(e.span, Expr::SectionL(x.clone(), op.clone())));
            let rsec = add_paren(Located::new(e.span, Expr::SectionR(op.clone(), y.clone())));
            let mut out: Vec<(Vec<LExpr>, String)> = dot_version(y)
                .into_iter()
                .map(|(mut xs, v)| {
                    xs.insert(0, lsec.clone());
                    (xs, v)
                })
                .collect();
            out.extend(dot_version(x).into_iter().map(|(mut xs, v)| {
                xs.insert(0, rsec.clone());
                (xs, v)
            }));
            out
        }
        _ => vec![],
    }
}

/// `usesRebindableSyntax`
pub fn uses_rebindable_syntax(r: &HintRule) -> bool {
    [&r.lhs, &r.rhs].iter().any(|e| universe_expr(e).iter().any(|x| matches!(x.node, Expr::If(..) | Expr::MultiIf(_) | Expr::Do(..))))
}

// ---------------------------------------------------------------------
// Matching

/// `matchIdea`
fn match_idea(
    sb: &Scope,
    decl_name: &str,
    rule: &HintRule,
    parent: Option<(usize, &LExpr)>,
    x: &LExpr,
) -> Option<(LExpr, LExpr, Vec<Note>, Vec<(String, crate::idea::RSpan)>)> {
    let lhs = &rule.lhs;
    let rhs = &rule.rhs;
    let sa = &rule.scope;
    let nm = |a: &RdrName, b: &RdrName| scope_match(sa, a, sb, b);
    let mut eu = Vec::new();
    let extra = unify_exp(&nm, true, lhs, &E::R(x), &mut eu)?;
    let u = valid_subst(&eu)?;
    let extra = extra.map(|e| e.build());
    let rhs2 = match extra {
        Some(fun) => rebracket1(app(fun, rhs.clone())),
        None => rhs.clone(),
    };
    let (e, (tpl, subst_no_parens)) = substitute(&u, &rhs2);
    let no_parens: Vec<String> = universe_expr(&tpl)
        .into_iter()
        .filter_map(|t| match &t.node {
            Expr::App(f, a) if var_to_str(f) == "_noParen_" => Some(var_to_str(from_paren(a)).to_string()),
            _ => None,
        })
        .collect();
    let u: Subst = u.into_iter().map(|(k, v)| if no_parens.iter().any(|n| *n == k) { (k, from_paren(&v).clone()) } else { (k, v) }).collect();
    let res = add_bracket_ty(add_bracket(parent, perform_special(substitute(&u, &unqualify(sa, sb, &rhs2)).0)));
    // Check no unexpected new free variables.
    let fv_e = vars(&e);
    let fv_rhs: HashSet<String> = vars(&rhs2).into_iter().filter(|v| !is_unify_var(v)).collect();
    let fv_x = vars(x);
    if !fv_e.iter().filter(|v| !fv_rhs.contains(*v)).all(|v| fv_x.contains(v)) {
        return None;
    }
    if universe_expr(lhs).iter().any(|l| is_lambda(l)) && universe_expr(x).iter().any(|y| is_quasi_quote_expr(y)) {
        return None;
    }
    let mut bind: Vec<(String, LExpr)> = vec![("original".to_string(), x.clone()), ("result".to_string(), res.clone())];
    bind.extend(u.iter().map(|(k, v)| (k.to_string(), v.clone())));
    if !check_side(rule.side.as_ref(), &bind) {
        return None;
    }
    if !check_define(decl_name, parent, rhs) {
        return None;
    }
    let (u, tpl) = if u.iter().any(|(_, v)| !v.span.is_real()) { (vec![], res.clone()) } else { (u, tpl) };
    let tpl = unqualify(sa, sb, &add_bracket(parent, perform_special(tpl)));
    let subts = u
        .iter()
        .filter(|(_, pos)| pos.span.is_real())
        .map(|(s, pos)| {
            let p = if subst_no_parens.iter().any(|n| n == s.as_str()) { from_paren(pos) } else { pos };
            (s.to_string(), rspan(p.span))
        })
        .collect();
    Some((res, tpl, rule.notes.clone(), subts))
}

/// `checkSide`
fn check_side(side: Option<&LExpr>, bind: &[(String, LExpr)]) -> bool {
    match side {
        None => true,
        Some(s) => side_bool(s, bind),
    }
}

fn sub(e: &LExpr, bind: &[(String, LExpr)]) -> LExpr {
    struct S<'b>(&'b [(String, LExpr)]);
    impl<'b> MutVisitor for S<'b> {
        fn visit_expr(&mut self, e: &mut LExpr) {
            walk_expr_mut(self, e);
            if let Some(v) = view_var(e) {
                if let Some((_, y)) = self.0.iter().find(|(k, _)| k == v) {
                    *e = y.clone();
                }
            }
        }
    }
    let mut e = e.clone();
    S(bind).visit_expr(&mut e);
    e
}

fn side_bool(e: &LExpr, bind: &[(String, LExpr)]) -> bool {
    match &e.node {
        Expr::OpApp(x, op, y) if var_to_str(op) == "&&" => return side_bool(x, bind) && side_bool(y, bind),
        Expr::OpApp(x, op, y) if var_to_str(op) == "||" => return side_bool(x, bind) || side_bool(y, bind),
        Expr::OpApp(x, op, y) if var_to_str(op) == "==" => {
            return side_expr(from_paren1(x), bind) == side_expr(from_paren1(y), bind);
        }
        Expr::App(f, y) if var_to_str(f) == "not" => return !side_bool(y, bind),
        Expr::Par(x) => return side_bool(x, bind),
        _ => {}
    }
    if let Expr::App(cond, y) = &e.node {
        if let Some(typ) = var_to_str(cond).strip_prefix("is") {
            return is_type(typ, &sub(y, bind));
        }
        if let Expr::App(cond2, x) = &cond.node {
            let c = var_to_str(cond2);
            if c == "notIn" {
                let xs = sub(x, bind);
                let ys = sub(y, bind);
                let list = |e: &LExpr| -> Vec<LExpr> {
                    match &e.node {
                        Expr::ExplicitList(xs) => xs.clone(),
                        _ => vec![e.clone()],
                    }
                };
                return list(&xs).iter().all(|x| list(&ys).iter().all(|y| !universe_expr(y).iter().any(|u| *u == x)));
            }
            if c == "notEq" {
                return sub(x, bind) != sub(y, bind);
            }
        }
    }
    let v = var_to_str(e);
    if v == "noTypeCheck" || v == "noQuickCheck" {
        return true;
    }
    eprintln!("Hint.Match.checkSide, unknown side condition: {}", show_expr(e));
    std::process::exit(1)
}

fn side_expr(e: &LExpr, bind: &[(String, LExpr)]) -> LExpr {
    if let Expr::App(f, x) = &e.node {
        if var_to_str(f) == "subst" {
            return sub(from_paren1(x), bind);
        }
    }
    e.clone()
}

fn as_int(e: &LExpr) -> Option<i128> {
    match &e.node {
        Expr::Par(x) => as_int(x),
        Expr::NegApp(x) => as_int(x).map(|v| -v),
        Expr::Lit(Lit::Int(_, v)) => Some(*v),
        Expr::OverLit(OverLit { val: OverLitVal::Integral(i) }) => Some(i.val),
        _ => None,
    }
}

fn has_fields_dot_dot(e: &LExpr) -> bool {
    struct V(bool);
    impl<'a> Visitor<'a> for V {
        fn visit_expr(&mut self, e: &'a LExpr) {
            if let Expr::RecordCon(_, f) = &e.node {
                if f.dotdot.is_some() {
                    self.0 = true;
                }
            }
            crate::visit::walk_expr(self, e)
        }
        fn visit_pat(&mut self, p: &'a LPat) {
            if let Pat::Con(_, ConPatDetails::Rec(f)) = &p.node {
                if f.dotdot.is_some() {
                    self.0 = true;
                }
            }
            crate::visit::walk_pat(self, p)
        }
    }
    let mut v = V(false);
    v.visit_expr(e);
    v.0
}

fn is_type(typ: &str, x: &LExpr) -> bool {
    match typ {
        "Compare" => return true,
        "Atom" => return is_atom(x),
        "WHNF" => return is_whnf(x),
        "Wildcard" => return has_fields_dot_dot(x),
        "Nat" if as_int(x).is_some() => return as_int(x).unwrap() >= 0,
        "Pos" if as_int(x).is_some() => return as_int(x).unwrap() > 0,
        "Neg" if as_int(x).is_some() => return as_int(x).unwrap() < 0,
        "NegZero" if as_int(x).is_some() => return as_int(x).unwrap() <= 0,
        "LitInt" if matches!(&x.node, Expr::Lit(Lit::Int(..)) | Expr::OverLit(OverLit { val: OverLitVal::Integral(_) })) => return true,
        "LitString" if matches!(&x.node, Expr::Lit(Lit::String(..))) => return true,
        "Var" if matches!(x.node, Expr::Var(_)) => return true,
        "App" if matches!(x.node, Expr::App(..)) => return true,
        "InfixApp" if matches!(x.node, Expr::OpApp(..)) => return true,
        "Paren" if matches!(x.node, Expr::Par(_)) => return true,
        "Tuple" if matches!(x.node, Expr::ExplicitTuple(..)) => return true,
        _ => {}
    }
    typ == expr_constr_name(&x.node)
}

/// `showConstr . toConstr` for expressions.
pub fn expr_constr_name(e: &Expr) -> &'static str {
    match e {
        Expr::Var(_) => "HsVar",
        Expr::UnboundVar(_) => "HsUnboundVar",
        Expr::OverLabel(..) => "HsOverLabel",
        Expr::IPVar(_) => "HsIPVar",
        Expr::OverLit(_) => "HsOverLit",
        Expr::Lit(_) => "HsLit",
        Expr::Lam(..) => "HsLam",
        Expr::App(..) => "HsApp",
        Expr::AppType(..) => "HsAppType",
        Expr::OpApp(..) => "OpApp",
        Expr::NegApp(_) => "NegApp",
        Expr::Par(_) => "HsPar",
        Expr::SectionL(..) => "SectionL",
        Expr::SectionR(..) => "SectionR",
        Expr::ExplicitTuple(..) => "ExplicitTuple",
        Expr::ExplicitSum(..) => "ExplicitSum",
        Expr::Case(..) => "HsCase",
        Expr::If(..) => "HsIf",
        Expr::MultiIf(_) => "HsMultiIf",
        Expr::Let(..) => "HsLet",
        Expr::Do(..) => "HsDo",
        Expr::ExplicitList(_) => "ExplicitList",
        Expr::RecordCon(..) => "RecordCon",
        Expr::RecordUpd(..) => "RecordUpd",
        Expr::GetField(..) => "HsGetField",
        Expr::Projection(_) => "HsProjection",
        Expr::ExprWithTySig(..) => "ExprWithTySig",
        Expr::ArithSeq(_) => "ArithSeq",
        Expr::TypedBracket(_) => "HsTypedBracket",
        Expr::UntypedBracket(_) => "HsUntypedBracket",
        Expr::TypedSplice(_) => "HsTypedSplice",
        Expr::UntypedSplice(_) => "HsUntypedSplice",
        Expr::Proc(..) => "HsProc",
        Expr::Static(_) => "HsStatic",
        Expr::PragE(..) => "HsPragE",
        Expr::EmbTy(_) => "HsEmbTy",
        Expr::ForAll(..) => "HsForAll",
        Expr::Qual(..) => "HsQual",
        Expr::FunArr(..) | Expr::PView(..) => "HsFunArr",
        _ => "",
    }
}

/// `checkDefine`: does the result look very much like the declaration?
fn check_define(decl_name: &str, parent: Option<(usize, &LExpr)>, y: &LExpr) -> bool {
    if parent.is_some() {
        return true;
    }
    fn fun_or_op(e: &LExpr) -> &LExpr {
        match &e.node {
            Expr::App(f, _) => fun_or_op(f),
            Expr::OpApp(_, op, _) => fun_or_op(op),
            _ => e,
        }
    }
    decl_name != var_to_str(fun_or_op(y))
}

/// `performSpecial`
fn perform_special(mut e: LExpr) -> LExpr {
    struct P;
    impl MutVisitor for P {
        fn visit_expr(&mut self, e: &mut LExpr) {
            walk_expr_mut(self, e);
            if let Expr::App(f, x) = &e.node {
                if var_to_str(f) == "_noParen_" {
                    *e = from_paren(x).clone();
                }
            }
        }
    }
    P.visit_expr(&mut e);
    e
}

/// `unqualify`
fn unqualify(from: &Scope, to: &Scope, e: &LExpr) -> LExpr {
    struct U<'s> {
        from: &'s Scope,
        to: &'s Scope,
    }
    impl<'s> U<'s> {
        fn name(&self, n: &mut LName) {
            if n.node.qual.is_none() && !n.node.exact && is_unify_var(&n.node.occ) {
                return;
            }
            *n = scope_move(self.from, n, self.to);
        }
    }
    impl<'s> MutVisitor for U<'s> {
        fn visit_expr(&mut self, e: &mut LExpr) {
            walk_expr_mut(self, e);
            match &mut e.node {
                Expr::Var(n) => self.name(n),
                Expr::RecordCon(n, _) => self.name(n),
                _ => {}
            }
        }
        fn visit_pat(&mut self, p: &mut LPat) {
            walk_pat_mut(self, p);
            match &mut p.node {
                Pat::Var(n) => self.name(n),
                Pat::Con(n, _) => self.name(n),
                _ => {}
            }
        }
    }
    let mut e = e.clone();
    U { from, to }.visit_expr(&mut e);
    e
}

/// `addBracket`
fn add_bracket(parent: Option<(usize, &LExpr)>, c: LExpr) -> LExpr {
    if let Some((i, p)) = parent {
        if need_bracket_old(i, p, &c) {
            return add_paren(c);
        }
    }
    c
}

/// `addBracketTy`
fn add_bracket_ty(mut e: LExpr) -> LExpr {
    struct T;
    impl MutVisitor for T {
        fn visit_type(&mut self, t: &mut LType) {
            walk_type_mut(self, t);
            if let Type::App(_, x) = &mut t.node {
                if matches!(x.node, Type::App(..)) {
                    let inner = std::mem::replace(&mut **x, noloc(Type::Wildcard));
                    **x = noloc(Type::Par(bx(inner)));
                }
            }
        }
    }
    T.visit_expr(&mut e);
    e
}
