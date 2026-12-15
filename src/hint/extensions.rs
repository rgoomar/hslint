//! `Hint.Extensions`: unused LANGUAGE pragmas.

use super::Ctx;
use crate::ast::*;
use crate::config::{Note, Severity};
use crate::exts::{extension_implied_enabled_by, extension_implies, read_extension, Ext};
use crate::idea::{Idea, Refactoring};
use crate::pragmas::{language_pragmas, module_pragmas};
use crate::visit::{walk_decl, walk_expr, walk_match, walk_pat, walk_stmt, walk_type, Visitor};
use std::collections::{BTreeMap, BTreeSet};

/// What the module uses, for deciding which extensions are needed.
#[derive(Default)]
struct Facts {
    mdo: bool,
    rec_stmt: bool,
    par_comp: bool,
    fundeps: bool,
    ip_name: bool,
    type_app: bool,
    kind_ty_app: bool,
    empty_data: bool,
    type_data: bool,
    empty_case: bool,
    any_type: bool,
    bang_pat: bool,
    strict_match: bool,
    th_splice: bool,
    typed_splice: bool,
    th_bracket: bool,
    foreign: bool,
    pattern_guards: bool,
    deriv_decl: bool,
    ty_op: bool,
    op_decl_name: bool,
    rec_wildcard: bool,
    field_pun: bool,
    unboxed_tuple: bool,
    unboxed: bool,
    deriving: bool,
    package_import: bool,
    qq_expr: bool,
    qq_type: bool,
    view_pat: bool,
    instance_sig: bool,
    default_sig: bool,
    multi_if: bool,
    numeric_underscore: bool,
    lambda_case: bool,
    tuple_section: bool,
    string_lit: bool,
    list_syntax: bool,
    over_label: bool,
    proc_: bool,
    trans_stmt: bool,
    magic_hash: bool,
    prim_lit: bool,
    pat_syn: bool,
    qualified_post: bool,
    kind_sig_decl: bool,
    dot_field: bool,
    whole_frac: bool,
    /// Derived classes, by strategy: stock, anyclass, newtype.
    derives: (Vec<String>, Vec<String>, Vec<String>),
}

fn overlit_has_underscore(l: &OverLit) -> bool {
    match &l.val {
        OverLitVal::Integral(i) => i.src.contains('_'),
        OverLitVal::Fractional(f) => f.src.contains('_'),
        _ => false,
    }
}

/// Is a fractional literal a whole number?
fn is_whole_frac(src: &str) -> bool {
    let s = src.replace('_', "");
    let s = s.trim_start_matches('-');
    if s.starts_with("0x") || s.starts_with("0X") {
        // hexadecimal floats: mantissa * 2^exp
        let body = &s[2..];
        let (mant, exp) = match body.find(['p', 'P']) {
            Some(k) => (&body[..k], body[k + 1..].parse::<i64>().unwrap_or(0)),
            None => (body, 0),
        };
        let (ip, fp) = match mant.find('.') {
            Some(k) => (&mant[..k], &mant[k + 1..]),
            None => (mant, ""),
        };
        let fp = fp.trim_end_matches('0');
        // value = (ip.fp)_16 * 2^exp; whole iff the fraction bits fit in exp
        let frac_bits = fp.len() as i64 * 4;
        let mut v: u128 = 0;
        for c in ip.chars().chain(fp.chars()) {
            v = v.wrapping_mul(16).wrapping_add(c.to_digit(16).unwrap_or(0) as u128);
        }
        let shift = exp - frac_bits;
        if shift >= 0 {
            return true;
        }
        let tz = if v == 0 { 128 } else { v.trailing_zeros() as i64 };
        return tz >= -shift;
    }
    let (mant, exp) = match s.find(['e', 'E']) {
        Some(k) => (&s[..k], s[k + 1..].trim_start_matches('+').parse::<i64>().unwrap_or(0)),
        None => (s, 0),
    };
    let (ip, fp) = match mant.find('.') {
        Some(k) => (&mant[..k], &mant[k + 1..]),
        None => (mant, ""),
    };
    let fp = fp.trim_end_matches('0');
    let digits: String = format!("{}{}", ip, fp);
    let shift = exp - fp.len() as i64;
    if shift >= 0 {
        return true;
    }
    // whole iff the last -shift digits are zero (or the value is zero)
    let trimmed = digits.trim_start_matches('0');
    if trimmed.is_empty() {
        return true;
    }
    let zeros = trimmed.len() - trimmed.trim_end_matches('0').len();
    zeros as i64 >= -shift
}

fn is_prim_lit(l: &Lit) -> bool {
    matches!(
        l,
        Lit::CharPrim(..) | Lit::StringPrim(..) | Lit::IntPrim(..) | Lit::WordPrim(..) | Lit::Int64Prim(..) | Lit::Word64Prim(..) | Lit::FloatPrim(_) | Lit::DoublePrim(_)
    )
}

impl Facts {
    fn name(&mut self, n: &RdrName) {
        if n.occ.ends_with('#') {
            self.magic_hash = true;
        }
    }
    fn lit(&mut self, l: &Lit) {
        if is_prim_lit(l) {
            self.prim_lit = true;
        }
        // a multiline string is GHC's `HsMultilineString`, not `HsString`
        if matches!(l, Lit::String(src, _) if !src.starts_with("\"\"\"")) {
            self.string_lit = true;
        }
    }
    fn splice(&mut self, s: &Splice) {
        if let Splice::Expr(_) = s {
            self.th_splice = true;
        }
    }
    fn grhs_guards(&mut self, g: &GRHS) {
        let pg = match g.guards.as_slice() {
            [] => false,
            [s] if matches!(s.node, Stmt::Body(_)) => false,
            _ => true,
        };
        if pg {
            self.pattern_guards = true;
        }
    }
    fn defn(&mut self, d: &DataDefn) {
        if let DataDefnCons::DataTypeCons(td, cs) = &d.cons {
            if cs.is_empty() {
                self.empty_data = true;
            }
            if *td {
                self.type_data = true;
            }
        }
        if !d.derivs.is_empty() {
            self.deriving = true;
        }
        let is_newtype = d.cons.is_newtype();
        for c in &d.derivs {
            let tys: Vec<&LSigType> = match &c.node.tys.node {
                DerivClauseTys::Single(t) => vec![t],
                DerivClauseTys::Multi(ts) => ts.iter().collect(),
            };
            let names: Vec<String> = tys.iter().map(|t| derived_to_str(t)).collect();
            self.add_derives(Some(is_newtype), c.node.strategy.as_ref().map(|s| &s.node), names);
        }
    }
    fn add_derives(&mut self, newtype: Option<bool>, strategy: Option<&DerivStrategy>, xs: Vec<String>) {
        match strategy {
            Some(DerivStrategy::Stock) => self.derives.0.extend(xs),
            Some(DerivStrategy::Anyclass) => self.derives.1.extend(xs),
            Some(DerivStrategy::Newtype) => self.derives.2.extend(xs),
            Some(DerivStrategy::Via(_)) => {}
            None => {
                let derive_haskell = ["Eq", "Ord", "Enum", "Ix", "Bounded", "Read", "Show"];
                let derive_generics = ["Data", "Typeable", "Generic", "Generic1", "Lift"];
                let derive_category = ["Functor", "Foldable", "Traversable"];
                let stock = |x: &str| derive_haskell.contains(&x) || derive_generics.contains(&x) || derive_category.contains(&x);
                let no_newtype = |x: &str| (derive_haskell.contains(&x) && x != "Enum") || derive_generics.contains(&x);
                for x in &xs {
                    if stock(x) {
                        self.derives.0.push(x.clone());
                    } else {
                        self.derives.1.push(x.clone());
                    }
                }
                if newtype.unwrap_or(true) {
                    self.derives.2.extend(xs.into_iter().filter(|x| !no_newtype(x)));
                }
            }
        }
    }
}

/// `derivedToStr`: the class name of a derived type.
fn derived_to_str(t: &LSigType) -> String {
    fn ih(t: &LType) -> String {
        match &t.node {
            Type::Qual(_, a) | Type::Par(a) => ih(a),
            Type::App(a, _) => ih(a),
            Type::TyVar(_, n) => {
                let u = RdrName { qual: None, occ: n.node.occ.clone(), ns: n.node.ns, exact: n.node.exact };
                crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(&u))
            }
            _ => crate::pretty::ppr::show_type(t),
        }
    }
    ih(&t.node.body)
}

impl<'a> Visitor<'a> for Facts {
    fn visit_name(&mut self, n: &'a LName) {
        self.name(&n.node);
    }
    fn visit_lit(&mut self, l: &'a Lit) {
        self.lit(l);
    }
    fn visit_overlit(&mut self, l: &'a OverLit) {
        if overlit_has_underscore(l) {
            self.numeric_underscore = true;
        }
    }
    fn visit_expr(&mut self, e: &'a LExpr) {
        match &e.node {
            Expr::Do(DoFlavour::MDoExpr(_), _, _) => self.mdo = true,
            Expr::IPVar(_) => self.ip_name = true,
            Expr::AppType(..) => self.type_app = true,
            Expr::Case(_, mg) if mg.alts.node.is_empty() => self.empty_case = true,
            Expr::Lam(LamVariant::Case, mg) => {
                self.lambda_case = true;
                if mg.alts.node.is_empty() {
                    self.empty_case = true;
                }
            }
            // ghc-lib-parser-ex 9.14's `isLCase` also matches `\cases`
            Expr::Lam(LamVariant::Cases, _) if crate::ghc::is_914() => self.lambda_case = true,
            Expr::TypedSplice(_) => self.typed_splice = true,
            Expr::UntypedSplice(Splice::QuasiQuote(..)) => self.qq_expr = true,
            Expr::UntypedSplice(s) => self.splice(s),
            Expr::TypedBracket(_) | Expr::UntypedBracket(_) => self.th_bracket = true,
            Expr::RecordCon(_, f) => {
                if f.dotdot.is_some() {
                    self.rec_wildcard = true;
                }
                if f.fields.iter().any(|x| x.node.pun) {
                    self.field_pun = true;
                }
            }
            Expr::RecordUpd(_, RecUpdFields::Regular(fs)) => {
                if fs.iter().any(|x| x.node.pun) {
                    self.field_pun = true;
                }
            }
            Expr::ExplicitTuple(args, b) => {
                if *b == Boxity::Unboxed {
                    self.unboxed = true;
                }
                if args.iter().any(|a| matches!(a.node, TupArg::Missing)) {
                    self.tuple_section = true;
                }
            }
            Expr::MultiIf(gs) => {
                self.multi_if = true;
                for g in gs {
                    self.grhs_guards(&g.node);
                }
            }
            Expr::Var(n) if n.node.occ == "[]" => self.list_syntax = true,
            Expr::ExplicitList(_) | Expr::ArithSeq(_) => self.list_syntax = true,
            Expr::OverLabel(..) => self.over_label = true,
            Expr::Proc(..) => self.proc_ = true,
            // `DotFieldOcc` also occurs in the fields of an overloaded update
            Expr::GetField(..) | Expr::Projection(_) => self.dot_field = true,
            Expr::RecordUpd(_, RecUpdFields::Overloaded(fs)) if !fs.is_empty() => self.dot_field = true,
            Expr::OverLit(OverLit { val: OverLitVal::Fractional(f) }) => {
                if is_whole_frac(&f.src) {
                    self.whole_frac = true;
                }
            }
            Expr::Lit(Lit::Rat(f)) => {
                if is_whole_frac(&f.src) {
                    self.whole_frac = true;
                }
            }
            _ => {}
        }
        walk_expr(self, e)
    }
    fn visit_pat(&mut self, p: &'a LPat) {
        match &p.node {
            Pat::Bang(_) => self.bang_pat = true,
            Pat::View(..) => self.view_pat = true,
            Pat::Tuple(_, Boxity::Unboxed) => self.unboxed = true,
            Pat::List(_) => self.list_syntax = true,
            Pat::Con(_, ConPatDetails::Rec(f)) => {
                if f.dotdot.is_some() {
                    self.rec_wildcard = true;
                }
                if f.fields.iter().any(|x| x.node.pun) {
                    self.field_pun = true;
                }
            }
            Pat::Splice(s) => self.splice(s),
            _ => {}
        }
        walk_pat(self, p)
    }
    fn visit_type(&mut self, t: &'a LType) {
        self.any_type = true;
        match &t.node {
            Type::AppKind(..) => self.kind_ty_app = true,
            Type::Op(..) => self.ty_op = true,
            Type::IParam(..) => self.ip_name = true,
            Type::Tuple(TupleSort::Unboxed, _) => self.unboxed_tuple = true,
            Type::Splice(Splice::QuasiQuote(..)) => self.qq_type = true,
            Type::Splice(s) => self.splice(s),
            _ => {}
        }
        walk_type(self, t)
    }
    fn visit_stmt(&mut self, s: &'a LStmt) {
        match &s.node {
            Stmt::Rec(_) => self.rec_stmt = true,
            Stmt::Par(_) => self.par_comp = true,
            Stmt::Trans { .. } => self.trans_stmt = true,
            _ => {}
        }
        walk_stmt(self, s)
    }
    fn visit_match(&mut self, m: &'a LMatch) {
        if let MatchContext::FunRhs { strict: true, .. } = m.node.ctxt {
            self.strict_match = true;
        }
        for g in &m.node.grhss.grhss {
            self.grhs_guards(&g.node);
        }
        walk_match(self, m)
    }
    fn visit_local_binds(&mut self, b: &'a LocalBinds) {
        if let LocalBinds::IP(..) = b {
            self.ip_name = true;
        }
        crate::visit::walk_local_binds(self, b)
    }
    fn visit_sig(&mut self, s: &'a LSig) {
        if let Sig::ClassOpSig(true, _, _) = &s.node {
            self.default_sig = true;
        }
        crate::visit::walk_sig(self, s)
    }
    fn visit_bind(&mut self, b: &'a LBind) {
        if let Bind::PatSyn(_) = &b.node {
            self.pat_syn = true;
        }
        if let Bind::Pat { rhs, .. } = &b.node {
            for g in &rhs.grhss {
                self.grhs_guards(&g.node);
            }
        }
        crate::visit::walk_bind(self, b)
    }
    fn visit_decl(&mut self, d: &'a LDecl) {
        match &d.node {
            Decl::TyCl(TyClDecl::Data { name, defn, .. }) => {
                self.defn(defn);
                if name.node.is_sym_name() {
                    self.op_decl_name = true;
                }
            }
            Decl::TyCl(TyClDecl::Syn { name, .. }) => {
                if name.node.is_sym_name() {
                    self.op_decl_name = true;
                }
            }
            Decl::TyCl(TyClDecl::Family(f)) => {
                if f.name.node.is_sym_name() {
                    self.op_decl_name = true;
                }
            }
            Decl::TyCl(TyClDecl::Class { name, fundeps, ats, .. }) => {
                if !fundeps.is_empty() {
                    self.fundeps = true;
                }
                if name.node.is_sym_name() || ats.iter().any(|a| a.node.name.node.is_sym_name()) {
                    self.op_decl_name = true;
                }
            }
            Decl::Inst(i) => {
                if instance_has_sig(i) {
                    self.instance_sig = true;
                }
                match i {
                    InstDecl::DataFamInst(f) => self.defn(&f.defn),
                    InstDecl::ClsInst(c) => {
                        for f in &c.datafam_insts {
                            self.defn(&f.node.defn);
                        }
                    }
                    _ => {}
                }
            }
            Decl::Deriv(dd) => {
                self.deriv_decl = true;
                self.deriving = true;
                self.add_derives(None, dd.strategy.as_ref().map(|s| &s.node), vec![derived_to_str(&dd.ty)]);
            }
            Decl::Foreign(_) => self.foreign = true,
            Decl::KindSig(_) => self.kind_sig_decl = true,
            Decl::Splice(s) => self.splice(&s.splice),
            Decl::Val(Bind::PatSyn(_)) => self.pat_syn = true,
            Decl::Val(Bind::Pat { rhs, .. }) => {
                for g in &rhs.grhss {
                    self.grhs_guards(&g.node);
                }
            }
            _ => {}
        }
        walk_decl(self, d)
    }
}

impl RdrName {
    fn is_sym_name(&self) -> bool {
        crate::pretty::ppr::is_sym_rdr(self)
    }
}

fn instance_has_sig(i: &InstDecl) -> bool {
    struct V(bool);
    impl<'a> Visitor<'a> for V {
        fn visit_sig(&mut self, _: &'a LSig) {
            self.0 = true;
        }
    }
    match i {
        InstDecl::ClsInst(c) => {
            if !c.sigs.is_empty() {
                return true;
            }
            let mut v = V(false);
            for b in &c.binds {
                v.visit_bind(b);
            }
            v.0
        }
        _ => false,
    }
}

fn facts(m: &Module) -> Facts {
    let mut f = Facts::default();
    for i in &m.imports {
        if i.node.pkg_qual.is_some() {
            f.package_import = true;
        }
        if i.node.qualified == ImportQualified::Post {
            f.qualified_post = true;
        }
        if let Some((_, ies)) = &i.node.list {
            ie_facts(&mut f, &ies.node);
        }
    }
    if let Some(e) = &m.exports {
        ie_facts(&mut f, &e.node);
    }
    for d in &m.decls {
        f.visit_decl(d);
    }
    f
}

fn ie_facts(f: &mut Facts, ies: &[LIE]) {
    let mut wrapped = |w: &IEWrappedName| {
        if let IEWrappedName::Pattern(..) = w {
            f.pat_syn = true;
        }
        f.name(&w.name().node);
    };
    for ie in ies {
        match &ie.node {
            IE::Var(w) | IE::ThingAbs(w) | IE::ThingAll(w) => wrapped(&w.node),
            IE::ThingWith(w, _, ws) => {
                wrapped(&w.node);
                for x in ws {
                    wrapped(&x.node);
                }
            }
            IE::Module(_) => {}
        }
    }
}

impl Facts {
    fn used_th(&self) -> bool {
        self.used(Ext::TemplateHaskell) || self.used(Ext::TemplateHaskellQuotes) || self.used(Ext::QuasiQuotes)
    }

    fn has_derive(&self, want: &[&str]) -> bool {
        self.derives.0.iter().any(|x| want.contains(&x.as_str()))
    }

    fn used_ext(&self, e: Ext) -> bool {
        match e {
            Ext::NumDecimals => self.whole_frac,
            Ext::DeriveLift => self.has_derive(&["Lift"]),
            Ext::DeriveAnyClass => !self.derives.1.is_empty(),
            _ => self.used(e),
        }
    }

    fn used(&self, e: Ext) -> bool {
        use Ext::*;
        match e {
            RecursiveDo => self.mdo || self.rec_stmt,
            ParallelListComp => self.par_comp,
            FunctionalDependencies => self.fundeps,
            ImplicitParams => self.ip_name,
            TypeApplications => self.type_app || self.kind_ty_app,
            EmptyDataDecls => self.empty_data,
            TypeData => self.type_data,
            EmptyCase => self.empty_case,
            KindSignatures => self.any_type,
            BangPatterns => self.bang_pat || self.strict_match,
            TemplateHaskell => self.th_splice || self.typed_splice,
            TemplateHaskellQuotes => self.th_bracket,
            ForeignFunctionInterface => self.foreign,
            PatternGuards => self.pattern_guards,
            StandaloneDeriving => self.deriv_decl,
            TypeOperators => self.ty_op || self.op_decl_name,
            RecordWildCards => self.rec_wildcard,
            NamedFieldPuns => self.field_pun,
            UnboxedTuples => self.unboxed_tuple || self.unboxed || self.deriving,
            PackageImports => self.package_import,
            QuasiQuotes => self.qq_expr || self.qq_type,
            ViewPatterns => self.view_pat,
            InstanceSigs => self.instance_sig,
            DefaultSignatures => self.default_sig,
            DeriveDataTypeable => self.has_derive(&["Data", "Typeable"]),
            DeriveFunctor => self.has_derive(&["Functor"]),
            DeriveFoldable => self.has_derive(&["Foldable"]),
            DeriveTraversable => self.has_derive(&["Traversable", "Foldable", "Functor"]),
            DeriveGeneric => self.has_derive(&["Generic", "Generic1"]),
            GeneralizedNewtypeDeriving => !self.derives.2.is_empty(),
            MultiWayIf => self.multi_if,
            NumericUnderscores => self.numeric_underscore,
            LambdaCase => self.lambda_case,
            TupleSections => self.tuple_section,
            OverloadedStrings => self.string_lit,
            OverloadedLists => self.list_syntax,
            OverloadedLabels => self.over_label,
            Arrows => self.proc_,
            TransformListComp => self.trans_stmt,
            MagicHash => self.magic_hash || self.prim_lit,
            PatternSynonyms => self.pat_syn,
            ImportQualifiedPost => self.qualified_post,
            StandaloneKindSignatures => self.kind_sig_decl,
            OverloadedRecordDot => self.dot_field,
            _ => true,
        }
    }
}

fn mk_language_pragma(exts: &[String]) -> String {
    format!("{{-# LANGUAGE {} #-}}", exts.join(", "))
}

/// List difference, as Haskell's `\\`.
fn list_diff<T: PartialEq + Clone>(a: &[T], b: &[T]) -> Vec<T> {
    let mut a = a.to_vec();
    for x in b {
        if let Some(p) = a.iter().position(|y| y == x) {
            a.remove(p);
        }
    }
    a
}

fn is_checkable_ext(e: Ext) -> bool {
    use Ext::*;
    matches!(
        e,
        NumDecimals
            | DeriveLift
            | DeriveAnyClass
            | RecursiveDo
            | ParallelListComp
            | FunctionalDependencies
            | ImplicitParams
            | TypeApplications
            | EmptyDataDecls
            | TypeData
            | EmptyCase
            | KindSignatures
            | BangPatterns
            | TemplateHaskell
            | TemplateHaskellQuotes
            | ForeignFunctionInterface
            | PatternGuards
            | StandaloneDeriving
            | TypeOperators
            | RecordWildCards
            | NamedFieldPuns
            | UnboxedTuples
            | PackageImports
            | QuasiQuotes
            | ViewPatterns
            | InstanceSigs
            | DefaultSignatures
            | DeriveDataTypeable
            | DeriveFunctor
            | DeriveFoldable
            | DeriveTraversable
            | DeriveGeneric
            | GeneralizedNewtypeDeriving
            | MultiWayIf
            | NumericUnderscores
            | LambdaCase
            | TupleSections
            | OverloadedStrings
            | OverloadedLists
            | OverloadedLabels
            | Arrows
            | TransformListComp
            | MagicHash
            | PatternSynonyms
            | ImportQualifiedPost
            | StandaloneKindSignatures
            | OverloadedRecordDot
    )
}

pub fn extensions_hint(ctx: &Ctx) -> Vec<Idea> {
    if !ctx.wanted(Severity::Warning, "Unused LANGUAGE pragma") {
        return vec![];
    }
    let pragmas = module_pragmas(ctx.m);
    let langs = language_pragmas(&pragmas);
    if langs.is_empty() {
        return vec![];
    }
    let extensions: BTreeSet<Ext> = langs.iter().flat_map(|(_, xs)| xs.iter().filter_map(|x| read_extension(x))).collect();
    // Fast bail-out: if none of the module's LANGUAGE pragmas are checkable for
    // usage or implied by another pragma in the module, skip the full AST walk!
    let any_candidate = extensions
        .iter()
        .any(|&e| is_checkable_ext(e) || extension_implied_enabled_by(e).iter().any(|a| extensions.contains(a)));
    if !any_candidate {
        return vec![];
    }
    let f = facts(&ctx.m.module);
    let used_th = f.used_th();
    let useful: BTreeSet<Ext> = if used_th {
        extensions.iter().copied().filter(|e| *e != Ext::TemplateHaskell || f.used_ext(Ext::TemplateHaskell)).collect()
    } else {
        extensions.iter().copied().filter(|e| f.used_ext(*e)).collect()
    };
    let mut implied: BTreeMap<Ext, Ext> = BTreeMap::new();
    for e in &useful {
        if let Some(a) = extension_implied_enabled_by(*e).iter().copied().find(|a| useful.contains(a)) {
            implied.insert(*e, a);
        }
    }
    let keep: BTreeSet<Ext> = useful.iter().copied().filter(|e| !implied.contains_key(e)).collect();
    // disappear: (e, [a]) for each a that e implied which is still needed
    let mut pairs: Vec<(Ext, Ext)> = Vec::new();
    for e in extensions.iter().filter(|e| !keep.contains(e)) {
        for &a in extension_implies(*e).0 {
            if !useful.contains(&a) && (used_th || f.used_ext(a)) {
                pairs.push((*e, a));
            }
        }
    }
    let mut seen_a: Vec<Ext> = Vec::new();
    let mut disappear: BTreeMap<Ext, Vec<Ext>> = BTreeMap::new();
    for (e, a) in pairs {
        if seen_a.contains(&a) {
            continue;
        }
        seen_a.push(a);
        disappear.entry(e).or_default().insert(0, a);
    }
    let reason = |x: Ext| match implied.get(&x) {
        Some(a) => format!("implied by {}", a.show()),
        None => "not used".to_string(),
    };
    let mut out = Vec::new();
    for (c, exts) in langs {
        let before: Vec<(String, Option<Ext>)> = exts.iter().map(|x| (x.clone(), read_extension(x))).collect();
        let after: Vec<(String, Option<Ext>)> = before.iter().filter(|(_, e)| e.map(|e| keep.contains(&e)).unwrap_or(true)).cloned().collect();
        if before == after {
            continue;
        }
        let removed = list_diff(&before, &after);
        let explained = if after.is_empty() && !before.iter().filter_map(|x| x.1).any(|e| implied.contains_key(&e)) { vec![] } else { removed.clone() };
        let new_pragma = if after.is_empty() { String::new() } else { mk_language_pragma(&after.iter().map(|x| x.0.clone()).collect::<Vec<_>>()) };
        let mut notes = Vec::new();
        for (_, x) in &removed {
            if let Some(x) = x {
                for gone in disappear.get(x).cloned().unwrap_or_default() {
                    notes.push(Note::RequiresExtension(gone.show().to_string()));
                }
            }
        }
        for (s, x) in &explained {
            if let Some(x) = x {
                notes.push(Note::Note(format!("Extension {} is {}", s, reason(*x))));
            }
        }
        let from = mk_language_pragma(&exts);
        let r = Refactoring::ModifyComment { pos: super::rspan(c.span), new: new_pragma.clone() };
        out.push(ctx.raw_idea(Severity::Warning, "Unused LANGUAGE pragma", c.span, from, Some(new_pragma), notes, vec![r]));
    }
    out
}
