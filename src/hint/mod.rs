//! Running hints over a module: a port of HLint's `Apply` and `Hint.All`.

pub mod bracket;
pub mod comment;
pub mod export;
pub mod extensions;
pub mod fixities;
pub mod import;
pub mod lambda;
pub mod list;
pub mod listrec;
pub mod matching;
pub mod monad;
pub mod naming;
pub mod negation;
pub mod newtype;
pub mod numliteral;
pub mod pattern;
pub mod pragma;
pub mod restrict;
pub mod smell;
pub mod stutter;
pub mod unsafe_;

use crate::ast::*;
use crate::config::{get_severity, word1, Classify, HintRule, Note, Setting, Severity};
use crate::idea::{ISpan, Idea, RSpan, Refactoring};
use crate::module::ModuleEx;
use crate::scope::Scope;
use crate::span::Span;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A pre-compiled wildcard pattern (`.` / `/` separated components with `*` and `**`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum WildcardPat {
    Any,
    MatchAll,
    Exact(String),
    PrefixDot(String),
    SuffixDot(String),
    PrefixOne(String),
    /// `**.*<suf>` (e.g. `**.*Spec`): matches any string ending in `<suf>`.
    EndsWith(String),
    /// `<pre>*` with literal prefix `<pre>` in the last segment (no further dots).
    PrefixStar(String),
    ContainsSeg(String),
    Parts(Vec<Box<str>>),
}

impl WildcardPat {
    pub fn new(p: &str) -> Self {
        if p.is_empty() {
            return WildcardPat::Any;
        }
        if !p.contains('*') {
            let norm = if p.contains('/') { p.replace('/', ".") } else { p.to_string() };
            return WildcardPat::Exact(norm);
        }
        let parts: Vec<Box<str>> = p.split(['.', '/']).map(Box::from).collect();
        if parts.len() == 1 && &*parts[0] == "**" {
            return WildcardPat::MatchAll;
        }
        let no_star = |xs: &[Box<str>]| xs.iter().all(|s| !s.contains('*'));
        if parts.len() >= 2 && &*parts[parts.len() - 1] == "**" && no_star(&parts[..parts.len() - 1]) {
            return WildcardPat::PrefixDot(parts[..parts.len() - 1].join("."));
        }
        if parts.len() >= 2 && &*parts[0] == "**" && no_star(&parts[1..]) {
            return WildcardPat::SuffixDot(parts[1..].join("."));
        }
        if parts.len() == 2 && &*parts[0] == "**" {
            if let Some(suf) = parts[1].strip_prefix('*') {
                if !suf.contains('*') {
                    return WildcardPat::EndsWith(suf.to_string());
                }
            }
        }
        if parts.len() >= 2 && &*parts[parts.len() - 1] == "*" && no_star(&parts[..parts.len() - 1]) {
            return WildcardPat::PrefixOne(parts[..parts.len() - 1].join("."));
        }
        if let Some(last) = parts.last() {
            if let Some(last_pre) = last.strip_suffix('*') {
                if !last_pre.is_empty() && !last_pre.contains('*') && no_star(&parts[..parts.len() - 1]) {
                    let mut pre = parts[..parts.len() - 1].join(".");
                    if !pre.is_empty() {
                        pre.push('.');
                    }
                    pre.push_str(last_pre);
                    return WildcardPat::PrefixStar(pre);
                }
            }
        }
        if parts.len() == 3 && &*parts[0] == "**" && &*parts[2] == "**" && !parts[1].contains('*') {
            return WildcardPat::ContainsSeg(parts[1].to_string());
        }
        WildcardPat::Parts(parts)
    }

    #[inline]
    pub fn is_any(&self) -> bool {
        matches!(self, WildcardPat::Any)
    }

    /// If this pattern requires the first `.`/`/`-separated segment of a
    /// matched module name to be an exact literal, return it.
    pub fn first_segment_prefix(&self) -> Option<&str> {
        match self {
            WildcardPat::Exact(s) | WildcardPat::PrefixDot(s) | WildcardPat::PrefixOne(s) => {
                let first = s.split('.').next().unwrap_or("");
                if !first.is_empty() { Some(first) } else { None }
            }
            WildcardPat::PrefixStar(s) => {
                // Only if there is a dot after the first segment (otherwise first segment itself has `*`).
                let dot = s.find('.')?;
                if dot > 0 { Some(&s[..dot]) } else { None }
            }
            WildcardPat::Parts(ps) => {
                let first = ps.first()?;
                if !first.is_empty() && !first.contains('*') { Some(first) } else { None }
            }
            _ => None,
        }
    }

    #[inline]
    pub fn matches(&self, m: &str) -> bool {
        match self {
            WildcardPat::Any | WildcardPat::MatchAll => true,
            WildcardPat::Exact(s) => {
                if !m.as_bytes().contains(&b'/') {
                    s == m
                } else {
                    s.len() == m.len()
                        && s.chars().eq(m.chars().map(|c| if c == '/' { '.' } else { c }))
                }
            }
            WildcardPat::PrefixDot(pre) => {
                if !m.as_bytes().contains(&b'/') {
                    m == pre || (m.len() > pre.len() && m.as_bytes()[pre.len()] == b'.' && m.starts_with(pre.as_str()))
                } else {
                    let norm = m.replace('/', ".");
                    norm == *pre || (norm.len() > pre.len() && norm.as_bytes()[pre.len()] == b'.' && norm.starts_with(pre.as_str()))
                }
            }
            WildcardPat::SuffixDot(suf) => {
                if !m.as_bytes().contains(&b'/') {
                    m == suf || (m.len() > suf.len() && m.as_bytes()[m.len() - suf.len() - 1] == b'.' && m.ends_with(suf.as_str()))
                } else {
                    let norm = m.replace('/', ".");
                    norm == *suf || (norm.len() > suf.len() && norm.as_bytes()[norm.len() - suf.len() - 1] == b'.' && norm.ends_with(suf.as_str()))
                }
            }
            WildcardPat::EndsWith(suf) => m.ends_with(suf.as_str()),
            WildcardPat::PrefixStar(pre) => {
                if !m.as_bytes().contains(&b'/') {
                    m.starts_with(pre.as_str()) && !m.as_bytes()[pre.len()..].contains(&b'.')
                } else {
                    let norm = m.replace('/', ".");
                    norm.starts_with(pre.as_str()) && !norm.as_bytes()[pre.len()..].contains(&b'.')
                }
            }
            WildcardPat::PrefixOne(pre) => {
                if !m.as_bytes().contains(&b'/') {
                    m.len() > pre.len() + 1
                        && m.as_bytes()[pre.len()] == b'.'
                        && m.starts_with(pre.as_str())
                        && !m.as_bytes()[pre.len() + 1..].contains(&b'.')
                } else {
                    let norm = m.replace('/', ".");
                    norm.len() > pre.len() + 1
                        && norm.as_bytes()[pre.len()] == b'.'
                        && norm.starts_with(pre.as_str())
                        && !norm.as_bytes()[pre.len() + 1..].contains(&b'.')
                }
            }
            WildcardPat::ContainsSeg(seg) => m.split(['.', '/']).any(|part| part == seg.as_str()),
            WildcardPat::Parts(ps) => match_parts(ps, m),
        }
    }
}

fn match_parts(ps: &[Box<str>], m: &str) -> bool {
    let mut stack = [""; 16];
    let mut n = 0;
    let mut overflow: Option<Vec<&str>> = None;
    for part in m.split(['.', '/']) {
        if let Some(v) = &mut overflow {
            v.push(part);
        } else if n < stack.len() {
            stack[n] = part;
            n += 1;
        } else {
            let mut v = Vec::with_capacity(32);
            v.extend_from_slice(&stack);
            v.push(part);
            overflow = Some(v);
        }
    }
    let ms: &[&str] = match &overflow {
        Some(v) => v,
        None => &stack[..n],
    };
    fn go(ps: &[Box<str>], ms: &[&str]) -> bool {
        match ps.first() {
            None => ms.is_empty(),
            Some(p) if &**p == "**" => (0..=ms.len()).any(|k| go(&ps[1..], &ms[k..])),
            Some(p) => !ms.is_empty() && star_match(p.as_bytes(), ms[0].as_bytes()) && go(&ps[1..], &ms[1..]),
        }
    }
    go(ps, ms)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CompiledEntry {
    severity: Severity,
    hint: String,
    module: WildcardPat,
    decl: WildcardPat,
}

/// Classifications pre-filtered to a single module. When module-specific or
/// local classifications exist, `Overlay` avoids cloning `default_mod` (and its
/// `FxHashMap`) by layering only the small per-module delta on top.
pub enum ModCls<'a> {
    Borrowed(&'a ModuleClassifiers),
    Overlay { base: &'a ModuleClassifiers, extra: ModuleClassifiers },
}

impl ModCls<'_> {
    #[inline]
    pub fn has_decl_rules(&self) -> bool {
        match self {
            ModCls::Borrowed(m) => m.has_decl_rules,
            ModCls::Overlay { base, extra } => base.has_decl_rules || extra.has_decl_rules,
        }
    }

    #[inline]
    pub fn has_decl_rule_for(&self, hint: &str) -> bool {
        match self {
            ModCls::Borrowed(m) => m.has_decl_rule_for(hint),
            ModCls::Overlay { base, extra } => extra.has_decl_rule_for(hint) || base.has_decl_rule_for(hint),
        }
    }

    #[inline]
    pub fn classify_severity(&self, sev: Severity, hint: &str, decl: &[String]) -> Severity {
        match self {
            ModCls::Borrowed(m) => m.classify_severity(sev, hint, decl),
            ModCls::Overlay { base, extra } => {
                let b = base.classify_best(hint, decl);
                let e = extra.classify_best(hint, decl);
                match (b, e) {
                    (Some((bo, bs)), Some((eo, es))) => if eo >= bo { es } else { bs },
                    (Some((_, bs)), None) => bs,
                    (None, Some((_, es))) => es,
                    (None, None) => sev,
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct ModuleClassifiers {
    /// `(orig_rule_order, severity, decl_pat)`
    entries: Vec<(u32, Severity, WildcardPat)>,
    any_hint: Vec<usize>,
    by_hint: FxHashMap<String, Vec<usize>>,
    has_decl_rules: bool,
}

impl ModuleClassifiers {
    fn from_entries<'a>(iter: impl Iterator<Item = (u32, &'a CompiledEntry)>) -> Self {
        let mut entries = Vec::new();
        let mut any_hint = Vec::new();
        let mut by_hint: FxHashMap<String, Vec<usize>> = FxHashMap::default();
        let mut has_decl_rules = false;
        for (orig_idx, c) in iter {
            let idx = entries.len();
            if !c.decl.is_any() {
                has_decl_rules = true;
            }
            entries.push((orig_idx, c.severity, c.decl.clone()));
            if c.hint.is_empty() {
                any_hint.push(idx);
            } else {
                by_hint.entry(c.hint.clone()).or_default().push(idx);
            }
        }
        ModuleClassifiers { entries, any_hint, by_hint, has_decl_rules }
    }

    #[inline]
    fn decl_matches(&self, idx: usize, decl: &[String]) -> bool {
        let pat = &self.entries[idx].2;
        pat.is_any() || decl.iter().any(|d| pat.matches(d))
    }

    /// True iff any classification rule affecting `hint` in this module has a
    /// non-`Any` declaration pattern.
    pub fn has_decl_rule_for(&self, hint: &str) -> bool {
        if !self.has_decl_rules {
            return false;
        }
        if self.any_hint.iter().any(|&idx| !self.entries[idx].2.is_any()) {
            return true;
        }
        let check = |k: &str| -> bool {
            self.by_hint.get(k).is_some_and(|idxs| idxs.iter().any(|&idx| !self.entries[idx].2.is_any()))
        };
        if check(hint) {
            return true;
        }
        if hint.as_bytes().contains(&b':') {
            for (pos, b) in hint.bytes().enumerate() {
                if b == b':' && check(&hint[..pos]) {
                    return true;
                }
            }
        }
        false
    }

    /// Does this overlay touch `hint` (either via `any_hint`, exact `by_hint`,
    /// or `:` prefix in `by_hint`)?
    #[inline]
    pub fn touches_hint(&self, hint: &str) -> bool {
        if !self.any_hint.is_empty() {
            return true;
        }
        if self.by_hint.contains_key(hint) {
            return true;
        }
        if hint.as_bytes().contains(&b':') {
            for (pos, b) in hint.bytes().enumerate() {
                if b == b':' && self.by_hint.contains_key(&hint[..pos]) {
                    return true;
                }
            }
        }
        false
    }

    #[inline]
    fn classify_best(&self, hint: &str, decl: &[String]) -> Option<(u32, Severity)> {
        let mut best: Option<usize> = None;
        for &idx in self.any_hint.iter().rev() {
            if self.decl_matches(idx, decl) {
                best = Some(idx);
                break;
            }
        }
        let mut check_key = |k: &str| {
            if let Some(idxs) = self.by_hint.get(k) {
                for &idx in idxs.iter().rev() {
                    if best.is_some_and(|b| idx <= b) {
                        break;
                    }
                    if self.decl_matches(idx, decl) {
                        best = Some(idx);
                        break;
                    }
                }
            }
        };
        check_key(hint);
        if hint.as_bytes().contains(&b':') {
            for (pos, b) in hint.bytes().enumerate() {
                if b == b':' {
                    check_key(&hint[..pos]);
                }
            }
        }
        best.map(|idx| (self.entries[idx].0, self.entries[idx].1))
    }

    #[inline]
    pub fn classify_severity(&self, sev: Severity, hint: &str, decl: &[String]) -> Severity {
        match self.classify_best(hint, decl) {
            Some((_, s)) => s,
            None => sev,
        }
    }
}

/// Pre-indexed classifications shared across all modules in a run.
#[derive(Serialize, Deserialize)]
pub struct CompiledClassifiers {
    pub all: Vec<Classify>,
    entries: Vec<CompiledEntry>,
    global_mod: Vec<usize>,
    exact_mod: FxHashMap<String, Vec<usize>>,
    /// Wildcard module patterns indexed by their required first dot-segment.
    prefix_wild_mod: FxHashMap<String, Vec<usize>>,
    /// Remaining wildcard module patterns with no fixed first segment (e.g. `**.*Spec`).
    other_wild_mod: Vec<usize>,
    default_mod: ModuleClassifiers,
}

impl CompiledClassifiers {
    pub fn new(all: Vec<Classify>) -> Self {
        let mut entries = Vec::with_capacity(all.len());
        let mut global_mod = Vec::new();
        let mut exact_mod: FxHashMap<String, Vec<usize>> = FxHashMap::default();
        let mut prefix_wild_mod: FxHashMap<String, Vec<usize>> = FxHashMap::default();
        let mut other_wild_mod = Vec::new();
        for (i, c) in all.iter().enumerate() {
            let mp = WildcardPat::new(&c.module);
            match &mp {
                WildcardPat::Any => global_mod.push(i),
                WildcardPat::Exact(s) => exact_mod.entry(s.clone()).or_default().push(i),
                _ => {
                    if let Some(seg) = mp.first_segment_prefix() {
                        prefix_wild_mod.entry(seg.to_string()).or_default().push(i);
                    } else {
                        other_wild_mod.push(i);
                    }
                }
            }
            entries.push(CompiledEntry {
                severity: c.severity,
                hint: c.hint.clone(),
                module: mp,
                decl: WildcardPat::new(&c.decl),
            });
        }
        let default_mod = ModuleClassifiers::from_entries(global_mod.iter().map(|&i| (i as u32, &entries[i])));
        CompiledClassifiers { all, entries, global_mod, exact_mod, prefix_wild_mod, other_wild_mod, default_mod }
    }

    pub fn for_module(&self, mod_name: &str, local: &[Classify]) -> ModCls<'_> {
        let mut extra: Vec<usize> = Vec::new();
        if !mod_name.is_empty() {
            if let Some(ex) = self.exact_mod.get(mod_name) {
                extra.extend_from_slice(ex);
            } else if mod_name.as_bytes().contains(&b'/') {
                let norm = mod_name.replace('/', ".");
                if let Some(ex) = self.exact_mod.get(&norm) {
                    extra.extend_from_slice(ex);
                }
            }
            if !self.prefix_wild_mod.is_empty() {
                let first_seg = mod_name.split(['.', '/']).next().unwrap_or("");
                if let Some(idxs) = self.prefix_wild_mod.get(first_seg) {
                    for &i in idxs {
                        if self.entries[i].module.matches(mod_name) {
                            extra.push(i);
                        }
                    }
                }
            }
            for &i in &self.other_wild_mod {
                if self.entries[i].module.matches(mod_name) {
                    extra.push(i);
                }
            }
        }
        if extra.is_empty() && local.is_empty() {
            return ModCls::Borrowed(&self.default_mod);
        }
        if extra.len() > 1 {
            extra.sort_unstable();
        }
        let local_base = self.entries.len() as u32;
        let local_entries: Vec<CompiledEntry> = local
            .iter()
            .map(|c| CompiledEntry {
                severity: c.severity,
                hint: c.hint.clone(),
                module: WildcardPat::Any,
                decl: WildcardPat::new(&c.decl),
            })
            .collect();
        let mc = ModuleClassifiers::from_entries(
            extra
                .iter()
                .map(|&i| (i as u32, &self.entries[i]))
                .chain(local_entries.iter().enumerate().map(|(k, c)| (local_base + k as u32, c))),
        );
        ModCls::Overlay { base: &self.default_mod, extra: mc }
    }
}

/// Bit positions for precomputed built-in hint `wanted` flags (`u64` bitmask).
pub mod want {
    use crate::config::Severity;

    pub const BRACKET_WARN: u64 = 1 << 0;
    pub const BRACKET_SUGG: u64 = 1 << 1;
    pub const REDUNDANT_DOLLAR: u64 = 1 << 2;
    pub const MOVE_BRACKETS_DOLLAR: u64 = 1 << 3;
    pub const REDUNDANT_SECTION: u64 = 1 << 4;
    pub const USE_CONS: u64 = 1 << 5;
    pub const USE_LIST_LITERAL: u64 = 1 << 6;
    pub const USE_STRING: u64 = 1 << 7;
    pub const USE_LIST_PAT: u64 = 1 << 8;
    pub const SHORT_CIRCUIT_COMP: u64 = 1 << 9;
    pub const REDUNDANT_TRUE_GUARDS: u64 = 1 << 10;
    pub const MOVE_GUARDS_FORWARD: u64 = 1 << 11;
    pub const MOVE_MAP_COMP: u64 = 1 << 12;
    pub const USE_SECTION: u64 = 1 << 13;
    pub const AVOID_LAMBDA_SUGG: u64 = 1 << 14;
    pub const AVOID_LAMBDA_WARN: u64 = 1 << 15;
    pub const AVOID_LAMBDA_INFIX_SUGG: u64 = 1 << 16;
    pub const AVOID_LAMBDA_INFIX_WARN: u64 = 1 << 17;
    pub const COLLAPSE_LAMBDAS: u64 = 1 << 18;
    pub const USE_TUPLE_SECTION: u64 = 1 << 19;
    pub const USE_LAMBDA: u64 = 1 << 20;
    pub const USE_LAMBDA_CASE: u64 = 1 << 21;
    pub const REDUNDANT_LAMBDA: u64 = 1 << 22;
    pub const ETA_REDUCE: u64 = 1 << 23;
    pub const USE_RECORD_PATS: u64 = 1 << 24;
    pub const USED_OTHERWISE_PAT: u64 = 1 << 25;
    pub const REDUNDANT_BANG_PAT: u64 = 1 << 26;
    pub const REDUNDANT_LAZY_PAT: u64 = 1 << 27;
    pub const REDUNDANT_AS_PAT: u64 = 1 << 28;
    pub const REDUNDANT_CASE: u64 = 1 << 29;
    pub const USE_NEWTYPE: u64 = 1 << 30;
    pub const USE_DERIVING_STRAT: u64 = 1 << 31;
    pub const USE_CAMEL_CASE: u64 = 1 << 32;
    pub const NEGATION: u64 = 1 << 33;
    pub const STUTTER: u64 = 1 << 34;

    pub const ALL: [(u64, Severity, &str); 35] = [
        (BRACKET_WARN, Severity::Warning, "Redundant bracket"),
        (BRACKET_SUGG, Severity::Suggestion, "Redundant bracket"),
        (REDUNDANT_DOLLAR, Severity::Suggestion, "Redundant $"),
        (MOVE_BRACKETS_DOLLAR, Severity::Suggestion, "Move brackets to avoid $"),
        (REDUNDANT_SECTION, Severity::Suggestion, "Redundant section"),
        (USE_CONS, Severity::Suggestion, "Use :"),
        (USE_LIST_LITERAL, Severity::Suggestion, "Use list literal"),
        (USE_STRING, Severity::Ignore, "Use String"),
        (USE_LIST_PAT, Severity::Suggestion, "Use list literal pattern"),
        (SHORT_CIRCUIT_COMP, Severity::Suggestion, "Short-circuited list comprehension"),
        (REDUNDANT_TRUE_GUARDS, Severity::Suggestion, "Redundant True guards"),
        (MOVE_GUARDS_FORWARD, Severity::Suggestion, "Move guards forward"),
        (MOVE_MAP_COMP, Severity::Suggestion, "Move map inside list comprehension"),
        (USE_SECTION, Severity::Suggestion, "Use section"),
        (AVOID_LAMBDA_SUGG, Severity::Suggestion, "Avoid lambda"),
        (AVOID_LAMBDA_WARN, Severity::Warning, "Avoid lambda"),
        (AVOID_LAMBDA_INFIX_SUGG, Severity::Suggestion, "Avoid lambda using `infix`"),
        (AVOID_LAMBDA_INFIX_WARN, Severity::Warning, "Avoid lambda using `infix`"),
        (COLLAPSE_LAMBDAS, Severity::Suggestion, "Collapse lambdas"),
        (USE_TUPLE_SECTION, Severity::Suggestion, "Use tuple-section"),
        (USE_LAMBDA, Severity::Suggestion, "Use lambda"),
        (USE_LAMBDA_CASE, Severity::Suggestion, "Use lambda-case"),
        (REDUNDANT_LAMBDA, Severity::Warning, "Redundant lambda"),
        (ETA_REDUCE, Severity::Warning, "Eta reduce"),
        (USE_RECORD_PATS, Severity::Suggestion, "Use record patterns"),
        (USED_OTHERWISE_PAT, Severity::Warning, "Used otherwise as a pattern"),
        (REDUNDANT_BANG_PAT, Severity::Warning, "Redundant bang pattern"),
        (REDUNDANT_LAZY_PAT, Severity::Warning, "Redundant irrefutable pattern"),
        (REDUNDANT_AS_PAT, Severity::Warning, "Redundant as-pattern"),
        (REDUNDANT_CASE, Severity::Suggestion, "Redundant case"),
        (USE_NEWTYPE, Severity::Suggestion, "Use newtype instead of data"),
        (USE_DERIVING_STRAT, Severity::Ignore, "Use DerivingStrategies"),
        (USE_CAMEL_CASE, Severity::Suggestion, "Use camelCase"),
        (NEGATION, Severity::Suggestion, "Parenthesize unary negation"),
        (STUTTER, Severity::Suggestion, "Redundant module qualifier"),
    ];
}

/// Per-run precomputed wanted tables for `default_mod`, shared lock-free
/// across all threads and all modules that have no module-specific overrides.
pub struct PrecompHints {
    pub default_rule_active: Vec<u8>,
    pub default_rule_active_rebindable: Vec<u8>,
    pub default_has_decl_rules: bool,
    pub default_builtin_mask: u64,
    pub default_builtin_decl_mask: u64,
}

impl PrecompHints {
    fn build(hints: &Hints) -> PrecompHints {
        let base = &hints.classifiers.default_mod;
        let (default_rule_active, default_rule_active_rebindable, default_has_decl_rules) =
            hints.matcher.precompute_default_active(base, &hints.filter);
        let mut default_builtin_mask = 0u64;
        let mut default_builtin_decl_mask = 0u64;
        for &(bit, sev, name) in &want::ALL {
            if base.has_decl_rule_for(name) {
                default_builtin_decl_mask |= bit;
                default_builtin_mask |= bit;
            } else {
                let s = base.classify_severity(sev, name, &[]);
                if hints.filter.keep(s, name) {
                    default_builtin_mask |= bit;
                }
            }
        }
        PrecompHints {
            default_rule_active,
            default_rule_active_rebindable,
            default_has_decl_rules,
            default_builtin_mask,
            default_builtin_decl_mask,
        }
    }
}

/// Everything about a module that the hints use.
pub struct Ctx<'a> {
    pub scope: &'a Scope,
    pub m: &'a ModuleEx,
    /// The classifications that apply to this module.
    pub cls: &'a ModCls<'a>,
    pub module_name: Vec<String>,
    /// The name of the declaration being checked.
    pub decl_name: std::cell::RefCell<Vec<String>>,
    pub filter: &'a Filter,
    /// `wanted` cache: `hint -> [u8; 4]` indexed by `Severity as usize` (0=unset, 1=false, 2=true).
    pub wanted_cache: std::cell::RefCell<FxHashMap<String, [u8; 4]>>,
    /// Precomputed bitmask for built-in hints (`want::*`), O(1) bit test with zero hashing.
    pub builtin_mask: std::cell::Cell<u64>,
    /// Bits in `want::*` that have decl-level rules and must be refreshed per declaration.
    pub builtin_decl_mask: u64,
}

/// Which ideas the run reports, as HLint's `keep`.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub show_all: bool,
    pub ignore_suggestions: bool,
    pub only: Vec<String>,
}

impl Filter {
    pub fn keep(&self, sev: Severity, hint: &str) -> bool {
        let filtered = if self.show_all {
            false
        } else if self.ignore_suggestions {
            sev == Severity::Ignore || sev == Severity::Suggestion
        } else {
            sev == Severity::Ignore
        };
        !filtered && (self.only.is_empty() || self.only.iter().any(|o| o == hint))
    }
}

impl<'a> Ctx<'a> {
    /// Would an idea from the current declaration be reported? Ideas that
    /// would not are not built, as HLint never renders them.
    #[inline]
    pub fn wanted(&self, sev: Severity, hint: &str) -> bool {
        let slot = sev as usize;
        if let Some(arr) = self.wanted_cache.borrow().get(hint) {
            let v = arr[slot];
            if v != 0 {
                return v == 2;
            }
        }
        let s = if self.cls.has_decl_rules() {
            let decl = self.decl_name.borrow();
            self.cls.classify_severity(sev, hint, &decl)
        } else {
            self.cls.classify_severity(sev, hint, &[])
        };
        let b = self.filter.keep(s, hint);
        let mut cache = self.wanted_cache.borrow_mut();
        if let Some(arr) = cache.get_mut(hint) {
            arr[slot] = if b { 2 } else { 1 };
        } else {
            let mut arr = [0u8; 4];
            arr[slot] = if b { 2 } else { 1 };
            cache.insert(hint.to_string(), arr);
        }
        b
    }

    /// O(1) bit test for precomputed built-in hint `wanted` flags (`want::*`).
    #[inline]
    pub fn want(&self, bit: u64) -> bool {
        (self.builtin_mask.get() & bit) != 0
    }

    /// O(1) bit test checking whether any of `bits` is wanted.
    #[inline]
    pub fn want_any(&self, bits: u64) -> bool {
        (self.builtin_mask.get() & bits) != 0
    }

    /// Set the declaration being checked.
    pub fn set_decl(&self, names: Vec<String>) {
        if self.cls.has_decl_rules() {
            *self.decl_name.borrow_mut() = names;
            self.wanted_cache.borrow_mut().clear();
            if self.builtin_decl_mask != 0 {
                let decl = self.decl_name.borrow();
                let mut mask = self.builtin_mask.get() & !self.builtin_decl_mask;
                for &(bit, sev, name) in &want::ALL {
                    if (self.builtin_decl_mask & bit) != 0 {
                        let s = self.cls.classify_severity(sev, name, &decl);
                        if self.filter.keep(s, name) {
                            mask |= bit;
                        }
                    }
                }
                self.builtin_mask.set(mask);
            }
        }
    }

    pub fn ispan(&self, s: Span) -> ISpan {
        self.m.ispan(s)
    }

    /// `rawIdea`
    pub fn raw_idea(&self, sev: Severity, hint: &str, span: Span, from: String, to: Option<String>, notes: Vec<Note>, refact: Vec<Refactoring>) -> Idea {
        Idea { module: vec![], decl: vec![], severity: sev, hint: hint.to_string(), span: self.ispan(span), from, to, notes, refactorings: refact }
    }
}

pub fn rspan(s: Span) -> RSpan {
    RSpan::of(s)
}

/// The compiled hints, shared by every module.
#[derive(Serialize, Deserialize)]
pub struct Hints {
    pub matcher: matching::Matcher,
    pub classifiers: CompiledClassifiers,
    pub builtin: Vec<Builtin>,
    pub restrictions: restrict::Restrictions,
    #[serde(skip)]
    pub filter: Filter,
    pub fixities: FxHashMap<String, crate::fixity::Fixity>,
    pub smells: FxHashMap<crate::config::SmellType, i64>,
    #[serde(skip)]
    pub precomp: std::sync::OnceLock<PrecompHints>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Builtin {
    List,
    ListRec,
    Monad,
    Lambda,
    Fixities,
    Negation,
    Bracket,
    Naming,
    Pattern,
    Import,
    Export,
    Pragma,
    Extensions,
    Unsafe,
    Duplicate,
    Restrict,
    Comment,
    NewType,
    Smell,
    NumLiteral,
    Stutter,
}

pub const ALL_BUILTINS: [Builtin; 21] = [
    Builtin::List,
    Builtin::ListRec,
    Builtin::Monad,
    Builtin::Lambda,
    Builtin::Fixities,
    Builtin::Negation,
    Builtin::Bracket,
    Builtin::Naming,
    Builtin::Pattern,
    Builtin::Import,
    Builtin::Export,
    Builtin::Pragma,
    Builtin::Extensions,
    Builtin::Unsafe,
    Builtin::Duplicate,
    Builtin::Restrict,
    Builtin::Comment,
    Builtin::NewType,
    Builtin::Smell,
    Builtin::NumLiteral,
    Builtin::Stutter,
];

impl Builtin {
    pub fn name(&self) -> &'static str {
        match self {
            Builtin::List => "List",
            Builtin::ListRec => "ListRec",
            Builtin::Monad => "Monad",
            Builtin::Lambda => "Lambda",
            Builtin::Fixities => "Fixities",
            Builtin::Negation => "Negation",
            Builtin::Bracket => "Bracket",
            Builtin::Naming => "Naming",
            Builtin::Pattern => "Pattern",
            Builtin::Import => "Import",
            Builtin::Export => "Export",
            Builtin::Pragma => "Pragma",
            Builtin::Extensions => "Extensions",
            Builtin::Unsafe => "Unsafe",
            Builtin::Duplicate => "Duplicate",
            Builtin::Restrict => "Restrict",
            Builtin::Comment => "Comment",
            Builtin::NewType => "NewType",
            Builtin::Smell => "Smell",
            Builtin::NumLiteral => "NumLiteral",
            Builtin::Stutter => "Stutter",
        }
    }
}

impl Hints {
    /// `allHints`, plus the classifiers from the settings.
    pub fn new(settings: &[Setting]) -> Hints {
        let rules: Vec<HintRule> = settings
            .iter()
            .filter_map(|s| match s {
                Setting::MatchExp(r) => Some(r.clone()),
                _ => None,
            })
            .collect();
        let mut builtin = Vec::new();
        for s in settings {
            if let Setting::Builtin(x) = s {
                let names: Vec<Builtin> =
                    if x == "All" { ALL_BUILTINS.to_vec() } else { ALL_BUILTINS.iter().copied().filter(|b| b.name() == x).collect() };
                for b in names {
                    if !builtin.contains(&b) {
                        builtin.push(b);
                    }
                }
            }
        }
        for b in ALL_BUILTINS {
            if !builtin.contains(&b) {
                builtin.push(b);
            }
        }
        let classifiers = CompiledClassifiers::new(
            settings
                .iter()
                .filter_map(|s| match s {
                    Setting::Classify(c) => Some(c.clone()),
                    _ => None,
                })
                .collect(),
        );
        let matcher = matching::Matcher::new(&rules);
        let restrictions = restrict::Restrictions::new(settings);
        Hints {
            matcher,
            classifiers,
            builtin,
            restrictions,
            filter: Filter::default(),
            fixities: fixities::fixity_map(settings),
            smells: smell::smells(settings),
            precomp: std::sync::OnceLock::new(),
        }
    }

    #[inline]
    pub fn precomp(&self) -> &PrecompHints {
        self.precomp.get_or_init(|| PrecompHints::build(self))
    }
}

/// `modName`
pub fn mod_name(m: &Module) -> String {
    match &m.name {
        Some(n) => n.node.to_string(),
        None => "Main".to_string(),
    }
}

/// Apply all hints to one module: `applyHintsReal` for a single module.
pub fn apply_hints(hints: &Hints, m: &ModuleEx) -> Vec<Idea> {
    let scope = Scope::create(&m.module.imports);
    let mut local_cls = Vec::new();
    for d in &m.module.decls {
        if let Decl::Ann(a) = &d.node {
            if let Some(c) = read_pragma(a) {
                local_cls.push(c);
            }
        }
    }
    for c in &m.comments {
        if c.kind == crate::lexer::CommentKind::Block {
            local_cls.extend(read_comment(m, c));
        }
    }
    let name = mod_name(&m.module);
    let mod_cls = hints.classifiers.for_module(&name, &local_cls);
    let pre = hints.precomp();
    let (builtin_mask, builtin_decl_mask) = match &mod_cls {
        ModCls::Borrowed(_) => (pre.default_builtin_mask, pre.default_builtin_decl_mask),
        ModCls::Overlay { extra, .. } => {
            let mut mask = pre.default_builtin_mask;
            let mut dmask = pre.default_builtin_decl_mask;
            for &(bit, sev, hname) in &want::ALL {
                if extra.touches_hint(hname) {
                    if mod_cls.has_decl_rule_for(hname) {
                        dmask |= bit;
                        mask |= bit;
                    } else {
                        dmask &= !bit;
                        let s = mod_cls.classify_severity(sev, hname, &[]);
                        if hints.filter.keep(s, hname) {
                            mask |= bit;
                        } else {
                            mask &= !bit;
                        }
                    }
                }
            }
            (mask, dmask)
        }
    };
    let ctx = Ctx {
        scope: &scope,
        m,
        cls: &mod_cls,
        module_name: if name.is_empty() { vec![] } else { vec![name.clone()] },
        decl_name: std::cell::RefCell::new(vec![]),
        filter: &hints.filter,
        wanted_cache: std::cell::RefCell::new(FxHashMap::default()),
        builtin_mask: std::cell::Cell::new(builtin_mask),
        builtin_decl_mask,
    };
    let env = ModEnv::new(&ctx);
    let modu_ideas = module_hints(hints, &ctx);
    let mut module_ideas = order(&name, &[], modu_ideas);
    let mut decl_ideas: Vec<Idea> = Vec::new();
    let mut match_scratch = matching::MatchScratch::new(&hints.matcher, pre, &ctx, env.rebindable);
    for d in &m.module.decls {
        if mod_cls.has_decl_rules() {
            let dn: Vec<String> = crate::hs::decl_name(d).into_iter().filter(|n| !n.is_empty()).collect();
            ctx.set_decl(dn.clone());
            match_scratch.reset_decl();
            let ideas = decl_hints(hints, &ctx, &env, d, &mut match_scratch);
            if !ideas.is_empty() {
                decl_ideas.extend(order(&name, &dn, ideas));
            }
        } else {
            let ideas = decl_hints(hints, &ctx, &env, d, &mut match_scratch);
            if !ideas.is_empty() {
                let dn: Vec<String> = crate::hs::decl_name(d).into_iter().filter(|n| !n.is_empty()).collect();
                decl_ideas.extend(order(&name, &dn, ideas));
            }
        }
    }
    module_ideas = merge_ideas(module_ideas, decl_ideas);
    if module_ideas.is_empty() {
        return module_ideas;
    }
    let unsound = unsound_hints(m);
    // `removeRequiresExtensionNotes` looks only at the module's comments
    let exts: Vec<String> = {
        let (mc, _) = crate::pragmas::mod_and_first_decl_comments(m);
        crate::pragmas::language_pragmas(&crate::pragmas::pragmas(&mc)).into_iter().flat_map(|(_, xs)| xs).collect()
    };
    module_ideas
        .into_iter()
        .filter(|i| !unsound.contains(&i.hint.as_str()))
        .map(|mut i| {
            i.notes.retain(|n| match n {
                Note::RequiresExtension(x) => !exts.contains(x),
                _ => true,
            });
            i.severity = mod_cls.classify_severity(i.severity, &i.hint, &i.decl);
            i
        })
        .collect()
}

fn unsound_hints(m: &ModuleEx) -> Vec<&'static str> {
    let mut v = Vec::new();
    if crate::pragmas::pragma_on("Strict", m) {
        v.extend(["Eta reduce", "Avoid lambda", "Avoid lambda using `infix`"]);
    }
    if crate::pragmas::pragma_on("RebindableSyntax", m) {
        v.push("Use guards");
    }
    v
}

fn nub_nonempty(xs: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in xs {
        if !x.is_empty() && !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

/// `order`: set the module and declaration, and sort by span (stably).
fn order(module: &str, decl: &[String], mut ideas: Vec<Idea>) -> Vec<Idea> {
    for i in ideas.iter_mut() {
        let mut ms = vec![module.to_string()];
        ms.extend(std::mem::take(&mut i.module));
        i.module = nub_nonempty(ms);
        let mut ds = decl.to_vec();
        ds.extend(std::mem::take(&mut i.decl));
        i.decl = nub_nonempty(ds);
    }
    hs_sort_by(ideas, &|a: &Idea, b: &Idea| compare_ispan(&a.span, &b.span))
}

/// Haskell's `Data.List.sortBy` (a merge sort of ascending and descending
/// runs). It gives the same result as HLint when the comparison is not a
/// total order, as with unhelpful spans.
pub fn hs_sort_by<T>(xs: Vec<T>, cmp: &dyn Fn(&T, &T) -> std::cmp::Ordering) -> Vec<T> {
    use std::cmp::Ordering::Greater;
    use std::collections::VecDeque;
    if xs.len() < 2 {
        return xs;
    }
    // sequences
    let mut runs: Vec<VecDeque<T>> = Vec::new();
    let mut it = xs.into_iter().peekable();
    while let Some(a) = it.next() {
        let Some(b) = it.next() else {
            runs.push(VecDeque::from(vec![a]));
            break;
        };
        if cmp(&a, &b) == Greater {
            // descending: b < a
            let mut run = VecDeque::new();
            run.push_front(a);
            let mut cur = b;
            while let Some(n) = it.peek() {
                if cmp(&cur, n) == Greater {
                    run.push_front(cur);
                    cur = it.next().unwrap();
                } else {
                    break;
                }
            }
            run.push_front(cur);
            runs.push(run);
        } else {
            let mut run = VecDeque::new();
            run.push_back(a);
            let mut cur = b;
            while let Some(n) = it.peek() {
                if cmp(&cur, n) != Greater {
                    run.push_back(cur);
                    cur = it.next().unwrap();
                } else {
                    break;
                }
            }
            run.push_back(cur);
            runs.push(run);
        }
    }
    while runs.len() > 1 {
        let mut next = Vec::with_capacity(runs.len() / 2 + 1);
        let mut r = runs.into_iter();
        while let Some(a) = r.next() {
            match r.next() {
                Some(b) => next.push(hs_merge(a, b, cmp)),
                None => next.push(a),
            }
        }
        runs = next;
    }
    runs.pop().map(|r| r.into_iter().collect()).unwrap_or_default()
}

fn hs_merge<T>(mut a: std::collections::VecDeque<T>, mut b: std::collections::VecDeque<T>, cmp: &dyn Fn(&T, &T) -> std::cmp::Ordering) -> std::collections::VecDeque<T> {
    let mut out = std::collections::VecDeque::with_capacity(a.len() + b.len());
    loop {
        match (a.front(), b.front()) {
            (Some(x), Some(y)) => {
                if cmp(x, y) == std::cmp::Ordering::Greater {
                    out.push_back(b.pop_front().unwrap());
                } else {
                    out.push_back(a.pop_front().unwrap());
                }
            }
            (Some(_), None) => {
                out.extend(a.drain(..));
                break;
            }
            (None, _) => {
                out.extend(b.drain(..));
                break;
            }
        }
    }
    out
}

pub fn compare_ispan(a: &ISpan, b: &ISpan) -> std::cmp::Ordering {
    if !a.is_real() || !b.is_real() {
        return std::cmp::Ordering::Equal;
    }
    (&*a.file, a.sl, a.sc, a.el, a.ec).cmp(&(&*b.file, b.sl, b.sc, b.el, b.ec))
}

/// `mergeBy`: merge two lists, taking from the left on ties.
fn merge_ideas(a: Vec<Idea>, b: Vec<Idea>) -> Vec<Idea> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let mut ai = a.into_iter().peekable();
    let mut bi = b.into_iter().peekable();
    loop {
        match (ai.peek(), bi.peek()) {
            (Some(x), Some(y)) => {
                if compare_ispan(&x.span, &y.span) != std::cmp::Ordering::Greater {
                    out.push(ai.next().unwrap());
                } else {
                    out.push(bi.next().unwrap());
                }
            }
            (Some(_), None) => out.push(ai.next().unwrap()),
            (None, Some(_)) => out.push(bi.next().unwrap()),
            (None, None) => break,
        }
    }
    out
}

/// `classify`
pub fn classify(cls: &[Classify], i: &mut Idea) {
    i.severity = classify_severity(cls, i.severity, &i.hint, &i.module, &i.decl);
}

/// The severity of an idea after the classifications.
pub fn classify_severity(cls: &[Classify], sev: Severity, hint: &str, module: &[String], decl: &[String]) -> Severity {
    let mut sev = sev;
    for c in cls {
        let hint_ok = c.hint.is_empty()
            || c.hint == hint
            || (hint.len() > c.hint.len() && hint.starts_with(c.hint.as_str()) && hint.as_bytes()[c.hint.len()] == b':');
        if hint_ok
            && (c.module.is_empty() || module.iter().any(|m| wildcard_match(&c.module, m)))
            && (c.decl.is_empty() || decl.iter().any(|d| wildcard_match(&c.decl, d)))
        {
            sev = c.severity;
        }
    }
    sev
}

/// `wildcardMatch`: a file pattern match with `.` as the separator.
pub fn wildcard_match(p: &str, m: &str) -> bool {
    if !p.contains('*') {
        let norm = |c: char| if c == '/' { '.' } else { c };
        return p.len() == m.len() && p.chars().map(norm).eq(m.chars().map(norm));
    }
    let mut p_stack = [""; 16];
    let mut pn = 0;
    let mut p_over: Option<Vec<&str>> = None;
    for part in p.split(['.', '/']) {
        if let Some(v) = &mut p_over { v.push(part); } else if pn < 16 { p_stack[pn] = part; pn += 1; } else { let mut v = p_stack.to_vec(); v.push(part); p_over = Some(v); }
    }
    let mut m_stack = [""; 16];
    let mut mn = 0;
    let mut m_over: Option<Vec<&str>> = None;
    for part in m.split(['.', '/']) {
        if let Some(v) = &mut m_over { v.push(part); } else if mn < 16 { m_stack[mn] = part; mn += 1; } else { let mut v = m_stack.to_vec(); v.push(part); m_over = Some(v); }
    }
    let ps: &[&str] = p_over.as_deref().unwrap_or(&p_stack[..pn]);
    let ms: &[&str] = m_over.as_deref().unwrap_or(&m_stack[..mn]);
    fn go(ps: &[&str], ms: &[&str]) -> bool {
        match ps.first() {
            None => ms.is_empty(),
            Some(&"**") => (0..=ms.len()).any(|k| go(&ps[1..], &ms[k..])),
            Some(p) => !ms.is_empty() && star_match(p.as_bytes(), ms[0].as_bytes()) && go(&ps[1..], &ms[1..]),
        }
    }
    go(ps, ms)
}

fn star_match(p: &[u8], s: &[u8]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(b'*') => (0..=s.len()).any(|k| star_match(&p[1..], &s[k..])),
        Some(c) => !s.is_empty() && s[0] == *c && star_match(&p[1..], &s[1..]),
    }
}

// ---------------------------------------------------------------------
// Classification from the source (Config.Haskell)

fn read_pragma(a: &AnnDecl) -> Option<Classify> {
    let name = match &a.provenance {
        AnnProvenance::Value(n) | AnnProvenance::Type(n) => n.node.occ.to_string(),
        AnnProvenance::Module => String::new(),
    };
    fn f(e: &LExpr, name: &str) -> Option<Classify> {
        match &e.node {
            Expr::Lit(Lit::String(_, s)) | Expr::OverLit(OverLit { val: OverLitVal::IsString(_, s) }) => {
                if s.to_lowercase().starts_with("hlint:") {
                    let rest = s.chars().skip(6).collect::<String>();
                    let rest = rest.trim_start();
                    let (a, b) = match rest.find(char::is_whitespace) {
                        Some(i) => (&rest[..i], &rest[i..]),
                        None => (rest, ""),
                    };
                    match get_severity(a) {
                        None => {
                            eprintln!("Error while reading hint file, bad classify pragma");
                            std::process::exit(1)
                        }
                        Some(sev) => Some(Classify { severity: sev, hint: b.trim_start().to_string(), module: String::new(), decl: name.to_string() }),
                    }
                } else {
                    None
                }
            }
            Expr::Par(x) => f(x, name),
            Expr::ExprWithTySig(x, _) => f(x, name),
            _ => None,
        }
    }
    f(&a.expr, &name)
}

/// `commentText`
pub fn comment_text(c: &crate::lexer::Comment) -> &str {
    let s = c.text.as_str();
    let s = s.strip_prefix("{-").or_else(|| s.strip_prefix("--")).unwrap_or(s);
    s.strip_suffix("-}").unwrap_or(s)
}

fn read_comment(m: &ModuleEx, c: &crate::lexer::Comment) -> Vec<Classify> {
    if c.kind != crate::lexer::CommentKind::Block {
        return vec![];
    }
    let x = comment_text(c);
    let (hash, x) = match x.strip_prefix('#') {
        Some(r) => (true, r),
        None => (false, x),
    };
    let x = x.trim();
    let (hlint, x) = word1(x);
    if hlint.to_lowercase() != "hlint" {
        return vec![];
    }
    let bad = || -> ! {
        let h = if hash { "#" } else { "" };
        eprintln!(
            "{}: Error while reading hint file, bad HLINT pragma, expected:\n    {{-{} HLINT <severity> <identifier> \"Hint name\" {}-}}\n{}",
            crate::idea::show_src_span(&m.ispan(c.span)),
            h,
            h,
            c.text
        );
        std::process::exit(1)
    };
    let x = if hash {
        match x.strip_suffix('#') {
            Some(r) => r,
            None => bad(),
        }
    } else {
        x
    };
    let (sev, mut x) = word1(x);
    let sev = match get_severity(sev) {
        Some(s) => s,
        None => bad(),
    };
    let mut things = Vec::new();
    loop {
        let (s, rest) = word1(x);
        if !s.is_empty() && !s.starts_with('"') {
            things.push(if s == "module" { String::new() } else { s.to_string() });
            x = rest;
        } else {
            break;
        }
    }
    let hint = if x.is_empty() {
        String::new()
    } else {
        match read_haskell_string(x) {
            Some(h) => h,
            None => bad(),
        }
    };
    if things.is_empty() {
        things.push(String::new());
    }
    things.into_iter().map(|t| Classify { severity: sev, hint: hint.clone(), module: String::new(), decl: t }).collect()
}

/// `readMaybe :: String -> Maybe String` for a Haskell string literal
/// surrounded by optional whitespace.
pub fn read_haskell_string(s: &str) -> Option<String> {
    let s = s.trim();
    let inner = s.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars().peekable();
    loop {
        let c = chars.next()?;
        match c {
            '"' => break,
            '\\' => {
                let e = chars.next()?;
                match e {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    'r' => out.push('\r'),
                    '&' => {}
                    c if c.is_ascii_digit() => {
                        let mut n = c.to_digit(10)?;
                        while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
                            n = n * 10 + d;
                            chars.next();
                        }
                        out.push(char::from_u32(n)?);
                    }
                    _ => return None,
                }
            }
            c => out.push(c),
        }
    }
    if chars.next().is_some() {
        return None;
    }
    Some(out)
}

// ---------------------------------------------------------------------
// Dispatch

fn module_hints(hints: &Hints, ctx: &Ctx) -> Vec<Idea> {
    let mut out = Vec::new();
    for b in &hints.builtin {
        let slot = 1 + ALL_BUILTINS.iter().position(|x| x == b).unwrap_or(0);
        timed(slot, || match b {
            Builtin::Extensions => out.extend(extensions::extensions_hint(ctx)),
            Builtin::Import => out.extend(import::import_hint(ctx)),
            Builtin::Pragma => out.extend(pragma::pragma_hint(ctx)),
            Builtin::Comment => out.extend(comment::comment_hint(ctx)),
            Builtin::Restrict => out.extend(restrict::restrict_hint(ctx, &hints.restrictions)),
            Builtin::Export => out.extend(export::export_hint(ctx)),
            Builtin::Smell if !hints.smells.is_empty() => out.extend(smell::smell_module_hint(ctx, &hints.smells)),
            _ => {}
        });
    }
    out
}

/// Work shared by every declaration of a module.
pub struct ModEnv {
    pub seen_names: FxHashSet<String>,
    pub rebindable: bool,
    pub numeric_underscores: bool,
    pub overloaded_lists: bool,
    pub strict_data: bool,
    /// A `Strict` LANGUAGE pragma is present.
    pub strict: bool,
    pub noinline: Vec<String>,
}

impl ModEnv {
    fn new(ctx: &Ctx) -> ModEnv {
        let names = crate::pragmas::language_pragma_names(ctx.m);
        let want_camel = ctx.want(want::USE_CAMEL_CASE) || (ctx.builtin_decl_mask & want::USE_CAMEL_CASE) != 0;
        ModEnv {
            seen_names: if want_camel { naming::seen_names(&ctx.m.module) } else { FxHashSet::default() },
            rebindable: crate::pragmas::pragma_on("RebindableSyntax", ctx.m),
            numeric_underscores: names.iter().any(|x| x == "NumericUnderscores"),
            overloaded_lists: names.iter().any(|x| x == "OverloadedLists"),
            strict: names.iter().any(|x| x == "Strict"),
            noinline: unsafe_::no_inline_names(&ctx.m.module),
            strict_data: names
                .iter()
                .filter(|x| ["StrictData", "NoStrictData", "Strict"].contains(&x.as_str()))
                .last()
                .map(|x| x != "NoStrictData")
                .unwrap_or(false),
        }
    }
}

/// Time spent in each hint, when `HSLINT_HINT_TIMING` is set.
pub static HINT_TIMES: [std::sync::atomic::AtomicU64; 32] = [const { std::sync::atomic::AtomicU64::new(0) }; 32];

pub fn hint_timing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HSLINT_HINT_TIMING").is_some())
}

fn timed<T>(slot: usize, f: impl FnOnce() -> T) -> T {
    if !hint_timing() && !crate::timing::on() {
        return f();
    }
    let t = std::time::Instant::now();
    let r = f();
    HINT_TIMES[slot].fetch_add(t.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
    r
}

/// Add the time spent in each hint to `--timing`'s report.
pub fn record_hint_times() {
    let names: Vec<&str> = std::iter::once("Match apply").chain(ALL_BUILTINS.iter().map(|b| b.name())).collect();
    for (i, n) in names.iter().enumerate() {
        let v = HINT_TIMES[i].load(std::sync::atomic::Ordering::Relaxed);
        if v > 0 {
            crate::timing::record("Hint", n, v as f64 / 1e9);
        }
    }
}

pub fn print_hint_times() {
    let st: Vec<u64> = matching::STATS.iter().map(|x| x.load(std::sync::atomic::Ordering::Relaxed)).collect();
    eprintln!("subjects {} candidates {} names {} subject-time {:.3}s", st[0], st[1], st[2], st[3] as f64 / 1e9);
    let names: Vec<&str> = std::iter::once("Match").chain(ALL_BUILTINS.iter().map(|b| b.name())).collect();
    for (i, n) in names.iter().enumerate() {
        let v = HINT_TIMES[i].load(std::sync::atomic::Ordering::Relaxed);
        if v > 0 {
            eprintln!("{:>12} {:.3}s", n, v as f64 / 1e9);
        }
    }
}

/// Fused single-pass expression walker running `dollar`, `lambda_exp`,
/// `pattern::exp_hint`, `monad_exp`, `list_comp`, and `negation` in one AST
/// traversal instead of six separate `walk_expr` passes.
fn fused_expr_pass(
    ctx: &Ctx,
    d: &LDecl,
    run_dollar: bool,
    run_lambda: bool,
    run_pat_exp: bool,
    run_monad: bool,
    run_list_comp: bool,
    run_negation: bool,
    out_bracket: &mut Vec<Idea>,
    out_lambda: &mut Vec<Idea>,
    out_pattern: &mut Vec<Idea>,
    out_monad: &mut Vec<Idea>,
    out_list: &mut Vec<Idea>,
    out_negation: &mut Vec<Idea>,
) {
    let want_dol = run_dollar && ctx.want(want::REDUNDANT_DOLLAR);
    let want_move = run_dollar && ctx.want(want::MOVE_BRACKETS_DOLLAR);
    let want_br_sugg = run_dollar && ctx.want(want::BRACKET_SUGG);
    let want_sec = run_dollar && ctx.want(want::REDUNDANT_SECTION);
    let do_dollar = want_dol || want_move || want_br_sugg || want_sec;
    const LAM_EXP_MASK: u64 = want::USE_SECTION
        | want::AVOID_LAMBDA_SUGG
        | want::AVOID_LAMBDA_WARN
        | want::AVOID_LAMBDA_INFIX_SUGG
        | want::AVOID_LAMBDA_INFIX_WARN
        | want::COLLAPSE_LAMBDAS
        | want::USE_TUPLE_SECTION
        | want::USE_LAMBDA
        | want::USE_LAMBDA_CASE;
    let do_lambda = run_lambda && ctx.want_any(LAM_EXP_MASK);
    let do_pat_exp = run_pat_exp && ctx.want(want::REDUNDANT_CASE);
    let do_list_comp = run_list_comp
        && ctx.want_any(want::SHORT_CIRCUIT_COMP | want::REDUNDANT_TRUE_GUARDS | want::MOVE_GUARDS_FORWARD | want::MOVE_MAP_COMP);
    let do_neg = run_negation && ctx.want(want::NEGATION);
    if !do_dollar && !do_lambda && !do_pat_exp && !run_monad && !do_list_comp && !do_neg {
        return;
    }
    let decl_str = if run_monad { crate::hs::decl_name(d).unwrap_or_default() } else { String::new() };

    struct State<'c, 'a, 'o> {
        ctx: &'c Ctx<'a>,
        decl_str: &'o str,
        want_dol: bool,
        want_move: bool,
        want_br_sugg: bool,
        want_sec: bool,
        do_dollar: bool,
        do_lambda: bool,
        do_pat_exp: bool,
        run_monad: bool,
        do_list_comp: bool,
        do_neg: bool,
        out_bracket: &'o mut Vec<Idea>,
        out_lambda: &'o mut Vec<Idea>,
        out_pattern: &'o mut Vec<Idea>,
        out_monad: &'o mut Vec<Idea>,
        out_list: &'o mut Vec<Idea>,
        out_negation: &'o mut Vec<Idea>,
    }

    fn go<'a>(st: &mut State<'_, '_, '_>, parent_do: Option<&'a LExpr>, parent: Option<(usize, &'a LExpr)>, x: &'a LExpr) {
        // Fast leaf bail-out: none of the 6 expression hints ever match leaves.
        if matches!(
            x.node,
            Expr::Var(_) | Expr::UnboundVar(_) | Expr::OverLit(_) | Expr::Lit(_) | Expr::IPVar(_) | Expr::OverLabel(..)
        ) {
            return;
        }
        match &x.node {
            Expr::OpApp(..) => {
                if st.do_dollar {
                    bracket::dollar_node(st.ctx, x, st.want_dol, st.want_move, st.want_br_sugg, st.want_sec, st.out_bracket);
                }
                if st.run_monad {
                    monad::monad_exp(st.ctx, st.decl_str, parent_do, parent, x, st.out_monad);
                }
                if st.do_list_comp {
                    list::list_comp(st.ctx, x, st.out_list);
                }
            }
            Expr::App(..) => {
                if st.do_dollar {
                    bracket::dollar_node(st.ctx, x, st.want_dol, st.want_move, st.want_br_sugg, st.want_sec, st.out_bracket);
                }
                if st.run_monad {
                    monad::monad_exp(st.ctx, st.decl_str, parent_do, parent, x, st.out_monad);
                }
                if st.do_list_comp {
                    list::list_comp(st.ctx, x, st.out_list);
                }
            }
            Expr::Par(_) => {
                if st.do_lambda {
                    lambda::lambda_exp(st.ctx, parent.map(|(_, p)| p), x, st.out_lambda);
                }
            }
            Expr::Lam(..) => {
                if st.do_lambda {
                    lambda::lambda_exp(st.ctx, parent.map(|(_, p)| p), x, st.out_lambda);
                }
            }
            Expr::Do(..) => {
                if st.run_monad {
                    monad::monad_exp(st.ctx, st.decl_str, parent_do, parent, x, st.out_monad);
                }
                if st.do_list_comp {
                    list::list_comp(st.ctx, x, st.out_list);
                }
            }
            Expr::Case(..) => {
                if st.do_pat_exp {
                    pattern::exp_hint(st.ctx, x, st.out_pattern);
                }
            }
            Expr::NegApp(_) => {
                if st.do_neg {
                    negation::negation_node(st.ctx, x, st.out_negation);
                }
            }
            _ => {}
        }
        let pd = if matches!(x.node, Expr::Do(..)) { Some(x) } else { parent_do };
        let mut i = 0usize;
        crate::hs::for_each_expr_child(x, |c| {
            go(st, pd, Some((i, x)), c);
            i += 1;
        });
    }

    let mut st = State {
        ctx,
        decl_str: &decl_str,
        want_dol,
        want_move,
        want_br_sugg,
        want_sec,
        do_dollar,
        do_lambda,
        do_pat_exp,
        run_monad,
        do_list_comp,
        do_neg,
        out_bracket,
        out_lambda,
        out_pattern,
        out_monad,
        out_list,
        out_negation,
    };
    crate::hs::for_each_decl_expr(d, |root| {
        go(&mut st, None, None, root);
    });
}

fn decl_hints<'a>(hints: &Hints, ctx: &Ctx, env: &ModEnv, d: &'a LDecl, match_scratch: &mut matching::MatchScratch<'a>) -> Vec<Idea> {
    let mut out = Vec::new();
    let is_timed = hint_timing() || crate::timing::on();
    out.extend(timed(0, || hints.matcher.find_ideas_with_scratch(ctx, d, match_scratch)));
    if !is_timed && !matches!(d.node, Decl::Ann(_) | Decl::Splice(_)) {
        // Fast fused path: combine the 6 full-expression traversals into ONE walk
        // while keeping exact per-builtin output ordering.
        let mut has_bracket = false;
        let mut has_lambda = false;
        let mut has_pattern = false;
        let mut has_monad = false;
        let mut has_list = false;
        let mut has_negation = false;
        for &b in &hints.builtin {
            match b {
                Builtin::Bracket => has_bracket = true,
                Builtin::Lambda => has_lambda = true,
                Builtin::Pattern => has_pattern = true,
                Builtin::Monad if !env.rebindable => has_monad = true,
                Builtin::List => has_list = true,
                Builtin::Negation => has_negation = true,
                _ => {}
            }
        }
        let mut f_bracket = Vec::new();
        let mut f_lambda = Vec::new();
        let mut f_pattern = Vec::new();
        let mut f_monad = Vec::new();
        let mut f_list = Vec::new();
        let mut f_negation = Vec::new();
        fused_expr_pass(
            ctx,
            d,
            has_bracket,
            has_lambda,
            has_pattern,
            has_monad,
            has_list,
            has_negation,
            &mut f_bracket,
            &mut f_lambda,
            &mut f_pattern,
            &mut f_monad,
            &mut f_list,
            &mut f_negation,
        );
        for b in &hints.builtin {
            match b {
                Builtin::Naming => out.extend(naming::naming_hint(ctx, &env.seen_names, d)),
                Builtin::Bracket => {
                    bracket::bracket_hint_no_dollar(ctx, d, &mut out);
                    out.extend(f_bracket.drain(..));
                }
                Builtin::Lambda => {
                    out.extend(f_lambda.drain(..));
                    lambda::lambda_hint_binds_only(ctx, d, &mut out);
                }
                Builtin::Stutter => out.extend(stutter::stutter_hint(ctx, d)),
                Builtin::Pattern => {
                    pattern::pattern_hint_no_exp(ctx, env, d, &mut out);
                    out.extend(f_pattern.drain(..));
                }
                Builtin::Monad if !env.rebindable => out.extend(f_monad.drain(..)),
                Builtin::List => {
                    list::list_hint_no_comp(ctx, env.overloaded_lists, d, &mut out);
                    out.extend(f_list.drain(..));
                }
                Builtin::ListRec => out.extend(listrec::list_rec_hint(ctx, d)),
                Builtin::NewType => out.extend(newtype::newtype_hint(ctx, env.strict_data, d)),
                Builtin::Negation => out.extend(f_negation.drain(..)),
                Builtin::Unsafe => out.extend(unsafe_::unsafe_hint(ctx, &env.noinline, d)),
                Builtin::Fixities => out.extend(fixities::fixities_hint(ctx, &hints.fixities, d)),
                Builtin::Smell if !hints.smells.is_empty() => out.extend(smell::smell_hint(ctx, &hints.smells, d)),
                Builtin::NumLiteral if env.numeric_underscores => out.extend(numliteral::num_literal_hint(ctx, d)),
                _ => {}
            }
        }
        return out;
    }
    for b in &hints.builtin {
        let slot = 1 + ALL_BUILTINS.iter().position(|x| x == b).unwrap_or(0);
        timed(slot, || match b {
            Builtin::Naming => out.extend(naming::naming_hint(ctx, &env.seen_names, d)),
            Builtin::Bracket => out.extend(bracket::bracket_hint(ctx, d)),
            Builtin::Lambda => out.extend(lambda::lambda_hint(ctx, d)),
            Builtin::Stutter => out.extend(stutter::stutter_hint(ctx, d)),
            Builtin::Pattern => out.extend(pattern::pattern_hint(ctx, env, d)),
            Builtin::Monad if !env.rebindable => out.extend(monad::monad_hint(ctx, d)),
            Builtin::List => out.extend(list::list_hint(ctx, env.overloaded_lists, d)),
            Builtin::ListRec => out.extend(listrec::list_rec_hint(ctx, d)),
            Builtin::NewType => out.extend(newtype::newtype_hint(ctx, env.strict_data, d)),
            Builtin::Negation => out.extend(negation::negation_hint(ctx, d)),
            Builtin::Unsafe => out.extend(unsafe_::unsafe_hint(ctx, &env.noinline, d)),
            Builtin::Fixities => out.extend(fixities::fixities_hint(ctx, &hints.fixities, d)),
            Builtin::Smell if !hints.smells.is_empty() => out.extend(smell::smell_hint(ctx, &hints.smells, d)),
            Builtin::NumLiteral if env.numeric_underscores => out.extend(numliteral::num_literal_hint(ctx, d)),
            _ => {}
        });
    }
    out
}

pub fn file_arc(s: &str) -> Arc<str> {
    Arc::from(s)
}
