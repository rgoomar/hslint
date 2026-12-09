//! Import scopes, a port of HLint's `GHC.Util.Scope`.

use crate::ast::*;
use crate::hs::noloc;
use crate::span::Str;

/// A scope is a list of import declarations, shared because every hint
/// rule from a configuration package carries the package's imports.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub imports: std::sync::Arc<Vec<ImportDecl>>,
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

impl Scope {
    /// `scopeCreate`
    pub fn create(imports: &[LImportDecl]) -> Scope {
        let res: Vec<ImportDecl> =
            imports.iter().filter(|i| !matches!(&i.node.pkg_qual, Some((_, p)) if p == "hint")).map(|i| i.node.clone()).collect();
        let mut out = Vec::with_capacity(res.len() + 1);
        if !res.iter().any(|i| i.module.node == "Prelude") {
            out.push(simple_import("Prelude"));
        }
        out.extend(res);
        Scope { imports: std::sync::Arc::new(out) }
    }

    pub fn from_decls(imports: Vec<ImportDecl>) -> Scope {
        Scope { imports: std::sync::Arc::new(imports) }
    }

    pub fn append(&mut self, o: &Scope) {
        std::sync::Arc::make_mut(&mut self.imports).extend(o.imports.iter().cloned());
    }
}

pub fn is_special(n: &RdrName) -> bool {
    n.exact
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum IsImported {
    Imported,
    PossiblyImported,
    NotImported,
}

fn unwrap_name(w: &IEWrappedName) -> &str {
    &w.name().node.occ
}

/// `possImport`: could the name come from this import?
fn poss_import(i: &ImportDecl, n: &RdrName) -> IsImported {
    poss_import_(i, n, false)
}

/// `as_unqualified`: treat the import as not qualified, as HLint does by
/// rewriting the import before recursing.
fn poss_import_(i: &ImportDecl, n: &RdrName, as_unqualified: bool) -> IsImported {
    if is_special(n) {
        return IsImported::NotImported;
    }
    match &n.qual {
        Some(m) => {
            let matches_mod = i.module.node == *m || i.as_.as_ref().map(|a| a.node == *m).unwrap_or(false);
            let un = RdrName { qual: None, occ: n.occ.clone(), ns: n.ns, exact: false };
            if matches_mod && poss_import_(i, &un, true) != IsImported::NotImported {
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
                    let tag: &str = &n.occ;
                    let mut any_true = false;
                    let mut any_none = false;
                    for x in xs.node.iter() {
                        let m = match &x.node {
                            IE::Var(y) => Some(tag == unwrap_name(&y.node)),
                            IE::ThingAbs(y) => Some(tag == unwrap_name(&y.node)),
                            IE::ThingAll(y) => {
                                if tag == unwrap_name(&y.node) {
                                    Some(true)
                                } else {
                                    None
                                }
                            }
                            IE::ThingWith(y, _, ys) => {
                                Some(tag == unwrap_name(&y.node) || ys.iter().any(|z| tag == unwrap_name(&z.node)))
                            }
                            IE::Module(_) => Some(false),
                        };
                        match m {
                            Some(true) => any_true = true,
                            None => any_none = true,
                            _ => {}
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
    let res0: Vec<(Str, bool)> = scope
        .imports
        .iter()
        .filter_map(|i| {
            let r = poss_import(i, x);
            if r != IsImported::NotImported { Some((i.module.node.clone(), r == IsImported::Imported)) } else { None }
        })
        .collect();
    let res: Vec<(Str, bool)> = if is_special(x) {
        vec![(Str::from(""), true)]
    } else if let Some(m) = &x.qual {
        let mut v = Vec::new();
        if res0.is_empty() {
            v.push((m.clone(), true));
        }
        v.extend(res0);
        v
    } else {
        res0
    };
    let prelude = Str::from("Prelude");
    let mut out = Vec::new();
    if !res.iter().any(|(m, _)| *m == prelude) && !res.iter().any(|(_, b)| *b) {
        out.push(prelude);
    }
    out.extend(res.into_iter().map(|x| x.0));
    out
}

/// `importedUnqualified`
pub fn imported_unqualified(scope: &Scope, x: &RdrName) -> Vec<Str> {
    scope.imports.iter().filter(|i| poss_import(i, x) == IsImported::Imported).map(|i| i.module.node.clone()).collect()
}

/// `scopeMatch`: could two names in two scopes refer to the same thing?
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
