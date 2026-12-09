//! `Hint.Bracket`: redundant brackets and `$`.

use super::{rspan, Ctx};
use crate::ast::*;
use crate::config::Severity;
use crate::hs::*;
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::ppr::{show_expr, show_pat, show_type};
use crate::span::Span;
use crate::visit::{walk_expr, walk_pat, walk_type, MutVisitor, Visitor};

/// The operations `bracket` needs, as HLint's `Brackets` class.
trait Br: Sized + Clone {
    fn rem_paren(&self) -> Option<&Self>;
    fn is_atom(&self) -> bool;
    fn need_bracket(i: usize, parent: &Self, child: &Self) -> bool;
    fn children(&self) -> Vec<&Self>;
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
        if matches!(p.node, Pat::Splice(_)) {
            self.0 = true;
        }
        walk_pat(self, p)
    }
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
    fn rem_paren(&self) -> Option<&Self> {
        rem_paren(self)
    }
    fn is_atom(&self) -> bool {
        is_atom(self)
    }
    fn need_bracket(i: usize, parent: &Self, child: &Self) -> bool {
        need_bracket(i, parent, child)
    }
    fn children(&self) -> Vec<&Self> {
        expr_children(self)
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
    fn rem_paren(&self) -> Option<&Self> {
        match &self.node {
            Pat::Par(x) => Some(x),
            _ => None,
        }
    }
    fn is_atom(&self) -> bool {
        pat_is_atom(self)
    }
    fn need_bracket(_: usize, parent: &Self, child: &Self) -> bool {
        pat_need_bracket(parent, child)
    }
    fn children(&self) -> Vec<&Self> {
        pat_children(self)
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
    fn rem_paren(&self) -> Option<&Self> {
        match &self.node {
            Type::Par(x) => Some(x),
            _ => None,
        }
    }
    fn is_atom(&self) -> bool {
        type_is_atom(self)
    }
    fn need_bracket(_: usize, parent: &Self, child: &Self) -> bool {
        type_need_bracket(parent, child)
    }
    fn children(&self) -> Vec<&Self> {
        type_children(self)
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

struct Bracket<'c, 'a> {
    ctx: &'c Ctx<'a>,
    root: bool,
    out: Vec<Idea>,
}

const MSG: &str = "Redundant bracket";

impl<'c, 'a> Bracket<'c, 'a> {
    fn idea<T: Br>(&mut self, sev: Severity, o: &T, x: &T) {
        if !self.ctx.wanted(sev, MSG) {
            return;
        }
        let r = replace_x(o, x);
        let i = self.ctx.raw_idea(sev, MSG, o.span(), o.show(), Some(x.show()), vec![], vec![r]);
        self.out.push(i);
    }

    fn f<T: Br>(&mut self, parent: Option<(usize, &T)>, o: &T) {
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
            Some((i, p)) => {
                if let Some(x) = rem_parens(o) {
                    if x.is_atom() && !T::is_partial_atom(Some(p), x) {
                        self.idea(Severity::Warning, o, x);
                        self.g(x);
                        return;
                    }
                    if !T::need_bracket(i, p, x) && !T::is_partial_atom(Some(p), x) && !p.has_splice_pat() {
                        if self.ctx.wanted(Severity::Suggestion, MSG) {
                            let r = replace_x(o, x);
                            let to = p.replace_child(i, x).pretty();
                            let idea = self.ctx.raw_idea(Severity::Suggestion, MSG, o.span(), p.pretty(), Some(to), vec![], vec![r]);
                            self.out.push(idea);
                        }
                        self.g(x);
                        return;
                    }
                }
            }
        }
        self.g(o)
    }

    fn g<T: Br>(&mut self, o: &T) {
        for (i, c) in o.children().into_iter().enumerate() {
            self.f(Some((i, o)), c);
        }
    }
}

fn suggest(ctx: &Ctx, hint: &str, x: &LExpr, y: &LExpr, r: Refactoring) -> Option<Idea> {
    if !ctx.wanted(Severity::Suggestion, hint) {
        return None;
    }
    Some(ctx.raw_idea(Severity::Suggestion, hint, x.span, show_expr(x), Some(show_expr(y)), vec![], vec![r]))
}

/// `dollar`
fn dollar(ctx: &Ctx, root: &LExpr, out: &mut Vec<Idea>) {
    for x in universe_expr(root) {
        if let Expr::OpApp(a, d, b) = &x.node {
            if is_dol(d) {
                let y = app((**a).clone(), (**b).clone());
                if !need_bracket(0, &y, a) && !need_bracket(1, &y, b) && !<LExpr as Br>::is_partial_atom(Some(x), b) {
                    let r = Refactoring::Replace {
                        rtype: RType::Expr,
                        pos: rspan(x.span),
                        subts: vec![("a".into(), rspan(a.span)), ("b".into(), rspan(b.span))],
                        orig: "a b".into(),
                    };
                    if let Some(mut i) = suggest(ctx, "Redundant $", x, &y, r) {
                        i.span = ctx.ispan(d.span);
                        out.push(i);
                    }
                }
            }
        }
        if let Expr::OpApp(lhs, op, rhs) = &x.node {
            for (which, e) in [(1, rhs), (0, lhs)] {
                if let Expr::Par(inner) = &e.node {
                    if let Expr::OpApp(a1, op1, a2) = &inner.node {
                        if is_dol(op1) && (is_var(a1) || is_app(a1) || is_par(a1)) && !is_atom(a2) && var_to_str(a1) != "select" {
                            let y = app((**a1).clone(), add_paren((**a2).clone()));
                            let ty = if which == 1 {
                                Located::new(x.span, Expr::OpApp(lhs.clone(), op.clone(), bx(y)))
                            } else {
                                Located::new(x.span, Expr::OpApp(bx(y), op.clone(), rhs.clone()))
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
        if let Expr::OpApp(p, o2, v3) = &x.node {
            if let Expr::Par(o1) = &p.node {
                if let Expr::OpApp(_, dot, _) = &o1.node {
                    if is_dot(dot) && var_to_str(o2) == "<$>" {
                        let y = op_app((**o1).clone(), (**o2).clone(), (**v3).clone());
                        let r = Refactoring::Replace {
                            rtype: RType::Expr,
                            pos: rspan(p.span),
                            subts: vec![("a".into(), rspan(o1.span))],
                            orig: "a".into(),
                        };
                        if let Some(mut i) = suggest(ctx, "Redundant bracket", x, &y, r) {
                            i.span = ctx.ispan(p.span);
                            out.push(i);
                        }
                    }
                }
            }
        }
        if let Expr::App(f, c) = &x.node {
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
    }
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

/// Remove contexts that are a single atomic type.
fn remove_single_atom_contexts(d: &LDecl) -> LDecl {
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
    d2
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

struct CollectFields<'a> {
    out: Vec<&'a LConDeclField>,
}

fn collect_fields(d: &LDecl) -> Vec<&LConDeclField> {
    let mut c = CollectFields { out: Vec::new() };
    match &d.node {
        Decl::TyCl(TyClDecl::Data { defn, .. }) => fields_in_defn(defn, &mut c.out),
        Decl::Inst(InstDecl::DataFamInst(f)) => fields_in_defn(&f.defn, &mut c.out),
        Decl::Inst(InstDecl::ClsInst(ci)) => {
            for f in &ci.datafam_insts {
                fields_in_defn(&f.node.defn, &mut c.out);
            }
        }
        _ => {}
    }
    c.out
}

fn fields_in_defn<'a>(defn: &'a DataDefn, out: &mut Vec<&'a LConDeclField>) {
    for c in defn.cons.cons() {
        match &c.node {
            ConDecl::H98 { args: ConDetails::Rec(fs), .. } => out.extend(fs.node.iter()),
            ConDecl::GADT { args: GADTDetails::Rec(fs), .. } => out.extend(fs.node.iter()),
            _ => {}
        }
    }
}

fn show_field(f: &ConDeclField, ty: &LType) -> String {
    use crate::pretty::doc::*;
    use crate::pretty::ppr::{ppr_ltype, ppr_rdr};
    let names = if f.names.len() == 1 {
        ppr_rdr(&f.names[0].node)
    } else {
        sep(punctuate(text(","), f.names.iter().map(|x| ppr_rdr(&x.node)).collect()))
    };
    render(&hsep(vec![names, text("::"), ppr_ltype(ty)]))
}

pub fn bracket_hint(ctx: &Ctx, d: &LDecl) -> Vec<Idea> {
    let mut out = Vec::new();
    let stripped = strip_root_parens(d);
    let dd = stripped.as_ref().unwrap_or(d);
    for e in decl_exprs(dd) {
        let mut b = Bracket { ctx, root: true, out: Vec::new() };
        b.f(None, e);
        out.extend(b.out);
        dollar(ctx, e, &mut out);
    }
    let pre = remove_single_atom_contexts(d);
    for t in decl_types(&pre) {
        let mut b = Bracket { ctx, root: false, out: Vec::new() };
        b.f(None, t);
        out.extend(b.out);
    }
    for p in decl_pats(d) {
        let mut b = Bracket { ctx, root: false, out: Vec::new() };
        b.f(None, p);
        out.extend(b.out);
    }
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
    out
}
