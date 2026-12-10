//! Unification of rule left-hand sides with code, a port of HLint's
//! `GHC.Util.Unify`.
//!
//! HLint unifies generically over GHC's `Data` instances. Here every node
//! is flattened to a sequence of tokens (constructor tags and leaf values),
//! with holes for sub-expressions, patterns and types. Two nodes unify by
//! default when their tokens are equal and their holes unify.

use crate::ast::*;
use crate::hs::*;
use crate::span::Str;
use std::hash::{Hash, Hasher};

pub type Subst = Vec<(Str, LExpr)>;

pub enum Tok<'a> {
    Int(i128),
    Str(&'a str),
    /// A name: only its constructor (unqualified, qualified or exact) is
    /// compared, since GHC's `OccName` has an abstract `Data` instance.
    Name(&'a RdrName),
    Expr(&'a LExpr),
    Pat(&'a LPat),
    Type(&'a LType),
    Decls(&'a Vec<LDecl>),
    Cmd(&'a LCmdTop),
}

pub struct Out<'a> {
    pub toks: Vec<Tok<'a>>,
}

impl<'a> Out<'a> {
    fn tag<T>(&mut self, x: &T) {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        std::mem::discriminant(x).hash(&mut h);
        self.toks.push(Tok::Int(h.finish() as i128));
    }
    fn int(&mut self, i: i128) {
        self.toks.push(Tok::Int(i));
    }
}

pub trait Flat {
    fn flat<'a>(&'a self, o: &mut Out<'a>);
}

impl<T: Flat> Flat for Box<T> {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        (**self).flat(o)
    }
}

impl<T: Flat> Flat for Vec<T> {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.int(self.len() as i128);
        for x in self {
            x.flat(o);
        }
    }
}

impl<T: Flat> Flat for Option<T> {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        match self {
            None => o.int(0),
            Some(x) => {
                o.int(1);
                x.flat(o)
            }
        }
    }
}

impl<A: Flat, B: Flat> Flat for (A, B) {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.0.flat(o);
        self.1.flat(o);
    }
}

impl<A: Flat, B: Flat, C: Flat> Flat for (A, B, C) {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.0.flat(o);
        self.1.flat(o);
        self.2.flat(o);
    }
}

impl Flat for Str {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.toks.push(Tok::Str(self.as_str()));
    }
}

impl Flat for String {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.toks.push(Tok::Str(self.as_str()));
    }
}

macro_rules! flat_int {
    ($($t:ty),*) => {
        $(impl Flat for $t {
            fn flat<'a>(&'a self, o: &mut Out<'a>) {
                o.int(*self as i128);
            }
        })*
    };
}
flat_int!(bool, u32, i64, i128, usize, char);

macro_rules! flat_tag {
    ($($t:ty),*) => {
        $(impl Flat for $t {
            fn flat<'a>(&'a self, o: &mut Out<'a>) {
                o.tag(self);
            }
        })*
    };
}
flat_tag!(LamVariant, Boxity, Origin, TransForm, Promoted, TupleSort, BndrFlag, InlineSpec, FixityDir);

impl Flat for () {
    fn flat<'a>(&'a self, _: &mut Out<'a>) {}
}

impl Flat for Anno {
    fn flat<'a>(&'a self, _: &mut Out<'a>) {}
}

impl Flat for RdrName {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.toks.push(Tok::Name(self));
    }
}

impl Flat for LExpr {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.toks.push(Tok::Expr(self));
    }
}

impl Flat for LPat {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.toks.push(Tok::Pat(self));
    }
}

impl Flat for LType {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.toks.push(Tok::Type(self));
    }
}

macro_rules! flat_located {
    ($($t:ty),*) => {
        $(impl Flat for Located<$t> {
            fn flat<'a>(&'a self, o: &mut Out<'a>) {
                self.node.flat(o)
            }
        })*
    };
}
flat_located!(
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
    Option<Str>
);

impl Flat for Lit {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            Lit::Char(s, c) | Lit::CharPrim(s, c) => {
                s.flat(o);
                c.flat(o)
            }
            Lit::String(s, v) | Lit::StringPrim(s, v) => {
                s.flat(o);
                v.flat(o)
            }
            Lit::Int(s, v)
            | Lit::IntPrim(s, v)
            | Lit::WordPrim(s, v)
            | Lit::Int8Prim(s, v)
            | Lit::Int16Prim(s, v)
            | Lit::Int32Prim(s, v)
            | Lit::Int64Prim(s, v)
            | Lit::Word8Prim(s, v)
            | Lit::Word16Prim(s, v)
            | Lit::Word32Prim(s, v)
            | Lit::Word64Prim(s, v)
            | Lit::Integer(s, v) => {
                s.flat(o);
                v.flat(o)
            }
            Lit::Rat(f) | Lit::FloatPrim(f) | Lit::DoublePrim(f) => f.flat(o),
        }
    }
}

impl Flat for FracLit {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.src.flat(o);
        self.neg.flat(o);
    }
}

impl Flat for OverLit {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(&self.val);
        match &self.val {
            OverLitVal::Integral(i) => {
                i.src.flat(o);
                i.neg.flat(o);
                i.val.flat(o)
            }
            OverLitVal::Fractional(f) => f.flat(o),
            OverLitVal::IsString(s, v) => {
                s.flat(o);
                v.flat(o)
            }
        }
    }
}

impl Flat for Expr {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            Expr::Var(n) => n.flat(o),
            Expr::UnboundVar(n) => n.flat(o),
            Expr::OverLabel(a, b) => {
                a.flat(o);
                b.flat(o)
            }
            Expr::IPVar(a) => a.flat(o),
            Expr::OverLit(l) => l.flat(o),
            Expr::Lit(l) => l.flat(o),
            Expr::Lam(v, mg) => {
                v.flat(o);
                mg.flat(o)
            }
            Expr::App(a, b) => {
                a.flat(o);
                b.flat(o)
            }
            Expr::AppType(a, t) => {
                a.flat(o);
                t.flat(o)
            }
            Expr::OpApp(a, b, c) => {
                a.flat(o);
                b.flat(o);
                c.flat(o)
            }
            Expr::NegApp(a) | Expr::Par(a) | Expr::TypedBracket(a) | Expr::TypedSplice(a) | Expr::Static(a) => a.flat(o),
            Expr::FunArr(m, a, b) => {
                if let Some(m) = m {
                    m.flat(o);
                }
                a.flat(o);
                b.flat(o)
            }
            Expr::SectionL(a, b) | Expr::SectionR(a, b) => {
                a.flat(o);
                b.flat(o)
            }
            Expr::ExplicitTuple(xs, b) => {
                xs.flat(o);
                b.flat(o)
            }
            Expr::ExplicitSum(a, b, e) => {
                a.flat(o);
                b.flat(o);
                e.flat(o)
            }
            Expr::Case(e, mg) => {
                e.flat(o);
                mg.flat(o)
            }
            Expr::If(a, b, c) => {
                a.flat(o);
                b.flat(o);
                c.flat(o)
            }
            Expr::MultiIf(gs) => gs.flat(o),
            Expr::Let(b, e) => {
                b.flat(o);
                e.flat(o)
            }
            Expr::Do(f, ss, ann) => {
                f.flat(o);
                ann.flat(o);
                ss.flat(o)
            }
            Expr::ExplicitList(xs) => xs.flat(o),
            Expr::RecordCon(n, f) => {
                n.flat(o);
                f.flat(o)
            }
            Expr::RecordUpd(e, f) => {
                e.flat(o);
                f.flat(o)
            }
            Expr::GetField(e, f) => {
                e.flat(o);
                f.flat(o)
            }
            Expr::Projection(fs) => fs.flat(o),
            Expr::ExprWithTySig(e, t) => {
                e.flat(o);
                t.flat(o)
            }
            Expr::ArithSeq(a) => a.flat(o),
            Expr::UntypedBracket(q) => q.flat(o),
            Expr::UntypedSplice(s) => s.flat(o),
            Expr::Proc(p, c) => {
                p.flat(o);
                o.toks.push(Tok::Cmd(c))
            }
            Expr::PragE(p, e) => {
                match p {
                    PragE::Scc(a, b) => {
                        a.flat(o);
                        b.flat(o)
                    }
                }
                e.flat(o)
            }
            Expr::EmbTy(t) | Expr::PTypeAbs(t) => t.flat(o),
            Expr::ForAll(t, e) => {
                t.flat(o);
                e.flat(o)
            }
            Expr::Qual(c, e) => {
                c.flat(o);
                e.flat(o)
            }
            Expr::PAs(n, e) => {
                n.flat(o);
                e.flat(o)
            }
            Expr::PLazy(e) | Expr::PBang(e) => e.flat(o),
            Expr::PView(a, b) => {
                a.flat(o);
                b.flat(o)
            }
            Expr::POr(xs) => xs.flat(o),
            Expr::PArrApp(a, b, h, l) => {
                a.flat(o);
                b.flat(o);
                h.flat(o);
                l.flat(o)
            }
            Expr::PArrForm(a, xs) => {
                a.flat(o);
                xs.flat(o)
            }
            Expr::PBoxedSum(a, b, x) => {
                o.int(*a as i128);
                o.int(*b as i128);
                x.flat(o)
            }
        }
    }
}

impl Flat for DoFlavour {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            // Module names have an abstract Data instance.
            DoFlavour::DoExpr(m) | DoFlavour::MDoExpr(m) => o.int(m.is_some() as i128),
            _ => {}
        }
    }
}

impl Flat for TupArg {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        if let TupArg::Present(e) = self {
            e.flat(o)
        }
    }
}

impl Flat for ArithSeqInfo {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            ArithSeqInfo::From(a) => a.flat(o),
            ArithSeqInfo::FromThen(a, b) | ArithSeqInfo::FromTo(a, b) => {
                a.flat(o);
                b.flat(o)
            }
            ArithSeqInfo::FromThenTo(a, b, c) => {
                a.flat(o);
                b.flat(o);
                c.flat(o)
            }
        }
    }
}

impl Flat for Quote {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            Quote::ExpBr(e, has_e) => {
                has_e.flat(o);
                e.flat(o)
            }
            Quote::PatBr(p) => p.flat(o),
            Quote::DecBrL(ds) => o.toks.push(Tok::Decls(ds)),
            Quote::TypBr(t) => t.flat(o),
            Quote::VarBr(b, n) => {
                b.flat(o);
                n.flat(o)
            }
        }
    }
}

impl Flat for Splice {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            Splice::Expr(e) => e.flat(o),
            Splice::QuasiQuote(n, s) => {
                n.flat(o);
                s.flat(o)
            }
        }
    }
}

impl<A: Flat> Flat for RecFields<A>
where
    Located<RecField<A>>: Flat,
{
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.fields.flat(o);
        self.dotdot.flat(o);
    }
}

impl<A: Flat> Flat for RecField<A> {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.lhs.flat(o);
        self.rhs.flat(o);
        self.pun.flat(o);
    }
}

impl Flat for RecUpdFields {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            RecUpdFields::Regular(fs) => fs.flat(o),
            RecUpdFields::Overloaded(fs) => fs.flat(o),
        }
    }
}

impl Flat for RecProjField {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.lhs.flat(o);
        self.rhs.flat(o);
        self.pun.flat(o);
    }
}

impl Flat for MatchGroup {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.origin.flat(o);
        self.ann.flat(o);
        self.alts.flat(o);
    }
}

/// The annotation of alternatives and statements (GHC's `SrcSpanAnnLW`).
/// HLint's port to GHC 9.14 ignores it, so explicit braces and comments no
/// longer stop a rule from matching.
impl Flat for ListAnn {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        if crate::ghc::is_914() {
            return;
        }
        o.int(self.braces as i128);
        o.int(self.comments as i128);
    }
}

impl Flat for MatchContext {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            MatchContext::FunRhs { fun, infix, strict } => {
                fun.flat(o);
                infix.flat(o);
                strict.flat(o)
            }
            MatchContext::LamAlt(v) => v.flat(o),
            _ => {}
        }
    }
}

impl Flat for Match {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.ctxt.flat(o);
        self.pats.flat(o);
        self.grhss.flat(o);
    }
}

impl Flat for GRHSs {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.int(self.ann.comments as i128);
        self.grhss.flat(o);
        self.binds.flat(o);
    }
}

impl Flat for GRHS {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.guards.flat(o);
        self.body.flat(o);
    }
}

impl Flat for Stmt {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            Stmt::Last(e) | Stmt::Body(e) => e.flat(o),
            Stmt::Bind(p, e) => {
                p.flat(o);
                e.flat(o)
            }
            Stmt::Let(b) => b.flat(o),
            Stmt::Par(xs) => xs.flat(o),
            Stmt::Trans { form, stmts, using, by } => {
                form.flat(o);
                stmts.flat(o);
                using.flat(o);
                by.flat(o)
            }
            Stmt::Rec(ss) => ss.flat(o),
        }
    }
}

impl Flat for LocalBinds {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            LocalBinds::Empty => {}
            LocalBinds::Val(_, bs, ss) => {
                bs.flat(o);
                ss.flat(o)
            }
            LocalBinds::IP(_, bs) => bs.flat(o),
        }
    }
}

impl Flat for IPBind {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.name.flat(o);
        self.expr.flat(o);
    }
}

impl Flat for Bind {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            Bind::Fun { id, matches } => {
                id.flat(o);
                matches.flat(o)
            }
            Bind::Pat { lhs, mult, rhs } => {
                lhs.flat(o);
                o.tag(mult);
                if let MultAnn::Ty(t) = mult {
                    t.flat(o)
                }
                rhs.flat(o)
            }
            Bind::PatSyn(p) => {
                p.id.flat(o);
                p.def.flat(o)
            }
        }
    }
}

impl Flat for Sig {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            Sig::TypeSig(ns, t) | Sig::PatSynSig(ns, t) => {
                ns.flat(o);
                t.flat(o)
            }
            Sig::ClassOpSig(b, ns, t) => {
                b.flat(o);
                ns.flat(o);
                t.flat(o)
            }
            Sig::FixSig(f) => {
                f.names.flat(o);
                f.prec.flat(o);
                f.dir.flat(o)
            }
            Sig::InlineSig(n, p) => {
                n.flat(o);
                p.flat(o)
            }
            Sig::SpecSig(n, ts, p) => {
                n.flat(o);
                ts.flat(o);
                p.flat(o)
            }
            Sig::SpecSigE(b, e, p) => {
                b.ty_bndrs.flat(o);
                b.tm_bndrs.flat(o);
                e.flat(o);
                p.flat(o)
            }
            Sig::SpecInstSig(s, t) => {
                s.flat(o);
                t.flat(o)
            }
            Sig::MinimalSig(s, f) => {
                s.flat(o);
                f.flat(o)
            }
            Sig::SCCFunSig(s, n, l) => {
                s.flat(o);
                n.flat(o);
                l.flat(o)
            }
            Sig::CompleteMatchSig(s, ns, t) => {
                s.flat(o);
                ns.flat(o);
                t.flat(o)
            }
        }
    }
}

impl Flat for InlinePragma {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.src.flat(o);
        self.kind.flat(o);
        self.conlike.flat(o);
        self.activation.flat(o);
    }
}

impl Flat for Activation {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            Activation::Active(s, n) | Activation::ActiveBefore(s, n) => {
                s.flat(o);
                n.flat(o)
            }
            _ => {}
        }
    }
}

impl Flat for BooleanFormula {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            BooleanFormula::Var(n) => n.flat(o),
            BooleanFormula::And(xs) | BooleanFormula::Or(xs) => xs.flat(o),
            BooleanFormula::Parens(x) => x.flat(o),
        }
    }
}

flat_located!(Vec<Located<BooleanFormula>>);

impl Flat for Located<Box<Located<BooleanFormula>>> {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.node.flat(o)
    }
}

impl Flat for SigType {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.bndrs.flat(o);
        self.body.flat(o);
    }
}

impl Flat for RuleBndr {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            RuleBndr::Plain(n) => n.flat(o),
            RuleBndr::Sig(n, t) => {
                n.flat(o);
                t.flat(o)
            }
        }
    }
}

impl Flat for TyVarBndr {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.flag.flat(o);
        self.name.flat(o);
        self.kind.flat(o);
    }
}

impl Flat for ForAllTelescope {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            ForAllTelescope::Vis(bs) | ForAllTelescope::Invis(bs) => bs.flat(o),
        }
    }
}

impl Flat for Pat {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            Pat::Wild => {}
            Pat::Var(n) => n.flat(o),
            Pat::Lazy(p) | Pat::Par(p) | Pat::Bang(p) => p.flat(o),
            Pat::As(n, p) => {
                n.flat(o);
                p.flat(o)
            }
            Pat::List(ps) | Pat::Or(ps) => ps.flat(o),
            Pat::Tuple(ps, b) => {
                ps.flat(o);
                b.flat(o)
            }
            Pat::Sum(p, a, b) => {
                p.flat(o);
                a.flat(o);
                b.flat(o)
            }
            Pat::Con(n, d) => {
                n.flat(o);
                d.flat(o)
            }
            Pat::View(e, p) => {
                e.flat(o);
                p.flat(o)
            }
            Pat::Splice(s) => s.flat(o),
            Pat::Lit(l) => l.flat(o),
            Pat::NPat(l, neg) => {
                l.flat(o);
                neg.flat(o)
            }
            Pat::NPlusK(n, l) => {
                n.flat(o);
                l.flat(o)
            }
            Pat::Sig(p, t) => {
                p.flat(o);
                t.flat(o)
            }
            Pat::EmbTy(t) | Pat::Invis(t) => t.flat(o),
        }
    }
}

impl Flat for ConPatDetails {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            ConPatDetails::Prefix(ts, ps) => {
                ts.flat(o);
                ps.flat(o)
            }
            ConPatDetails::Infix(a, b) => {
                a.flat(o);
                b.flat(o)
            }
            ConPatDetails::Rec(r) => r.flat(o),
        }
    }
}

impl Flat for Arrow {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        if let Arrow::Explicit(t) = self {
            t.flat(o)
        }
    }
}

impl Flat for TyLit {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            TyLit::Num(s, v) => {
                s.flat(o);
                v.flat(o)
            }
            TyLit::Str(s, v) => {
                s.flat(o);
                v.flat(o)
            }
            TyLit::Char(s, c) => {
                s.flat(o);
                c.flat(o)
            }
        }
    }
}

impl Flat for SrcBang {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.unpack.flat(o);
        self.strict.flat(o);
    }
}

impl Flat for ConDeclField {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        self.names.flat(o);
        self.mult.flat(o);
        self.ty.flat(o);
    }
}

impl Flat for Type {
    fn flat<'a>(&'a self, o: &mut Out<'a>) {
        o.tag(self);
        match self {
            Type::ForAll(t, b) => {
                t.flat(o);
                b.flat(o)
            }
            Type::Qual(c, b) => {
                c.flat(o);
                b.flat(o)
            }
            Type::TyVar(p, n) => {
                p.flat(o);
                n.flat(o)
            }
            Type::App(a, b) | Type::AppKind(a, b) | Type::KindSig(a, b) => {
                a.flat(o);
                b.flat(o)
            }
            Type::Fun(ar, a, b) => {
                ar.flat(o);
                a.flat(o);
                b.flat(o)
            }
            Type::List(t) | Type::Par(t) => t.flat(o),
            Type::Tuple(s, ts) => {
                s.flat(o);
                ts.flat(o)
            }
            Type::Sum(ts) => ts.flat(o),
            Type::Op(p, a, n, b) => {
                p.flat(o);
                a.flat(o);
                n.flat(o);
                b.flat(o)
            }
            Type::IParam(n, t) => {
                n.flat(o);
                t.flat(o)
            }
            Type::Star(b) => b.flat(o),
            Type::Splice(s) => s.flat(o),
            Type::Bang(b, t) => {
                b.flat(o);
                t.flat(o)
            }
            Type::Record(fs) => fs.flat(o),
            Type::ExplicitList(p, ts) | Type::ExplicitTuple(p, ts) => {
                p.flat(o);
                ts.flat(o)
            }
            Type::Lit(l) => l.flat(o),
            Type::Wildcard => {}
        }
    }
}

// ---------------------------------------------------------------------
// Unification

pub type NameMatch<'n> = &'n dyn Fn(&RdrName, &RdrName) -> bool;

pub use crate::config::is_unify_var;

use std::rc::Rc;

/// A view of the code being matched. Unification rewrites the code (`$` to
/// application, operators to prefix form); the rewritten nodes are built
/// here without copying the code, and only a successful match is turned
/// back into syntax.
#[derive(Clone)]
pub enum E<'a> {
    R(&'a LExpr),
    App(Rc<E<'a>>, Rc<E<'a>>),
    Op(Rc<E<'a>>, Rc<E<'a>>, Rc<E<'a>>),
    Par(Rc<E<'a>>),
    Var(RdrName),
    /// A type bound to a type variable, as HLint's `HsAppType __unused__`.
    TyApp(crate::span::Span, &'a LType),
}

impl<'a> E<'a> {
    fn var(&self) -> Option<&RdrName> {
        match self {
            E::R(Located { node: Expr::Var(n), .. }) => Some(&n.node),
            E::Var(n) => Some(n),
            _ => None,
        }
    }
    fn is_type_app(&self) -> bool {
        matches!(self, E::R(Located { node: Expr::AppType(..), .. }) | E::TyApp(..))
    }
    fn app(&self) -> Option<(E<'a>, E<'a>)> {
        match self {
            E::R(Located { node: Expr::App(a, b), .. }) => Some((E::R(a), E::R(b))),
            E::App(a, b) => Some(((**a).clone(), (**b).clone())),
            _ => None,
        }
    }
    fn opapp(&self) -> Option<(E<'a>, E<'a>, E<'a>)> {
        match self {
            E::R(Located { node: Expr::OpApp(a, o, b), .. }) => Some((E::R(a), E::R(o), E::R(b))),
            E::Op(a, o, b) => Some(((**a).clone(), (**o).clone(), (**b).clone())),
            _ => None,
        }
    }
    fn is_section(&self) -> bool {
        matches!(self, E::R(Located { node: Expr::SectionL(..) | Expr::SectionR(..), .. }))
    }
    /// `remParen`
    fn rem_paren(&self) -> Option<E<'a>> {
        match self {
            E::R(e) => rem_paren(e).map(E::R),
            E::Par(x) if !x.is_section() => Some((**x).clone()),
            _ => None,
        }
    }
    fn from_paren(&self) -> E<'a> {
        let mut cur = self.clone();
        while let Some(x) = cur.rem_paren() {
            cur = x;
        }
        cur
    }
    fn is_tag(&self, t: &str) -> bool {
        self.var().map(|n| n.occ == t).unwrap_or(false)
    }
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
            E::App(a, b) => app(a.build(), b.build()),
            E::Op(a, o, b) => op_app(a.build(), o.build(), b.build()),
            E::Par(a) => add_paren(a.build()),
            E::Var(n) => noloc(Expr::Var(noloc(n.clone()))),
            E::TyApp(span, t) => Located::new(*span, Expr::AppType(bx(str_to_var("__unused__")), (*t).clone())),
        }
    }
    fn span(&self) -> crate::span::Span {
        match self {
            E::R(e) => e.span,
            E::TyApp(s, _) => *s,
            _ => crate::span::NO_SPAN,
        }
    }
}

fn evar<'a>(s: &str) -> E<'a> {
    E::Var(RdrName::var(s))
}

fn eapp<'a>(a: E<'a>, b: E<'a>) -> E<'a> {
    E::App(Rc::new(a), Rc::new(b))
}

pub type ESubst<'a> = Vec<(Str, E<'a>)>;

fn kind_of(n: &RdrName) -> u8 {
    if n.exact {
        2
    } else if n.qual.is_some() {
        1
    } else {
        0
    }
}

/// `unifyDef'`: same constructor, and every field unifies.
fn unify_def<'a, T: Flat>(nm: NameMatch, x: &T, y: &'a T, out: &mut ESubst<'a>) -> bool {
    if std::mem::discriminant(x) != std::mem::discriminant(y) {
        return false;
    }
    let mut ox = Out { toks: Vec::new() };
    let mut oy = Out { toks: Vec::new() };
    x.flat(&mut ox);
    y.flat(&mut oy);
    if ox.toks.len() != oy.toks.len() {
        return false;
    }
    for (a, b) in ox.toks.iter().zip(oy.toks.iter()) {
        let ok = match (a, b) {
            (Tok::Int(a), Tok::Int(b)) => a == b,
            (Tok::Str(a), Tok::Str(b)) => a == b,
            (Tok::Name(a), Tok::Name(b)) => kind_of(a) == kind_of(b),
            (Tok::Expr(_), Tok::Expr(_)) | (Tok::Pat(_), Tok::Pat(_)) | (Tok::Type(_), Tok::Type(_)) => true,
            (Tok::Decls(a), Tok::Decls(b)) => a == b,
            (Tok::Cmd(a), Tok::Cmd(b)) => a == b,
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    for (a, b) in ox.toks.iter().zip(oy.toks.into_iter()) {
        let ok = match (a, b) {
            (Tok::Expr(a), Tok::Expr(b)) => unify_exp_(nm, false, a, &E::R(b), out),
            (Tok::Pat(a), Tok::Pat(b)) => unify_pat(nm, a, b, out),
            (Tok::Type(a), Tok::Type(b)) => unify_type(nm, a, b, out),
            _ => true,
        };
        if !ok {
            return false;
        }
    }
    true
}

fn op_var(e: &LExpr) -> Option<&RdrName> {
    match &e.node {
        Expr::Var(n) => Some(&n.node),
        _ => None,
    }
}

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
            let new11 = E::Op(Rc::new(y11), Rc::new(dot), Rc::new(y121));
            return unify_composed(nm, x1, new11, dot2, y122, out);
        }
    }
    None
}

/// `unifyExp`: on success the bindings are appended to `out`, and the
/// unmatched head of a composition is returned.
pub fn unify_exp<'a>(nm: NameMatch, root: bool, x: &LExpr, y: &E<'a>, out: &mut ESubst<'a>) -> Option<Option<E<'a>>> {
    // Match wildcard operators.
    if let (Expr::OpApp(lhs1, op1, rhs1), Some((lhs2, op2, rhs2))) = (&x.node, y.opapp()) {
        if let (Some(v), Some(o2)) = (op_var(op1), op2.var()) {
            if is_unify_var(&v.occ) {
                out.push((v.occ.clone(), evar(&o2.occ)));
                if unify_exp_(nm, false, lhs1, &lhs2, out) && unify_exp_(nm, false, rhs1, &rhs2, out) {
                    return Some(None);
                }
                return None;
            }
        }
    }
    // Options: match directly, and expand through '.'
    if let (Expr::App(x1, x2), Some((y1, y2))) = (&x.node, y.app()) {
        let mark = out.len();
        if unify_exp_(nm, false, x1, &y1, out) && unify_exp_(nm, false, x2, &y2, out) {
            return Some(None);
        }
        out.truncate(mark);
        let y1p = y1.from_paren();
        if let Some((y11, dot, y12)) = y1p.opapp() {
            if dot.is_tag(".") {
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
        }
        return None;
    }
    // Options: match directly, then expand through '$', then desugar infix.
    if let Some((lhs2, op2, rhs2)) = y.opapp() {
        if let Some(op2n) = op2.var() {
            if let Expr::OpApp(lhs1, op1, rhs1) = &x.node {
                if let Some(op1n) = op_var(op1) {
                    if !nm(op1n, op2n) {
                        return None;
                    }
                    if unify_exp_(nm, false, lhs1, &lhs2, out) && unify_exp_(nm, false, rhs1, &rhs2, out) {
                        return Some(None);
                    }
                    return None;
                }
            }
            if op2.is_tag("$") {
                return unify_exp(nm, root, x, &eapp(lhs2, rhs2), out);
            }
            if op2.is_tag("&") {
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
            let desugared = eapp(eapp(op2, add_par(lhs2)), add_par(rhs2));
            return unify_exp(nm, root, x, &desugared, out);
        }
    }
    if unify_exp_(nm, root, x, y, out) { Some(None) } else { None }
}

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
    let y_op = y.opapp();
    if let (Expr::OpApp(_, op1, _), Some((_, op2, _))) = (&x.node, &y_op) {
        if op_var(op1).is_some() && op2.var().is_some() {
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
    if matches!(x.node, Expr::App(..)) && y.app().is_some() {
        let mark = out.len();
        let ok = no_extra(unify_exp(nm, root, x, y, out));
        if !ok {
            out.truncate(mark);
        }
        return ok;
    }
    if let Some((_, op2, _)) = &y_op {
        if op2.var().is_some() {
            let mark = out.len();
            let ok = no_extra(unify_exp(nm, root, x, y, out));
            if !ok {
                out.truncate(mark);
            }
            return ok;
        }
    }
    if let E::R(ye) = y {
        if let (Expr::UntypedBracket(Quote::VarBr(b0, v1)), Expr::UntypedBracket(Quote::VarBr(b1, v2))) = (&x.node, &ye.node) {
            if b0 == b1 && is_unify_var(&v1.node.occ) {
                out.push((v1.node.occ.clone(), evar(&v2.node.occ)));
                return true;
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
            out.push((n.node.occ.clone(), E::TyApp(x.span, y)));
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
    let mut idx: Vec<usize> = (0..s.len()).collect();
    idx.sort_by(|&a, &b| s[a].0.cmp(&s[b].0));
    let mut out: Subst = Vec::new();
    let mut i = 0;
    while i < idx.len() {
        let key = &s[idx[i]].0;
        let first = &s[idx[i]].1;
        let mut j = i + 1;
        while j < idx.len() && s[idx[j]].0 == *key {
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
                    *t = y.clone();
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
