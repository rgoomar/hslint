//! Helpers over the syntax tree: ports of HLint's `GHC.Util.*` modules and
//! ghc-lib-parser-ex's predicates.

use crate::ast::*;
use crate::span::{Span, NO_SPAN};
use crate::visit::{self, Visitor};

pub fn bx<T>(x: T) -> Box<T> {
    Box::new(x)
}

pub fn noloc<T>(x: T) -> Located<T> {
    Located::new(NO_SPAN, x)
}

// ---------------------------------------------------------------------
// Names and simple constructors

/// `strToVar`
pub fn str_to_var(s: &str) -> LExpr {
    noloc(Expr::Var(noloc(RdrName::var(s))))
}

/// `strToPat`
pub fn str_to_pat(s: &str) -> LPat {
    if s == "True" || s == "False" {
        return noloc(Pat::Con(noloc(RdrName::unqual(s, NameSpace::Data)), ConPatDetails::Prefix(vec![], vec![])));
    }
    if s == "[]" {
        return noloc(Pat::Con(noloc(RdrName::exact("[]", NameSpace::Data)), ConPatDetails::Prefix(vec![], vec![])));
    }
    noloc(Pat::Var(noloc(RdrName::var(s))))
}

/// `varToStr`
pub fn var_to_str(e: &LExpr) -> &str {
    match &e.node {
        Expr::Var(n) => &n.node.occ,
        _ => "",
    }
}

/// `isTag`
pub fn is_tag(tag: &str, e: &LExpr) -> bool {
    matches!(&e.node, Expr::Var(n) if n.node.occ == tag)
}

pub fn is_dol(e: &LExpr) -> bool {
    is_tag("$", e)
}
pub fn is_dot(e: &LExpr) -> bool {
    is_tag(".", e)
}
pub fn is_return(e: &LExpr) -> bool {
    is_tag("return", e) || is_tag("pure", e)
}
pub fn is_section(e: &LExpr) -> bool {
    matches!(e.node, Expr::SectionL(..) | Expr::SectionR(..))
}
pub fn is_rec_constr(e: &LExpr) -> bool {
    matches!(e.node, Expr::RecordCon(..))
}
pub fn is_rec_update(e: &LExpr) -> bool {
    matches!(e.node, Expr::RecordUpd(..))
}
pub fn is_var(e: &LExpr) -> bool {
    matches!(e.node, Expr::Var(_))
}
pub fn is_par(e: &LExpr) -> bool {
    matches!(e.node, Expr::Par(_))
}
pub fn is_app(e: &LExpr) -> bool {
    matches!(e.node, Expr::App(..))
}
pub fn is_op_app(e: &LExpr) -> bool {
    matches!(e.node, Expr::OpApp(..))
}
pub fn is_any_app(e: &LExpr) -> bool {
    is_app(e) || is_op_app(e)
}
pub fn is_lexeme(e: &LExpr) -> bool {
    matches!(e.node, Expr::Var(_) | Expr::OverLit(_) | Expr::Lit(_))
}
pub fn is_lambda(e: &LExpr) -> bool {
    matches!(e.node, Expr::Lam(LamVariant::Single, _))
}
pub fn is_dot_app(e: &LExpr) -> bool {
    matches!(&e.node, Expr::OpApp(_, op, _) if is_dot(op))
}
pub fn is_type_app(e: &LExpr) -> bool {
    matches!(e.node, Expr::AppType(..))
}
pub fn is_quasi_quote_expr(e: &LExpr) -> bool {
    matches!(e.node, Expr::UntypedSplice(Splice::QuasiQuote(..)))
}

/// `isRdrDataCon`
pub fn is_rdr_data_con(n: &RdrName) -> bool {
    if n.exact {
        return n.ns == NameSpace::Data;
    }
    n.ns == NameSpace::Data
}

/// `isWHNF`
pub fn is_whnf(e: &LExpr) -> bool {
    match &e.node {
        Expr::Var(n) => is_rdr_data_con(&n.node),
        Expr::Lit(l) => !matches!(l, Lit::String(..) | Lit::Int(..) | Lit::Rat(..)),
        Expr::Lam(..) => true,
        Expr::ExplicitTuple(..) => true,
        Expr::ExplicitList(..) => true,
        Expr::Par(x) => is_whnf(x),
        Expr::ExprWithTySig(x, _) => is_whnf(x),
        Expr::App(f, _) => matches!(&f.node, Expr::Var(n) if ["Just", "Left", "Right"].contains(&n.node.occ.as_str())),
        _ => false,
    }
}

// ---------------------------------------------------------------------
// Brackets (GHC.Util.Brackets)

/// `remParen` for expressions: sections keep their parens.
pub fn rem_paren(e: &LExpr) -> Option<&LExpr> {
    match &e.node {
        Expr::Par(x) => match x.node {
            Expr::SectionL(..) | Expr::SectionR(..) => None,
            _ => Some(x),
        },
        _ => None,
    }
}

pub fn from_paren(e: &LExpr) -> &LExpr {
    let mut cur = e;
    while let Some(x) = rem_paren(cur) {
        cur = x;
    }
    cur
}

/// `fromParen1`: remove one layer.
pub fn from_paren1(e: &LExpr) -> &LExpr {
    rem_paren(e).unwrap_or(e)
}

pub fn add_paren(e: LExpr) -> LExpr {
    noloc(Expr::Par(bx(e)))
}

pub fn from_pparen(p: &LPat) -> &LPat {
    match &p.node {
        Pat::Par(x) => from_pparen(x),
        _ => p,
    }
}

fn is_negative_lit(l: &Lit) -> bool {
    match l {
        Lit::Int(_, v) | Lit::Integer(_, v) | Lit::IntPrim(_, v) | Lit::Int64Prim(_, v) => *v < 0,
        Lit::Rat(f) | Lit::FloatPrim(f) | Lit::DoublePrim(f) => f.neg,
        _ => false,
    }
}

fn is_negative_overlit(l: &OverLit) -> bool {
    match &l.val {
        OverLitVal::Integral(i) => i.neg,
        OverLitVal::Fractional(f) => f.neg,
        OverLitVal::IsString(..) => false,
    }
}

pub fn is_atom(e: &LExpr) -> bool {
    match &e.node {
        Expr::Var(_)
        | Expr::UnboundVar(_)
        | Expr::GetField(..)
        | Expr::OverLabel(..)
        | Expr::IPVar(_)
        | Expr::Par(_)
        | Expr::ExplicitTuple(..)
        | Expr::ExplicitSum(..)
        | Expr::ExplicitList(_)
        | Expr::RecordCon(..)
        | Expr::RecordUpd(..)
        | Expr::ArithSeq(_)
        | Expr::TypedBracket(_)
        | Expr::UntypedBracket(_)
        | Expr::TypedSplice(_)
        | Expr::UntypedSplice(_) => true,
        Expr::OverLit(l) => !is_negative_overlit(l),
        Expr::Lit(l) => !is_negative_lit(l),
        _ => false,
    }
}

fn is_atom_or_app(e: &LExpr) -> bool {
    if is_atom(e) {
        return true;
    }
    match &e.node {
        Expr::App(_, x) => is_atom_or_app(x),
        _ => false,
    }
}

/// `needBracket i parent child` for expressions.
pub fn need_bracket(i: usize, parent: &LExpr, child: &LExpr) -> bool {
    if is_atom(child) {
        return false;
    }
    if is_section(parent) && is_app(child) {
        return false;
    }
    if is_op_app(parent) && is_app(child) && (i != 0 || is_atom_or_app(child)) {
        return false;
    }
    match &parent.node {
        Expr::ExplicitList(_) | Expr::ExplicitTuple(..) => return false,
        Expr::If(..) if is_any_app(child) => return false,
        Expr::App(..) if i == 0 && is_app(child) => return false,
        Expr::ExprWithTySig(..) if i == 0 && is_app(child) => return false,
        Expr::RecordCon(..) => return false,
        Expr::RecordUpd(..) if i != 0 => return false,
        Expr::Let(..) if is_app(child) => return false,
        Expr::Do(..) if is_any_app(child) => return false,
        Expr::Lam(..) if is_any_app(child) => return false,
        Expr::Case(..) if is_any_app(child) => return false,
        Expr::Par(_) => return false,
        _ => {}
    }
    true
}

/// `needBracketOld`
pub fn need_bracket_old(i: usize, parent: &LExpr, child: &LExpr) -> bool {
    if is_dot_app(parent) && is_dot_app(child) && i == 2 {
        return false;
    }
    need_bracket(i, parent, child)
}

pub fn pat_is_atom(p: &LPat) -> bool {
    match &p.node {
        Pat::Par(_) | Pat::Tuple(..) | Pat::List(_) => true,
        Pat::Con(_, ConPatDetails::Rec(_)) => false,
        Pat::Con(_, ConPatDetails::Prefix(ts, args)) if ts.is_empty() && args.is_empty() => true,
        Pat::Var(_) | Pat::Wild | Pat::Sum(..) | Pat::As(..) | Pat::Splice(_) => true,
        Pat::Lit(l) => !matches!(
            l,
            Lit::Int(..) | Lit::IntPrim(..) | Lit::Int64Prim(..) | Lit::Integer(..) | Lit::Rat(_) | Lit::FloatPrim(_) | Lit::DoublePrim(_)
        ),
        _ => false,
    }
}

pub fn pat_need_bracket(parent: &LPat, child: &LPat) -> bool {
    if pat_is_atom(child) {
        return false;
    }
    !matches!(parent.node, Pat::Tuple(..) | Pat::List(_))
}

pub fn type_is_atom(t: &LType) -> bool {
    matches!(
        t.node,
        Type::Par(_) | Type::Tuple(..) | Type::List(_) | Type::ExplicitTuple(..) | Type::ExplicitList(..) | Type::TyVar(..) | Type::Sum(_) | Type::Wildcard
    )
}

pub fn type_need_bracket(parent: &LType, child: &LType) -> bool {
    if type_is_atom(child) {
        return false;
    }
    match (&parent.node, &child.node) {
        (Type::Fun(..), Type::App(..)) => false,
        (Type::Tuple(..), _) | (Type::List(_), _) | (Type::ExplicitTuple(..), _) | (Type::ExplicitList(..), _) => false,
        (Type::Op(..), Type::App(..)) => false,
        (Type::Par(_), _) => false,
        _ => true,
    }
}

// ---------------------------------------------------------------------
// Children and universes (Uniplate)

struct CollectExprs<'a> {
    out: Vec<&'a LExpr>,
}

impl<'a> Visitor<'a> for CollectExprs<'a> {
    fn visit_expr(&mut self, e: &'a LExpr) {
        self.out.push(e);
    }
}

/// Visit each direct sub-expression child of `e` in `Data` order without allocating.
#[inline]
pub fn for_each_expr_child<'a>(e: &'a LExpr, mut f: impl FnMut(&'a LExpr)) {
    struct V<F>(F);
    impl<'a, F: FnMut(&'a LExpr)> Visitor<'a> for V<F> {
        fn visit_expr(&mut self, e: &'a LExpr) {
            (self.0)(e);
        }
    }
    let mut v = V(&mut f);
    visit::walk_expr(&mut v, e);
}

/// Visit `e` and all its sub-expressions in pre-order without allocating.
#[inline]
pub fn visit_universe_expr<'a>(e: &'a LExpr, mut f: impl FnMut(&'a LExpr)) {
    struct V<F>(F);
    impl<'a, F: FnMut(&'a LExpr)> Visitor<'a> for V<F> {
        fn visit_expr(&mut self, e: &'a LExpr) {
            (self.0)(e);
            visit::walk_expr(self, e);
        }
    }
    let mut v = V(&mut f);
    v.visit_expr(e);
}

/// `children` of an expression: the maximal proper sub-expressions, in
/// `Data` order.
pub fn expr_children(e: &LExpr) -> Vec<&LExpr> {
    let mut c = CollectExprs { out: Vec::new() };
    visit::walk_expr(&mut c, e);
    c.out
}

/// `childrenBi decl :: [LHsExpr]`
pub fn decl_exprs(d: &LDecl) -> Vec<&LExpr> {
    let mut c = CollectExprs { out: Vec::new() };
    visit::walk_decl(&mut c, d);
    c.out
}

/// Zero-allocation version of `decl_exprs`.
#[inline]
pub fn for_each_decl_expr<'a>(d: &'a LDecl, mut f: impl FnMut(&'a LExpr)) {
    struct V<F>(F);
    impl<'a, F: FnMut(&'a LExpr)> Visitor<'a> for V<F> {
        #[inline]
        fn visit_expr(&mut self, e: &'a LExpr) {
            (self.0)(e);
        }
    }
    let mut v = V(&mut f);
    visit::walk_decl(&mut v, d);
}

/// `universe` of an expression: itself and all sub-expressions, pre-order.
pub fn universe_expr(e: &LExpr) -> Vec<&LExpr> {
    let mut out = Vec::new();
    visit_universe_expr(e, |x| out.push(x));
    out
}

/// `universeBi decl :: [LHsExpr]`
pub fn universe_decl_exprs(d: &LDecl) -> Vec<&LExpr> {
    struct U<'a>(Vec<&'a LExpr>);
    impl<'a> Visitor<'a> for U<'a> {
        fn visit_expr(&mut self, e: &'a LExpr) {
            self.0.push(e);
            visit::walk_expr(self, e);
        }
    }
    let mut u = U(Vec::new());
    visit::walk_decl(&mut u, d);
    u.0
}

/// `universeParentExp`: every expression with its parent and index.
pub fn universe_parent_exprs<'a>(roots: Vec<&'a LExpr>) -> Vec<(Option<(usize, &'a LExpr)>, &'a LExpr)> {
    let mut out = Vec::new();
    fn go<'a>(p: &'a LExpr, out: &mut Vec<(Option<(usize, &'a LExpr)>, &'a LExpr)>) {
        let mut i = 0;
        for_each_expr_child(p, |c| {
            out.push((Some((i, p)), c));
            i += 1;
            go(c, out);
        });
    }
    for r in roots {
        out.push((None, r));
        go(r, &mut out);
    }
    out
}

struct CollectPats<'a> {
    out: Vec<&'a LPat>,
}
impl<'a> Visitor<'a> for CollectPats<'a> {
    fn visit_pat(&mut self, p: &'a LPat) {
        self.out.push(p);
    }
}

#[inline]
pub fn for_each_pat_child<'a>(p: &'a LPat, mut f: impl FnMut(&'a LPat)) {
    struct V<F>(F);
    impl<'a, F: FnMut(&'a LPat)> Visitor<'a> for V<F> {
        fn visit_pat(&mut self, p: &'a LPat) {
            (self.0)(p);
        }
    }
    let mut v = V(&mut f);
    visit::walk_pat(&mut v, p);
}

pub fn pat_children(p: &LPat) -> Vec<&LPat> {
    let mut c = CollectPats { out: Vec::new() };
    visit::walk_pat(&mut c, p);
    c.out
}

pub fn decl_pats(d: &LDecl) -> Vec<&LPat> {
    let mut c = CollectPats { out: Vec::new() };
    visit::walk_decl(&mut c, d);
    c.out
}

/// Zero-allocation version of `decl_pats`.
#[inline]
pub fn for_each_decl_pat<'a>(d: &'a LDecl, mut f: impl FnMut(&'a LPat)) {
    struct V<F>(F);
    impl<'a, F: FnMut(&'a LPat)> Visitor<'a> for V<F> {
        #[inline]
        fn visit_pat(&mut self, p: &'a LPat) {
            (self.0)(p);
        }
    }
    let mut v = V(&mut f);
    visit::walk_decl(&mut v, d);
}

pub fn universe_pat(p: &LPat) -> Vec<&LPat> {
    struct U<'a>(Vec<&'a LPat>);
    impl<'a> Visitor<'a> for U<'a> {
        fn visit_pat(&mut self, p: &'a LPat) {
            self.0.push(p);
            visit::walk_pat(self, p);
        }
    }
    let mut u = U(Vec::new());
    u.visit_pat(p);
    u.0
}

struct CollectTypes<'a> {
    out: Vec<&'a LType>,
}
impl<'a> Visitor<'a> for CollectTypes<'a> {
    fn visit_type(&mut self, t: &'a LType) {
        self.out.push(t);
    }
}

#[inline]
pub fn for_each_type_child<'a>(t: &'a LType, mut f: impl FnMut(&'a LType)) {
    struct V<F>(F);
    impl<'a, F: FnMut(&'a LType)> Visitor<'a> for V<F> {
        fn visit_type(&mut self, t: &'a LType) {
            (self.0)(t);
        }
    }
    let mut v = V(&mut f);
    visit::walk_type(&mut v, t);
}

pub fn type_children(t: &LType) -> Vec<&LType> {
    let mut c = CollectTypes { out: Vec::new() };
    visit::walk_type(&mut c, t);
    c.out
}

pub fn decl_types(d: &LDecl) -> Vec<&LType> {
    let mut c = CollectTypes { out: Vec::new() };
    visit::walk_decl(&mut c, d);
    c.out
}

/// Zero-allocation version of `decl_types`.
#[inline]
pub fn for_each_decl_type<'a>(d: &'a LDecl, mut f: impl FnMut(&'a LType)) {
    struct V<F>(F);
    impl<'a, F: FnMut(&'a LType)> Visitor<'a> for V<F> {
        #[inline]
        fn visit_type(&mut self, t: &'a LType) {
            (self.0)(t);
        }
    }
    let mut v = V(&mut f);
    visit::walk_decl(&mut v, d);
}

pub fn universe_type(t: &LType) -> Vec<&LType> {
    struct U<'a>(Vec<&'a LType>);
    impl<'a> Visitor<'a> for U<'a> {
        fn visit_type(&mut self, t: &'a LType) {
            self.0.push(t);
            visit::walk_type(self, t);
        }
    }
    let mut u = U(Vec::new());
    u.visit_type(t);
    u.0
}

struct CollectNames<'a> {
    out: Vec<&'a LName>,
}
impl<'a> Visitor<'a> for CollectNames<'a> {
    fn visit_name(&mut self, n: &'a LName) {
        self.out.push(n);
    }
}

/// `universeBi x :: [LocatedN RdrName]` for a declaration.
pub fn decl_names(d: &LDecl) -> Vec<&LName> {
    let mut c = CollectNames { out: Vec::new() };
    visit::walk_decl(&mut c, d);
    c.out
}

pub fn expr_names(e: &LExpr) -> Vec<&LName> {
    let mut c = CollectNames { out: Vec::new() };
    visit::walk_expr(&mut c, e);
    c.out
}

// ---------------------------------------------------------------------
// Views (GHC.Util.View)

/// `view -> Var_ x`
pub fn view_var(e: &LExpr) -> Option<&str> {
    match &from_paren(e).node {
        Expr::Var(n) => Some(&n.node.occ),
        _ => None,
    }
}

pub fn view_rdr(e: &LExpr) -> Option<&LName> {
    match &from_paren(e).node {
        Expr::Var(n) => Some(n),
        _ => None,
    }
}

/// `view -> App2 op x y`
pub fn view_app2(e: &LExpr) -> Option<(&LExpr, &LExpr, &LExpr)> {
    match &from_paren(e).node {
        Expr::OpApp(l, op, r) => Some((op, l, r)),
        Expr::App(f, y) => match &f.node {
            Expr::App(f2, x) => Some((f2, x, y)),
            _ => None,
        },
        _ => None,
    }
}

/// `view -> PVar_ x`
pub fn view_pvar(p: &LPat) -> Option<&str> {
    match &from_pparen(p).node {
        Pat::Var(n) => Some(&n.node.occ),
        _ => None,
    }
}

/// The value arguments of a prefix constructor pattern. A GHC 9.14 type
/// argument after a value argument is an invisible pattern among them.
pub fn con_pat_value_args(args: &[LPat]) -> impl Iterator<Item = &LPat> {
    args.iter().filter(|a| !matches!(a.node, Pat::Invis(_)))
}

/// `view -> PApp_ name args`
pub fn view_papp(p: &LPat) -> Option<(&str, Vec<&LPat>)> {
    match &from_pparen(p).node {
        Pat::Con(n, ConPatDetails::Prefix(_, args)) => Some((&n.node.occ, con_pat_value_args(args).collect())),
        Pat::Con(n, ConPatDetails::Infix(a, b)) => Some((&n.node.occ, vec![&**a, &**b])),
        _ => None,
    }
}

/// `SimpleLambda vs body`: a single-alternative lambda without guards or
/// where clauses.
pub fn simple_lambda(e: &LExpr) -> Option<(&Vec<LPat>, &LExpr)> {
    if let Expr::Lam(LamVariant::Single, mg) = &e.node {
        if mg.alts.node.len() == 1 {
            let m = &mg.alts.node[0].node;
            if m.grhss.grhss.len() == 1 && m.grhss.grhss[0].node.guards.is_empty() && matches!(m.grhss.binds, LocalBinds::Empty) {
                return Some((&m.pats.node, &m.grhss.grhss[0].node.body));
            }
        }
    }
    None
}

/// `view -> LamConst1 x`: `\_ -> x`
pub fn view_lam_const1(e: &LExpr) -> Option<&LExpr> {
    let e = from_paren(e);
    if let Expr::Lam(_, mg) = &e.node {
        if mg.origin == Origin::FromSource && mg.alts.node.len() == 1 {
            let m = &mg.alts.node[0].node;
            if matches!(m.ctxt, MatchContext::LamAlt(_))
                && m.pats.node.len() == 1
                && matches!(m.pats.node[0].node, Pat::Wild)
                && m.grhss.grhss.len() == 1
                && m.grhss.grhss[0].node.guards.is_empty()
                && matches!(m.grhss.binds, LocalBinds::Empty)
            {
                return Some(&m.grhss.grhss[0].node.body);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------
// Construction helpers (GHC.Util.HsExpr)

pub fn app(f: LExpr, x: LExpr) -> LExpr {
    noloc(Expr::App(bx(f), bx(x)))
}

pub fn op_app(l: LExpr, op: LExpr, r: LExpr) -> LExpr {
    noloc(Expr::OpApp(bx(l), bx(op), bx(r)))
}

/// `dotApp`
pub fn dot_app(x: LExpr, y: LExpr) -> LExpr {
    op_app(x, str_to_var("."), y)
}

/// `dotApps`
pub fn dot_apps(mut xs: Vec<LExpr>) -> LExpr {
    let last = xs.pop().expect("dotApps on empty list");
    let mut acc = last;
    while let Some(x) = xs.pop() {
        acc = dot_app(x, acc);
    }
    acc
}

/// `apps`
pub fn apps(xs: Vec<LExpr>) -> LExpr {
    let mut it = xs.into_iter();
    let mut acc = it.next().expect("apps on empty list");
    for x in it {
        acc = app(acc, x);
    }
    acc
}

/// `fromApps`
pub fn from_apps(e: &LExpr) -> Vec<&LExpr> {
    match &e.node {
        Expr::App(f, x) => {
            let mut v = from_apps(f);
            v.push(x);
            v
        }
        _ => vec![e],
    }
}

/// `paren`: bracket if not atomic.
pub fn paren(e: LExpr) -> LExpr {
    if is_atom(&e) { e } else { add_paren(e) }
}

/// `lambda pats body`
pub fn lambda(pats: Vec<LPat>, body: LExpr) -> LExpr {
    let m = Match {
        ctxt: MatchContext::LamAlt(LamVariant::Single),
        pats: noloc(pats),
        grhss: GRHSs { grhss: vec![noloc(GRHS { guards: vec![], body })], binds: LocalBinds::Empty, ann: ListAnn::default() },
    };
    noloc(Expr::Lam(LamVariant::Single, MatchGroup { origin: Origin::Generated, alts: noloc(vec![noloc(m)]), ann: ListAnn::default() }))
}

/// Replace the direct expression children of `e`, in `children` order,
/// with the results of `f(index, child)`.
pub fn descend_index(e: &mut LExpr, f: &mut dyn FnMut(usize, &mut LExpr)) {
    struct D<'f> {
        i: usize,
        f: &'f mut dyn FnMut(usize, &mut LExpr),
    }
    impl<'f> crate::visit::MutVisitor for D<'f> {
        fn visit_expr(&mut self, e: &mut LExpr) {
            let i = self.i;
            self.i += 1;
            (self.f)(i, e);
        }
    }
    let mut d = D { i: 0, f };
    crate::visit::walk_expr_mut(&mut d, e);
}

/// `rebracket1`: add brackets to direct children where needed.
pub fn rebracket1(mut e: LExpr) -> LExpr {
    let parent = e.clone();
    descend_index(&mut e, &mut |i, c| {
        if need_bracket(i, &parent, c) {
            let inner = std::mem::replace(c, str_to_var(""));
            *c = add_paren(inner);
        }
    });
    e
}

/// `appsBracket`
pub fn apps_bracket(xs: Vec<LExpr>) -> LExpr {
    let mut it = xs.into_iter();
    let mut acc = it.next().expect("appsBracket on empty list");
    for x in it {
        acc = rebracket1(app(acc, x));
    }
    acc
}

// ---------------------------------------------------------------------
// Structural equality (astEq)

pub fn name_eq(a: &RdrName, b: &RdrName) -> bool {
    a.occ == b.occ && a.qual == b.qual && a.exact == b.exact
}

/// Structural equality ignoring locations, as `astEq` (comparing the
/// `showAstData` output) does.
pub fn ast_eq_expr(a: &LExpr, b: &LExpr) -> bool {
    a == b
}

pub fn ast_eq_pat(a: &LPat, b: &LPat) -> bool {
    a == b
}

pub fn ast_eq_type(a: &LType, b: &LType) -> bool {
    a == b
}

// ---------------------------------------------------------------------
// Declarations (GHC.Util.HsDecl)

/// `declName`
pub fn decl_name(d: &LDecl) -> Option<String> {
    let n: &RdrName = match &d.node {
        Decl::TyCl(TyClDecl::Family(f)) => &f.name.node,
        Decl::TyCl(TyClDecl::Syn { name, .. }) => &name.node,
        Decl::TyCl(TyClDecl::Data { name, .. }) => &name.node,
        Decl::TyCl(TyClDecl::Class { name, .. }) => &name.node,
        Decl::Val(Bind::Fun { id, .. }) => &id.node,
        Decl::Val(Bind::PatSyn(ps)) => &ps.id.node,
        Decl::Sig(Sig::TypeSig(ns, _)) | Decl::Sig(Sig::PatSynSig(ns, _)) | Decl::Sig(Sig::ClassOpSig(_, ns, _)) => &ns.first()?.node,
        Decl::Foreign(ForeignDecl::Import { name, .. }) | Decl::Foreign(ForeignDecl::Export { name, .. }) => &name.node,
        _ => return None,
    };
    Some(n.occ.to_string())
}

/// `bindName`
pub fn bind_name(b: &LBind) -> Option<String> {
    match &b.node {
        Bind::Fun { id, .. } => Some(id.node.occ.to_string()),
        _ => None,
    }
}

pub fn span_of_names(ns: &[LName]) -> Span {
    ns.iter().fold(NO_SPAN, |s, n| s.combine(n.span))
}
