//! Import scopes, a port of HLint's `GHC.Util.Scope`.

use crate::ast::*;
use crate::hs::noloc;
use crate::span::Str;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A scope is a list of import declarations, shared because every hint
/// rule from a configuration package carries the package's imports.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub imports: std::sync::Arc<Vec<ImportDecl>>,
    /// True iff `imports` contains an unqualified `import Prelude` with no
    /// import/hiding list, in which case `"Prelude"` is always in
    /// `poss_modules(self, x)` for any non-special unqualified `x`.
    has_open_prelude: bool,
}

impl Serialize for Scope {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (&*self.imports, self.has_open_prelude).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Scope {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (imports, has_open_prelude) = <(Vec<ImportDecl>, bool)>::deserialize(deserializer)?;
        Ok(Scope { imports: std::sync::Arc::new(imports), has_open_prelude })
    }
}

fn simple_import(m: &str) -> ImportDecl {
    ImportDecl {
        module: noloc(Str::from(m)),
        pkg_qual: None,
        source: false,
        safe: false,
        qualified: ImportQualified::Not,
        as_: None,
        list: None,
        level: None,
    }
}

fn check_open_prelude(imports: &[ImportDecl]) -> bool {
    imports.iter().any(|i| i.module.node == "Prelude" && i.qualified == ImportQualified::Not && i.list.is_none())
}

impl Scope {
    /// `scopeCreate`
    pub fn create(imports: &[LImportDecl]) -> Scope {
        let mut out = Vec::with_capacity(imports.len() + 1);
        let mut has_prelude = false;
        for i in imports {
            if matches!(&i.node.pkg_qual, Some((_, p)) if p == "hint") {
                continue;
            }
            if i.node.module.node == "Prelude" {
                has_prelude = true;
            }
            out.push(i.node.clone());
        }
        if !has_prelude {
            out.insert(0, simple_import("Prelude"));
        }
        let has_open_prelude = check_open_prelude(&out);
        Scope { imports: std::sync::Arc::new(out), has_open_prelude }
    }

    pub fn from_decls(imports: Vec<ImportDecl>) -> Scope {
        let has_open_prelude = check_open_prelude(&imports);
        Scope { imports: std::sync::Arc::new(imports), has_open_prelude }
    }

    pub fn append(&mut self, o: &Scope) {
        std::sync::Arc::make_mut(&mut self.imports).extend(o.imports.iter().cloned());
        self.has_open_prelude |= o.has_open_prelude;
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

#[inline]
fn unwrap_name(w: &IEWrappedName) -> &str {
    &w.name().node.occ
}

/// `possImport`: could the name come from this import?
#[inline]
fn poss_import(i: &ImportDecl, n: &RdrName) -> IsImported {
    if is_special(n) {
        return IsImported::NotImported;
    }
    poss_import_raw(i, n.qual.as_deref(), n.occ.as_str(), false)
}

fn poss_import_raw(i: &ImportDecl, qual: Option<&str>, tag: &str, as_unqualified: bool) -> IsImported {
    match qual {
        Some(m) => {
            let matches_mod = i.module.node.as_str() == m || i.as_.as_ref().is_some_and(|a| a.node.as_str() == m);
            if matches_mod && poss_import_raw(i, None, tag, true) != IsImported::NotImported {
                IsImported::Imported
            } else {
                IsImported::NotImported
            }
        }
        None => {
            if !as_unqualified && i.qualified != ImportQualified::Not {
                return IsImported::NotImported;
            }
            match &i.list {
                None => IsImported::PossiblyImported,
                Some((kind, xs)) => {
                    let hide = *kind == ImportListKind::EverythingBut;
                    let mut any_true = false;
                    let mut any_none = false;
                    for x in xs.node.iter() {
                        match &x.node {
                            IE::Var(y) | IE::ThingAbs(y) => {
                                if tag == unwrap_name(&y.node) {
                                    any_true = true;
                                    break;
                                }
                            }
                            IE::ThingAll(y) => {
                                if tag == unwrap_name(&y.node) {
                                    any_true = true;
                                    break;
                                } else {
                                    any_none = true;
                                }
                            }
                            IE::ThingWith(y, _, ys) => {
                                if tag == unwrap_name(&y.node) || ys.iter().any(|z| tag == unwrap_name(&z.node)) {
                                    any_true = true;
                                    break;
                                }
                            }
                            IE::Module(_) => {}
                        }
                    }
                    if hide {
                        if any_true { IsImported::NotImported } else { IsImported::PossiblyImported }
                    } else if any_true {
                        IsImported::Imported
                    } else if any_none {
                        IsImported::PossiblyImported
                    } else {
                        IsImported::NotImported
                    }
                }
            }
        }
    }
}

/// `possModules`: which modules a name could come from. Prelude is added
/// unless we are certain.
pub fn poss_modules(scope: &Scope, x: &RdrName) -> Vec<Str> {
    if is_special(x) {
        return vec![Str::from("")];
    }
    let mut out: Vec<Str> = Vec::new();
    let mut any_certain = false;
    let mut has_prelude = false;
    for i in scope.imports.iter() {
        let r = poss_import_raw(i, x.qual.as_deref(), x.occ.as_str(), false);
        if r != IsImported::NotImported {
            if r == IsImported::Imported {
                any_certain = true;
            }
            if i.module.node == "Prelude" {
                has_prelude = true;
            }
            out.push(i.module.node.clone());
        }
    }
    if let Some(m) = &x.qual {
        if out.is_empty() {
            out.push(m.clone());
            any_certain = true;
        }
    }
    if !has_prelude && !any_certain {
        out.insert(0, Str::from("Prelude"));
    }
    out
}

/// `importedUnqualified`
pub fn imported_unqualified(scope: &Scope, x: &RdrName) -> Vec<Str> {
    scope.imports.iter().filter(|i| poss_import(i, x) == IsImported::Imported).map(|i| i.module.node.clone()).collect()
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
    if x.qual.is_none() && y.qual.is_none() && a.has_open_prelude && b.has_open_prelude {
        return true;
    }
    scope_match_slow(a, x, b, y)
}

fn scope_match_slow(a: &Scope, x: &RdrName, b: &Scope, y: &RdrName) -> bool {
    let pa = poss_modules(a, x);
    let pb = poss_modules(b, y);
    pa.iter().any(|m| pb.contains(m))
}

/// `scopeMove`: a name valid in the new scope for a name in the old.
pub fn scope_move(a: &Scope, x: &LName, b: &Scope) -> LName {
    let name = &x.node;
    if name.exact {
        return x.clone();
    }
    let unq = |n: &LName| -> LName { Located::new(n.span, RdrName { qual: None, occ: n.node.occ.clone(), ns: n.node.ns, exact: false }) };
    let real: Vec<LName> = poss_modules(a, name)
        .into_iter()
        .map(|m| noloc(RdrName { qual: Some(m), occ: name.occ.clone(), ns: name.ns, exact: false }))
        .collect();
    let imps: Vec<&ImportDecl> =
        real.iter().flat_map(|r| b.imports.iter().filter(move |i| poss_import(i, &r.node) != IsImported::NotImported)).collect();
    match imps.first() {
        None => {
            if real.iter().any(|r| r.node.qual.as_deref() == Some("Prelude")) {
                unq(x)
            } else {
                real.into_iter().next().unwrap_or_else(|| x.clone())
            }
        }
        Some(imp) => {
            if imps.iter().all(|i| i.qualified != ImportQualified::Not) {
                let m = imps.iter().find_map(|i| i.as_.as_ref().map(|a| a.node.clone())).unwrap_or_else(|| imp.module.node.clone());
                noloc(RdrName { qual: Some(m), occ: name.occ.clone(), ns: name.ns, exact: false })
            } else {
                unq(x)
            }
        }
    }
}
