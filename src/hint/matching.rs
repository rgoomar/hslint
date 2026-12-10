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
use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet as HashSet;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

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

const ANY_ROOT: u8 = 255;

#[derive(Serialize, Deserialize)]
struct AnchorRule {
    rule_idx: u32,
    root: u8,
    /// Required names OTHER than the anchor itself.
    extra: Box<[u32]>,
}

pub struct Matcher {
    rules: Vec<HintRule>,
    /// True for rules that must be skipped under `RebindableSyntax`.
    rebindable_skip: Vec<bool>,
    name_ids: FxHashMap<Str, u32>,
    /// Dense table indexed by `anchor_id as usize`.
    by_anchor: Vec<Vec<AnchorRule>>,
    /// For each root constructor, the rules that require no names and may
    /// match it.
    unanchored_by_root: [Vec<u32>; NUM_TAGS],
}

#[derive(Serialize, Deserialize)]
struct WireRule {
    severity: crate::config::Severity,
    name: String,
    notes: Vec<Note>,
    scope_idx: u32,
    lhs: LExpr,
    rhs: LExpr,
    side: Option<LExpr>,
}

impl Serialize for Matcher {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Deduplicate shared `Scope` Arcs so the serialized form stays compact.
        let mut scope_ids: FxHashMap<usize, u32> = FxHashMap::default();
        let mut scopes: Vec<&Scope> = Vec::new();
        let mut wire_rules: Vec<WireRule> = Vec::with_capacity(self.rules.len());
        for r in &self.rules {
            let ptr = std::sync::Arc::as_ptr(&r.scope.imports) as usize;
            let scope_idx = *scope_ids.entry(ptr).or_insert_with(|| {
                let id = scopes.len() as u32;
                scopes.push(&r.scope);
                id
            });
            wire_rules.push(WireRule {
                severity: r.severity,
                name: r.name.clone(),
                notes: r.notes.clone(),
                scope_idx,
                lhs: r.lhs.clone(),
                rhs: r.rhs.clone(),
                side: r.side.clone(),
            });
        }
        (&scopes, &wire_rules, &self.rebindable_skip, &self.name_ids, &self.by_anchor, self.unanchored_by_root.as_slice())
            .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Matcher {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (scopes, wire_rules, rebindable_skip, name_ids, by_anchor, unanchored_vec): (
            Vec<Scope>,
            Vec<WireRule>,
            Vec<bool>,
            FxHashMap<Str, u32>,
            Vec<Vec<AnchorRule>>,
            Vec<Vec<u32>>,
        ) = Deserialize::deserialize(deserializer)?;
        let unanchored_by_root: [Vec<u32>; NUM_TAGS] = unanchored_vec
            .try_into()
            .map_err(|v: Vec<Vec<u32>>| serde::de::Error::invalid_length(v.len(), &"48 unanchored_by_root buckets"))?;
        if rebindable_skip.len() != wire_rules.len() {
            return Err(serde::de::Error::custom("mismatched rebindable_skip length in compiled hints"));
        }
        let mut rules = Vec::with_capacity(wire_rules.len());
        for w in wire_rules {
            let scope = scopes
                .get(w.scope_idx as usize)
                .ok_or_else(|| serde::de::Error::custom("invalid scope index in compiled hints"))?
                .clone();
            rules.push(HintRule {
                severity: w.severity,
                name: w.name,
                notes: w.notes,
                scope,
                lhs: w.lhs,
                rhs: w.rhs,
                side: w.side,
            });
        }
        Ok(Matcher { rules, rebindable_skip, name_ids, by_anchor, unanchored_by_root })
    }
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
    pub fn new(raw_rules: &[HintRule]) -> Matcher {
        let mut rules: Vec<HintRule> = Vec::with_capacity(raw_rules.len());
        let mut rebindable_skip: Vec<bool> = Vec::with_capacity(raw_rules.len());
        for r in raw_rules {
            let skip = uses_rebindable_syntax(r);
            for expanded in read_rule(r) {
                rules.push(expanded);
                rebindable_skip.push(skip);
            }
        }
        let mut name_ids: FxHashMap<Str, u32> = FxHashMap::default();
        let mut required: Vec<Vec<u32>> = Vec::new();
        for r in &rules {
            let mut ids: Vec<u32> = required_names(&r.lhs)
                .into_iter()
                .map(|n| {
                    let k = name_ids.len() as u32;
                    *name_ids.entry(n).or_insert(k)
                })
                .collect();
            ids.sort_unstable();
            ids.dedup();
            required.push(ids);
        }
        let num_names = name_ids.len();
        let mut count: Vec<usize> = vec![0; num_names];
        for ns in &required {
            for &n in ns {
                count[n as usize] += 1;
            }
        }
        let root_of: Vec<u8> = rules.iter().map(|r| root_constructor(&r.lhs).unwrap_or(ANY_ROOT)).collect();
        let mut by_anchor: Vec<Vec<AnchorRule>> = (0..num_names).map(|_| Vec::new()).collect();
        let mut unanchored: Vec<u32> = Vec::new();
        for (i, ns) in required.iter().enumerate() {
            if ns.is_empty() {
                unanchored.push(i as u32);
            } else {
                let anchor = *ns.iter().min_by_key(|&&n| (count[n as usize], n)).unwrap();
                let extra: Box<[u32]> = ns.iter().copied().filter(|&x| x != anchor).collect();
                by_anchor[anchor as usize].push(AnchorRule { rule_idx: i as u32, root: root_of[i], extra });
            }
        }
        let fits = |r: u8, t: u8| r == ANY_ROOT || r == t || (r == APP_TAG && t == OP_TAG);
        let unanchored_by_root: [Vec<u32>; NUM_TAGS] =
            std::array::from_fn(|t| unanchored.iter().copied().filter(|&i| fits(root_of[i as usize], t as u8)).collect());
        Matcher { rules, rebindable_skip, name_ids, by_anchor, unanchored_by_root }
    }

    pub fn num_rules(&self) -> usize {
        self.rules.len()
    }

    #[inline]
    fn fits_root(rule_root: u8, subject_root: u8) -> bool {
        rule_root == ANY_ROOT || rule_root == subject_root || (rule_root == APP_TAG && subject_root == OP_TAG)
    }

    fn candidates(&self, present: &[u32], root: u8, hits: &mut Vec<u32>) {
        hits.clear();
        for &n in present {
            for r in &self.by_anchor[n as usize] {
                if Self::fits_root(r.root, root)
                    && (r.extra.is_empty()
                        || r.extra.iter().all(|&x| {
                            if present.len() <= 16 {
                                present.contains(&x)
                            } else {
                                present.binary_search(&x).is_ok()
                            }
                        }))
                {
                    hits.push(r.rule_idx);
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

    /// `findIdeas`, reusing `wanted` (0=unset, 1=false, 2=true) across declarations.
    pub fn find_ideas_with_buf(&self, ctx: &Ctx, decl: &LDecl, rebindable: bool, wanted: &mut Vec<u8>) -> Vec<Idea> {
        if self.rules.is_empty() {
            return vec![];
        }
        if wanted.len() != self.rules.len() {
            wanted.clear();
            wanted.resize(self.rules.len(), 0);
        }
        let mut out = Vec::new();
        let timing = super::hint_timing();
        let mut subjects: Vec<(Option<(usize, &LExpr)>, &LExpr, u32, u32)> = Vec::new();
        let mut pool: Vec<u32> = Vec::new();
        let mut seen: Vec<u64> = vec![0; (self.by_anchor.len() + 63) / 64];
        let mut cands: Vec<u32> = Vec::new();
        let mut eu: crate::unify::ESubst = Vec::new();
        for (name, root) in find_decls(decl) {
            subjects.clear();
            pool.clear();
            let t0 = if timing { Some(std::time::Instant::now()) } else { None };
            self.collect_subjects(None, root, &mut subjects, &mut pool, &mut seen);
            if let Some(t0) = t0 {
                STATS[3].fetch_add(t0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
            }
            for &(parent, x, start, len) in &subjects {
                let root_idx = ctor_index(&x.node);
                let names = &pool[start as usize..(start + len) as usize];
                let slice: &[u32] = if names.is_empty() {
                    &self.unanchored_by_root[root_idx as usize]
                } else {
                    self.candidates(names, root_idx, &mut cands);
                    &cands
                };
                if timing {
                    STATS[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    STATS[1].fetch_add(slice.len() as u64, std::sync::atomic::Ordering::Relaxed);
                    STATS[2].fetch_add(len as u64, std::sync::atomic::Ordering::Relaxed);
                }
                for &ri in slice {
                    let i = ri as usize;
                    if rebindable && self.rebindable_skip[i] {
                        continue;
                    }
                    let m = &self.rules[i];
                    let w = match wanted[i] {
                        2 => true,
                        1 => false,
                        _ => {
                            let b = ctx.wanted(m.severity, &m.name);
                            wanted[i] = if b { 2 } else { 1 };
                            b
                        }
                    };
                    if !w {
                        continue;
                    }
                    eu.clear();
                    if let Some((y, tpl, notes, subst)) = match_idea(ctx.scope, &name, m, parent, x, &mut eu) {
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

    pub fn find_ideas(&self, ctx: &Ctx, decl: &LDecl) -> Vec<Idea> {
        let mut wanted = Vec::new();
        self.find_ideas_with_buf(ctx, decl, false, &mut wanted)
    }

    /// `subjects`: every subexpression in pre-order with its range `(start, len)`
    /// of deduplicated required name ids in `pool`. Reuses single-child slices
    /// with zero copying!
    fn collect_subjects<'a>(
        &self,
        parent: Option<(usize, &'a LExpr)>,
        x: &'a LExpr,
        out: &mut Vec<(Option<(usize, &'a LExpr)>, &'a LExpr, u32, u32)>,
        pool: &mut Vec<u32>,
        seen: &mut [u64],
    ) -> (u32, u32) {
        let pos = out.len();
        out.push((parent, x, 0, 0));
        let own = match &x.node {
            Expr::Var(n) => self.name_ids.get(&n.node.occ).copied(),
            _ => None,
        };
        // Fast path for leaf nodes with no child expressions
        if matches!(x.node, Expr::Var(_) | Expr::UnboundVar(_) | Expr::OverLit(_) | Expr::Lit(_) | Expr::IPVar(_) | Expr::OverLabel(..)) {
            if let Some(id) = own {
                let s = pool.len() as u32;
                pool.push(id);
                out[pos].2 = s;
                out[pos].3 = 1;
                return (s, 1);
            }
            return (0, 0);
        }
        let mut first_slice: (u32, u32) = (0, 0);
        let mut child_slices: [(u32, u32); 4] = [(0, 0); 4];
        let mut n_nonempty = 0usize;
        let mut overflow: Option<Vec<(u32, u32)>> = None;
        let mut idx = 0usize;
        for_each_expr_child(x, |c| {
            let cs = self.collect_subjects(Some((idx, x)), c, out, pool, seen);
            idx += 1;
            if cs.1 > 0 {
                if n_nonempty == 0 {
                    first_slice = cs;
                }
                if let Some(v) = &mut overflow {
                    v.push(cs);
                } else if n_nonempty < 4 {
                    child_slices[n_nonempty] = cs;
                } else {
                    let mut v = Vec::with_capacity(8);
                    v.extend_from_slice(&child_slices);
                    v.push(cs);
                    overflow = Some(v);
                }
                n_nonempty += 1;
            }
        });
        if own.is_none() {
            if n_nonempty == 0 {
                return (0, 0);
            }
            if n_nonempty == 1 {
                // Single non-empty child: reuse its slice directly — ZERO copy!
                out[pos].2 = first_slice.0;
                out[pos].3 = first_slice.1;
                return first_slice;
            }
        } else if n_nonempty == 0 {
            let s = pool.len() as u32;
            pool.push(own.unwrap());
            out[pos].2 = s;
            out[pos].3 = 1;
            return (s, 1);
        }
        // Merge `own` + non-empty child slices into `pool` using `seen` bitset.
        let start = pool.len() as u32;
        if let Some(id) = own {
            let w = (id as usize) >> 6;
            let b = 1u64 << (id & 63);
            seen[w] |= b;
            pool.push(id);
        }
        let slices: &[(u32, u32)] = match &overflow {
            Some(v) => v,
            None => &child_slices[..n_nonempty],
        };
        for &(cs, cl) in slices {
            for k in cs as usize..(cs + cl) as usize {
                let id = pool[k];
                let w = (id as usize) >> 6;
                let b = 1u64 << (id & 63);
                if seen[w] & b == 0 {
                    seen[w] |= b;
                    pool.push(id);
                }
            }
        }
        let end = pool.len();
        for &id in &pool[start as usize..end] {
            seen[(id as usize) >> 6] &= !(1u64 << (id & 63));
        }
        let len = (end as u32) - start;
        if len > 16 {
            pool[start as usize..end].sort_unstable();
        }
        out[pos].2 = start;
        out[pos].3 = len;
        (start, len)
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
            let mut fv = HashSet::default();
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
fn match_idea<'a>(
    sb: &Scope,
    decl_name: &str,
    rule: &HintRule,
    parent: Option<(usize, &'a LExpr)>,
    x: &'a LExpr,
    eu: &mut crate::unify::ESubst<'a>,
) -> Option<(LExpr, LExpr, Vec<Note>, Vec<(String, crate::idea::RSpan)>)> {
    let lhs = &rule.lhs;
    let rhs = &rule.rhs;
    let sa = &rule.scope;
    let nm = |a: &RdrName, b: &RdrName| scope_match(sa, a, sb, b);
    let extra = unify_exp(&nm, true, lhs, &E::R(x), eu)?;
    let u = valid_subst(eu)?;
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
