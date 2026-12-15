//! Import scopes, a port of HLint's `GHC.Util.Scope`.
//!
//! Each `Scope` stores a compact flat `entries` + `name_pool` representation
//! (avoiding deep-cloning `ImportDecl` ASTs) and lazily builds hash indices
//! only when a module with many imports actually performs a slow scope lookup.

use crate::ast::*;
use crate::hs::noloc;
use crate::span::Str;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::{Arc, OnceLock};

const NONE_IDX: u32 = u32::MAX;
const INDEX_THRESHOLD: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum ListKind {
    Open,
    Hiding,
    Explicit { has_thing_all: bool },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ImportEntry {
    module: Str,
    as_: Option<Str>,
    qualified: bool,
    list_kind: ListKind,
    name_start: u32,
    name_len: u32,
}

#[derive(Debug)]
struct ScopeIndex {
    unqual_open_modules: FxHashSet<Str>,
    unqual_always_poss: Vec<u32>,
    unqual_explicit: FxHashMap<Str, u32>,
    unqual_explicit_nodes: Vec<(u32, u32)>,
    by_qual: FxHashMap<Str, u32>,
    by_qual_nodes: Vec<(u32, u32)>,
}

impl ScopeIndex {
    fn build(entries: &[ImportEntry], name_pool: &[Str]) -> ScopeIndex {
        let mut unqual_open_modules = FxHashSet::default();
        let mut unqual_always_poss = Vec::new();
        let mut unqual_explicit: FxHashMap<Str, u32> = FxHashMap::default();
        let mut unqual_explicit_nodes: Vec<(u32, u32)> = Vec::new();
        let mut by_qual: FxHashMap<Str, u32> = FxHashMap::default();
        let mut by_qual_nodes: Vec<(u32, u32)> = Vec::with_capacity(entries.len() * 2);

        for (idx_usize, e) in entries.iter().enumerate().rev() {
            let idx = idx_usize as u32;
            let head = by_qual.entry(e.module.clone()).or_insert(NONE_IDX);
            let node = by_qual_nodes.len() as u32;
            by_qual_nodes.push((idx, *head));
            *head = node;
            if let Some(a) = &e.as_ {
                if a != &e.module {
                    let head = by_qual.entry(a.clone()).or_insert(NONE_IDX);
                    let node = by_qual_nodes.len() as u32;
                    by_qual_nodes.push((idx, *head));
                    *head = node;
                }
            }
            if !e.qualified {
                match e.list_kind {
                    ListKind::Open => {
                        unqual_open_modules.insert(e.module.clone());
                    }
                    ListKind::Hiding => {}
                    ListKind::Explicit { .. } => {
                        let slice = &name_pool[e.name_start as usize..(e.name_start + e.name_len) as usize];
                        for name in slice {
                            let head = unqual_explicit.entry(name.clone()).or_insert(NONE_IDX);
                            let node = unqual_explicit_nodes.len() as u32;
                            unqual_explicit_nodes.push((idx, *head));
                            *head = node;
                        }
                    }
                }
            }
        }
        for (idx_usize, e) in entries.iter().enumerate() {
            if !e.qualified {
                match e.list_kind {
                    ListKind::Open | ListKind::Hiding | ListKind::Explicit { has_thing_all: true } => {
                        unqual_always_poss.push(idx_usize as u32);
                    }
                    ListKind::Explicit { has_thing_all: false } => {}
                }
            }
        }
        ScopeIndex {
            unqual_open_modules,
            unqual_always_poss,
            unqual_explicit,
            unqual_explicit_nodes,
            by_qual,
            by_qual_nodes,
        }
    }
}

#[derive(Debug, Default)]
struct ScopeInner {
    entries: Vec<ImportEntry>,
    name_pool: Vec<Str>,
    has_open_prelude: bool,
    index: OnceLock<ScopeIndex>,
}

impl ScopeInner {
    fn new(entries: Vec<ImportEntry>, name_pool: Vec<Str>) -> ScopeInner {
        let has_open_prelude = entries
            .iter()
            .any(|e| !e.qualified && e.list_kind == ListKind::Open && e.module == "Prelude");
        ScopeInner { entries, name_pool, has_open_prelude, index: OnceLock::new() }
    }

    #[inline]
    fn get_index(&self) -> Option<&ScopeIndex> {
        if self.entries.len() <= INDEX_THRESHOLD {
            None
        } else {
            Some(self.index.get_or_init(|| ScopeIndex::build(&self.entries, &self.name_pool)))
        }
    }

    #[inline]
    fn entry_has_name(&self, e: &ImportEntry, tag: &str) -> bool {
        let len = e.name_len as usize;
        if len == 0 {
            return false;
        }
        let start = e.name_start as usize;
        let slice = &self.name_pool[start..start + len];
        if len <= 8 {
            slice.iter().any(|n| n.as_str() == tag)
        } else {
            slice.binary_search_by(|n| n.as_str().cmp(tag)).is_ok()
        }
    }

    #[inline]
    fn check_entry_list(&self, e: &ImportEntry, tag: &str) -> IsImported {
        match e.list_kind {
            ListKind::Open => IsImported::PossiblyImported,
            ListKind::Hiding => {
                if self.entry_has_name(e, tag) {
                    IsImported::NotImported
                } else {
                    IsImported::PossiblyImported
                }
            }
            ListKind::Explicit { has_thing_all } => {
                if self.entry_has_name(e, tag) {
                    IsImported::Imported
                } else if has_thing_all {
                    IsImported::PossiblyImported
                } else {
                    IsImported::NotImported
                }
            }
        }
    }

    #[inline]
    fn check_entry(&self, e: &ImportEntry, qual: Option<&str>, tag: &str) -> IsImported {
        match qual {
            Some(m) => {
                let matches_mod = e.module.as_str() == m || e.as_.as_deref() == Some(m);
                if matches_mod && self.check_entry_list(e, tag) != IsImported::NotImported {
                    IsImported::Imported
                } else {
                    IsImported::NotImported
                }
            }
            None => {
                if e.qualified {
                    IsImported::NotImported
                } else {
                    self.check_entry_list(e, tag)
                }
            }
        }
    }

    fn collect_poss_modules<'a>(&'a self, x: &'a RdrName, ordered: bool, stack: &mut [&'a str; 32], over: &mut Option<Vec<&'a str>>) -> usize {
        let mut n = 0usize;
        let push = |m: &'a str, stack: &mut [&'a str; 32], over: &mut Option<Vec<&'a str>>, n: &mut usize| {
            if let Some(v) = over {
                v.push(m);
            } else if *n < stack.len() {
                stack[*n] = m;
            } else {
                let mut v = Vec::with_capacity(64);
                v.extend_from_slice(stack);
                v.push(m);
                *over = Some(v);
            }
            *n += 1;
        };

        if is_special(x) {
            push("", stack, over, &mut n);
            return n;
        }

        let tag = x.occ.as_str();
        let mut any_certain = false;
        let mut has_prelude = false;

        if let Some(idx) = self.get_index() {
            match x.qual.as_deref() {
                Some(m) => {
                    if let Some(&head) = idx.by_qual.get(m) {
                        let mut cur = head;
                        while cur != NONE_IDX {
                            let (eidx, next) = idx.by_qual_nodes[cur as usize];
                            cur = next;
                            let e = &self.entries[eidx as usize];
                            if self.check_entry_list(e, tag) != IsImported::NotImported {
                                any_certain = true;
                                if e.module == "Prelude" {
                                    has_prelude = true;
                                }
                                push(e.module.as_str(), stack, over, &mut n);
                            }
                        }
                    }
                    if n == 0 {
                        push(m, stack, over, &mut n);
                        any_certain = true;
                    }
                }
                None => {
                    let exp_head = idx.unqual_explicit.get(tag).copied().unwrap_or(NONE_IDX);
                    if !ordered || exp_head == NONE_IDX {
                        let mut cur = exp_head;
                        while cur != NONE_IDX {
                            let (eidx, next) = idx.unqual_explicit_nodes[cur as usize];
                            cur = next;
                            let e = &self.entries[eidx as usize];
                            any_certain = true;
                            if e.module == "Prelude" {
                                has_prelude = true;
                            }
                            push(e.module.as_str(), stack, over, &mut n);
                        }
                        for &eidx in &idx.unqual_always_poss {
                            let e = &self.entries[eidx as usize];
                            let matched = match e.list_kind {
                                ListKind::Open => true,
                                ListKind::Hiding => !self.entry_has_name(e, tag),
                                ListKind::Explicit { has_thing_all: true } => !self.entry_has_name(e, tag),
                                ListKind::Explicit { has_thing_all: false } => false,
                            };
                            if matched {
                                if e.module == "Prelude" {
                                    has_prelude = true;
                                }
                                push(e.module.as_str(), stack, over, &mut n);
                            }
                        }
                    } else {
                        let mut cur = exp_head;
                        let mut ai = 0usize;
                        let ap = &idx.unqual_always_poss;
                        while cur != NONE_IDX || ai < ap.len() {
                            let exp_idx = if cur != NONE_IDX { idx.unqual_explicit_nodes[cur as usize].0 } else { NONE_IDX };
                            let ap_idx = if ai < ap.len() { ap[ai] } else { NONE_IDX };
                            if exp_idx <= ap_idx {
                                let e = &self.entries[exp_idx as usize];
                                any_certain = true;
                                if e.module == "Prelude" {
                                    has_prelude = true;
                                }
                                push(e.module.as_str(), stack, over, &mut n);
                                cur = idx.unqual_explicit_nodes[cur as usize].1;
                                if exp_idx == ap_idx {
                                    ai += 1;
                                }
                            } else {
                                let e = &self.entries[ap_idx as usize];
                                ai += 1;
                                let matched = match e.list_kind {
                                    ListKind::Open => true,
                                    ListKind::Hiding => !self.entry_has_name(e, tag),
                                    ListKind::Explicit { has_thing_all: true } => !self.entry_has_name(e, tag),
                                    ListKind::Explicit { has_thing_all: false } => false,
                                };
                                if matched {
                                    if e.module == "Prelude" {
                                        has_prelude = true;
                                    }
                                    push(e.module.as_str(), stack, over, &mut n);
                                }
                            }
                        }
                    }
                }
            }
        } else {
            let qual = x.qual.as_deref();
            for e in &self.entries {
                let r = self.check_entry(e, qual, tag);
                if r != IsImported::NotImported {
                    if r == IsImported::Imported {
                        any_certain = true;
                    }
                    if e.module == "Prelude" {
                        has_prelude = true;
                    }
                    push(e.module.as_str(), stack, over, &mut n);
                }
            }
            if let Some(m) = qual {
                if n == 0 {
                    push(m, stack, over, &mut n);
                    any_certain = true;
                }
            }
        }

        if !has_prelude && !any_certain {
            if ordered && n > 0 {
                if let Some(v) = over {
                    v.insert(0, "Prelude");
                } else if n < stack.len() {
                    stack.copy_within(0..n, 1);
                    stack[0] = "Prelude";
                } else {
                    let mut v = Vec::with_capacity(64);
                    v.push("Prelude");
                    v.extend_from_slice(stack);
                    *over = Some(v);
                }
                n += 1;
            } else {
                push("Prelude", stack, over, &mut n);
            }
        }
        n
    }
}

/// A scope is a list of import declarations, shared because every hint
/// rule from a configuration package carries the package's imports.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    inner: Arc<ScopeInner>,
}

impl Serialize for Scope {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (&self.inner.entries, &self.inner.name_pool).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Scope {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (entries, name_pool) = <(Vec<ImportEntry>, Vec<Str>)>::deserialize(deserializer)?;
        Ok(Scope { inner: Arc::new(ScopeInner::new(entries, name_pool)) })
    }
}

fn push_import_decl(i: &ImportDecl, entries: &mut Vec<ImportEntry>, name_pool: &mut Vec<Str>) {
    let start = name_pool.len() as u32;
    let list_kind = match &i.list {
        None => ListKind::Open,
        Some((kind, xs)) => {
            let mut has_thing_all = false;
            for x in &xs.node {
                match &x.node {
                    IE::Var(y) | IE::ThingAbs(y) => name_pool.push(y.node.name().node.occ.clone()),
                    IE::ThingAll(y) => {
                        name_pool.push(y.node.name().node.occ.clone());
                        has_thing_all = true;
                    }
                    IE::ThingWith(y, _, ys) => {
                        name_pool.push(y.node.name().node.occ.clone());
                        for z in ys {
                            name_pool.push(z.node.name().node.occ.clone());
                        }
                    }
                    IE::Module(_) => {}
                }
            }
            let slice = &mut name_pool[start as usize..];
            if slice.len() > 1 {
                slice.sort_unstable();
                let mut write = 1;
                for read in 1..slice.len() {
                    if slice[read] != slice[write - 1] {
                        if write != read {
                            slice.swap(write, read);
                        }
                        write += 1;
                    }
                }
                name_pool.truncate(start as usize + write);
            }
            if *kind == ImportListKind::EverythingBut {
                ListKind::Hiding
            } else {
                ListKind::Explicit { has_thing_all }
            }
        }
    };
    let name_len = (name_pool.len() as u32) - start;
    entries.push(ImportEntry {
        module: i.module.node.clone(),
        as_: i.as_.as_ref().map(|a| a.node.clone()),
        qualified: i.qualified != ImportQualified::Not,
        list_kind,
        name_start: start,
        name_len,
    });
}

fn prelude_entry() -> ImportEntry {
    ImportEntry {
        module: Str::from("Prelude"),
        as_: None,
        qualified: false,
        list_kind: ListKind::Open,
        name_start: 0,
        name_len: 0,
    }
}

impl Scope {
    #[inline]
    pub fn ptr_id(&self) -> usize {
        Arc::as_ptr(&self.inner) as usize
    }

    /// `scopeCreate`
    pub fn create(imports: &[LImportDecl]) -> Scope {
        let mut entries = Vec::with_capacity(imports.len() + 1);
        let mut name_pool = Vec::new();
        let mut has_prelude = false;
        for i in imports {
            if matches!(&i.node.pkg_qual, Some((_, p)) if p == "hint") {
                continue;
            }
            if i.node.module.node == "Prelude" {
                has_prelude = true;
            }
            push_import_decl(&i.node, &mut entries, &mut name_pool);
        }
        if !has_prelude {
            entries.insert(0, prelude_entry());
        }
        Scope { inner: Arc::new(ScopeInner::new(entries, name_pool)) }
    }

    pub fn from_decls(imports: Vec<ImportDecl>) -> Scope {
        let mut entries = Vec::with_capacity(imports.len());
        let mut name_pool = Vec::new();
        for i in &imports {
            push_import_decl(i, &mut entries, &mut name_pool);
        }
        Scope { inner: Arc::new(ScopeInner::new(entries, name_pool)) }
    }

    #[inline]
    pub fn with_poss_modules<R>(&self, x: &RdrName, f: impl FnOnce(&[&str]) -> R) -> R {
        let mut stack = [""; 32];
        let mut over: Option<Vec<&str>> = None;
        let n = self.inner.collect_poss_modules(x, false, &mut stack, &mut over);
        let slice: &[&str] = match &over {
            Some(v) => v.as_slice(),
            None => &stack[..n],
        };
        f(slice)
    }
}

#[inline]
pub fn is_special(n: &RdrName) -> bool {
    n.exact
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum IsImported {
    Imported,
    PossiblyImported,
    NotImported,
}

/// `possModules`: which modules a name could come from. Prelude is added
/// unless we are certain.
pub fn poss_modules(scope: &Scope, x: &RdrName) -> Vec<Str> {
    let mut stack = [""; 32];
    let mut over: Option<Vec<&str>> = None;
    let n = scope.inner.collect_poss_modules(x, true, &mut stack, &mut over);
    let slice: &[&str] = match &over {
        Some(v) => v.as_slice(),
        None => &stack[..n],
    };
    slice.iter().map(|&s| Str::from(s)).collect()
}

/// `importedUnqualified`
pub fn imported_unqualified(scope: &Scope, x: &RdrName) -> Vec<Str> {
    if is_special(x) {
        return Vec::new();
    }
    let inner = &scope.inner;
    let tag = x.occ.as_str();
    let mut out = Vec::new();
    if let Some(idx) = inner.get_index() {
        match x.qual.as_deref() {
            Some(m) => {
                if let Some(&head) = idx.by_qual.get(m) {
                    let mut cur = head;
                    while cur != NONE_IDX {
                        let (eidx, next) = idx.by_qual_nodes[cur as usize];
                        cur = next;
                        let e = &inner.entries[eidx as usize];
                        if inner.check_entry_list(e, tag) != IsImported::NotImported {
                            out.push(e.module.clone());
                        }
                    }
                }
            }
            None => {
                if let Some(&head) = idx.unqual_explicit.get(tag) {
                    let mut cur = head;
                    while cur != NONE_IDX {
                        let (eidx, next) = idx.unqual_explicit_nodes[cur as usize];
                        cur = next;
                        out.push(inner.entries[eidx as usize].module.clone());
                    }
                }
            }
        }
    } else {
        let qual = x.qual.as_deref();
        for e in &inner.entries {
            if inner.check_entry(e, qual, tag) == IsImported::Imported {
                out.push(e.module.clone());
            }
        }
    }
    out
}

/// `scopeMatch`: could two names in two scopes refer to the same thing?
#[inline]
pub fn scope_match(a: &Scope, x: &RdrName, b: &Scope, y: &RdrName) -> bool {
    if is_special(x) && is_special(y) {
        return x.occ == y.occ;
    }
    if is_special(x) || is_special(y) {
        return false;
    }
    if x.occ != y.occ {
        return false;
    }
    // Fast path: two unqualified names when both scopes have an open `import Prelude`.
    if x.qual.is_none() && y.qual.is_none() && a.inner.has_open_prelude && b.inner.has_open_prelude {
        return true;
    }
    scope_match_slow(a, x, b, y)
}

fn scope_match_slow(a: &Scope, x: &RdrName, b: &Scope, y: &RdrName) -> bool {
    let mut sb_stack = [""; 32];
    let mut sb_over: Option<Vec<&str>> = None;
    let nb = b.inner.collect_poss_modules(y, false, &mut sb_stack, &mut sb_over);
    let pb: &[&str] = match &sb_over {
        Some(v) => v.as_slice(),
        None => &sb_stack[..nb],
    };

    if x.qual.is_none() {
        if let Some(aidx) = a.inner.get_index() {
            if !aidx.unqual_open_modules.is_empty() {
                for &m in pb {
                    if aidx.unqual_open_modules.contains(m) {
                        return true;
                    }
                }
            }
        }
    }

    let mut sa_stack = [""; 32];
    let mut sa_over: Option<Vec<&str>> = None;
    let na = a.inner.collect_poss_modules(x, false, &mut sa_stack, &mut sa_over);
    let pa: &[&str] = match &sa_over {
        Some(v) => v.as_slice(),
        None => &sa_stack[..na],
    };

    pa.iter().any(|m| pb.contains(m))
}

/// `scopeMove`: a name valid in the new scope for a name in the old.
pub fn scope_move(a: &Scope, x: &LName, b: &Scope) -> LName {
    let name = &x.node;
    if name.exact {
        return x.clone();
    }
    let unq = |n: &LName| -> LName { Located::new(n.span, RdrName { qual: None, occ: n.node.occ.clone(), ns: n.node.ns, exact: false }) };
    let mut sa_stack = [""; 32];
    let mut sa_over: Option<Vec<&str>> = None;
    let na = a.inner.collect_poss_modules(name, true, &mut sa_stack, &mut sa_over);
    let real: &[&str] = match &sa_over {
        Some(v) => v.as_slice(),
        None => &sa_stack[..na],
    };
    let tag = name.occ.as_str();
    let bi = &b.inner;
    let mut first_imp: Option<&ImportEntry> = None;
    let mut all_qualified = true;
    let mut first_alias: Option<&str> = None;
    if let Some(bidx) = bi.get_index() {
        for &rm in real {
            if let Some(&head) = bidx.by_qual.get(rm) {
                let mut cur = head;
                while cur != NONE_IDX {
                    let (eidx, next) = bidx.by_qual_nodes[cur as usize];
                    cur = next;
                    let e = &bi.entries[eidx as usize];
                    if bi.check_entry_list(e, tag) != IsImported::NotImported {
                        if first_imp.is_none() {
                            first_imp = Some(e);
                        }
                        if !e.qualified {
                            all_qualified = false;
                        }
                        if first_alias.is_none() {
                            if let Some(al) = &e.as_ {
                                first_alias = Some(al.as_str());
                            }
                        }
                    }
                }
            }
        }
    } else {
        for &rm in real {
            for e in &bi.entries {
                if bi.check_entry(e, Some(rm), tag) != IsImported::NotImported {
                    if first_imp.is_none() {
                        first_imp = Some(e);
                    }
                    if !e.qualified {
                        all_qualified = false;
                    }
                    if first_alias.is_none() {
                        if let Some(al) = &e.as_ {
                            first_alias = Some(al.as_str());
                        }
                    }
                }
            }
        }
    }
    match first_imp {
        None => {
            if real.contains(&"Prelude") {
                unq(x)
            } else if let Some(&m) = real.first() {
                noloc(RdrName { qual: Some(Str::from(m)), occ: name.occ.clone(), ns: name.ns, exact: false })
            } else {
                x.clone()
            }
        }
        Some(imp) => {
            if all_qualified {
                let m = first_alias.unwrap_or(imp.module.as_str());
                noloc(RdrName { qual: Some(Str::from(m)), occ: name.occ.clone(), ns: name.ns, exact: false })
            } else {
                unq(x)
            }
        }
    }
}
