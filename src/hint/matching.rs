//! The rules from the configuration files: a port of HLint's `Hint.Match`
//! and `Hint.Match.Index`.

use super::{rspan, Ctx};
use crate::ast::*;
use crate::config::{is_unify_var, HintRule, Note, Severity};
use crate::freevars::{collect_free_vars_expr, for_each_free_var_expr, vars};
use crate::hs::*;
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::ppr::show_expr;
use crate::scope::{scope_match, scope_move, Scope};
use crate::span::{Str, NO_SPAN};
use crate::unify::{lookup, substitute, unify_exp, valid_subst, ESubst, Subst, E};
use crate::visit::{walk_expr_mut, walk_pat_mut, walk_type_mut, MutVisitor, Visitor};
use rustc_hash::{FxHashMap, FxHashSet};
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
#[inline]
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
const VAR_TAG: u8 = 0;
const APP_TAG: u8 = 7;
const OP_TAG: u8 = 9;
const LIST_TAG: u8 = 21;
const GETFIELD_TAG: u8 = 24;
const PROJ_TAG: u8 = 25;

pub static STATS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

const ANY_ROOT: u8 = 255;
const NONE_HEAD: u32 = u32::MAX;
const UNKNOWN_HEAD: u32 = u32::MAX - 1;
const ANY_LIST_LEN: u16 = u16::MAX;

#[derive(Serialize, Deserialize)]
struct AnchorRule {
    rule_idx: u32,
    root: u8,
    /// For `App` rules with a plain concrete-head spine `f a1 .. ak`, `app_head_id`
    /// is the `name_ids` index of `f` (else `NONE_HEAD`) and `app_arity` is `k`.
    app_head_id: u32,
    app_arity: u8,
    /// Required names OTHER than the anchor itself.
    extra: Box<[u32]>,
}

#[derive(Serialize, Deserialize)]
struct OpRule {
    rule_idx: u32,
    /// If the RHS of the rule's root `OpApp` (after `rem_paren`) is not a unify
    /// var, its constructor tag (else `ANY_ROOT`).
    rhs_tag: u8,
    /// If `rhs_tag == LIST_TAG`, the required `ExplicitList` length (else `ANY_LIST_LEN`).
    rhs_list_len: u16,
    /// Required names OTHER than the root operator itself.
    extra: Box<[u32]>,
}

#[derive(Serialize, Deserialize)]
struct RuleMeta {
    /// Index into `Matcher::hint_keys` (`(Severity, hint_name)`).
    hint_key_idx: u32,
    rebindable_skip: bool,
    has_lambda_lhs: bool,
    side_uses_result: bool,
    rhs_has_no_paren: bool,
    /// Precomputed non-unify-var free variables of `rule.rhs`.
    rhs_free_vars: Box<[Str]>,
}

/// Reusable per-module scratch buffers for `Matcher`, eliminating per-decl allocations.
pub struct MatchScratch<'a> {
    subjects: Vec<(Option<(usize, &'a LExpr)>, &'a LExpr, u32, u32)>,
    pool: Vec<u32>,
    seen: Vec<u64>,
    cands: Vec<u32>,
    eu: ESubst<'a>,
    /// Per-rule status for the current module:
    /// 0 = inactive, 1 = active for whole module, 2 = check per declaration.
    /// Borrows `PrecompHints::default_rule_active` with zero allocation on the common path.
    rule_active: std::borrow::Cow<'a, [u8]>,
    /// Per-decl cache when `rule_active[i] == 2`: 0 = unset, 1 = false, 2 = true.
    decl_wanted: Vec<u8>,
    has_decl_rules: bool,
}

impl<'a> MatchScratch<'a> {
    pub fn new(matcher: &Matcher, pre: &'a super::PrecompHints, ctx: &Ctx, rebindable: bool) -> MatchScratch<'a> {
        let base_active: &'a [u8] = if rebindable { &pre.default_rule_active_rebindable } else { &pre.default_rule_active };
        let (rule_active, has_decl_rules) = match ctx.cls {
            super::ModCls::Borrowed(_) => (std::borrow::Cow::Borrowed(base_active), pre.default_has_decl_rules),
            super::ModCls::Overlay { extra, .. } => {
                let mut ra = base_active.to_vec();
                let mut any_decl = pre.default_has_decl_rules;
                // O(K + R): compute updated status per unique hint_key once, then apply in one linear pass.
                let mut ks_stack = [255u8; 512];
                let mut ks_heap: Vec<u8>;
                let ks: &mut [u8] = if matcher.hint_keys.len() <= ks_stack.len() {
                    &mut ks_stack[..matcher.hint_keys.len()]
                } else {
                    ks_heap = vec![255u8; matcher.hint_keys.len()];
                    &mut ks_heap
                };
                let mut any_changed = false;
                for (kidx, (sev, name)) in matcher.hint_keys.iter().enumerate() {
                    if !extra.touches_hint(name) {
                        continue;
                    }
                    any_changed = true;
                    ks[kidx] = if ctx.cls.has_decl_rule_for(name) {
                        any_decl = true;
                        2u8
                    } else if ctx.wanted(*sev, name) {
                        1u8
                    } else {
                        0u8
                    };
                }
                if any_changed {
                    for (ri, meta) in matcher.rule_meta.iter().enumerate() {
                        let st = ks[meta.hint_key_idx as usize];
                        if st != 255 {
                            ra[ri] = if rebindable && meta.rebindable_skip { 0 } else { st };
                        }
                    }
                }
                (std::borrow::Cow::Owned(ra), any_decl)
            }
        };
        let decl_wanted = if has_decl_rules { vec![0; matcher.rules.len()] } else { Vec::new() };
        MatchScratch {
            subjects: Vec::new(),
            pool: Vec::new(),
            seen: vec![0; (matcher.by_anchor.len() + 63) / 64],
            cands: Vec::new(),
            eu: Vec::new(),
            rule_active,
            decl_wanted,
            has_decl_rules,
        }
    }

    #[inline]
    pub fn reset_decl(&mut self) {
        if self.has_decl_rules {
            self.decl_wanted.fill(0);
        }
    }
}

pub struct Matcher {
    rules: Vec<HintRule>,
    rule_meta: Vec<RuleMeta>,
    /// Deduplicated `(Severity, hint_name)` pairs referenced by `RuleMeta::hint_key_idx`.
    hint_keys: Vec<(Severity, String)>,
    name_ids: FxHashMap<Str, u32>,
    /// Dense table indexed by `anchor_id as usize` for general anchored rules.
    by_anchor: Vec<Vec<AnchorRule>>,
    /// Dense table indexed by `name_id as usize` for concrete `Expr::Var(v)` rules.
    by_root_var: Vec<Vec<u32>>,
    /// Rules whose root is `Expr::OpApp(_, Var(op), _)` with concrete `op`.
    by_root_op: FxHashMap<Str, Vec<OpRule>>,
    /// Rules whose root is `Expr::GetField(_, field)`.
    by_root_getfield: FxHashMap<Str, Vec<AnchorRule>>,
    /// Rules whose root is `Expr::Projection(fs)` (keyed by first field).
    by_root_proj: FxHashMap<Str, Vec<AnchorRule>>,
    /// For each root constructor, the rules that require no names and are not
    /// in any of the specialized root tables above.
    unanchored_by_root: [Vec<u32>; NUM_TAGS],
    /// Maximum `app_arity` among all rules with `app_head_id != NONE_HEAD`,
    /// bounding `plain_spine_from` to O(1) even on 100k-deep `App` chains.
    max_app_arity: u8,
}

#[derive(Serialize, Deserialize)]
struct WireRule {
    severity: Severity,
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
            let ptr = r.scope.ptr_id();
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
        (
            &scopes,
            &wire_rules,
            &self.rule_meta,
            &self.hint_keys,
            &self.name_ids,
            &self.by_anchor,
            &self.by_root_var,
            &self.by_root_op,
            &self.by_root_getfield,
            &self.by_root_proj,
            self.unanchored_by_root.as_slice(),
            self.max_app_arity,
        )
            .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Matcher {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        type Wire = (
            Vec<Scope>,
            Vec<WireRule>,
            Vec<RuleMeta>,
            Vec<(Severity, String)>,
            FxHashMap<Str, u32>,
            Vec<Vec<AnchorRule>>,
            Vec<Vec<u32>>,
            FxHashMap<Str, Vec<OpRule>>,
            FxHashMap<Str, Vec<AnchorRule>>,
            FxHashMap<Str, Vec<AnchorRule>>,
            Vec<Vec<u32>>,
            u8,
        );
        let (
            scopes,
            wire_rules,
            rule_meta,
            hint_keys,
            name_ids,
            by_anchor,
            by_root_var,
            by_root_op,
            by_root_getfield,
            by_root_proj,
            unanchored_vec,
            max_app_arity,
        ): Wire = Deserialize::deserialize(deserializer)?;
        let unanchored_by_root: [Vec<u32>; NUM_TAGS] = unanchored_vec
            .try_into()
            .map_err(|v: Vec<Vec<u32>>| serde::de::Error::invalid_length(v.len(), &"48 unanchored_by_root buckets"))?;
        if rule_meta.len() != wire_rules.len() {
            return Err(serde::de::Error::custom("mismatched rule_meta length in compiled hints"));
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
        Ok(Matcher {
            rules,
            rule_meta,
            hint_keys,
            name_ids,
            by_anchor,
            by_root_var,
            by_root_op,
            by_root_getfield,
            by_root_proj,
            unanchored_by_root,
            max_app_arity,
        })
    }
}

/// `requiredNames`
fn required_names(lhs: &LExpr) -> Vec<Str> {
    let mut out = Vec::new();
    visit_universe_expr(lhs, |e| {
        if let Expr::Var(n) = &e.node {
            if !is_unify_var(&n.node.occ) {
                out.push(n.node.occ.clone());
            }
        }
    });
    out
}

fn root_constructor(lhs: &LExpr) -> Option<u8> {
    match &lhs.node {
        Expr::Var(n) if is_unify_var(&n.node.occ) => None,
        e => Some(ctor_index(e)),
    }
}

/// Walk a left-application spine (following `App`, `rem_paren`, and `$`/`&`
/// at root) to extract `(head_occ, arity)` when the spine ends in a plain `Var`
/// without any `.` composition on the left spine.
///
/// Bounded by `max_arity` so deeply nested `App` chains (like GHC's 100k-arg
/// `parsing001.hs`) stay O(1) instead of O(N^2). If `arity > max_arity`,
/// returns `Some((None, 255))` (which rejects every concrete-head rule of arity
/// `<= max_arity` in O(1)).
#[inline]
fn plain_spine_from<'a>(mut cur: &'a LExpr, mut arity: u32, max_arity: u32) -> Option<(Option<&'a Str>, u8)> {
    loop {
        if let Some(inner) = rem_paren(cur) {
            cur = inner;
            continue;
        }
        match &cur.node {
            Expr::App(f, _) => {
                arity += 1;
                if arity > max_arity {
                    return Some((None, 255));
                }
                cur = f;
            }
            Expr::Var(n) => {
                if arity <= 255 {
                    return Some((Some(&n.node.occ), arity as u8));
                }
                return None;
            }
            _ => return None,
        }
    }
}

#[inline]
fn plain_app_spine(e: &LExpr, max_arity: u32) -> Option<(Option<&Str>, u8)> {
    match &e.node {
        Expr::App(f, _) => plain_spine_from(f, 1, max_arity),
        Expr::OpApp(l, op, r) => match &op.node {
            Expr::Var(n) => match n.node.occ.as_str() {
                "$" => plain_spine_from(l, 1, max_arity),
                "&" => plain_spine_from(r, 1, max_arity),
                _ => Some((Some(&n.node.occ), 2)),
            },
            _ => None,
        },
        _ => None,
    }
}

fn expr_mentions_var(e: &LExpr, target: &str) -> bool {
    let mut found = false;
    visit_universe_expr(e, |x| {
        if !found {
            if let Expr::Var(n) = &x.node {
                if n.node.occ == target {
                    found = true;
                }
            }
        }
    });
    found
}

fn expr_has_no_paren(e: &LExpr) -> bool {
    let mut found = false;
    visit_universe_expr(e, |x| {
        if !found {
            if let Expr::App(f, _) = &x.node {
                if var_to_str(f) == "_noParen_" {
                    found = true;
                }
            }
        }
    });
    found
}

fn expr_has_lambda(e: &LExpr) -> bool {
    let mut found = false;
    visit_universe_expr(e, |x| {
        if !found && is_lambda(x) {
            found = true;
        }
    });
    found
}

fn expr_has_quasi_quote(e: &LExpr) -> bool {
    let mut found = false;
    visit_universe_expr(e, |x| {
        if !found && is_quasi_quote_expr(x) {
            found = true;
        }
    });
    found
}

impl Matcher {
    pub fn new(raw_rules: &[HintRule]) -> Matcher {
        let mut rules: Vec<HintRule> = Vec::with_capacity(raw_rules.len());
        let mut rule_meta: Vec<RuleMeta> = Vec::with_capacity(raw_rules.len());
        let mut hint_key_map: FxHashMap<(Severity, String), u32> = FxHashMap::default();
        let mut hint_keys: Vec<(Severity, String)> = Vec::new();
        for r in raw_rules {
            let skip = uses_rebindable_syntax(r);
            let key = (r.severity, r.name.clone());
            let hint_key_idx = *hint_key_map.entry(key).or_insert_with(|| {
                let id = hint_keys.len() as u32;
                hint_keys.push((r.severity, r.name.clone()));
                id
            });
            for expanded in read_rule(r) {
                let has_lambda_lhs = expr_has_lambda(&expanded.lhs);
                let side_uses_result = expanded.side.as_ref().is_some_and(|s| expr_mentions_var(s, "result"));
                let rhs_has_no_paren = expr_has_no_paren(&expanded.rhs);
                let mut rhs_fvs: Vec<Str> = Vec::new();
                for_each_free_var_expr(&expanded.rhs, |v| {
                    if !is_unify_var(v) {
                        rhs_fvs.push(Str::from(v));
                    }
                });
                rhs_fvs.sort_unstable();
                rhs_fvs.dedup();
                rule_meta.push(RuleMeta {
                    hint_key_idx,
                    rebindable_skip: skip,
                    has_lambda_lhs,
                    side_uses_result,
                    rhs_has_no_paren,
                    rhs_free_vars: rhs_fvs.into_boxed_slice(),
                });
                rules.push(expanded);
            }
        }

        // First classify which rules go into specialized root tables vs general anchor table.
        enum Placement {
            RootVar(Str),
            RootOp(Str),
            RootGetField(Str),
            RootProj(Str),
            General,
        }
        let placements: Vec<Placement> = rules
            .iter()
            .map(|r| match &r.lhs.node {
                Expr::Var(n) if !is_unify_var(&n.node.occ) => Placement::RootVar(n.node.occ.clone()),
                Expr::OpApp(_, op, _) => match &op.node {
                    Expr::Var(n) if !is_unify_var(&n.node.occ) => Placement::RootOp(n.node.occ.clone()),
                    _ => Placement::General,
                },
                Expr::GetField(_, f) => Placement::RootGetField(f.node.clone()),
                Expr::Projection(fs) if !fs.is_empty() => Placement::RootProj(fs[0].node.clone()),
                _ => Placement::General,
            })
            .collect();

        let mut name_ids: FxHashMap<Str, u32> = FxHashMap::default();
        let mut required: Vec<Vec<u32>> = Vec::with_capacity(rules.len());
        for (r, pl) in rules.iter().zip(&placements) {
            let mut ids: Vec<u32> = match pl {
                Placement::RootVar(v) => {
                    let k = name_ids.len() as u32;
                    let id = *name_ids.entry(v.clone()).or_insert(k);
                    vec![id]
                }
                Placement::RootOp(op_occ) => required_names(&r.lhs)
                    .into_iter()
                    .filter(|n| n != op_occ)
                    .map(|n| {
                        let k = name_ids.len() as u32;
                        *name_ids.entry(n).or_insert(k)
                    })
                    .collect(),
                Placement::RootGetField(_) | Placement::RootProj(_) | Placement::General => required_names(&r.lhs)
                    .into_iter()
                    .map(|n| {
                        let k = name_ids.len() as u32;
                        *name_ids.entry(n).or_insert(k)
                    })
                    .collect(),
            };
            ids.sort_unstable();
            ids.dedup();
            required.push(ids);
        }

        let num_names = name_ids.len();
        let mut count: Vec<usize> = vec![0; num_names];
        for (ns, pl) in required.iter().zip(&placements) {
            if matches!(pl, Placement::General) {
                for &n in ns {
                    count[n as usize] += 1;
                }
            }
        }
        let root_of: Vec<u8> = rules.iter().map(|r| root_constructor(&r.lhs).unwrap_or(ANY_ROOT)).collect();
        let mut by_anchor: Vec<Vec<AnchorRule>> = (0..num_names).map(|_| Vec::new()).collect();
        let mut by_root_var: Vec<Vec<u32>> = (0..num_names).map(|_| Vec::new()).collect();
        let mut by_root_op: FxHashMap<Str, Vec<OpRule>> = FxHashMap::default();
        let mut by_root_getfield: FxHashMap<Str, Vec<AnchorRule>> = FxHashMap::default();
        let mut by_root_proj: FxHashMap<Str, Vec<AnchorRule>> = FxHashMap::default();
        let mut unanchored: Vec<u32> = Vec::new();

        let mut max_app_arity: u8 = 2;
        for (i, (ns, pl)) in required.iter().zip(placements).enumerate() {
            let ri = i as u32;
            match pl {
                Placement::RootVar(_) => {
                    by_root_var[ns[0] as usize].push(ri);
                }
                Placement::RootOp(op_occ) => {
                    let (rhs_tag, rhs_list_len) = if let Expr::OpApp(_, _, rhs) = &rules[i].lhs.node {
                        let ru = rem_paren(rhs).unwrap_or(rhs);
                        match &ru.node {
                            Expr::Var(n) if is_unify_var(&n.node.occ) => (ANY_ROOT, ANY_LIST_LEN),
                            Expr::ExplicitList(xs) => {
                                (LIST_TAG, if xs.len() < ANY_LIST_LEN as usize { xs.len() as u16 } else { ANY_LIST_LEN })
                            }
                            other => (ctor_index(other), ANY_LIST_LEN),
                        }
                    } else {
                        (ANY_ROOT, ANY_LIST_LEN)
                    };
                    by_root_op.entry(op_occ).or_default().push(OpRule {
                        rule_idx: ri,
                        rhs_tag,
                        rhs_list_len,
                        extra: ns.clone().into_boxed_slice(),
                    });
                }
                Placement::RootGetField(f) => {
                    by_root_getfield.entry(f).or_default().push(AnchorRule {
                        rule_idx: ri,
                        root: GETFIELD_TAG,
                        app_head_id: NONE_HEAD,
                        app_arity: 0,
                        extra: ns.clone().into_boxed_slice(),
                    });
                }
                Placement::RootProj(f) => {
                    by_root_proj.entry(f).or_default().push(AnchorRule {
                        rule_idx: ri,
                        root: PROJ_TAG,
                        app_head_id: NONE_HEAD,
                        app_arity: 0,
                        extra: ns.clone().into_boxed_slice(),
                    });
                }
                Placement::General => {
                    if ns.is_empty() {
                        unanchored.push(ri);
                    } else {
                        let anchor = *ns.iter().min_by_key(|&&n| (count[n as usize], n)).unwrap();
                        let extra: Box<[u32]> = ns.iter().copied().filter(|&x| x != anchor).collect();
                        let (app_head_id, app_arity) = match plain_app_spine(&rules[i].lhs, 254) {
                            Some((Some(h), ar)) if !is_unify_var(h) => {
                                let hid = name_ids.get(h).copied().unwrap_or(NONE_HEAD);
                                if hid != NONE_HEAD && ar > max_app_arity {
                                    max_app_arity = ar;
                                }
                                (hid, ar)
                            }
                            _ => (NONE_HEAD, 0),
                        };
                        by_anchor[anchor as usize].push(AnchorRule {
                            rule_idx: ri,
                            root: root_of[i],
                            app_head_id,
                            app_arity,
                            extra,
                        });
                    }
                }
            }
        }

        let fits = |r: u8, t: u8| r == ANY_ROOT || r == t || (r == APP_TAG && t == OP_TAG);
        let unanchored_by_root: [Vec<u32>; NUM_TAGS] =
            std::array::from_fn(|t| unanchored.iter().copied().filter(|&i| fits(root_of[i as usize], t as u8)).collect());
        Matcher {
            rules,
            rule_meta,
            hint_keys,
            name_ids,
            by_anchor,
            by_root_var,
            by_root_op,
            by_root_getfield,
            by_root_proj,
            unanchored_by_root,
            max_app_arity,
        }
    }

    pub fn num_rules(&self) -> usize {
        self.rules.len()
    }

    /// Precompute per-rule active tables for `default_mod` once per run.
    pub fn precompute_default_active(
        &self,
        base: &super::ModuleClassifiers,
        filter: &super::Filter,
    ) -> (Vec<u8>, Vec<u8>, bool) {
        let mut key_status = vec![0u8; self.hint_keys.len()];
        let mut any_decl = false;
        for (idx, (sev, name)) in self.hint_keys.iter().enumerate() {
            if base.has_decl_rule_for(name) {
                key_status[idx] = 2;
                any_decl = true;
            } else {
                let s = base.classify_severity(*sev, name, &[]);
                key_status[idx] = if filter.keep(s, name) { 1 } else { 0 };
            }
        }
        let mut normal = Vec::with_capacity(self.rules.len());
        let mut rebind = Vec::with_capacity(self.rules.len());
        for meta in &self.rule_meta {
            let st = key_status[meta.hint_key_idx as usize];
            normal.push(st);
            rebind.push(if meta.rebindable_skip { 0 } else { st });
        }
        (normal, rebind, any_decl)
    }

    #[inline]
    fn fits_root(rule_root: u8, subject_root: u8) -> bool {
        rule_root == ANY_ROOT || rule_root == subject_root || (rule_root == APP_TAG && subject_root == OP_TAG)
    }

    #[inline]
    fn has_all_extra(present: &[u32], extra: &[u32]) -> bool {
        if extra.is_empty() {
            return true;
        }
        if present.len() <= 16 {
            extra.iter().all(|&x| present.contains(&x))
        } else {
            extra.iter().all(|&x| present.binary_search(&x).is_ok())
        }
    }

    fn collect_candidates(
        &self,
        x: &LExpr,
        root: u8,
        present: &[u32],
        rule_active: &[u8],
        hits: &mut Vec<u32>,
    ) {
        hits.clear();

        // Fast specialized root dispatch for `Var` using the already-resolved
        // `name_id` in `present[0]` — zero HashMap lookup!
        if root == VAR_TAG {
            if let Some(&id) = present.first() {
                for &ri in &self.by_root_var[id as usize] {
                    if rule_active[ri as usize] != 0 {
                        hits.push(ri);
                    }
                }
            }
            for &ri in &self.unanchored_by_root[VAR_TAG as usize] {
                if rule_active[ri as usize] != 0 {
                    hits.push(ri);
                }
            }
            if hits.len() > 1 {
                hits.sort_unstable();
            }
            return;
        }

        // Specialized root dispatch for `GetField` and `Projection`.
        if root == GETFIELD_TAG {
            if let Expr::GetField(_, f) = &x.node {
                if let Some(rs) = self.by_root_getfield.get(&f.node) {
                    for r in rs {
                        if rule_active[r.rule_idx as usize] != 0 && Self::has_all_extra(present, &r.extra) {
                            hits.push(r.rule_idx);
                        }
                    }
                }
            }
        } else if root == PROJ_TAG {
            if let Expr::Projection(fs) = &x.node {
                if let Some(f0) = fs.first() {
                    if let Some(rs) = self.by_root_proj.get(&f0.node) {
                        for r in rs {
                            if rule_active[r.rule_idx as usize] != 0 && Self::has_all_extra(present, &r.extra) {
                                hits.push(r.rule_idx);
                            }
                        }
                    }
                }
            }
        } else if root == OP_TAG {
            // Specialized root dispatch for `OpApp(_, Var(op), _)`.
            if let Expr::OpApp(_, op, rhs) = &x.node {
                if let Expr::Var(n) = &op.node {
                    if let Some(rs) = self.by_root_op.get(&n.node.occ) {
                        let ru = rem_paren(rhs).unwrap_or(rhs);
                        let subj_rhs_tag = ctor_index(&ru.node);
                        let subj_rhs_list_len = match &ru.node {
                            Expr::ExplicitList(xs) if xs.len() < ANY_LIST_LEN as usize => xs.len() as u16,
                            _ => ANY_LIST_LEN,
                        };
                        for r in rs {
                            if rule_active[r.rule_idx as usize] != 0
                                && (r.rhs_tag == ANY_ROOT || r.rhs_tag == subj_rhs_tag)
                                && (r.rhs_list_len == ANY_LIST_LEN || r.rhs_list_len == subj_rhs_list_len)
                                && Self::has_all_extra(present, &r.extra)
                            {
                                hits.push(r.rule_idx);
                            }
                        }
                    }
                }
            }
        }

        // For plain `App` or `OpApp` spines `h a1 .. ak`, precompute `(head_id, arity)`
        // once (bounded to `self.max_app_arity` steps = O(1)) so concrete-head `App`
        // rules with a different head or arity reject in 1 compare.
        let (subj_head_id, subj_arity) = if root == APP_TAG || root == OP_TAG {
            match plain_app_spine(x, self.max_app_arity as u32) {
                Some((Some(h), ar)) => (self.name_ids.get(h).copied().unwrap_or(UNKNOWN_HEAD), ar),
                Some((None, ar)) => (UNKNOWN_HEAD, ar),
                None => (NONE_HEAD, 0),
            }
        } else {
            (NONE_HEAD, 0)
        };

        for &n in present {
            for r in &self.by_anchor[n as usize] {
                if rule_active[r.rule_idx as usize] != 0
                    && Self::fits_root(r.root, root)
                    && (r.app_head_id == NONE_HEAD
                        || subj_head_id == NONE_HEAD
                        || (r.app_head_id == subj_head_id && r.app_arity == subj_arity))
                    && Self::has_all_extra(present, &r.extra)
                {
                    hits.push(r.rule_idx);
                }
            }
        }

        for &ri in &self.unanchored_by_root[root as usize] {
            if rule_active[ri as usize] != 0 {
                hits.push(ri);
            }
        }

        if hits.len() > 1 {
            hits.sort_unstable();
        }
    }

    /// `findIdeas`, reusing `scratch` across all declarations of a module.
    pub fn find_ideas_with_scratch<'a>(&self, ctx: &Ctx, decl: &'a LDecl, scratch: &mut MatchScratch<'a>) -> Vec<Idea> {
        if self.rules.is_empty() {
            return vec![];
        }
        let mut out = Vec::new();
        let timing = super::hint_timing();
        for_each_decl_root(decl, |name, root| {
            scratch.subjects.clear();
            scratch.pool.clear();
            let t0 = if timing { Some(std::time::Instant::now()) } else { None };
            self.collect_subjects(None, root, &mut scratch.subjects, &mut scratch.pool, &mut scratch.seen);
            if let Some(t0) = t0 {
                STATS[3].fetch_add(t0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
            }
            for &(parent, x, start, len) in &scratch.subjects {
                let root_idx = ctor_index(&x.node);
                let names = &scratch.pool[start as usize..(start + len) as usize];
                self.collect_candidates(x, root_idx, names, &scratch.rule_active, &mut scratch.cands);
                if timing {
                    STATS[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    STATS[1].fetch_add(scratch.cands.len() as u64, std::sync::atomic::Ordering::Relaxed);
                    STATS[2].fetch_add(len as u64, std::sync::atomic::Ordering::Relaxed);
                }
                for &ri in &scratch.cands {
                    let i = ri as usize;
                    let m = &self.rules[i];
                    if scratch.rule_active[i] == 2 {
                        let w = match scratch.decl_wanted[i] {
                            2 => true,
                            1 => false,
                            _ => {
                                let b = ctx.wanted(m.severity, &m.name);
                                scratch.decl_wanted[i] = if b { 2 } else { 1 };
                                b
                            }
                        };
                        if !w {
                            continue;
                        }
                    }
                    scratch.eu.clear();
                    if let Some((y, tpl, notes, subst)) = match_idea(ctx.scope, name, m, &self.rule_meta[i], parent, x, &mut scratch.eu) {
                        let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(x.span), subts: subst, orig: show_expr(&tpl) };
                        let mut idea = ctx.raw_idea(m.severity, &m.name, x.span, show_expr(x), Some(show_expr(&y)), vec![], vec![r]);
                        idea.notes = notes;
                        out.push(idea);
                    }
                }
            }
        });
        out
    }

    pub fn find_ideas(&self, ctx: &Ctx, decl: &LDecl) -> Vec<Idea> {
        let mut ra = vec![0u8; self.rules.len()];
        for (i, r) in self.rules.iter().enumerate() {
            ra[i] = if ctx.wanted(r.severity, &r.name) { 1 } else { 0 };
        }
        let mut scratch = MatchScratch {
            subjects: Vec::new(),
            pool: Vec::new(),
            seen: vec![0; (self.by_anchor.len() + 63) / 64],
            cands: Vec::new(),
            eu: Vec::new(),
            rule_active: std::borrow::Cow::Owned(ra),
            decl_wanted: Vec::new(),
            has_decl_rules: false,
        };
        self.find_ideas_with_scratch(ctx, decl, &mut scratch)
    }

    /// `subjects`: every matchable subexpression in pre-order with its range `(start, len)`
    /// of deduplicated required name ids in `pool`. Skips unmatchable leaf nodes
    /// (cutting `subjects` by ~60%) and reuses single-child slices with zero copying.
    fn collect_subjects<'a>(
        &self,
        parent: Option<(usize, &'a LExpr)>,
        x: &'a LExpr,
        out: &mut Vec<(Option<(usize, &'a LExpr)>, &'a LExpr, u32, u32)>,
        pool: &mut Vec<u32>,
        seen: &mut [u64],
    ) -> (u32, u32) {
        // Fast path for leaf nodes with no child expressions: avoid pushing
        // unmatchable leaves into `out` altogether!
        match &x.node {
            Expr::Var(n) => {
                if let Some(&id) = self.name_ids.get(&n.node.occ) {
                    let s = pool.len() as u32;
                    pool.push(id);
                    if !self.by_root_var[id as usize].is_empty() || !self.unanchored_by_root[VAR_TAG as usize].is_empty() {
                        out.push((parent, x, s, 1));
                    }
                    // Only propagate into parent's anchor pool if `id` is actually used by
                    // a non-RootVar rule (`!by_anchor[id].is_empty()` or extra). Note:
                    // propagating `id` is still cheap and needed for `extra` checks!
                    return (s, 1);
                }
                if !self.unanchored_by_root[VAR_TAG as usize].is_empty() {
                    out.push((parent, x, 0, 0));
                }
                return (0, 0);
            }
            Expr::UnboundVar(_) | Expr::OverLit(_) | Expr::Lit(_) | Expr::IPVar(_) | Expr::OverLabel(..) => {
                let tag = ctor_index(&x.node);
                if !self.unanchored_by_root[tag as usize].is_empty() {
                    out.push((parent, x, 0, 0));
                }
                return (0, 0);
            }
            _ => {}
        }
        let pos = out.len();
        out.push((parent, x, 0, 0));
        let own: Option<u32> = None;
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

/// Zero-allocation version of `findDecls`.
fn for_each_decl_root<'a>(decl: &'a LDecl, mut f: impl FnMut(&str, &'a LExpr)) {
    struct VisitExprs<'f, F> {
        name: &'f str,
        f: F,
    }
    impl<'a, 'f, F: FnMut(&str, &'a LExpr)> Visitor<'a> for VisitExprs<'f, F> {
        fn visit_expr(&mut self, e: &'a LExpr) {
            (self.f)(self.name, e);
        }
    }
    match &decl.node {
        Decl::Inst(InstDecl::ClsInst(c)) => {
            for b in &c.binds {
                let n = bind_name(b).unwrap_or_default();
                let mut v = VisitExprs { name: &n, f: &mut f };
                crate::visit::walk_bind(&mut v, b);
            }
        }
        Decl::Rule(_) => {}
        _ => {
            let n = decl_name(decl).unwrap_or_default();
            let mut v = VisitExprs { name: &n, f: &mut f };
            crate::visit::walk_decl(&mut v, decl);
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
            let mut fv = FxHashSet::default();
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
    let mut found = false;
    for e in [&r.lhs, &r.rhs] {
        visit_universe_expr(e, |x| {
            if !found && matches!(x.node, Expr::If(..) | Expr::MultiIf(_) | Expr::Do(..)) {
                found = true;
            }
        });
        if found {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------
// Matching

/// `matchIdea`
fn match_idea<'a>(
    sb: &Scope,
    decl_name: &str,
    rule: &HintRule,
    meta: &RuleMeta,
    parent: Option<(usize, &'a LExpr)>,
    x: &'a LExpr,
    eu: &mut ESubst<'a>,
) -> Option<(LExpr, LExpr, Vec<Note>, Vec<(String, crate::idea::RSpan)>)> {
    let lhs = &rule.lhs;
    let rhs = &rule.rhs;
    let sa = &rule.scope;
    let nm = |a: &RdrName, b: &RdrName| scope_match(sa, a, sb, b);
    let extra = unify_exp(&nm, true, lhs, &E::R(x), eu)?;
    // Cheap checks before building `Subst` / substituting / computing free variables.
    if !check_define(decl_name, parent, rhs) {
        return None;
    }
    if meta.has_lambda_lhs && expr_has_quasi_quote(x) {
        return None;
    }
    let u = valid_subst(eu)?;
    // If the side condition does not reference `result` (99% of rules), check it now
    // BEFORE doing `substitute`, `unqualify`, and `free_vars`!
    if !meta.side_uses_result {
        if let Some(side) = &rule.side {
            if !side_bool(side, x, None, &u) {
                return None;
            }
        }
    }
    let extra = extra.map(|e| e.build());
    let has_extra = extra.is_some();
    let rhs2 = match extra {
        Some(fun) => rebracket1(app(fun, rhs.clone())),
        None => rhs.clone(),
    };
    let (e, (tpl, subst_no_parens)) = substitute(&u, &rhs2);
    // Check no unexpected new free variables using borrowed `&str` sets (zero `String` cloning).
    let mut fv_bound: Vec<&str> = Vec::new();
    let mut fv_x: FxHashSet<&str> = FxHashSet::default();
    collect_free_vars_expr(x, &mut fv_bound, &mut fv_x);
    let mut ok_fv = true;
    if !has_extra {
        for_each_free_var_expr(&e, |v| {
            if ok_fv && !fv_x.contains(v) && meta.rhs_free_vars.binary_search_by(|s| s.as_str().cmp(v)).is_err() {
                ok_fv = false;
            }
        });
    } else {
        let mut fv_rhs2: FxHashSet<&str> = FxHashSet::default();
        for_each_free_var_expr(&rhs2, |v| {
            if !is_unify_var(v) {
                fv_rhs2.insert(v);
            }
        });
        for_each_free_var_expr(&e, |v| {
            if ok_fv && !fv_x.contains(v) && !fv_rhs2.contains(v) {
                ok_fv = false;
            }
        });
    }
    if !ok_fv {
        return None;
    }
    let u: Subst = if meta.rhs_has_no_paren {
        let mut no_parens: Vec<Str> = Vec::new();
        visit_universe_expr(&tpl, |t| {
            if let Expr::App(f, a) = &t.node {
                if var_to_str(f) == "_noParen_" {
                    no_parens.push(Str::from(var_to_str(from_paren(a))));
                }
            }
        });
        if no_parens.is_empty() {
            u
        } else {
            u.into_iter()
                .map(|(k, v)| if no_parens.iter().any(|n| *n == k) { (k, from_paren(&v).clone()) } else { (k, v) })
                .collect()
        }
    } else {
        u
    };
    let res = add_bracket_ty(add_bracket(parent, perform_special(substitute(&u, &unqualify(sa, sb, &rhs2)).0)));
    if meta.side_uses_result {
        if let Some(side) = &rule.side {
            if !side_bool(side, x, Some(&res), &u) {
                return None;
            }
        }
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

#[inline]
fn lookup_side<'b>(k: &str, orig: &'b LExpr, res: Option<&'b LExpr>, u: &'b Subst) -> Option<&'b LExpr> {
    if k == "original" {
        return Some(orig);
    }
    if k == "result" {
        return res;
    }
    lookup(u, k)
}

/// Resolve `e` under side-condition bindings, borrowing without cloning when
/// `e` is a single variable (the overwhelming common case like `isAtom x`,
/// `notEq a b`, `notIn x y`).
fn sub_cow<'b>(e: &'b LExpr, orig: &'b LExpr, res: Option<&'b LExpr>, u: &'b Subst) -> std::borrow::Cow<'b, LExpr> {
    if let Some(v) = view_var(e) {
        return match lookup_side(v, orig, res, u) {
            Some(y) => std::borrow::Cow::Borrowed(y),
            None => std::borrow::Cow::Borrowed(e),
        };
    }
    struct S<'b> {
        orig: &'b LExpr,
        res: Option<&'b LExpr>,
        u: &'b Subst,
    }
    impl<'b> MutVisitor for S<'b> {
        fn visit_expr(&mut self, e: &mut LExpr) {
            walk_expr_mut(self, e);
            if let Some(v) = view_var(e) {
                if let Some(y) = lookup_side(v, self.orig, self.res, self.u) {
                    *e = y.clone();
                }
            }
        }
    }
    let mut cloned = e.clone();
    S { orig, res, u }.visit_expr(&mut cloned);
    std::borrow::Cow::Owned(cloned)
}

fn side_bool(e: &LExpr, orig: &LExpr, res: Option<&LExpr>, u: &Subst) -> bool {
    match &e.node {
        Expr::OpApp(x, op, y) if var_to_str(op) == "&&" => return side_bool(x, orig, res, u) && side_bool(y, orig, res, u),
        Expr::OpApp(x, op, y) if var_to_str(op) == "||" => return side_bool(x, orig, res, u) || side_bool(y, orig, res, u),
        Expr::OpApp(x, op, y) if var_to_str(op) == "==" => {
            return side_expr(from_paren1(x), orig, res, u) == side_expr(from_paren1(y), orig, res, u);
        }
        Expr::App(f, y) if var_to_str(f) == "not" => return !side_bool(y, orig, res, u),
        Expr::Par(x) => return side_bool(x, orig, res, u),
        _ => {}
    }
    if let Expr::App(cond, y) = &e.node {
        if let Some(typ) = var_to_str(cond).strip_prefix("is") {
            return is_type(typ, &sub_cow(y, orig, res, u));
        }
        if let Expr::App(cond2, x) = &cond.node {
            let c = var_to_str(cond2);
            if c == "notIn" {
                let xs = sub_cow(x, orig, res, u);
                let ys = sub_cow(y, orig, res, u);
                let xs_slice: &[LExpr] = match &xs.node {
                    Expr::ExplicitList(v) => v,
                    _ => std::slice::from_ref(&*xs),
                };
                let ys_slice: &[LExpr] = match &ys.node {
                    Expr::ExplicitList(v) => v,
                    _ => std::slice::from_ref(&*ys),
                };
                for xi in xs_slice {
                    for yi in ys_slice {
                        let mut found = false;
                        visit_universe_expr(yi, |ue| {
                            if !found && ue == xi {
                                found = true;
                            }
                        });
                        if found {
                            return false;
                        }
                    }
                }
                return true;
            }
            if c == "notEq" {
                return sub_cow(x, orig, res, u) != sub_cow(y, orig, res, u);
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

fn side_expr<'b>(e: &'b LExpr, orig: &'b LExpr, res: Option<&'b LExpr>, u: &'b Subst) -> std::borrow::Cow<'b, LExpr> {
    if let Expr::App(f, x) = &e.node {
        if var_to_str(f) == "subst" {
            return sub_cow(from_paren1(x), orig, res, u);
        }
    }
    std::borrow::Cow::Borrowed(e)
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
            if self.0 {
                return;
            }
            if let Expr::RecordCon(_, f) = &e.node {
                if f.dotdot.is_some() {
                    self.0 = true;
                    return;
                }
            }
            crate::visit::walk_expr(self, e)
        }
        fn visit_pat(&mut self, p: &'a LPat) {
            if self.0 {
                return;
            }
            if let Pat::Con(_, ConPatDetails::Rec(f)) = &p.node {
                if f.dotdot.is_some() {
                    self.0 = true;
                    return;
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
