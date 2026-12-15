//! `Hint.Restrict`: restricted modules, extensions, flags and functions.

use super::{Ctx, WildcardPat};
use crate::ast::*;
use crate::config::{
    ImportStyle, Note, QualifiedStyle, Restrict, RestrictIdents, RestrictType, RestrictTypeApp, Setting, Severity,
};
use crate::idea::Idea;
use crate::pragmas::{flags, language_pragmas, module_pragmas};
use crate::pretty::ppr::{ppr_import, ppr_rdr, show};
use crate::span::Span;
use crate::visit::{walk_expr, walk_pat, Visitor};
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RestrictItem {
    as_: Vec<String>,
    as_required: Option<bool>,
    import_style: Option<ImportStyle>,
    qualified_style: Option<QualifiedStyle>,
    /// Indices into `Restrictions::within_pool`.
    within: Vec<u32>,
    idents: RestrictIdents,
    /// Indices into `Restrictions::msg_pool` (concatenated in order).
    message: Vec<u32>,
}

/// Pre-indexed `within:` exemption set for O(1) exact module matching.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct WithinSet {
    /// True if any entry has `module == Any && decl == Any` (unconditional allow).
    always: bool,
    /// Exact module names with `decl == Any` -> O(1) hash lookup.
    exact_mod_any_decl: FxHashSet<String>,
    /// Exact module names with non-`Any` decl patterns.
    exact_mod_with_decl: FxHashMap<String, Vec<WildcardPat>>,
    /// Wildcard module patterns indexed by their required first dot-segment.
    prefix_wild: FxHashMap<String, Vec<(WildcardPat, WildcardPat)>>,
    /// Remaining wildcard module patterns with no fixed first segment.
    other_wild: Vec<(WildcardPat, WildcardPat)>,
}

impl WithinSet {
    fn from_pairs(xs: &[(String, String)]) -> WithinSet {
        let mut ws = WithinSet::default();
        for (a, b) in xs {
            let mp = WildcardPat::new(a);
            let dp = WildcardPat::new(b);
            if matches!(mp, WildcardPat::Any | WildcardPat::MatchAll) && dp.is_any() {
                ws.always = true;
                continue;
            }
            match mp {
                WildcardPat::Exact(s) => {
                    if dp.is_any() {
                        ws.exact_mod_any_decl.insert(s);
                    } else {
                        ws.exact_mod_with_decl.entry(s).or_default().push(dp);
                    }
                }
                _ => {
                    if let Some(seg) = mp.first_segment_prefix() {
                        ws.prefix_wild.entry(seg.to_string()).or_default().push((mp, dp));
                    } else {
                        ws.other_wild.push((mp, dp));
                    }
                }
            }
        }
        ws
    }

    #[inline]
    fn matches(&self, modu: &str, func: &str) -> bool {
        if self.always {
            return true;
        }
        if !self.exact_mod_any_decl.is_empty() {
            if !modu.as_bytes().contains(&b'/') {
                if self.exact_mod_any_decl.contains(modu) {
                    return true;
                }
            } else {
                let norm = modu.replace('/', ".");
                if self.exact_mod_any_decl.contains(&norm) {
                    return true;
                }
            }
        }
        if !self.exact_mod_with_decl.is_empty() {
            let found = if !modu.as_bytes().contains(&b'/') {
                self.exact_mod_with_decl.get(modu)
            } else {
                let norm = modu.replace('/', ".");
                self.exact_mod_with_decl.get(&norm)
            };
            if let Some(dps) = found {
                if dps.iter().any(|dp| dp.matches(func)) {
                    return true;
                }
            }
        }
        if !self.prefix_wild.is_empty() {
            let first_seg = modu.split(['.', '/']).next().unwrap_or("");
            if let Some(ps) = self.prefix_wild.get(first_seg) {
                if ps.iter().any(|(a, b)| a.matches(modu) && b.matches(func)) {
                    return true;
                }
            }
        }
        self.other_wild.iter().any(|(a, b)| a.matches(modu) && b.matches(func))
    }
}

impl RestrictItem {
    fn combine(&self, o: &RestrictItem) -> RestrictItem {
        let mut as_ = self.as_.clone();
        as_.extend(o.as_.iter().cloned());
        let mut within = self.within.clone();
        within.extend_from_slice(&o.within);
        let idents = match (&self.idents, &o.idents) {
            (RestrictIdents::NoRestrict, x) | (x, RestrictIdents::NoRestrict) => x.clone(),
            (RestrictIdents::Forbid(a), RestrictIdents::Forbid(b)) => RestrictIdents::Forbid(a.iter().chain(b.iter()).cloned().collect()),
            (RestrictIdents::Only(a), RestrictIdents::Only(b)) => RestrictIdents::Only(a.iter().chain(b.iter()).cloned().collect()),
            (a, b) => {
                eprintln!("Incompatible restrictions: {:?} {:?}", a, b);
                std::process::exit(1)
            }
        };
        let mut message = self.message.clone();
        message.extend_from_slice(&o.message);
        RestrictItem {
            as_,
            as_required: self.as_required.or(o.as_required),
            import_style: self.import_style.or(o.import_style),
            qualified_style: self.qualified_style.or(o.qualified_style),
            within,
            idents,
            message,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FunEntry {
    /// Indices into `Restrictions::within_pool`.
    within: Vec<u32>,
    /// Indices into `Restrictions::msg_pool` (concatenated in order).
    message: Vec<u32>,
    type_app: Option<(usize, RestrictTypeApp)>,
}

fn combine_fun(a: &FunEntry, b: &FunEntry) -> FunEntry {
    let mut w = a.within.clone();
    w.extend_from_slice(&b.within);
    let mut message = a.message.clone();
    message.extend_from_slice(&b.message);
    let ta = match (a.type_app, b.type_app) {
        (Some(x), Some(y)) => Some(if x.0 >= y.0 { x } else { y }),
        (x, None) => x,
        (None, y) => y,
    };
    FunEntry { within: w, message, type_app: ta }
}

#[derive(Serialize, Deserialize)]
struct RestrictGroup {
    default: bool,
    exact: FxHashMap<String, RestrictItem>,
    /// Wildcard entries in reverse BTreeMap key order (matching `wild.reverse()`).
    wild: Vec<(WildcardPat, RestrictItem)>,
    /// Indices into `wild` keyed by required first dot-segment.
    prefix_wild: FxHashMap<String, Vec<usize>>,
    /// Indices into `wild` with no fixed first segment.
    other_wild: Vec<usize>,
}

/// Compact 512-bit L1-resident Bloom filter for fast rejection of unrestricted
/// function names before touching `Restrictions::functions`.
#[inline]
fn bloom_hash(s: &str) -> (usize, u64) {
    let b = s.as_bytes();
    let mut h: u64 = 0xcbf29ce484222325 ^ (b.len() as u64);
    for &c in b {
        h = (h ^ (c as u64)).wrapping_mul(0x100000001b3);
    }
    let word = ((h >> 6) as usize) & 7;
    let mask = (1u64 << (h & 63)) | (1u64 << ((h >> 16) & 63));
    (word, mask)
}

/// The restrictions from the settings, computed once.
#[derive(Default, Serialize, Deserialize)]
pub struct Restrictions {
    fun_default: bool,
    /// Shared compiled `within` tables referenced by `FunEntry` and `RestrictItem`.
    within_pool: Vec<WithinSet>,
    /// Shared restriction messages referenced by `FunEntry` and `RestrictItem`.
    msg_pool: Vec<String>,
    /// 128-bit ASCII first-byte mask + 64-bit length mask for 2-instruction rejection
    /// before computing `bloom_hash`.
    fun_first_byte: [u64; 2],
    fun_len_mask: u64,
    /// 512-bit Bloom filter over `functions` keys for O(1) L1-cache rejection.
    fun_bloom: [u64; 8],
    /// name -> sorted `(module or None, entry)`
    functions: FxHashMap<String, Vec<(Option<String>, FunEntry)>>,
    others: FxHashMap<RestrictType, RestrictGroup>,
}

impl Restrictions {
    pub fn new(settings: &[Setting]) -> Restrictions {
        let rs: Vec<&Restrict> = settings
            .iter()
            .filter_map(|s| match s {
                Setting::Restrict(r) => Some(r),
                _ => None,
            })
            .collect();
        let mut within_pool: Vec<WithinSet> = Vec::new();
        let mut msg_pool: Vec<String> = Vec::new();
        let mut push_within = |w: &[(String, String)]| -> Vec<u32> {
            if w.is_empty() {
                Vec::new()
            } else {
                let id = within_pool.len() as u32;
                within_pool.push(WithinSet::from_pairs(w));
                vec![id]
            }
        };
        let mut push_msg = |m: &Option<String>| -> Vec<u32> {
            match m {
                None => Vec::new(),
                Some(s) => {
                    let id = msg_pool.len() as u32;
                    msg_pool.push(s.clone());
                    vec![id]
                }
            }
        };

        let rfs: Vec<&Restrict> = rs.iter().copied().filter(|r| r.rtype == RestrictType::Function).collect();
        let mut functions_tmp: FxHashMap<String, BTreeMap<Option<String>, FunEntry>> = FxHashMap::default();
        for (i, r) in rfs.iter().enumerate() {
            if r.name.is_empty() {
                continue;
            }
            let within = push_within(&r.within);
            let message = push_msg(&r.message);
            for s in &r.name {
                let (modu, name) = match s.rfind('.') {
                    Some(k) => {
                        let m = &s[..k];
                        (if m.is_empty() && k == 0 { Some(String::new()) } else { Some(m.to_string()) }, s[k + 1..].to_string())
                    }
                    None => (None, s.clone()),
                };
                let entry = FunEntry { within: within.clone(), message: message.clone(), type_app: r.type_app.map(|t| (i, t)) };
                let m = functions_tmp.entry(name).or_default();
                match m.get(&modu) {
                    Some(old) => {
                        let c = combine_fun(&entry, old);
                        m.insert(modu, c);
                    }
                    None => {
                        m.insert(modu, entry);
                    }
                }
            }
        }
        let mut fun_first_byte = [0u64; 2];
        let mut fun_len_mask = 0u64;
        let mut fun_bloom = [0u64; 8];
        let functions: FxHashMap<String, Vec<(Option<String>, FunEntry)>> = functions_tmp
            .into_iter()
            .map(|(k, m)| {
                let kb = k.as_bytes();
                let b0 = kb.first().copied().unwrap_or(0);
                if b0 < 128 {
                    fun_first_byte[(b0 >> 6) as usize] |= 1u64 << (b0 & 63);
                } else {
                    // Non-ASCII first byte: set bit 0 as catch-all sentinel.
                    fun_first_byte[0] |= 1;
                }
                fun_len_mask |= 1u64 << kb.len().min(63);
                let (w, mask) = bloom_hash(&k);
                fun_bloom[w] |= mask;
                (k, m.into_iter().collect())
            })
            .collect();
        let fun_default = rfs.iter().all(|r| r.default);
        let mut others: FxHashMap<RestrictType, RestrictGroup> = FxHashMap::default();
        for t in [RestrictType::Module, RestrictType::Extension, RestrictType::Flag] {
            let group: Vec<&Restrict> = rs.iter().copied().filter(|r| r.rtype == t).collect();
            if group.is_empty() {
                continue;
            }
            let def = group.iter().all(|r| r.default);
            let mut m: BTreeMap<String, RestrictItem> = BTreeMap::new();
            for r in group.iter().rev() {
                if r.name.is_empty() {
                    continue;
                }
                let within = push_within(&r.within);
                let message = push_msg(&r.message);
                for s in &r.name {
                    let item = RestrictItem {
                        as_: r.as_.clone(),
                        as_required: r.as_required,
                        import_style: r.import_style,
                        qualified_style: r.qualified_style,
                        within: within.clone(),
                        idents: r.idents.clone(),
                        message: message.clone(),
                    };
                    let c = match m.get(s) {
                        Some(old) => item.combine(old),
                        None => item,
                    };
                    m.insert(s.clone(), c);
                }
            }
            let mut exact = FxHashMap::default();
            let mut wild = Vec::new();
            for (k, v) in m {
                if k.contains('*') {
                    wild.push((WildcardPat::new(&k), v));
                } else {
                    exact.insert(k, v);
                }
            }
            wild.reverse();
            let mut prefix_wild: FxHashMap<String, Vec<usize>> = FxHashMap::default();
            let mut other_wild: Vec<usize> = Vec::new();
            for (idx, (pat, _)) in wild.iter().enumerate() {
                if let Some(seg) = pat.first_segment_prefix() {
                    prefix_wild.entry(seg.to_string()).or_default().push(idx);
                } else {
                    other_wild.push(idx);
                }
            }
            others.insert(t, RestrictGroup { default: def, exact, wild, prefix_wild, other_wild });
        }
        Restrictions { fun_default, within_pool, msg_pool, fun_first_byte, fun_len_mask, fun_bloom, functions, others }
    }
}

#[inline]
fn within(modu: &str, func: &str, pool: &[WithinSet], idxs: &[u32]) -> bool {
    idxs.iter().any(|&i| pool[i as usize].matches(modu, func))
}

fn note_may_break() -> Note {
    Note::Note("may break the code".to_string())
}

fn resolve_message(pool: &[String], idxs: &[u32]) -> Option<String> {
    match idxs {
        [] => None,
        [i] => Some(pool[*i as usize].clone()),
        _ => {
            let mut s = String::new();
            for &i in idxs {
                s.push_str(&pool[i as usize]);
            }
            Some(s)
        }
    }
}

fn idea_message(pool: &[String], idxs: &[u32], mut i: Idea) -> Idea {
    i.notes = vec![match resolve_message(pool, idxs) {
        Some(m) => Note::Note(m),
        None => note_may_break(),
    }];
    i
}

fn check_pragmas(ctx: &Ctx, r: &Restrictions, modu: &str, out: &mut Vec<Idea>) {
    let has_flag = r.others.contains_key(&RestrictType::Flag);
    let has_ext = r.others.contains_key(&RestrictType::Extension);
    if !has_flag && !has_ext {
        return;
    }
    let ps = module_pragmas(ctx.m);
    let fl = if has_flag { flags(&ps) } else { vec![] };
    let ex = if has_ext { language_pragmas(&ps) } else { vec![] };
    for (tag, name, xs) in [(RestrictType::Flag, "flags", &fl), (RestrictType::Extension, "extensions", &ex)] {
        let Some(grp) = r.others.get(&tag) else { continue };
        for (c, les) in xs.iter() {
            let is_good = |x: &String| match grp.exact.get(x) {
                Some(it) => within(modu, "", &r.within_pool, &it.within),
                None => grp.default,
            };
            if les.iter().all(is_good) {
                continue;
            }
            let notes = les
                .iter()
                .filter(|x| !is_good(x))
                .map(|x| match grp.exact.get(x).and_then(|it| resolve_message(&r.msg_pool, &it.message)) {
                    Some(m) => Note::Note(m),
                    None => note_may_break(),
                })
                .collect();
            out.push(ctx.raw_idea(Severity::Warning, &format!("Avoid restricted {}", name), c.span, c.text.clone(), None, notes, vec![]));
        }
    }
}

fn import_list_idents(ies: &[LIE]) -> FxHashSet<String> {
    let from_name = |w: &IEWrappedName| -> Option<String> {
        let n = &w.name().node;
        if n.exact {
            return None;
        }
        Some(match w {
            IEWrappedName::Pattern(..) => format!("pattern {}", n.occ),
            IEWrappedName::Type(..) => format!("type {}", n.occ),
            _ => n.occ.to_string(),
        })
    };
    let mut out = FxHashSet::default();
    for ie in ies {
        match &ie.node {
            IE::Var(n) | IE::ThingAbs(n) | IE::ThingAll(n) => {
                if let Some(s) = from_name(&n.node) {
                    out.insert(s);
                }
            }
            IE::ThingWith(n, _, ns) => {
                if let Some(s) = from_name(&n.node) {
                    out.insert(s);
                }
                for x in ns {
                    if let Some(s) = from_name(&x.node) {
                        out.insert(s);
                    }
                }
            }
            IE::Module(_) => {}
        }
    }
    out
}

fn show_import(i: &ImportDecl) -> String {
    show(&ppr_import(i))
}

fn check_import(ctx: &Ctx, r: &Restrictions, modu: &str, i: &LImportDecl, it: &RestrictItem) -> Option<Idea> {
    let d = &i.node;
    let warn_ = |hint: &str, to: Option<String>| ctx.raw_idea(Severity::Warning, hint, i.span, show_import(d), to, vec![], vec![]);
    if !within(modu, "", &r.within_pool, &it.within) {
        return Some(warn_("Avoid restricted module", None));
    }
    if !matches!(it.idents, RestrictIdents::NoRestrict) {
        let imported: FxHashSet<String> = match &d.list {
            Some((ImportListKind::Exactly, lxs)) => import_list_idents(&lxs.node),
            _ => FxHashSet::default(),
        };
        let invalid = match &it.idents {
            RestrictIdents::NoRestrict => false,
            RestrictIdents::Forbid(bad) => bad.iter().any(|b| imported.contains(b)),
            RestrictIdents::Only(only) => imported.iter().any(|x| !only.contains(x)),
        };
        if invalid {
            return Some(warn_("Avoid restricted identifiers", None));
        }
    }
    if !it.as_.is_empty() {
        let qual_allowed = match &d.as_ {
            None => !it.as_required.unwrap_or(false),
            Some(a) => it.as_.iter().any(|x| *x == a.node.as_str()),
        };
        if !qual_allowed {
            let mut i2 = d.clone();
            i2.as_ = it.as_.first().map(|a| crate::hs::noloc(a.as_str().into()));
            return Some(warn_("Avoid restricted alias", Some(show_import(&i2))));
        }
    }
    #[derive(PartialEq, Clone, Copy)]
    enum Q {
        PostOrPre,
        Is(ImportQualified),
    }
    let (eq_q, eq_label): (Q, &'static str) = match it.qualified_style.unwrap_or(QualifiedStyle::Unrestricted) {
        QualifiedStyle::Unrestricted => (Q::PostOrPre, "qualified"),
        QualifiedStyle::Post => (Q::Is(ImportQualified::Post), "post-qualified"),
        QualifiedStyle::Pre => (Q::Is(ImportQualified::Pre), "pre-qualified"),
    };
    let explicit_list = matches!(&d.list, Some((ImportListKind::Exactly, _)));
    let (expected_q, suffix, clear_list): (Option<Q>, &'static str, bool) = match it.import_style.unwrap_or(ImportStyle::Unrestricted) {
        ImportStyle::Unrestricted => {
            if d.qualified == ImportQualified::Not {
                (None, "", false)
            } else {
                (Some(eq_q), " or unqualified", false)
            }
        }
        ImportStyle::Qualified => (Some(eq_q), "", false),
        ImportStyle::ExplicitOrQualified => {
            if explicit_list {
                (None, "", false)
            } else {
                (Some(eq_q), " or with an explicit import list", false)
            }
        }
        ImportStyle::Explicit => {
            if explicit_list {
                (None, "", false)
            } else {
                (Some(Q::Is(ImportQualified::Not)), "unqualified", true)
            }
        }
        ImportStyle::Unqualified => (Some(Q::Is(ImportQualified::Not)), "unqualified", false),
    };
    let mismatch = match expected_q {
        None => false,
        Some(Q::Is(q)) => q != d.qualified,
        Some(Q::PostOrPre) => !matches!(d.qualified, ImportQualified::Post | ImportQualified::Pre),
    };
    if mismatch {
        let q = expected_q.unwrap();
        let mut i2 = d.clone();
        i2.qualified = match q {
            Q::Is(x) => x,
            Q::PostOrPre => ImportQualified::Pre,
        };
        if clear_list {
            i2.list = Some((ImportListKind::Exactly, crate::hs::noloc(vec![])));
        }
        let msg = if matches!(q, Q::Is(ImportQualified::Not)) {
            format!("{} should be imported {}", d.module.node, suffix)
        } else {
            format!("{} should be imported {}{}", d.module.node, eq_label, suffix)
        };
        return Some(warn_(&msg, Some(show_import(&i2))));
    }
    None
}

fn check_imports(ctx: &Ctx, r: &Restrictions, modu: &str, out: &mut Vec<Idea>) {
    let Some(grp) = r.others.get(&RestrictType::Module) else { return };
    for i in &ctx.m.module.imports {
        let name = i.node.module.node.as_str();
        let exact = grp.exact.get(name);
        if grp.wild.is_empty() {
            match exact {
                Some(it) => {
                    if let Some(idea) = check_import(ctx, r, modu, i, it) {
                        out.push(idea_message(&r.msg_pool, &it.message, idea));
                    }
                }
                None if !grp.default => {
                    let idea = ctx.raw_idea(Severity::Warning, "Avoid restricted module", i.span, show_import(&i.node), None, vec![], vec![]);
                    out.push(idea_message(&r.msg_pool, &[], idea));
                }
                None => {}
            }
            continue;
        }
        let mut wild_idxs: Vec<usize> = Vec::new();
        if !grp.prefix_wild.is_empty() {
            let first_seg = name.split(['.', '/']).next().unwrap_or("");
            if let Some(idxs) = grp.prefix_wild.get(first_seg) {
                for &idx in idxs {
                    if grp.wild[idx].0.matches(name) {
                        wild_idxs.push(idx);
                    }
                }
            }
        }
        for &idx in &grp.other_wild {
            if grp.wild[idx].0.matches(name) {
                wild_idxs.push(idx);
            }
        }
        if wild_idxs.len() > 1 {
            wild_idxs.sort_unstable();
        }
        let wild_hits: Vec<&RestrictItem> = wild_idxs.into_iter().map(|idx| &grp.wild[idx].1).collect();
        match exact {
            Some(ex) => {
                if wild_hits.is_empty() {
                    if let Some(idea) = check_import(ctx, r, modu, i, ex) {
                        out.push(idea_message(&r.msg_pool, &ex.message, idea));
                    }
                } else {
                    let mut acc = ex.clone();
                    for w in wild_hits {
                        acc = acc.combine(w);
                    }
                    if let Some(idea) = check_import(ctx, r, modu, i, &acc) {
                        out.push(idea_message(&r.msg_pool, &acc.message, idea));
                    }
                }
            }
            None => {
                if wild_hits.is_empty() {
                    if !grp.default {
                        let idea = ctx.raw_idea(Severity::Warning, "Avoid restricted module", i.span, show_import(&i.node), None, vec![], vec![]);
                        out.push(idea_message(&r.msg_pool, &[], idea));
                    }
                } else {
                    for it in wild_hits {
                        if let Some(idea) = check_import(ctx, r, modu, i, it) {
                            out.push(idea_message(&r.msg_pool, &it.message, idea));
                        }
                    }
                }
            }
        }
    }
}

/// Visit every located name in a declaration in traversal order. In GHC 9.12,
/// quasi-quoter names are unlocated and skipped.
fn visit_decl_names<'a>(d: &'a LDecl, mut f: impl FnMut(&'a LName)) {
    let skip_qq = !crate::ghc::is_914();
    struct V<F> {
        skip_qq: bool,
        f: F,
    }
    impl<'a, F: FnMut(&'a LName)> Visitor<'a> for V<F> {
        fn visit_name(&mut self, n: &'a LName) {
            (self.f)(n);
        }
        fn visit_expr(&mut self, e: &'a LExpr) {
            if self.skip_qq && matches!(e.node, Expr::UntypedSplice(Splice::QuasiQuote(..))) {
                return;
            }
            walk_expr(self, e)
        }
        fn visit_pat(&mut self, p: &'a LPat) {
            if self.skip_qq && matches!(p.node, Pat::Splice(Splice::QuasiQuote(..))) {
                return;
            }
            walk_pat(self, p)
        }
        fn visit_type(&mut self, t: &'a LType) {
            if self.skip_qq && matches!(t.node, Type::Splice(Splice::QuasiQuote(..))) {
                return;
            }
            crate::visit::walk_type(self, t)
        }
    }
    if skip_qq && matches!(d.node, Decl::Splice(SpliceDecl { splice: Splice::QuasiQuote(..), .. })) {
        return;
    }
    let mut v = V { skip_qq, f: &mut f };
    v.visit_decl(d);
}

#[derive(Default, Clone, Copy)]
struct TypeAppCount {
    written: usize,
    fixed: usize,
}

struct Sites {
    sites: FxHashSet<Span>,
    counts: FxHashMap<Span, TypeAppCount>,
}

fn type_app_head(e: &LExpr) -> Option<&LName> {
    match &e.node {
        Expr::Var(n) => Some(n),
        Expr::App(f, _) | Expr::AppType(f, _) | Expr::Par(f) => type_app_head(f),
        _ => None,
    }
}

fn sites(decls: &[LDecl]) -> Sites {
    struct V {
        sites: FxHashSet<Span>,
        ops: FxHashSet<Span>,
        counts: FxHashMap<Span, TypeAppCount>,
    }
    fn count(tys: &[&LType]) -> TypeAppCount {
        TypeAppCount { written: tys.len(), fixed: tys.iter().filter(|t| !matches!(t.node, Type::Wildcard)).count() }
    }
    impl<'a> Visitor<'a> for V {
        fn visit_expr(&mut self, e: &'a LExpr) {
            match &e.node {
                Expr::Var(n) => {
                    self.sites.insert(n.span);
                }
                Expr::OpApp(_, op, _) | Expr::SectionL(_, op) | Expr::SectionR(op, _) => {
                    if let Expr::Var(n) = &op.node {
                        self.ops.insert(n.span);
                    }
                }
                Expr::AppType(f, ty) => {
                    if let Some(h) = type_app_head(f) {
                        let c = count(&[ty]);
                        let e = self.counts.entry(h.span).or_default();
                        e.written += c.written;
                        e.fixed += c.fixed;
                    }
                }
                _ => {}
            }
            walk_expr(self, e)
        }
        fn visit_pat(&mut self, p: &'a LPat) {
            if let Pat::Con(n, ConPatDetails::Prefix(tys, _)) = &p.node {
                self.sites.insert(n.span);
                if !tys.is_empty() {
                    let c = count(&tys.iter().collect::<Vec<_>>());
                    let e = self.counts.entry(n.span).or_default();
                    e.written += c.written;
                    e.fixed += c.fixed;
                }
            }
            walk_pat(self, p)
        }
    }
    let mut v = V { sites: FxHashSet::default(), ops: FxHashSet::default(), counts: FxHashMap::default() };
    for d in decls {
        v.visit_decl(d);
    }
    let sites = v.sites.difference(&v.ops).copied().collect();
    Sites { sites, counts: v.counts }
}

fn check_functions(ctx: &Ctx, r: &Restrictions, modu: &str, out: &mut Vec<Idea>) {
    if r.functions.is_empty() && r.fun_default {
        return;
    }
    let decls = &ctx.m.module.decls;
    let mut st: Option<Sites> = None;
    for d in decls {
        let mut dname_cache: Option<String> = None;
        visit_decl_names(d, |x| {
            let occ = x.node.occ.as_str();
            if r.fun_default {
                let ob = occ.as_bytes();
                if (r.fun_len_mask & (1u64 << ob.len().min(63))) == 0 {
                    return;
                }
                let b0 = ob.first().copied().unwrap_or(0);
                let fb_ok = if b0 < 128 {
                    (r.fun_first_byte[(b0 >> 6) as usize] & (1u64 << (b0 & 63))) != 0
                } else {
                    (r.fun_first_byte[0] & 1) != 0
                };
                if !fb_ok {
                    return;
                }
                let (w, mask) = bloom_hash(occ);
                if (r.fun_bloom[w] & mask) != mask {
                    return;
                }
            }
            let Some(mp) = r.functions.get(occ) else {
                if !r.fun_default {
                    let dname = dname_cache.get_or_insert_with(|| crate::hs::decl_name(d).unwrap_or_default());
                    let mut i = ctx.raw_idea(Severity::Warning, "Avoid restricted function", x.span, show(&ppr_rdr(&x.node)), None, vec![], vec![]);
                    i = idea_message(&r.msg_pool, &[], i);
                    i.decl = vec![dname.clone()];
                    out.push(i);
                }
                return;
            };
            let entry_cow: Option<std::borrow::Cow<'_, FunEntry>> = if mp.len() == 1 && mp[0].0.is_none() {
                Some(std::borrow::Cow::Borrowed(&mp[0].1))
            } else {
                ctx.scope.with_poss_modules(&x.node, |poss| {
                    let mut matched: Option<std::borrow::Cow<'_, FunEntry>> = None;
                    for (k, v) in mp {
                        let ok = match k {
                            None => true,
                            Some(m) => poss.iter().any(|&pm| pm == m.as_str()),
                        };
                        if ok {
                            matched = Some(match matched {
                                None => std::borrow::Cow::Borrowed(v),
                                Some(acc) => std::borrow::Cow::Owned(combine_fun(&acc, v)),
                            });
                        }
                    }
                    matched
                })
            };
            let Some(entry) = entry_cow else {
                if !r.fun_default {
                    let dname = dname_cache.get_or_insert_with(|| crate::hs::decl_name(d).unwrap_or_default());
                    let mut i = ctx.raw_idea(Severity::Warning, "Avoid restricted function", x.span, show(&ppr_rdr(&x.node)), None, vec![], vec![]);
                    i = idea_message(&r.msg_pool, &[], i);
                    i.decl = vec![dname.clone()];
                    out.push(i);
                }
                return;
            };
            let dname = dname_cache.get_or_insert_with(|| crate::hs::decl_name(d).unwrap_or_default());
            let hint = if !within(modu, dname, &r.within_pool, &entry.within) {
                Some("Avoid restricted function")
            } else {
                match entry.type_app {
                    None => None,
                    Some((_, ta)) => {
                        let s = st.get_or_insert_with(|| sites(decls));
                        if !s.sites.contains(&x.span) {
                            None
                        } else {
                            let c = s.counts.get(&x.span).copied().unwrap_or_default();
                            match ta {
                                RestrictTypeApp::Required(n) if (c.fixed as i64) < n => Some("Use visible type application"),
                                RestrictTypeApp::Forbidden if c.written > 0 => Some("Avoid visible type application"),
                                _ => None,
                            }
                        }
                    }
                }
            };
            if let Some(h) = hint {
                let mut i = ctx.raw_idea(Severity::Warning, h, x.span, show(&ppr_rdr(&x.node)), None, vec![], vec![]);
                i = idea_message(&r.msg_pool, &entry.message, i);
                i.decl = vec![dname.clone()];
                out.push(i);
            }
        });
    }
}

pub fn restrict_hint(ctx: &Ctx, r: &Restrictions) -> Vec<Idea> {
    let mut out = Vec::new();
    let modu = super::mod_name(&ctx.m.module);
    check_pragmas(ctx, r, &modu, &mut out);
    check_imports(ctx, r, &modu, &mut out);
    check_functions(ctx, r, &modu, &mut out);
    out
}
