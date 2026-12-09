//! `Hint.Restrict`: restricted modules, extensions, flags and functions.

use super::{wildcard_match, Ctx};
use crate::ast::*;
use crate::config::{
    ImportStyle, Note, QualifiedStyle, Restrict, RestrictIdents, RestrictType, RestrictTypeApp, Setting, Severity,
};
use crate::idea::Idea;
use crate::pragmas::{flags, language_pragmas, module_pragmas};
use crate::pretty::ppr::{ppr_import, ppr_rdr, show};
use crate::scope::poss_modules;
use crate::span::Span;
use crate::visit::{walk_expr, walk_pat, Visitor};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct RestrictItem {
    as_: Vec<String>,
    as_required: Option<bool>,
    import_style: Option<ImportStyle>,
    qualified_style: Option<QualifiedStyle>,
    within: Vec<(String, String)>,
    idents: RestrictIdents,
    message: Option<String>,
}

fn concat_msg(a: &Option<String>, b: &Option<String>) -> Option<String> {
    match (a, b) {
        (Some(x), Some(y)) => Some(format!("{}{}", x, y)),
        (Some(x), None) => Some(x.clone()),
        (None, Some(y)) => Some(y.clone()),
        (None, None) => None,
    }
}

impl RestrictItem {
    fn combine(&self, o: &RestrictItem) -> RestrictItem {
        let mut as_ = self.as_.clone();
        as_.extend(o.as_.iter().cloned());
        let mut within = self.within.clone();
        within.extend(o.within.iter().cloned());
        let idents = match (&self.idents, &o.idents) {
            (RestrictIdents::NoRestrict, x) | (x, RestrictIdents::NoRestrict) => x.clone(),
            (RestrictIdents::Forbid(a), RestrictIdents::Forbid(b)) => RestrictIdents::Forbid(a.iter().chain(b.iter()).cloned().collect()),
            (RestrictIdents::Only(a), RestrictIdents::Only(b)) => RestrictIdents::Only(a.iter().chain(b.iter()).cloned().collect()),
            (a, b) => {
                eprintln!("Incompatible restrictions: {:?} {:?}", a, b);
                std::process::exit(1)
            }
        };
        RestrictItem {
            as_,
            as_required: self.as_required.or(o.as_required),
            import_style: self.import_style.or(o.import_style),
            qualified_style: self.qualified_style.or(o.qualified_style),
            within,
            idents,
            message: concat_msg(&self.message, &o.message),
        }
    }
}

type FunEntry = (Vec<(String, String)>, Option<String>, Option<(usize, RestrictTypeApp)>);

fn combine_fun(a: &FunEntry, b: &FunEntry) -> FunEntry {
    let mut w = a.0.clone();
    w.extend(b.0.iter().cloned());
    let ta = match (a.2, b.2) {
        (Some(x), Some(y)) => Some(if x.0 >= y.0 { x } else { y }),
        (x, None) => x,
        (None, y) => y,
    };
    (w, concat_msg(&a.1, &b.1), ta)
}

/// The restrictions from the settings, computed once.
#[derive(Default)]
pub struct Restrictions {
    fun_default: bool,
    /// name -> (module or "" for none -> entry)
    functions: HashMap<String, BTreeMap<Option<String>, FunEntry>>,
    others: HashMap<RestrictType, (bool, BTreeMap<String, RestrictItem>)>,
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
        let rfs: Vec<&Restrict> = rs.iter().copied().filter(|r| r.rtype == RestrictType::Function).collect();
        let mut functions: HashMap<String, BTreeMap<Option<String>, FunEntry>> = HashMap::new();
        for (i, r) in rfs.iter().enumerate() {
            for s in &r.name {
                let (modu, name) = match s.rfind('.') {
                    Some(k) => {
                        let m = &s[..k];
                        (if m.is_empty() && k == 0 { Some(String::new()) } else { Some(m.to_string()) }, s[k + 1..].to_string())
                    }
                    None => (None, s.clone()),
                };
                let entry: FunEntry = (r.within.clone(), r.message.clone(), r.type_app.map(|t| (i, t)));
                // Map.fromListWith (<>): new <> old
                let m = functions.entry(name).or_default();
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
        let fun_default = rfs.iter().all(|r| r.default);
        let mut others: HashMap<RestrictType, (bool, BTreeMap<String, RestrictItem>)> = HashMap::new();
        for t in [RestrictType::Module, RestrictType::Extension, RestrictType::Flag] {
            let group: Vec<&Restrict> = rs.iter().copied().filter(|r| r.rtype == t).collect();
            if group.is_empty() {
                continue;
            }
            let def = group.iter().all(|r| r.default);
            // fromListWith (++) reverses the list, then fromListWith (<>)
            // combines new <> old: the result is in settings order.
            let mut m: BTreeMap<String, RestrictItem> = BTreeMap::new();
            for r in group.iter().rev() {
                for s in &r.name {
                    let item = RestrictItem {
                        as_: r.as_.clone(),
                        as_required: r.as_required,
                        import_style: r.import_style,
                        qualified_style: r.qualified_style,
                        within: r.within.clone(),
                        idents: r.idents.clone(),
                        message: r.message.clone(),
                    };
                    let c = match m.get(s) {
                        Some(old) => item.combine(old),
                        None => item,
                    };
                    m.insert(s.clone(), c);
                }
            }
            others.insert(t, (def, m));
        }
        Restrictions { fun_default, functions, others }
    }
}

fn within(modu: &str, func: &str, xs: &[(String, String)]) -> bool {
    xs.iter().any(|(a, b)| (wildcard_match(a, modu) || a.is_empty()) && (wildcard_match(b, func) || b.is_empty()))
}

fn note_may_break() -> Note {
    Note::Note("may break the code".to_string())
}

fn idea_message(message: &Option<String>, mut i: Idea) -> Idea {
    i.notes = vec![match message {
        Some(m) => Note::Note(m.clone()),
        None => note_may_break(),
    }];
    i
}

fn check_pragmas(ctx: &Ctx, r: &Restrictions, modu: &str, out: &mut Vec<Idea>) {
    let ps = module_pragmas(ctx.m);
    let fl = flags(&ps);
    let ex = language_pragmas(&ps);
    for (tag, name, xs) in [(RestrictType::Flag, "flags", &fl), (RestrictType::Extension, "extensions", &ex)] {
        let Some((def, mp)) = r.others.get(&tag) else { continue };
        for (c, les) in xs.iter() {
            let is_good = |x: &String| match mp.get(x) {
                Some(it) => within(modu, "", &it.within),
                None => *def,
            };
            let bad: Vec<&String> = les.iter().filter(|x| !is_good(x)).collect();
            if bad.is_empty() {
                continue;
            }
            let notes = bad
                .iter()
                .map(|x| match mp.get(*x).and_then(|it| it.message.clone()) {
                    Some(m) => Note::Note(m),
                    None => note_may_break(),
                })
                .collect();
            out.push(ctx.raw_idea(Severity::Warning, &format!("Avoid restricted {}", name), c.span, c.text.clone(), None, notes, vec![]));
        }
    }
}

fn lookup_restrict_item(name: &str, mp: &BTreeMap<String, RestrictItem>) -> Vec<RestrictItem> {
    let mut wild: Vec<RestrictItem> = mp.iter().filter(|(k, _)| k.contains('*') && wildcard_match(k, name)).map(|(_, v)| v.clone()).collect();
    wild.reverse();
    match mp.get(name) {
        None => wild,
        Some(exact) => {
            let mut acc = exact.clone();
            for w in &wild {
                acc = acc.combine(w);
            }
            vec![acc]
        }
    }
}

fn import_list_idents(ies: &[LIE]) -> Vec<String> {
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
    let mut out = Vec::new();
    for ie in ies {
        match &ie.node {
            IE::Var(n) | IE::ThingAbs(n) | IE::ThingAll(n) => out.extend(from_name(&n.node)),
            IE::ThingWith(n, _, ns) => {
                out.extend(from_name(&n.node));
                for x in ns {
                    out.extend(from_name(&x.node));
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

fn check_import(ctx: &Ctx, modu: &str, i: &LImportDecl, it: &RestrictItem) -> Option<Idea> {
    let d = &i.node;
    let warn_ = |hint: &str, to: Option<String>| ctx.raw_idea(Severity::Warning, hint, i.span, show_import(d), to, vec![], vec![]);
    if !within(modu, "", &it.within) {
        return Some(warn_("Avoid restricted module", None));
    }
    let imported: HashSet<String> = match &d.list {
        Some((ImportListKind::Exactly, lxs)) => import_list_idents(&lxs.node).into_iter().collect(),
        _ => HashSet::new(),
    };
    let invalid = match &it.idents {
        RestrictIdents::NoRestrict => false,
        RestrictIdents::Forbid(bad) => bad.iter().any(|b| imported.contains(b)),
        RestrictIdents::Only(only) => imported.iter().any(|x| !only.contains(x)),
    };
    if invalid {
        return Some(warn_("Avoid restricted identifiers", None));
    }
    let qual_allowed = if it.as_.is_empty() {
        true
    } else {
        match &d.as_ {
            None => !it.as_required.unwrap_or(false),
            Some(a) => it.as_.iter().any(|x| *x == a.node.as_str()),
        }
    };
    if !qual_allowed {
        let mut i2 = d.clone();
        i2.as_ = it.as_.first().map(|a| crate::hs::noloc(a.as_str().into()));
        return Some(warn_("Avoid restricted alias", Some(show_import(&i2))));
    }
    #[derive(PartialEq, Clone, Copy)]
    enum Q {
        PostOrPre,
        Is(ImportQualified),
    }
    let expected_qual_style = match it.qualified_style.unwrap_or(QualifiedStyle::Unrestricted) {
        QualifiedStyle::Unrestricted => (Q::PostOrPre, "qualified".to_string()),
        QualifiedStyle::Post => (Q::Is(ImportQualified::Post), "post-qualified".to_string()),
        QualifiedStyle::Pre => (Q::Is(ImportQualified::Pre), "pre-qualified".to_string()),
    };
    let explicit_list = matches!(&d.list, Some((ImportListKind::Exactly, _)));
    let (expected, expected_hiding): (Option<(Q, String)>, Option<Option<(ImportListKind, Located<Vec<LIE>>)>>) =
        match it.import_style.unwrap_or(ImportStyle::Unrestricted) {
            ImportStyle::Unrestricted => {
                if d.qualified == ImportQualified::Not {
                    (None, None)
                } else {
                    (Some((expected_qual_style.0, format!("{} or unqualified", expected_qual_style.1))), None)
                }
            }
            ImportStyle::Qualified => (Some(expected_qual_style.clone()), None),
            ImportStyle::ExplicitOrQualified => {
                if explicit_list {
                    (None, None)
                } else {
                    (Some((expected_qual_style.0, format!("{} or with an explicit import list", expected_qual_style.1))), None)
                }
            }
            ImportStyle::Explicit => {
                if explicit_list {
                    (None, None)
                } else {
                    (Some((Q::Is(ImportQualified::Not), "unqualified".into())), Some(Some((ImportListKind::Exactly, crate::hs::noloc(vec![])))))
                }
            }
            ImportStyle::Unqualified => (Some((Q::Is(ImportQualified::Not), "unqualified".into())), None),
        };
    let qual_idea = match &expected {
        Some((Q::Is(q), _)) if *q == d.qualified => None,
        Some((Q::PostOrPre, _)) if matches!(d.qualified, ImportQualified::Post | ImportQualified::Pre) => None,
        x => x.clone(),
    };
    if let Some((q, hint)) = qual_idea {
        let mut i2 = d.clone();
        i2.qualified = match q {
            Q::Is(x) => x,
            Q::PostOrPre => ImportQualified::Pre,
        };
        if let Some(h) = expected_hiding {
            i2.list = h;
        }
        let msg = format!("{} should be imported {}", d.module.node, hint);
        return Some(warn_(&msg, Some(show_import(&i2))));
    }
    None
}

fn check_imports(ctx: &Ctx, r: &Restrictions, modu: &str, out: &mut Vec<Idea>) {
    let Some((def, mp)) = r.others.get(&RestrictType::Module) else { return };
    for i in &ctx.m.module.imports {
        let mut items = lookup_restrict_item(&i.node.module.node, mp);
        if items.is_empty() {
            items.push(RestrictItem {
                as_: vec![],
                as_required: None,
                import_style: None,
                qualified_style: None,
                within: if *def { vec![(String::new(), String::new())] } else { vec![] },
                idents: RestrictIdents::NoRestrict,
                message: None,
            });
        }
        for it in &items {
            if let Some(idea) = check_import(ctx, modu, i, it) {
                out.push(idea_message(&it.message, idea));
            }
        }
    }
}

/// Every located name in a declaration, in traversal order. A quasi-quoter
/// is an unlocated name in GHC 9.12, so `universeBi` does not find it. GHC
/// 9.14 locates it.
fn decl_all_names(d: &LDecl) -> Vec<&LName> {
    if crate::ghc::is_914() {
        return crate::hs::decl_names(d);
    }
    struct Q(HashSet<*const LName>);
    impl Q {
        fn splice(&mut self, s: &Splice) {
            if let Splice::QuasiQuote(n, _) = s {
                self.0.insert(n as *const LName);
            }
        }
    }
    impl<'a> Visitor<'a> for Q {
        fn visit_expr(&mut self, e: &'a LExpr) {
            if let Expr::UntypedSplice(s) = &e.node {
                self.splice(s);
            }
            walk_expr(self, e)
        }
        fn visit_pat(&mut self, p: &'a LPat) {
            if let Pat::Splice(s) = &p.node {
                self.splice(s);
            }
            walk_pat(self, p)
        }
        fn visit_type(&mut self, t: &'a LType) {
            if let Type::Splice(s) = &t.node {
                self.splice(s);
            }
            crate::visit::walk_type(self, t)
        }
    }
    let mut q = Q(HashSet::new());
    if let Decl::Splice(s) = &d.node {
        q.splice(&s.splice);
    }
    crate::visit::walk_decl(&mut q, d);
    crate::hs::decl_names(d).into_iter().filter(|n| !q.0.contains(&(*n as *const LName))).collect()
}

#[derive(Default, Clone, Copy)]
struct TypeAppCount {
    written: usize,
    fixed: usize,
}

struct Sites {
    sites: HashSet<Span>,
    counts: HashMap<Span, TypeAppCount>,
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
        sites: HashSet<Span>,
        ops: HashSet<Span>,
        counts: HashMap<Span, TypeAppCount>,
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
    let mut v = V { sites: HashSet::new(), ops: HashSet::new(), counts: HashMap::new() };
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
        let dname = crate::hs::decl_name(d).unwrap_or_default();
        for x in decl_all_names(d) {
            let found = r.functions.get(x.node.occ.as_str()).and_then(|mp| {
                let poss: Vec<String> = poss_modules(ctx.scope, &x.node).iter().map(|m| m.to_string()).collect();
                let entries: Vec<&FunEntry> = mp.iter().filter(|(k, _)| k.as_ref().map(|m| poss.contains(m)).unwrap_or(true)).map(|(_, v)| v).collect();
                let first = *entries.first()?;
                let mut acc = first.clone();
                for e in &entries[1..] {
                    acc = combine_fun(&acc, e);
                }
                Some(acc)
            });
            let (withins, message, type_app) =
                found.unwrap_or_else(|| (if r.fun_default { vec![(String::new(), String::new())] } else { vec![] }, None, None));
            let hint = if !within(modu, &dname, &withins) {
                Some("Avoid restricted function")
            } else {
                match type_app {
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
                i = idea_message(&message, i);
                i.decl = vec![dname.clone()];
                out.push(i);
            }
        }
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
