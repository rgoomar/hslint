//! Unification of rule left-hand sides with code, a port of HLint's
//! `GHC.Util.Unify`.
//!
//! Unifies AST nodes directly via structural traversal (`Unify` trait) with
//! immediate short-circuiting on mismatch and zero intermediate token buffers.

use crate::ast::*;
use crate::hs::*;
use crate::span::Str;
use std::rc::Rc;

pub type Subst = Vec<(Str, LExpr)>;
pub type NameMatch<'n> = &'n dyn Fn(&RdrName, &RdrName) -> bool;

pub use crate::config::is_unify_var;

/// A view of the code being matched. Unification rewrites the code (`$` to
/// application, operators to prefix form); the rewritten nodes are built
/// here without copying the code, and only a successful match is turned
/// back into syntax.
///
/// Kept to 16 bytes so passing and cloning `E` (overwhelmingly `E::R`) is cheap.
#[derive(Clone)]
pub enum E<'a> {
    R(&'a LExpr),
    App(Rc<(E<'a>, E<'a>)>),
    Op(Rc<(E<'a>, E<'a>, E<'a>)>),
    Par(Rc<E<'a>>),
    Var(Box<RdrName>),
    /// A type bound to a type variable, as HLint's `HsAppType __unused__`.
    TyApp(Box<(crate::span::Span, &'a LType)>),
}

impl<'a> E<'a> {
    #[inline]
    fn var(&self) -> Option<&RdrName> {
        match self {
            E::R(Located { node: Expr::Var(n), .. }) => Some(&n.node),
            E::Var(n) => Some(n),
            _ => None,
        }
    }
    #[inline]
    fn is_type_app(&self) -> bool {
        matches!(self, E::R(Located { node: Expr::AppType(..), .. }) | E::TyApp(..))
    }
    #[inline]
    fn is_app(&self) -> bool {
        matches!(self, E::R(Located { node: Expr::App(..), .. }) | E::App(_))
    }
    #[inline]
    fn op_var_ref(&self) -> Option<&RdrName> {
        match self {
            E::R(Located { node: Expr::OpApp(_, o, _), .. }) => op_var(o),
            E::Op(b) => b.1.var(),
            _ => None,
        }
    }
    #[inline]
    fn app(&self) -> Option<(E<'a>, E<'a>)> {
        match self {
            E::R(Located { node: Expr::App(a, b), .. }) => Some((E::R(a), E::R(b))),
            E::App(p) => Some((p.0.clone(), p.1.clone())),
            _ => None,
        }
    }
    #[inline]
    fn opapp(&self) -> Option<(E<'a>, E<'a>, E<'a>)> {
        match self {
            E::R(Located { node: Expr::OpApp(a, o, b), .. }) => Some((E::R(a), E::R(o), E::R(b))),
            E::Op(p) => Some((p.0.clone(), p.1.clone(), p.2.clone())),
            _ => None,
        }
    }
    #[inline]
    fn is_section(&self) -> bool {
        matches!(self, E::R(Located { node: Expr::SectionL(..) | Expr::SectionR(..), .. }))
    }
    /// `remParen`
    #[inline]
    fn rem_paren(&self) -> Option<E<'a>> {
        match self {
            E::R(e) => rem_paren(e).map(E::R),
            E::Par(x) if !x.is_section() => Some((**x).clone()),
            _ => None,
        }
    }
    #[inline]
    fn from_paren(&self) -> E<'a> {
        let mut cur = self.clone();
        while let Some(x) = cur.rem_paren() {
            cur = x;
        }
        cur
    }
    #[inline]
    fn is_tag(&self, t: &str) -> bool {
        self.var().is_some_and(|n| n.occ == t)
    }
    #[inline]
    fn is_atom(&self) -> bool {
        match self {
            E::R(e) => is_atom(e),
            E::Par(_) | E::Var(_) => true,
            _ => false,
        }
    }
    /// Turn back into syntax.
    pub fn build(&self) -> LExpr {
        match self {
            E::R(e) => (*e).clone(),
            E::App(p) => app(p.0.build(), p.1.build()),
            E::Op(p) => op_app(p.0.build(), p.1.build(), p.2.build()),
            E::Par(a) => add_paren(a.build()),
            E::Var(n) => noloc(Expr::Var(noloc((**n).clone()))),
            E::TyApp(b) => Located::new(b.0, Expr::AppType(bx(str_to_var("__unused__")), bx(b.1.clone()))),
        }
    }
    #[inline]
    fn span(&self) -> crate::span::Span {
        match self {
            E::R(e) => e.span,
            E::TyApp(b) => b.0,
            _ => crate::span::NO_SPAN,
        }
    }
}

#[inline]
fn evar<'a>(s: &str) -> E<'a> {
    E::Var(Box::new(RdrName::var(s)))
}

#[inline]
fn eapp<'a>(a: E<'a>, b: E<'a>) -> E<'a> {
    E::App(Rc::new((a, b)))
}

#[inline]
fn eop<'a>(a: E<'a>, o: E<'a>, b: E<'a>) -> E<'a> {
    E::Op(Rc::new((a, o, b)))
}

pub type ESubst<'a> = Vec<(Str, E<'a>)>;

#[inline]
fn kind_of(n: &RdrName) -> u8 {
    if n.exact {
        2
    } else if n.qual.is_some() {
        1
    } else {
        0
    }
}

// ---------------------------------------------------------------------
// Direct structural unification (replaces Flat + Vec<Tok> + SipHash)

trait Unify {
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool;
}

impl<T: Unify> Unify for Box<T> {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        (**self).unify(&**other, nm, out)
    }
}

impl<T: Unify> Unify for Vec<T> {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        if self.len() != other.len() {
            return false;
        }
        for (a, b) in self.iter().zip(other.iter()) {
            if !a.unify(b, nm, out) {
                return false;
            }
        }
        true
    }
}

impl<T: Unify> Unify for Option<T> {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (None, None) => true,
            (Some(a), Some(b)) => a.unify(b, nm, out),
            _ => false,
        }
    }
}

impl<A: Unify, B: Unify> Unify for (A, B) {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.0.unify(&other.0, nm, out) && self.1.unify(&other.1, nm, out)
    }
}

impl<A: Unify, B: Unify, C: Unify> Unify for (A, B, C) {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.0.unify(&other.0, nm, out) && self.1.unify(&other.1, nm, out) && self.2.unify(&other.2, nm, out)
    }
}

macro_rules! unify_eq {
    ($($t:ty),*) => {
        $(impl Unify for $t {
            #[inline]
            fn unify<'a>(&self, other: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
                self == other
            }
        })*
    };
}
unify_eq!(
    bool,
    u32,
    i64,
    i128,
    usize,
    char,
    Str,
    String,
    LamVariant,
    Boxity,
    Origin,
    TransForm,
    Promoted,
    TupleSort,
    BndrFlag,
    InlineSpec,
    FixityDir
);

impl Unify for () {
    #[inline]
    fn unify<'a>(&self, _: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        true
    }
}

impl Unify for Anno {
    #[inline]
    fn unify<'a>(&self, _: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        true
    }
}

impl Unify for RdrName {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        kind_of(self) == kind_of(other)
    }
}

impl Unify for LExpr {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        unify_exp_(nm, false, self, &E::R(other), out)
    }
}

impl Unify for LPat {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        unify_pat(nm, self, other, out)
    }
}

impl Unify for LType {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        unify_type(nm, self, other, out)
    }
}

macro_rules! unify_located {
    ($($t:ty),*) => {
        $(impl Unify for Located<$t> {
            #[inline]
            fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
                self.node.unify(&other.node, nm, out)
            }
        })*
    };
}
unify_located!(
    RdrName,
    Str,
    String,
    (),
    Vec<LExpr>,
    Vec<LPat>,
    Vec<LStmt>,
    Vec<LMatch>,
    Vec<LType>,
    Vec<Located<Str>>,
    Match,
    GRHS,
    Stmt,
    Bind,
    Sig,
    TupArg,
    RecField<LExpr>,
    RecField<LPat>,
    RecProjField,
    IPBind,
    OverLit,
    SigType,
    TyVarBndr,
    ConDeclField,
    RuleBndr,
    usize,
    (Str, String),
    BooleanFormula,
    Option<Str>,
    Vec<Located<BooleanFormula>>,
    Box<Located<BooleanFormula>>
);

impl Unify for FracLit {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        self.src == other.src && self.neg == other.neg
    }
}

impl Unify for Lit {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Lit::Char(s1, c1), Lit::Char(s2, c2)) | (Lit::CharPrim(s1, c1), Lit::CharPrim(s2, c2)) => s1 == s2 && c1 == c2,
            (Lit::String(s1, v1), Lit::String(s2, v2)) | (Lit::StringPrim(s1, v1), Lit::StringPrim(s2, v2)) => s1 == s2 && v1 == v2,
            (Lit::Int(s1, v1), Lit::Int(s2, v2))
            | (Lit::IntPrim(s1, v1), Lit::IntPrim(s2, v2))
            | (Lit::WordPrim(s1, v1), Lit::WordPrim(s2, v2))
            | (Lit::Int8Prim(s1, v1), Lit::Int8Prim(s2, v2))
            | (Lit::Int16Prim(s1, v1), Lit::Int16Prim(s2, v2))
            | (Lit::Int32Prim(s1, v1), Lit::Int32Prim(s2, v2))
            | (Lit::Int64Prim(s1, v1), Lit::Int64Prim(s2, v2))
            | (Lit::Word8Prim(s1, v1), Lit::Word8Prim(s2, v2))
            | (Lit::Word16Prim(s1, v1), Lit::Word16Prim(s2, v2))
            | (Lit::Word32Prim(s1, v1), Lit::Word32Prim(s2, v2))
            | (Lit::Word64Prim(s1, v1), Lit::Word64Prim(s2, v2))
            | (Lit::Integer(s1, v1), Lit::Integer(s2, v2)) => s1 == s2 && v1 == v2,
            (Lit::Rat(f1), Lit::Rat(f2)) | (Lit::FloatPrim(f1), Lit::FloatPrim(f2)) | (Lit::DoublePrim(f1), Lit::DoublePrim(f2)) => {
                f1.src == f2.src && f1.neg == f2.neg
            }
            _ => false,
        }
    }
}

impl Unify for OverLit {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        match (&self.val, &other.val) {
            (OverLitVal::Integral(i1), OverLitVal::Integral(i2)) => i1.src == i2.src && i1.neg == i2.neg && i1.val == i2.val,
            (OverLitVal::Fractional(f1), OverLitVal::Fractional(f2)) => f1.src == f2.src && f1.neg == f2.neg,
            (OverLitVal::IsString(s1, v1), OverLitVal::IsString(s2, v2)) => s1 == s2 && v1 == v2,
            _ => false,
        }
    }
}

impl Unify for DoFlavour {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (DoFlavour::DoExpr(a), DoFlavour::DoExpr(b)) | (DoFlavour::MDoExpr(a), DoFlavour::MDoExpr(b)) => a.is_some() == b.is_some(),
            (DoFlavour::ListComp, DoFlavour::ListComp)
            | (DoFlavour::MonadComp, DoFlavour::MonadComp)
            | (DoFlavour::GhciStmt, DoFlavour::GhciStmt) => true,
            _ => false,
        }
    }
}

impl Unify for TupArg {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (TupArg::Present(a), TupArg::Present(b)) => a.unify(b, nm, out),
            (TupArg::Missing, TupArg::Missing) => true,
            _ => false,
        }
    }
}

impl Unify for ArithSeqInfo {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (ArithSeqInfo::From(a1), ArithSeqInfo::From(a2)) => a1.unify(a2, nm, out),
            (ArithSeqInfo::FromThen(a1, b1), ArithSeqInfo::FromThen(a2, b2))
            | (ArithSeqInfo::FromTo(a1, b1), ArithSeqInfo::FromTo(a2, b2)) => a1.unify(a2, nm, out) && b1.unify(b2, nm, out),
            (ArithSeqInfo::FromThenTo(a1, b1, c1), ArithSeqInfo::FromThenTo(a2, b2, c2)) => {
                a1.unify(a2, nm, out) && b1.unify(b2, nm, out) && c1.unify(c2, nm, out)
            }
            _ => false,
        }
    }
}

impl Unify for Quote {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Quote::ExpBr(e1, h1), Quote::ExpBr(e2, h2)) => h1 == h2 && e1.unify(e2, nm, out),
            (Quote::PatBr(p1), Quote::PatBr(p2)) => p1.unify(p2, nm, out),
            (Quote::DecBrL(d1), Quote::DecBrL(d2)) => d1 == d2,
            (Quote::TypBr(t1), Quote::TypBr(t2)) => t1.unify(t2, nm, out),
            (Quote::VarBr(b1, n1), Quote::VarBr(b2, n2)) => b1 == b2 && n1.unify(n2, nm, out),
            _ => false,
        }
    }
}

impl Unify for Splice {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Splice::Expr(e1), Splice::Expr(e2)) => e1.unify(e2, nm, out),
            (Splice::QuasiQuote(b1), Splice::QuasiQuote(b2)) => b1.0.unify(&b2.0, nm, out) && b1.1.node == b2.1.node,
            _ => false,
        }
    }
}

impl<A: Unify> Unify for RecFields<A>
where
    Located<RecField<A>>: Unify,
{
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.dotdot.unify(&other.dotdot, nm, out) && self.fields.unify(&other.fields, nm, out)
    }
}

impl<A: Unify> Unify for RecField<A> {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.pun == other.pun && self.lhs.unify(&other.lhs, nm, out) && self.rhs.unify(&other.rhs, nm, out)
    }
}

impl Unify for RecUpdFields {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (RecUpdFields::Regular(a), RecUpdFields::Regular(b)) => a.unify(b, nm, out),
            (RecUpdFields::Overloaded(a), RecUpdFields::Overloaded(b)) => a.unify(b, nm, out),
            _ => false,
        }
    }
}

impl Unify for RecProjField {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.pun == other.pun && self.lhs.unify(&other.lhs, nm, out) && self.rhs.unify(&other.rhs, nm, out)
    }
}

impl Unify for ListAnn {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        if crate::ghc::is_914() {
            return true;
        }
        self.braces == other.braces && self.comments == other.comments
    }
}

impl Unify for MatchGroup {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.origin == other.origin && self.ann.unify(&other.ann, nm, out) && self.alts.unify(&other.alts, nm, out)
    }
}

impl Unify for MatchContext {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (
                MatchContext::FunRhs { fun: f1, infix: i1, strict: s1 },
                MatchContext::FunRhs { fun: f2, infix: i2, strict: s2 },
            ) => i1 == i2 && s1 == s2 && f1.unify(f2, nm, out),
            (MatchContext::LamAlt(v1), MatchContext::LamAlt(v2)) => v1 == v2,
            (MatchContext::CaseAlt, MatchContext::CaseAlt)
            | (MatchContext::IfAlt, MatchContext::IfAlt)
            | (MatchContext::PatBindRhs, MatchContext::PatBindRhs)
            | (MatchContext::StmtCtxt, MatchContext::StmtCtxt) => true,
            _ => false,
        }
    }
}

impl Unify for Match {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.ctxt.unify(&other.ctxt, nm, out) && self.pats.unify(&other.pats, nm, out) && self.grhss.unify(&other.grhss, nm, out)
    }
}

impl Unify for GRHSs {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.ann.comments == other.ann.comments && self.grhss.unify(&other.grhss, nm, out) && self.binds.unify(&other.binds, nm, out)
    }
}

impl Unify for GRHS {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.guards.unify(&other.guards, nm, out) && self.body.unify(&other.body, nm, out)
    }
}

impl Unify for Stmt {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Stmt::Last(a), Stmt::Last(b)) | (Stmt::Body(a), Stmt::Body(b)) => a.unify(b, nm, out),
            (Stmt::Bind(p1, e1), Stmt::Bind(p2, e2)) => p1.unify(p2, nm, out) && e1.unify(e2, nm, out),
            (Stmt::Let(a), Stmt::Let(b)) => a.unify(b, nm, out),
            (Stmt::Par(a), Stmt::Par(b)) => a.unify(b, nm, out),
            (Stmt::Trans(t1), Stmt::Trans(t2)) => {
                t1.form == t2.form && t1.stmts.unify(&t2.stmts, nm, out) && t1.using.unify(&t2.using, nm, out) && t1.by.unify(&t2.by, nm, out)
            }
            (Stmt::Rec(a), Stmt::Rec(b)) => a.unify(b, nm, out),
            _ => false,
        }
    }
}

impl Unify for LocalBinds {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (LocalBinds::Empty, LocalBinds::Empty) => true,
            (LocalBinds::Val(_, b1, s1), LocalBinds::Val(_, b2, s2)) => b1.unify(b2, nm, out) && s1.unify(s2, nm, out),
            (LocalBinds::IP(_, b1), LocalBinds::IP(_, b2)) => b1.unify(b2, nm, out),
            _ => false,
        }
    }
}

impl Unify for IPBind {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.name.node == other.name.node && self.expr.unify(&other.expr, nm, out)
    }
}

impl Unify for Bind {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Bind::Fun { id: i1, matches: m1 }, Bind::Fun { id: i2, matches: m2 }) => {
                i1.unify(i2, nm, out) && m1.unify(m2, nm, out)
            }
            (Bind::Pat { lhs: l1, mult: m1, rhs: r1 }, Bind::Pat { lhs: l2, mult: m2, rhs: r2 }) => {
                if std::mem::discriminant(m1) != std::mem::discriminant(m2) {
                    return false;
                }
                if !l1.unify(l2, nm, out) {
                    return false;
                }
                if let (MultAnn::Ty(t1), MultAnn::Ty(t2)) = (m1, m2) {
                    if !t1.unify(t2, nm, out) {
                        return false;
                    }
                }
                r1.unify(r2, nm, out)
            }
            (Bind::PatSyn(p1), Bind::PatSyn(p2)) => p1.id.unify(&p2.id, nm, out) && p1.def.unify(&p2.def, nm, out),
            _ => false,
        }
    }
}

impl Unify for Sig {
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Sig::TypeSig(n1, t1), Sig::TypeSig(n2, t2)) | (Sig::PatSynSig(n1, t1), Sig::PatSynSig(n2, t2)) => {
                n1.unify(n2, nm, out) && t1.unify(t2, nm, out)
            }
            (Sig::ClassOpSig(b1, n1, t1), Sig::ClassOpSig(b2, n2, t2)) => {
                b1 == b2 && n1.unify(n2, nm, out) && t1.unify(t2, nm, out)
            }
            (Sig::FixSig(f1), Sig::FixSig(f2)) => {
                f1.prec == f2.prec && f1.dir == f2.dir && f1.names.unify(&f2.names, nm, out)
            }
            (Sig::InlineSig(n1, p1), Sig::InlineSig(n2, p2)) => n1.unify(n2, nm, out) && p1.unify(p2, nm, out),
            (Sig::SpecSig(n1, t1, p1), Sig::SpecSig(n2, t2, p2)) => {
                n1.unify(n2, nm, out) && t1.unify(t2, nm, out) && p1.unify(p2, nm, out)
            }
            (Sig::SpecSigE(x1), Sig::SpecSigE(x2)) => {
                x1.0.ty_bndrs.unify(&x2.0.ty_bndrs, nm, out)
                    && x1.0.tm_bndrs.unify(&x2.0.tm_bndrs, nm, out)
                    && x1.1.unify(&x2.1, nm, out)
                    && x1.2.unify(&x2.2, nm, out)
            }
            (Sig::SpecInstSig(s1, t1), Sig::SpecInstSig(s2, t2)) => s1 == s2 && t1.unify(t2, nm, out),
            (Sig::MinimalSig(s1, f1), Sig::MinimalSig(s2, f2)) => s1 == s2 && f1.unify(f2, nm, out),
            (Sig::SCCFunSig(s1, n1, l1), Sig::SCCFunSig(s2, n2, l2)) => {
                s1 == s2 && n1.unify(n2, nm, out) && l1.unify(l2, nm, out)
            }
            (Sig::CompleteMatchSig(s1, n1, t1), Sig::CompleteMatchSig(s2, n2, t2)) => {
                s1 == s2 && n1.unify(n2, nm, out) && t1.unify(t2, nm, out)
            }
            _ => false,
        }
    }
}

impl Unify for InlinePragma {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.src == other.src && self.kind == other.kind && self.conlike == other.conlike && self.activation.unify(&other.activation, nm, out)
    }
}

impl Unify for Activation {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Activation::Always, Activation::Always) | (Activation::Never, Activation::Never) => true,
            (Activation::Active(s1, n1), Activation::Active(s2, n2))
            | (Activation::ActiveBefore(s1, n1), Activation::ActiveBefore(s2, n2)) => s1 == s2 && n1 == n2,
            _ => false,
        }
    }
}

impl Unify for BooleanFormula {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (BooleanFormula::Var(a), BooleanFormula::Var(b)) => a.unify(b, nm, out),
            (BooleanFormula::And(a), BooleanFormula::And(b)) | (BooleanFormula::Or(a), BooleanFormula::Or(b)) => a.unify(b, nm, out),
            (BooleanFormula::Parens(a), BooleanFormula::Parens(b)) => a.unify(b, nm, out),
            _ => false,
        }
    }
}

impl Unify for SigType {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.bndrs.unify(&other.bndrs, nm, out) && self.body.unify(&other.body, nm, out)
    }
}

impl Unify for RuleBndr {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (RuleBndr::Plain(a), RuleBndr::Plain(b)) => a.unify(b, nm, out),
            (RuleBndr::Sig(n1, t1), RuleBndr::Sig(n2, t2)) => n1.unify(n2, nm, out) && t1.unify(t2, nm, out),
            _ => false,
        }
    }
}

impl Unify for TyVarBndr {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.flag == other.flag && self.name.unify(&other.name, nm, out) && self.kind.unify(&other.kind, nm, out)
    }
}

impl Unify for ForAllTelescope {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (ForAllTelescope::Vis(a), ForAllTelescope::Vis(b)) | (ForAllTelescope::Invis(a), ForAllTelescope::Invis(b)) => {
                a.unify(b, nm, out)
            }
            _ => false,
        }
    }
}

impl Unify for ConPatDetails {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (ConPatDetails::Prefix(t1, p1), ConPatDetails::Prefix(t2, p2)) => t1.unify(t2, nm, out) && p1.unify(p2, nm, out),
            (ConPatDetails::Infix(a1, b1), ConPatDetails::Infix(a2, b2)) => a1.unify(a2, nm, out) && b1.unify(b2, nm, out),
            (ConPatDetails::Rec(r1), ConPatDetails::Rec(r2)) => r1.unify(r2, nm, out),
            _ => false,
        }
    }
}

impl Unify for Pat {
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Pat::Wild, Pat::Wild) => true,
            (Pat::Var(a), Pat::Var(b)) => a.unify(b, nm, out),
            (Pat::Lazy(a), Pat::Lazy(b)) | (Pat::Par(a), Pat::Par(b)) | (Pat::Bang(a), Pat::Bang(b)) => a.unify(b, nm, out),
            (Pat::As(n1, p1), Pat::As(n2, p2)) => n1.unify(n2, nm, out) && p1.unify(p2, nm, out),
            (Pat::List(a), Pat::List(b)) | (Pat::Or(a), Pat::Or(b)) => a.unify(b, nm, out),
            (Pat::Tuple(p1, b1), Pat::Tuple(p2, b2)) => b1 == b2 && p1.unify(p2, nm, out),
            (Pat::Sum(p1, a1, b1), Pat::Sum(p2, a2, b2)) => a1 == a2 && b1 == b2 && p1.unify(p2, nm, out),
            (Pat::Con(n1, d1), Pat::Con(n2, d2)) => n1.unify(n2, nm, out) && d1.unify(d2, nm, out),
            (Pat::View(e1, p1), Pat::View(e2, p2)) => e1.unify(e2, nm, out) && p1.unify(p2, nm, out),
            (Pat::Splice(a), Pat::Splice(b)) => a.unify(b, nm, out),
            (Pat::Lit(a), Pat::Lit(b)) => a.unify(b, nm, out),
            (Pat::NPat(l1, n1), Pat::NPat(l2, n2)) => n1 == n2 && l1.unify(l2, nm, out),
            (Pat::NPlusK(n1, l1), Pat::NPlusK(n2, l2)) => n1.unify(n2, nm, out) && l1.unify(l2, nm, out),
            (Pat::Sig(p1, t1), Pat::Sig(p2, t2)) => p1.unify(p2, nm, out) && t1.unify(t2, nm, out),
            (Pat::EmbTy(a), Pat::EmbTy(b)) | (Pat::Invis(a), Pat::Invis(b)) => a.unify(b, nm, out),
            _ => false,
        }
    }
}

impl Unify for Arrow {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Arrow::Unrestricted, Arrow::Unrestricted) | (Arrow::Linear, Arrow::Linear) => true,
            (Arrow::Explicit(a), Arrow::Explicit(b)) => a.unify(b, nm, out),
            _ => false,
        }
    }
}

impl Unify for TyLit {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (TyLit::Num(s1, v1), TyLit::Num(s2, v2)) => s1 == s2 && v1 == v2,
            (TyLit::Str(s1, v1), TyLit::Str(s2, v2)) => s1 == s2 && v1 == v2,
            (TyLit::Char(s1, c1), TyLit::Char(s2, c2)) => s1 == s2 && c1 == c2,
            _ => false,
        }
    }
}

impl Unify for SrcBang {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, _: NameMatch, _: &mut ESubst<'a>) -> bool {
        self.unpack == other.unpack && self.strict == other.strict
    }
}

impl Unify for ConDeclField {
    #[inline]
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        self.names.unify(&other.names, nm, out) && self.mult.unify(&other.mult, nm, out) && self.ty.unify(&other.ty, nm, out)
    }
}

impl Unify for Type {
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Type::ForAll(t1, b1), Type::ForAll(t2, b2)) => t1.unify(t2, nm, out) && b1.unify(b2, nm, out),
            (Type::Qual(c1, b1), Type::Qual(c2, b2)) => c1.unify(c2, nm, out) && b1.unify(b2, nm, out),
            (Type::TyVar(p1, n1), Type::TyVar(p2, n2)) => p1 == p2 && n1.unify(n2, nm, out),
            (Type::App(a1, b1), Type::App(a2, b2))
            | (Type::AppKind(a1, b1), Type::AppKind(a2, b2))
            | (Type::KindSig(a1, b1), Type::KindSig(a2, b2)) => a1.unify(a2, nm, out) && b1.unify(b2, nm, out),
            (Type::Fun(ar1, a1, b1), Type::Fun(ar2, a2, b2)) => {
                ar1.unify(ar2, nm, out) && a1.unify(a2, nm, out) && b1.unify(b2, nm, out)
            }
            (Type::List(a), Type::List(b)) | (Type::Par(a), Type::Par(b)) => a.unify(b, nm, out),
            (Type::Tuple(s1, t1), Type::Tuple(s2, t2)) => s1 == s2 && t1.unify(t2, nm, out),
            (Type::Sum(a), Type::Sum(b)) => a.unify(b, nm, out),
            (Type::Op(p1, a1, n1, b1), Type::Op(p2, a2, n2, b2)) => {
                p1 == p2 && n1.unify(n2, nm, out) && a1.unify(a2, nm, out) && b1.unify(b2, nm, out)
            }
            (Type::IParam(n1, t1), Type::IParam(n2, t2)) => n1.node == n2.node && t1.unify(t2, nm, out),
            (Type::Star(a), Type::Star(b)) => a == b,
            (Type::Splice(a), Type::Splice(b)) => a.unify(b, nm, out),
            (Type::Bang(b1, t1), Type::Bang(b2, t2)) => b1.unify(b2, nm, out) && t1.unify(t2, nm, out),
            (Type::Record(a), Type::Record(b)) => a.unify(b, nm, out),
            (Type::ExplicitList(p1, t1), Type::ExplicitList(p2, t2))
            | (Type::ExplicitTuple(p1, t1), Type::ExplicitTuple(p2, t2)) => p1 == p2 && t1.unify(t2, nm, out),
            (Type::Lit(a), Type::Lit(b)) => a.unify(b, nm, out),
            (Type::Wildcard, Type::Wildcard) => true,
            _ => false,
        }
    }
}

impl Unify for Expr {
    fn unify<'a>(&self, other: &'a Self, nm: NameMatch, out: &mut ESubst<'a>) -> bool {
        match (self, other) {
            (Expr::Var(a), Expr::Var(b)) => a.unify(b, nm, out),
            (Expr::UnboundVar(a), Expr::UnboundVar(b)) => a.unify(b, nm, out),
            (Expr::OverLabel(a1, b1), Expr::OverLabel(a2, b2)) => a1 == a2 && b1 == b2,
            (Expr::IPVar(a), Expr::IPVar(b)) => a == b,
            (Expr::OverLit(a), Expr::OverLit(b)) => a.unify(b, nm, out),
            (Expr::Lit(a), Expr::Lit(b)) => a.unify(b, nm, out),
            (Expr::Lam(v1, m1), Expr::Lam(v2, m2)) => v1 == v2 && m1.unify(m2, nm, out),
            (Expr::App(a1, b1), Expr::App(a2, b2)) => a1.unify(a2, nm, out) && b1.unify(b2, nm, out),
            (Expr::AppType(a1, t1), Expr::AppType(a2, t2)) => a1.unify(a2, nm, out) && t1.unify(t2, nm, out),
            (Expr::OpApp(a1, b1, c1), Expr::OpApp(a2, b2, c2)) => {
                a1.unify(a2, nm, out) && b1.unify(b2, nm, out) && c1.unify(c2, nm, out)
            }
            (Expr::NegApp(a), Expr::NegApp(b))
            | (Expr::Par(a), Expr::Par(b))
            | (Expr::TypedBracket(a), Expr::TypedBracket(b))
            | (Expr::TypedSplice(a), Expr::TypedSplice(b))
            | (Expr::Static(a), Expr::Static(b))
            | (Expr::PLazy(a), Expr::PLazy(b))
            | (Expr::PBang(a), Expr::PBang(b)) => a.unify(b, nm, out),
            (Expr::FunArr(m1, a1, b1), Expr::FunArr(m2, a2, b2)) => {
                m1.unify(m2, nm, out) && a1.unify(a2, nm, out) && b1.unify(b2, nm, out)
            }
            (Expr::SectionL(a1, b1), Expr::SectionL(a2, b2))
            | (Expr::SectionR(a1, b1), Expr::SectionR(a2, b2))
            | (Expr::PView(a1, b1), Expr::PView(a2, b2)) => a1.unify(a2, nm, out) && b1.unify(b2, nm, out),
            (Expr::ExplicitTuple(x1, b1), Expr::ExplicitTuple(x2, b2)) => b1 == b2 && x1.unify(x2, nm, out),
            (Expr::ExplicitSum(a1, b1, e1), Expr::ExplicitSum(a2, b2, e2)) => a1 == a2 && b1 == b2 && e1.unify(e2, nm, out),
            (Expr::Case(e1, m1), Expr::Case(e2, m2)) => e1.unify(e2, nm, out) && m1.unify(m2, nm, out),
            (Expr::If(a1, b1, c1), Expr::If(a2, b2, c2)) => {
                a1.unify(a2, nm, out) && b1.unify(b2, nm, out) && c1.unify(c2, nm, out)
            }
            (Expr::MultiIf(a), Expr::MultiIf(b)) => a.unify(b, nm, out),
            (Expr::Let(b1, e1), Expr::Let(b2, e2)) => b1.unify(b2, nm, out) && e1.unify(e2, nm, out),
            (Expr::Do(f1, s1, a1), Expr::Do(f2, s2, a2)) => {
                f1.unify(f2, nm, out) && a1.unify(a2, nm, out) && s1.unify(s2, nm, out)
            }
            (Expr::ExplicitList(a), Expr::ExplicitList(b)) => a.unify(b, nm, out),
            (Expr::RecordCon(n1, f1), Expr::RecordCon(n2, f2)) => n1.unify(n2, nm, out) && f1.unify(f2, nm, out),
            (Expr::RecordUpd(e1, f1), Expr::RecordUpd(e2, f2)) => e1.unify(e2, nm, out) && f1.unify(f2, nm, out),
            (Expr::GetField(e1, f1), Expr::GetField(e2, f2)) => f1.node == f2.node && e1.unify(e2, nm, out),
            (Expr::Projection(a), Expr::Projection(b)) => a.unify(b, nm, out),
            (Expr::ExprWithTySig(e1, t1), Expr::ExprWithTySig(e2, t2)) => e1.unify(e2, nm, out) && t1.unify(t2, nm, out),
            (Expr::ArithSeq(a), Expr::ArithSeq(b)) => a.unify(b, nm, out),
            (Expr::UntypedBracket(a), Expr::UntypedBracket(b)) => a.unify(b, nm, out),
            (Expr::UntypedSplice(a), Expr::UntypedSplice(b)) => a.unify(b, nm, out),
            (Expr::Proc(p1, c1), Expr::Proc(p2, c2)) => c1 == c2 && p1.unify(p2, nm, out),
            (Expr::PragE(PragE::Scc(a1, b1), e1), Expr::PragE(PragE::Scc(a2, b2), e2)) => {
                a1 == a2 && b1 == b2 && e1.unify(e2, nm, out)
            }
            (Expr::EmbTy(a), Expr::EmbTy(b)) | (Expr::PTypeAbs(a), Expr::PTypeAbs(b)) => a.unify(b, nm, out),
            (Expr::ForAll(t1, e1), Expr::ForAll(t2, e2)) => t1.unify(t2, nm, out) && e1.unify(e2, nm, out),
            (Expr::Qual(c1, e1), Expr::Qual(c2, e2)) => c1.unify(c2, nm, out) && e1.unify(e2, nm, out),
            (Expr::PAs(n1, e1), Expr::PAs(n2, e2)) => n1.unify(n2, nm, out) && e1.unify(e2, nm, out),
            (Expr::POr(a), Expr::POr(b)) => a.unify(b, nm, out),
            (Expr::PArrApp(a1, b1, h1, l1), Expr::PArrApp(a2, b2, h2, l2)) => {
                h1 == h2 && l1 == l2 && a1.unify(a2, nm, out) && b1.unify(b2, nm, out)
            }
            (Expr::PArrForm(a1, x1), Expr::PArrForm(a2, x2)) => a1.unify(a2, nm, out) && x1.unify(x2, nm, out),
            (Expr::PBoxedSum(a1, b1, x1), Expr::PBoxedSum(a2, b2, x2)) => a1 == a2 && b1 == b2 && x1.unify(x2, nm, out),
            _ => false,
        }
    }
}

#[inline]
fn unify_def<'a, T: Unify>(nm: NameMatch, x: &T, y: &'a T, out: &mut ESubst<'a>) -> bool {
    x.unify(y, nm, out)
}

#[inline]
fn op_var(e: &LExpr) -> Option<&RdrName> {
    match &e.node {
        Expr::Var(n) => Some(&n.node),
        _ => None,
    }
}

#[inline]
fn add_par<'a>(x: E<'a>) -> E<'a> {
    if x.is_atom() { x } else { E::Par(Rc::new(x)) }
}

/// `unifyComposed'`
fn unify_composed<'a>(nm: NameMatch, x1: &LExpr, y11: E<'a>, dot: E<'a>, y12: E<'a>, out: &mut ESubst<'a>) -> Option<Option<E<'a>>> {
    let mark = out.len();
    if unify_exp_(nm, false, x1, &y12, out) {
        return Some(Some(y11));
    }
    out.truncate(mark);
    if let Some((y121, dot2, y122)) = y12.opapp() {
        if dot2.is_tag(".") {
            let new11 = eop(y11, dot, y121);
            return unify_composed(nm, x1, new11, dot2, y122, out);
        }
    }
    None
}

/// `unifyExp`: on success the bindings are appended to `out`, and the
/// unmatched head of a composition is returned.
pub fn unify_exp<'a>(nm: NameMatch, root: bool, x: &LExpr, y: &E<'a>, out: &mut ESubst<'a>) -> Option<Option<E<'a>>> {
    // Fast path when `y` is an OpApp (check operator by reference before unpacking `E`).
    if let Some(op2n) = y.op_var_ref() {
        if let Expr::OpApp(lhs1, op1, rhs1) = &x.node {
            if let Some(op1n) = op_var(op1) {
                if is_unify_var(&op1n.occ) {
                    let (lhs2, _, rhs2) = y.opapp().unwrap();
                    out.push((op1n.occ.clone(), evar(&op2n.occ)));
                    if unify_exp_(nm, false, lhs1, &lhs2, out) && unify_exp_(nm, false, rhs1, &rhs2, out) {
                        return Some(None);
                    }
                    return None;
                }
                if !nm(op1n, op2n) {
                    return None;
                }
                let (lhs2, _, rhs2) = y.opapp().unwrap();
                if unify_exp_(nm, false, lhs1, &lhs2, out) && unify_exp_(nm, false, rhs1, &rhs2, out) {
                    return Some(None);
                }
                return None;
            }
        }
        if op2n.occ == "$" {
            let (lhs2, _, rhs2) = y.opapp().unwrap();
            return unify_exp(nm, root, x, &eapp(lhs2, rhs2), out);
        }
        if op2n.occ == "&" {
            let (lhs2, _, rhs2) = y.opapp().unwrap();
            return unify_exp(nm, root, x, &eapp(rhs2, lhs2), out);
        }
        // Fast rejection before allocating `eapp(eapp(op2, add_par(lhs2)), add_par(rhs2))`:
        // `desugared` is an `App(App(op2, _), _)`, so only `App` or a unify-var can match it.
        match &x.node {
            Expr::Var(v) if is_unify_var(&v.node.occ) => {}
            Expr::App(x1, _) => {
                let x1u = rem_paren(x1).unwrap_or(x1);
                match &x1u.node {
                    Expr::Var(v) if !is_unify_var(&v.node.occ) => return None,
                    Expr::App(x11, _) => {
                        let x11u = rem_paren(x11).unwrap_or(x11);
                        if let Expr::Var(v) = &x11u.node {
                            if !is_unify_var(&v.node.occ) && !nm(&v.node, op2n) {
                                return None;
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => return None,
        }
        let (lhs2, op2, rhs2) = y.opapp().unwrap();
        let desugared = eapp(eapp(op2, add_par(lhs2)), add_par(rhs2));
        return unify_exp(nm, root, x, &desugared, out);
    }
    // Options: match directly, and expand through '.'
    if let Expr::App(x1, x2) = &x.node {
        if let Some((y1, y2)) = y.app() {
            let mark = out.len();
            if unify_exp_(nm, false, x1, &y1, out) && unify_exp_(nm, false, x2, &y2, out) {
                return Some(None);
            }
            out.truncate(mark);
            let y1p = y1.from_paren();
            if y1p.op_var_ref().is_some_and(|n| n.occ == ".") {
                let (y11, dot, y12) = y1p.opapp().unwrap();
                if !root {
                    let synth = eapp(y11, eapp(y12, y2));
                    return if unify_exp_(nm, root, x, &synth, out) { Some(None) } else { None };
                } else {
                    let mut rhs = Vec::new();
                    if !unify_exp_(nm, false, x2, &y2, &mut rhs) {
                        return None;
                    }
                    let extra = unify_composed(nm, x1, y11, dot, y12, out)?;
                    out.extend(rhs);
                    return Some(extra);
                }
            }
            return None;
        }
    }
    if unify_exp_(nm, root, x, y, out) { Some(None) } else { None }
}

#[inline]
fn no_extra<'a>(r: Option<Option<E<'a>>>) -> bool {
    matches!(r, Some(None))
}

/// `unifyExp'`
pub fn unify_exp_<'a>(nm: NameMatch, root: bool, x: &LExpr, y: &E<'a>, out: &mut ESubst<'a>) -> bool {
    if let Expr::Var(v) = &x.node {
        if is_unify_var(&v.node.occ) && !y.is_type_app() {
            out.push((v.node.occ.clone(), y.clone()));
            return true;
        }
        if let Some(w) = y.var() {
            if nm(&v.node, w) {
                return true;
            }
        }
    }
    if !root {
        let x2 = rem_paren(x);
        let y2 = y.rem_paren();
        if x2.is_some() || y2.is_some() {
            let y3 = y2.unwrap_or_else(|| y.clone());
            return unify_exp_(nm, root, x2.unwrap_or(x), &y3, out);
        }
    }
    let y_has_op_var = y.op_var_ref().is_some();
    if let Expr::OpApp(_, op1, _) = &x.node {
        if y_has_op_var && op_var(op1).is_some() {
            let mark = out.len();
            let ok = no_extra(unify_exp(nm, root, x, y, out));
            if !ok {
                out.truncate(mark);
            }
            return ok;
        }
    }
    if let E::R(ye) = y {
        if let (Expr::SectionL(e1, op1), Expr::SectionL(e2, op2)) = (&x.node, &ye.node) {
            if let (Some(v), Some(o2)) = (op_var(op1), op_var(op2)) {
                if is_unify_var(&v.occ) {
                    out.push((v.occ.clone(), evar(&o2.occ)));
                    return unify_exp_(nm, false, e1, &E::R(e2), out);
                }
            }
        }
        if let (Expr::SectionR(op1, e1), Expr::SectionR(op2, e2)) = (&x.node, &ye.node) {
            if let (Some(v), Some(o2)) = (op_var(op1), op_var(op2)) {
                if is_unify_var(&v.occ) {
                    out.push((v.occ.clone(), evar(&o2.occ)));
                    return unify_exp_(nm, false, e1, &E::R(e2), out);
                }
            }
        }
    }
    if matches!(x.node, Expr::App(..)) && y.is_app() {
        let mark = out.len();
        let ok = no_extra(unify_exp(nm, root, x, y, out));
        if !ok {
            out.truncate(mark);
        }
        return ok;
    }
    if y_has_op_var {
        let mark = out.len();
        let ok = no_extra(unify_exp(nm, root, x, y, out));
        if !ok {
            out.truncate(mark);
        }
        return ok;
    }
    if let E::R(ye) = y {
        if let (Expr::UntypedBracket(q1), Expr::UntypedBracket(q2)) = (&x.node, &ye.node) {
            if let (Quote::VarBr(b0, v1), Quote::VarBr(b1, v2)) = (&**q1, &**q2) {
                if b0 == b1 && is_unify_var(&v1.node.occ) {
                    out.push((v1.node.occ.clone(), evar(&v2.node.occ)));
                    return true;
                }
            }
        }
    }
    let x_other = !matches!(x.node, Expr::Var(_) | Expr::App(..) | Expr::OpApp(..));
    match y {
        E::R(ye) => {
            let y_other = !matches!(ye.node, Expr::Var(_) | Expr::App(..) | Expr::OpApp(..));
            if x_other && y_other {
                let mark = out.len();
                let ok = unify_def(nm, &x.node, &ye.node, out);
                if !ok {
                    out.truncate(mark);
                }
                return ok;
            }
            false
        }
        E::Par(inner) => {
            // A bracket added while desugaring: the same as a real one.
            if let Expr::Par(xi) = &x.node {
                return unify_exp_(nm, false, xi, inner, out);
            }
            false
        }
        _ => false,
    }
}

/// `unifyPat'`
pub fn unify_pat<'a>(nm: NameMatch, x: &LPat, y: &'a LPat, out: &mut ESubst<'a>) -> bool {
    match (&x.node, &y.node) {
        (Pat::Var(a), Pat::Var(b)) => {
            out.push((a.node.occ.clone(), evar(&b.node.occ)));
            true
        }
        (Pat::Var(a), Pat::Wild) => {
            out.push((a.node.occ.clone(), evar(&format!("_{}", a.node.occ))));
            true
        }
        (Pat::Con(a, _), Pat::Con(b, _)) if a.node.occ != b.node.occ => false,
        _ => unify_def(nm, &x.node, &y.node, out),
    }
}

/// `unifyType'`
pub fn unify_type<'a>(nm: NameMatch, x: &LType, y: &'a LType, out: &mut ESubst<'a>) -> bool {
    match &x.node {
        Type::TyVar(_, n) => {
            out.push((n.node.occ.clone(), E::TyApp(Box::new((x.span, y)))));
            true
        }
        _ => unify_def(nm, &x.node, &y.node, out),
    }
}

/// Equality of bound code, as `astEq`.
fn e_eq(a: &E, b: &E) -> bool {
    match (a, b) {
        (E::R(x), E::R(y)) => x == y,
        _ => a.build() == b.build(),
    }
}

/// `validSubst`: group by name; every binding of a name must be equal.
/// Returns the bindings as syntax.
pub fn valid_subst(s: &ESubst) -> Option<Subst> {
    let n = s.len();
    if n == 0 {
        return Some(Vec::new());
    }
    if n == 1 {
        return Some(vec![(s[0].0.clone(), s[0].1.build())]);
    }
    if n == 2 {
        return match s[0].0.cmp(&s[1].0) {
            std::cmp::Ordering::Equal => {
                if e_eq(&s[0].1, &s[1].1) {
                    Some(vec![(s[0].0.clone(), s[0].1.build())])
                } else {
                    None
                }
            }
            std::cmp::Ordering::Less => Some(vec![(s[0].0.clone(), s[0].1.build()), (s[1].0.clone(), s[1].1.build())]),
            std::cmp::Ordering::Greater => Some(vec![(s[1].0.clone(), s[1].1.build()), (s[0].0.clone(), s[0].1.build())]),
        };
    }
    let mut stack_idx = [0usize; 16];
    let mut heap_idx: Vec<usize>;
    let idx: &mut [usize] = if n <= 16 {
        for (k, slot) in stack_idx[..n].iter_mut().enumerate() {
            *slot = k;
        }
        &mut stack_idx[..n]
    } else {
        heap_idx = (0..n).collect();
        &mut heap_idx
    };
    idx.sort_by(|&a, &b| s[a].0.cmp(&s[b].0));
    let mut out: Subst = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        let key = &s[idx[i]].0;
        let first = &s[idx[i]].1;
        let mut j = i + 1;
        while j < n && s[idx[j]].0 == *key {
            if !e_eq(first, &s[idx[j]].1) {
                return None;
            }
            j += 1;
        }
        out.push((key.clone(), first.build()));
        i = j;
    }
    Some(out)
}

/// The span of a binding, without building it.
pub fn e_span(e: &E) -> crate::span::Span {
    e.span()
}

pub fn lookup<'s>(s: &'s Subst, k: &str) -> Option<&'s LExpr> {
    s.iter().find(|(a, _)| a == k).map(|(_, b)| b)
}

// ---------------------------------------------------------------------
// Substitution

/// `substitute`: (suggested replacement, (refactoring template, no-bracket
/// variables)).
pub fn substitute(bind: &Subst, rhs: &LExpr) -> (LExpr, (LExpr, Vec<String>)) {
    use crate::visit::MutVisitor;
    let mut x = rhs.clone();
    // transformBi typ, then transformBi pat (both bottom-up)
    struct Typ<'s>(&'s Subst);
    impl<'s> MutVisitor for Typ<'s> {
        fn visit_type(&mut self, t: &mut LType) {
            crate::visit::walk_type_mut(self, t);
            if let Type::TyVar(_, n) = &t.node {
                if let Some(Located { node: Expr::AppType(_, y), .. }) = lookup(self.0, &n.node.occ) {
                    *t = (**y).clone();
                }
            }
        }
    }
    struct PatS<'s>(&'s Subst);
    impl<'s> MutVisitor for PatS<'s> {
        fn visit_pat(&mut self, p: &mut LPat) {
            crate::visit::walk_pat_mut(self, p);
            if let Pat::Var(n) = &p.node {
                if let Some(y @ Located { node: Expr::Var(_), .. }) = lookup(self.0, &n.node.occ) {
                    *p = str_to_pat(var_to_str(y));
                }
            }
        }
    }
    Typ(bind).visit_expr(&mut x);
    PatS(bind).visit_expr(&mut x);
    let op = |e: &LExpr| -> Option<LExpr> {
        match &e.node {
            Expr::Var(n) => lookup(bind, &n.node.occ).cloned(),
            Expr::OpApp(l, o, r) => match &o.node {
                Expr::Var(n) => lookup(bind, &n.node.occ).map(|y| Located::new(e.span, Expr::OpApp(l.clone(), bx(y.clone()), r.clone()))),
                _ => None,
            },
            Expr::SectionL(a, o) => match &o.node {
                Expr::Var(n) => lookup(bind, &n.node.occ).map(|y| Located::new(e.span, Expr::SectionL(a.clone(), bx(y.clone())))),
                _ => None,
            },
            Expr::SectionR(o, a) => match &o.node {
                Expr::Var(n) => lookup(bind, &n.node.occ).map(|y| Located::new(e.span, Expr::SectionR(bx(y.clone()), a.clone()))),
                _ => None,
            },
            _ => None,
        }
    };
    let ((_, b), (z, w)) = transform_bracket_old_g(&op, &x);
    (b, (z, w))
}

fn is_op_var(e: &LExpr) -> bool {
    matches!(&e.node, Expr::Var(n) if n.node.is_sym())
}

/// `g` from `transformBracketOld`: returns ((changed, replacement),
/// (template, no-bracket vars)).
fn transform_bracket_old_g(op: &dyn Fn(&LExpr) -> Option<LExpr>, x: &LExpr) -> ((bool, LExpr), (LExpr, Vec<String>)) {
    let (desc, (tpl, w)) = descend_bracket_old(op, x);
    let f = match op(&desc) {
        Some(y) => (true, y),
        None => (false, desc),
    };
    (f, (tpl, w))
}

fn descend_bracket_old(op: &dyn Fn(&LExpr) -> Option<LExpr>, x: &LExpr) -> (LExpr, (LExpr, Vec<String>)) {
    let mut sugg = x.clone();
    let mut tpl = x.clone();
    let mut results: Vec<(LExpr, (LExpr, Vec<String>))> = Vec::new();
    {
        let children = expr_children(x);
        for (i, y) in children.into_iter().enumerate() {
            let ((a, b), (z, w)) = transform_bracket_old_g(op, y);
            if a {
                results.push(fix_brackets(i, x, b, z, w));
            } else {
                results.push((b, (z, w)));
            }
        }
    }
    let mut all_w = Vec::new();
    let mut it = results.into_iter();
    let mut tpls = Vec::new();
    descend_index(&mut sugg, &mut |_, c| {
        if let Some((b, (z, w))) = it.next() {
            *c = b;
            tpls.push(z);
            all_w.extend(w);
        }
    });
    let mut it2 = tpls.into_iter();
    descend_index(&mut tpl, &mut |_, c| {
        if let Some(z) = it2.next() {
            *c = z;
        }
    });
    (sugg, (tpl, all_w))
}

fn fix_brackets(i: usize, x: &LExpr, b: LExpr, z: LExpr, mut w: Vec<String>) -> (LExpr, (LExpr, Vec<String>)) {
    if let Expr::Par(y) = &b.node {
        if !need_bracket_old(i, x, y) {
            let y = (**y).clone();
            return match &z.node {
                Expr::Var(_) => {
                    w.insert(0, var_to_str(&z).to_string());
                    (y, (z, w))
                }
                _ => (y, (from_paren(&z).clone(), w)),
            };
        }
    }
    if need_bracket_old(i, x, &b) {
        return (add_paren(b), (add_paren(z), w));
    }
    if is_op_var(&b) {
        return (b, (add_paren(z), w));
    }
    (b, (z, w))
}
