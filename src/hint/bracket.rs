//! `Hint.Bracket`: redundant brackets and `$`.

use super::{rspan, want, Ctx};
use crate::ast::*;
use crate::config::Severity;
use crate::hs::*;
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::doc::{beside, brackets, char, fsep, render, Doc};
use crate::pretty::ppr::{ppr_lexpr, show_expr, show_pat, show_type};
use crate::span::Span;
use crate::visit::{walk_expr, walk_pat, walk_type, MutVisitor, Visitor};

/// The operations `bracket` needs, as HLint's `Brackets` class.
trait Br: Sized + Clone {
    fn rem_paren(&self) -> Option<&Self>;
    fn is_atom(&self) -> bool;
    fn need_bracket(i: usize, parent: &Self, child: &Self) -> bool;
    fn for_each_child<'a>(&'a self, f: impl FnMut(usize, &'a Self));
    fn replace_child(&self, i: usize, x: &Self) -> Self;
    fn show(&self) -> String;
    fn pretty(&self) -> String {
        self.show()
    }
    fn rtype() -> RType;
    fn span(&self) -> Span;
    fn is_partial_atom(parent: Option<&Self>, x: &Self) -> bool;
    fn has_splice_pat(&self) -> bool;
}

struct HasSplicePat(bool);
impl<'a> Visitor<'a> for HasSplicePat {
    fn visit_pat(&mut self, p: &'a LPat) {
        if self.0 {
            return;
        }
        if matches!(p.node, Pat::Splice(_)) {
            self.0 = true;
            return;
        }
        walk_pat(self, p)
    }
    fn visit_expr(&mut self, e: &'a LExpr) {
        if !self.0 {
            walk_expr(self, e)
        }
    }
    fn visit_type(&mut self, t: &'a LType) {
        if !self.0 {
            walk_type(self, t)
        }
    }
}

fn decl_has_splice_pat(d: &LDecl) -> bool {
    let mut v = HasSplicePat(false);
    v.visit_decl(d);
    v.0
}

struct NthPat<'x> {
    i: usize,
    target: usize,
    x: &'x LPat,
}
impl<'x> MutVisitor for NthPat<'x> {
    fn visit_pat(&mut self, p: &mut LPat) {
        if self.i == self.target {
            *p = self.x.clone();
        }
        self.i += 1;
    }
}

struct NthType<'x> {
    i: usize,
    target: usize,
    x: &'x LType,
}
impl<'x> MutVisitor for NthType<'x> {
    fn visit_type(&mut self, t: &mut LType) {
        if self.i == self.target {
            *t = self.x.clone();
        }
        self.i += 1;
    }
}

impl Br for LExpr {
    #[inline]
    fn rem_paren(&self) -> Option<&Self> {
        rem_paren(self)
    }
    #[inline]
    fn is_atom(&self) -> bool {
        is_atom(self)
    }
    #[inline]
    fn need_bracket(i: usize, parent: &Self, child: &Self) -> bool {
        need_bracket(i, parent, child)
    }
    #[inline]
    fn for_each_child<'a>(&'a self, mut f: impl FnMut(usize, &'a Self)) {
        let mut i = 0;
        for_each_expr_child(self, |c| {
            f(i, c);
            i += 1;
        });
    }
    fn replace_child(&self, i: usize, x: &Self) -> Self {
        let mut e = self.clone();
        descend_index(&mut e, &mut |j, c| {
            if j == i {
                *c = x.clone();
            }
        });
        e
    }
    fn show(&self) -> String {
        show_expr(self)
    }
    fn pretty(&self) -> String {
        if is_section(self) { show_expr(&add_paren(self.clone())) } else { show_expr(self) }
    }
    fn rtype() -> RType {
        RType::Expr
    }
    fn span(&self) -> Span {
        self.span
    }
    #[inline]
    fn is_partial_atom(parent: Option<&Self>, x: &Self) -> bool {
        if matches!(x.node, Expr::UntypedSplice(Splice::Expr(_))) {
            return true;
        }
        if let Some(p) = parent {
            if matches!(p.node, Expr::UntypedSplice(_)) {
                return true;
            }
        }
        is_rec_constr(x) || is_rec_update(x)
    }
    fn has_splice_pat(&self) -> bool {
        let mut v = HasSplicePat(false);
        walk_expr(&mut v, self);
        v.0
    }
}

impl Br for LPat {
    #[inline]
    fn rem_paren(&self) -> Option<&Self> {
        match &self.node {
            Pat::Par(x) => Some(x),
            _ => None,
        }
    }
    #[inline]
    fn is_atom(&self) -> bool {
        pat_is_atom(self)
    }
    #[inline]
    fn need_bracket(_: usize, parent: &Self, child: &Self) -> bool {
        pat_need_bracket(parent, child)
    }
    #[inline]
    fn for_each_child<'a>(&'a self, mut f: impl FnMut(usize, &'a Self)) {
        let mut i = 0;
        for_each_pat_child(self, |c| {
            f(i, c);
            i += 1;
        });
    }
    fn replace_child(&self, i: usize, x: &Self) -> Self {
        let mut p = self.clone();
        let mut v = NthPat { i: 0, target: i, x };
        crate::visit::walk_pat_mut(&mut v, &mut p);
        p
    }
    fn show(&self) -> String {
        show_pat(self)
    }
    fn rtype() -> RType {
        RType::Pattern
    }
    fn span(&self) -> Span {
        self.span
    }
    #[inline]
    fn is_partial_atom(_: Option<&Self>, _: &Self) -> bool {
        false
    }
    fn has_splice_pat(&self) -> bool {
        let mut v = HasSplicePat(false);
        v.visit_pat(self);
        v.0
    }
}

impl Br for LType {
    #[inline]
    fn rem_paren(&self) -> Option<&Self> {
        match &self.node {
            Type::Par(x) => Some(x),
            _ => None,
        }
    }
    #[inline]
    fn is_atom(&self) -> bool {
        type_is_atom(self)
    }
    #[inline]
    fn need_bracket(_: usize, parent: &Self, child: &Self) -> bool {
        type_need_bracket(parent, child)
    }
    #[inline]
    fn for_each_child<'a>(&'a self, mut f: impl FnMut(usize, &'a Self)) {
        let mut i = 0;
        for_each_type_child(self, |c| {
            f(i, c);
            i += 1;
        });
    }
    fn replace_child(&self, i: usize, x: &Self) -> Self {
        let mut t = self.clone();
        let mut v = NthType { i: 0, target: i, x };
        crate::visit::walk_type_mut(&mut v, &mut t);
        t
    }
    fn show(&self) -> String {
        show_type(self)
    }
    fn rtype() -> RType {
        RType::Type
    }
    fn span(&self) -> Span {
        self.span
    }
    #[inline]
    fn is_partial_atom(_: Option<&Self>, _: &Self) -> bool {
        false
    }
    fn has_splice_pat(&self) -> bool {
        let mut v = HasSplicePat(false);
        walk_type(&mut v, self);
        v.0
    }
}

/// `remParens'`: remove all the brackets, if there is at least one.
#[inline]
fn rem_parens<T: Br>(x: &T) -> Option<&T> {
    let mut cur = x.rem_paren()?;
    while let Some(y) = cur.rem_paren() {
        cur = y;
    }
    Some(cur)
}

fn replace_x<T: Br>(o: &T, x: &T) -> Refactoring {
    Refactoring::Replace { rtype: T::rtype(), pos: rspan(o.span()), subts: vec![("x".to_string(), rspan(x.span()))], orig: "x".to_string() }
}

struct Bracket<'c, 'a, 'd> {
    ctx: &'c Ctx<'a>,
    decl: &'d LDecl,
    /// Cached `decl_has_splice_pat(decl)`, computed lazily only when a
    /// non-atomic redundant bracket is found.
    decl_splice: &'d mut Option<bool>,
    want_warn: bool,
    want_sugg: bool,
    root: bool,
    out: &'d mut Vec<Idea>,
}

const MSG: &str = "Redundant bracket";

impl<'c, 'a, 'd> Bracket<'c, 'a, 'd> {
    fn idea<T: Br>(&mut self, sev: Severity, o: &T, x: &T) {
        let wanted = if sev == Severity::Warning { self.want_warn } else { self.want_sugg };
        if !wanted {
            return;
        }
        let r = replace_x(o, x);
        let i = self.ctx.raw_idea(sev, MSG, o.span(), o.show(), Some(x.show()), vec![], vec![r]);
        self.out.push(i);
    }

    fn f<T: Br>(&mut self, parent: Option<(usize, &T, &mut Option<String>)>, o: &T) {
        match parent {
            None => {
                if let Some(x) = rem_parens(o) {
                    if (self.root || x.is_atom()) && !T::is_partial_atom(None, x) {
                        let sev = if x.is_atom() { Severity::Warning } else { Severity::Suggestion };
                        self.idea(sev, o, x);
                        self.g(x);
                        return;
                    }
                }
            }
            Some((i, p, p_pretty)) => {
                if let Some(x) = rem_parens(o) {
                    if x.is_atom() && !T::is_partial_atom(Some(p), x) {
                        self.idea(Severity::Warning, o, x);
                        self.g(x);
                        return;
                    }
                    if !T::need_bracket(i, p, x) && !T::is_partial_atom(Some(p), x) {
                        let has_sp = *self.decl_splice.get_or_insert_with(|| decl_has_splice_pat(self.decl));
                        if !has_sp || !p.has_splice_pat() {
                            if self.want_sugg {
                                let r = replace_x(o, x);
                                let from = p_pretty.get_or_insert_with(|| p.pretty()).clone();
                                let to = p.replace_child(i, x).pretty();
                                let idea = self.ctx.raw_idea(Severity::Suggestion, MSG, o.span(), from, Some(to), vec![], vec![r]);
                                self.out.push(idea);
                            }
                            self.g(x);
                            return;
                        }
                    }
                }
            }
        }
        self.g(o)
    }

    fn g<T: Br>(&mut self, o: &T) {
        let mut p_pretty: Option<String> = None;
        o.for_each_child(|i, c| {
            self.f(Some((i, o, &mut p_pretty)), c);
        });
    }

    /// Specialized traversal for `LExpr` that avoids O(N^2) AST cloning and
    /// re-building `Doc`s when a large `ExplicitList` has many redundant brackets.
    fn f_expr(&mut self, parent: Option<(usize, &LExpr, &mut Option<String>)>, o: &LExpr) {
        match parent {
            None => {
                if let Some(x) = rem_parens(o) {
                    if (self.root || x.is_atom()) && !<LExpr as Br>::is_partial_atom(None, x) {
                        let sev = if x.is_atom() { Severity::Warning } else { Severity::Suggestion };
                        self.idea(sev, o, x);
                        self.g_expr(x);
                        return;
                    }
                }
            }
            Some((i, p, p_pretty)) => {
                if let Some(x) = rem_parens(o) {
                    if x.is_atom() && !<LExpr as Br>::is_partial_atom(Some(p), x) {
                        self.idea(Severity::Warning, o, x);
                        self.g_expr(x);
                        return;
                    }
                    if !<LExpr as Br>::need_bracket(i, p, x) && !<LExpr as Br>::is_partial_atom(Some(p), x) {
                        let has_sp = *self.decl_splice.get_or_insert_with(|| decl_has_splice_pat(self.decl));
                        if !has_sp || !p.has_splice_pat() {
                            if self.want_sugg {
                                let r = replace_x(o, x);
                                let from = p_pretty.get_or_insert_with(|| p.pretty()).clone();
                                let to = p.replace_child(i, x).pretty();
                                let idea = self.ctx.raw_idea(Severity::Suggestion, MSG, o.span(), from, Some(to), vec![], vec![r]);
                                self.out.push(idea);
                            }
                            self.g_expr(x);
                            return;
                        }
                    }
                }
            }
        }
        self.g_expr(o)
    }

    fn g_expr(&mut self, o: &LExpr) {
        if let Expr::ExplicitList(es) = &o.node {
            if es.len() >= 4 {
                self.g_explicit_list(o, es);
                return;
            }
        }
        let mut p_pretty: Option<String> = None;
        let mut i = 0;
        for_each_expr_child(o, |c| {
            self.f_expr(Some((i, o, &mut p_pretty)), c);
            i += 1;
        });
    }

    fn g_explicit_list(&mut self, p: &LExpr, es: &[LExpr]) {
        let mut p_pretty: Option<String> = None;
        let mut elem_docs: Option<Vec<Doc>> = None;
        let n = es.len();
        for (i, o) in es.iter().enumerate() {
            if let Some(x) = rem_parens(o) {
                if x.is_atom() && !<LExpr as Br>::is_partial_atom(Some(p), x) {
                    self.idea(Severity::Warning, o, x);
                    self.g_expr(x);
                    continue;
                }
                if !<LExpr as Br>::need_bracket(i, p, x) && !<LExpr as Br>::is_partial_atom(Some(p), x) {
                    let has_sp = *self.decl_splice.get_or_insert_with(|| decl_has_splice_pat(self.decl));
                    if !has_sp || !p.has_splice_pat() {
                        if self.want_sugg {
                            let docs = elem_docs.get_or_insert_with(|| {
                                let comma = char(',');
                                es.iter()
                                    .enumerate()
                                    .map(|(k, e)| {
                                        let d = ppr_lexpr(e);
                                        if k + 1 < n { beside(d, comma.clone()) } else { d }
                                    })
                                    .collect()
                            });
                            let from = p_pretty.get_or_insert_with(|| render(&brackets(fsep(docs.clone())))).clone();
                            let repl = {
                                let d = ppr_lexpr(x);
                                if i + 1 < n { beside(d, char(',')) } else { d }
                            };
                            let old = std::mem::replace(&mut docs[i], repl);
                            let to = render(&brackets(fsep(docs.clone())));
                            docs[i] = old;
                            let r = replace_x(o, x);
                            let idea = self.ctx.raw_idea(Severity::Suggestion, MSG, o.span(), from, Some(to), vec![], vec![r]);
                            self.out.push(idea);
                        }
                        self.g_expr(x);
                        continue;
                    }
                }
            }
            self.g_expr(o);
        }
    }
}

fn suggest(ctx: &Ctx, hint: &str, x: &LExpr, y: &LExpr, r: Refactoring) -> Option<Idea> {
    Some(ctx.raw_idea(Severity::Suggestion, hint, x.span, show_expr(x), Some(show_expr(y)), vec![], vec![r]))
}

/// Single-node check for `dollar` (used by both `dollar` and the fused decl pass).
#[inline]
pub(super) fn dollar_node(ctx: &Ctx, x: &LExpr, want_dol: bool, want_move: bool, want_br_sugg: bool, want_sec: bool, out: &mut Vec<Idea>) {
    match &x.node {
        Expr::OpApp(a, d, b) => {
            // Redundant $: `need_bracket(0, App, a)` is `!is_atom(a) && !is_app(a)`,
            // `need_bracket(1, App, b)` is `!is_atom(b)`.
            if want_dol
                && is_dol(d)
                && (is_atom(a) || is_app(a))
                && is_atom(b)
                && !<LExpr as Br>::is_partial_atom(Some(x), b)
            {
                let y = app((**a).clone(), (**b).clone());
                let r = Refactoring::Replace {
                    rtype: RType::Expr,
                    pos: rspan(x.span),
                    subts: vec![("a".into(), rspan(a.span)), ("b".into(), rspan(b.span))],
                    orig: "a b".into(),
                };
                let mut i = ctx.raw_idea(Severity::Suggestion, "Redundant $", x.span, show_expr(x), Some(show_expr(&y)), vec![], vec![r]);
                i.span = ctx.ispan(d.span);
                out.push(i);
            }
            if want_move {
                for (which, e) in [(1, b), (0, a)] {
                    if let Expr::Par(inner) = &e.node {
                        if let Expr::OpApp(a1, op1, a2) = &inner.node {
                            if is_dol(op1)
                                && (is_var(a1) || is_app(a1) || is_par(a1))
                                && !is_atom(a2)
                                && var_to_str(a1) != "select"
                            {
                                let y = app((**a1).clone(), add_paren((**a2).clone()));
                                let ty = if which == 1 {
                                    Located::new(x.span, Expr::OpApp(a.clone(), d.clone(), bx(y)))
                                } else {
                                    Located::new(x.span, Expr::OpApp(bx(y), d.clone(), b.clone()))
                                };
                                let r = Refactoring::Replace {
                                    rtype: RType::Expr,
                                    pos: rspan(e.span),
                                    subts: vec![("a".into(), rspan(a1.span)), ("b".into(), rspan(a2.span))],
                                    orig: "a (b)".into(),
                                };
                                out.extend(suggest(ctx, "Move brackets to avoid $", x, &ty, r));
                            }
                        }
                    }
                }
            }
            if want_br_sugg {
                if let Expr::Par(o1) = &a.node {
                    if let Expr::OpApp(_, dot, _) = &o1.node {
                        if is_dot(dot) && var_to_str(d) == "<$>" {
                            let y = op_app((**o1).clone(), (**d).clone(), (**b).clone());
                            let r = Refactoring::Replace {
                                rtype: RType::Expr,
                                pos: rspan(a.span),
                                subts: vec![("a".into(), rspan(o1.span))],
                                orig: "a".into(),
                            };
                            if let Some(mut i) = suggest(ctx, "Redundant bracket", x, &y, r) {
                                i.span = ctx.ispan(a.span);
                                out.push(i);
                            }
                        }
                    }
                }
            }
        }
        Expr::App(f, c) if want_sec => {
            if let Expr::Par(s) = &f.node {
                if let Expr::SectionL(a, b) = &s.node {
                    let y = op_app((**a).clone(), (**b).clone(), (**c).clone());
                    let r = Refactoring::Replace {
                        rtype: RType::Expr,
                        pos: rspan(x.span),
                        subts: vec![("x".into(), rspan(a.span)), ("op".into(), rspan(b.span)), ("y".into(), rspan(c.span))],
                        orig: "x op y".into(),
                    };
                    out.extend(suggest(ctx, "Redundant section", x, &y, r));
                }
            }
        }
        _ => {}
    }
}

/// `dollar`
fn dollar(ctx: &Ctx, root: &LExpr, want_dol: bool, want_move: bool, want_br_sugg: bool, want_sec: bool, out: &mut Vec<Idea>) {
    visit_universe_expr(root, |x| dollar_node(ctx, x, want_dol, want_move, want_br_sugg, want_sec, out));
}

/// Strip the brackets at the root of annotation and splice declarations.
fn strip_root_parens(d: &LDecl) -> Option<LDecl> {
    match &d.node {
        Decl::Ann(_) | Decl::Splice(_) => {
            struct S;
            impl MutVisitor for S {
                fn visit_expr(&mut self, e: &mut LExpr) {
                    if let Expr::Par(x) = &e.node {
                        *e = (**x).clone();
                    }
                }
            }
            let mut d2 = d.clone();
            crate::visit::walk_decl_mut(&mut S, &mut d2);
            Some(d2)
        }
        _ => None,
    }
}

fn has_single_atom_ctx_opt(c: &Option<Located<Vec<LType>>>) -> bool {
    c.as_ref().is_some_and(|c| c.node.len() == 1 && type_is_atom(&c.node[0]))
}

/// Fast read-only check so we avoid cloning declarations that have no
/// single-atom contexts (the vast majority of declarations).
fn has_single_atom_context(d: &LDecl) -> bool {
    match &d.node {
        Decl::TyCl(TyClDecl::Class { ctxt, .. }) if has_single_atom_ctx_opt(ctxt) => return true,
        Decl::TyCl(TyClDecl::Data { defn, .. }) => {
            if has_single_atom_ctx_opt(&defn.ctxt) {
                return true;
            }
            for c in defn.cons.cons() {
                match &c.node {
                    ConDecl::H98 { ctxt, .. } | ConDecl::GADT { ctxt, .. } if has_single_atom_ctx_opt(ctxt) => return true,
                    _ => {}
                }
            }
        }
        _ => {}
    }
    struct C(bool);
    impl<'a> Visitor<'a> for C {
        fn visit_type(&mut self, t: &'a LType) {
            if self.0 {
                return;
            }
            if let Type::Qual(ctx, _) = &t.node {
                if ctx.node.len() == 1 && type_is_atom(&ctx.node[0]) {
                    self.0 = true;
                    return;
                }
            }
            walk_type(self, t);
        }
        fn visit_expr(&mut self, e: &'a LExpr) {
            if !self.0 {
                walk_expr(self, e);
            }
        }
        fn visit_pat(&mut self, p: &'a LPat) {
            if !self.0 {
                walk_pat(self, p);
            }
        }
    }
    let mut c = C(false);
    c.visit_decl(d);
    c.0
}

/// Remove contexts that are a single atomic type.
fn remove_single_atom_contexts(d: &LDecl) -> Option<LDecl> {
    if !has_single_atom_context(d) {
        return None;
    }
    struct R;
    impl MutVisitor for R {
        fn visit_type(&mut self, t: &mut LType) {
            if let Type::Qual(ctx, _) = &mut t.node {
                if ctx.node.len() == 1 && type_is_atom(&ctx.node[0]) {
                    ctx.node.clear();
                }
            }
            crate::visit::walk_type_mut(self, t)
        }
        fn visit_decl(&mut self, d: &mut LDecl) {
            crate::visit::walk_decl_mut(self, d);
            ctxs_in_decl(d);
        }
    }
    let mut d2 = d.clone();
    R.visit_decl(&mut d2);
    Some(d2)
}

/// Contexts that are not inside a type (class, data and instance heads).
fn ctxs_in_decl(d: &mut LDecl) {
    let clear = |c: &mut Option<Located<Vec<LType>>>| {
        if let Some(c) = c {
            if c.node.len() == 1 && type_is_atom(&c.node[0]) {
                c.node.clear();
            }
        }
    };
    match &mut d.node {
        Decl::TyCl(TyClDecl::Class { ctxt, .. }) => clear(ctxt),
        Decl::TyCl(TyClDecl::Data { defn, .. }) => {
            clear(&mut defn.ctxt);
            let cons: Vec<&mut LConDecl> = match &mut defn.cons {
                DataDefnCons::NewTypeCon(c) => vec![c],
                DataDefnCons::DataTypeCons(_, cs) => cs.iter_mut().collect(),
            };
            for c in cons {
                match &mut c.node {
                    ConDecl::H98 { ctxt, .. } | ConDecl::GADT { ctxt, .. } => clear(ctxt),
                }
            }
        }
        _ => {}
    }
}

/// `childrenBi` for fields: the outermost fields of the declaration, in
/// traversal order, including those of record types used as arguments or
/// elsewhere.
fn collect_fields(d: &LDecl) -> Vec<&LConDeclField> {
    struct C<'a>(Vec<&'a LConDeclField>);
    impl<'a> Visitor<'a> for C<'a> {
        fn visit_con_decl_field(&mut self, f: &'a LConDeclField) {
            self.0.push(f)
        }
    }
    let mut c = C(Vec::new());
    c.visit_decl(d);
    c.0
}

/// The field as HLint shows it: with its own printer for GHC 9.12, and with
/// GHC 9.14's `Outputable` instance, which prints operators in prefix form
/// and the multiplicity.
fn show_field(f: &ConDeclField, ty: &LType) -> String {
    use crate::pretty::doc::*;
    use crate::pretty::ppr::{ppr_ltype, ppr_mult_ann, ppr_prefix_occ, ppr_rdr};
    let name = |n: &RdrName| if crate::ghc::is_914() { ppr_prefix_occ(n) } else { ppr_rdr(n) };
    let names = if f.names.len() == 1 {
        name(&f.names[0].node)
    } else {
        sep(punctuate(text(","), f.names.iter().map(|x| name(&x.node)).collect()))
    };
    let mut parts = vec![names];
    if let Some(m) = &f.mult {
        parts.push(ppr_mult_ann(m));
    }
    parts.extend([text("::"), ppr_ltype(ty)]);
    render(&hsep(parts))
}

/// Run only the bracket/type/pat/field parts of `bracket_hint` (skipping `dollar`,
/// which is handled by the fused expression pass). Note: for `Decl::Ann` / `Decl::Splice`,
/// `strip_root_parens` strips root parens so `dollar` runs on the stripped copy too.
pub(super) fn bracket_hint_no_dollar(ctx: &Ctx, d: &LDecl, out: &mut Vec<Idea>) {
    let want_warn = ctx.want(want::BRACKET_WARN);
    let want_sugg = ctx.want(want::BRACKET_SUGG);
    if !want_warn && !want_sugg {
        return;
    }
    let mut decl_splice: Option<bool> = None;
    let stripped = strip_root_parens(d);
    let dd = stripped.as_ref().unwrap_or(d);
    for_each_decl_expr(dd, |e| {
        let mut b = Bracket { ctx, decl: dd, decl_splice: &mut decl_splice, want_warn, want_sugg, root: true, out };
        b.f_expr(None, e);
    });
    let pre_owned = remove_single_atom_contexts(d);
    let pre = pre_owned.as_ref().unwrap_or(d);
    for_each_decl_type(pre, |t| {
        let mut b = Bracket { ctx, decl: pre, decl_splice: &mut decl_splice, want_warn, want_sugg, root: false, out };
        b.f(None, t);
    });
    for_each_decl_pat(d, |p| {
        let mut b = Bracket { ctx, decl: d, decl_splice: &mut decl_splice, want_warn, want_sugg, root: false, out };
        b.f(None, p);
    });
    if want_sugg {
        for f in collect_fields(d) {
            if let Type::Par(c) = &f.node.ty.node {
                let r = Refactoring::Replace {
                    rtype: RType::Type,
                    pos: rspan(f.node.ty.span),
                    subts: vec![("x".into(), rspan(c.span))],
                    orig: "x".into(),
                };
                let from = show_field(&f.node, &f.node.ty);
                let to = show_field(&f.node, c);
                out.push(ctx.raw_idea(Severity::Suggestion, MSG, f.node.ty.span, from, Some(to), vec![], vec![r]));
            }
        }
    }
}

pub fn bracket_hint(ctx: &Ctx, d: &LDecl) -> Vec<Idea> {
    let want_warn = ctx.want(want::BRACKET_WARN);
    let want_sugg = ctx.want(want::BRACKET_SUGG);
    let want_bracket = want_warn || want_sugg;
    let want_dol = ctx.want(want::REDUNDANT_DOLLAR);
    let want_move = ctx.want(want::MOVE_BRACKETS_DOLLAR);
    let want_sec = ctx.want(want::REDUNDANT_SECTION);
    let want_dollar = want_dol || want_move || want_sec || want_sugg;
    if !want_bracket && !want_dollar {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut decl_splice: Option<bool> = None;
    let stripped = strip_root_parens(d);
    let dd = stripped.as_ref().unwrap_or(d);
    for_each_decl_expr(dd, |e| {
        if want_bracket {
            let mut b = Bracket { ctx, decl: dd, decl_splice: &mut decl_splice, want_warn, want_sugg, root: true, out: &mut out };
            b.f_expr(None, e);
        }
        if want_dollar {
            dollar(ctx, e, want_dol, want_move, want_sugg, want_sec, &mut out);
        }
    });
    if want_bracket {
        let pre_owned = remove_single_atom_contexts(d);
        let pre = pre_owned.as_ref().unwrap_or(d);
        for_each_decl_type(pre, |t| {
            let mut b = Bracket { ctx, decl: pre, decl_splice: &mut decl_splice, want_warn, want_sugg, root: false, out: &mut out };
            b.f(None, t);
        });
        for_each_decl_pat(d, |p| {
            let mut b = Bracket { ctx, decl: d, decl_splice: &mut decl_splice, want_warn, want_sugg, root: false, out: &mut out };
            b.f(None, p);
        });
        if want_sugg {
            for f in collect_fields(d) {
                if let Type::Par(c) = &f.node.ty.node {
                    let r = Refactoring::Replace {
                        rtype: RType::Type,
                        pos: rspan(f.node.ty.span),
                        subts: vec![("x".into(), rspan(c.span))],
                        orig: "x".into(),
                    };
                    let from = show_field(&f.node, &f.node.ty);
                    let to = show_field(&f.node, c);
                    out.push(ctx.raw_idea(Severity::Suggestion, MSG, f.node.ty.span, from, Some(to), vec![], vec![r]));
                }
            }
        }
    }
    out
}
