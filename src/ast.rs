//! The Haskell syntax tree, modeled on GHC 9.12's parsed syntax (`GhcPs`).
//! Constructors and field order follow GHC, because traversal order
//! (GHC's `Data` instances) decides the order of children that hints see.

use crate::span::{Span, Str, NO_SPAN};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Located<T> {
    pub span: Span,
    pub node: T,
}

/// Equality ignores locations, as HLint's `astEq` does.
impl<T: PartialEq> PartialEq for Located<T> {
    fn eq(&self, other: &Self) -> bool {
        self.node == other.node
    }
}

/// The parts of GHC's annotation of a list (alternatives, statements)
/// that HLint's unification compares: explicit braces, and comments
/// attached to the list. Equality (`astEq`) ignores them.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct ListAnn {
    pub braces: bool,
    pub comments: bool,
}

impl PartialEq for ListAnn {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A location that does not take part in equality.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Anno(pub Span);

impl PartialEq for Anno {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl<T> Located<T> {
    pub fn new(span: Span, node: T) -> Located<T> {
        Located { span, node }
    }
    pub fn nospan(node: T) -> Located<T> {
        Located { span: NO_SPAN, node }
    }
}

// ---------------------------------------------------------------------
// Names

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NameSpace {
    Var,
    Data,
    TvName,
    TcClsName,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RdrName {
    pub qual: Option<Str>,
    pub occ: Str,
    pub ns: NameSpace,
    /// GHC `Exact` names, made by the parser for built-in syntax such as
    /// `()`, `[]`, `(,)` and `:`.
    pub exact: bool,
}

impl PartialEq for RdrName {
    fn eq(&self, o: &Self) -> bool {
        self.occ == o.occ && self.qual == o.qual && self.exact == o.exact
    }
}
impl Eq for RdrName {}
impl std::hash::Hash for RdrName {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.occ.hash(h);
        self.qual.hash(h);
        self.exact.hash(h);
    }
}

impl RdrName {
    pub fn unqual(occ: &str, ns: NameSpace) -> RdrName {
        RdrName { qual: None, occ: Str::from(occ), ns, exact: false }
    }
    pub fn var(occ: &str) -> RdrName {
        RdrName::unqual(occ, NameSpace::Var)
    }
    pub fn qual(m: &str, occ: &str, ns: NameSpace) -> RdrName {
        RdrName { qual: Some(Str::from(m)), occ: Str::from(occ), ns, exact: false }
    }
    pub fn exact(occ: &str, ns: NameSpace) -> RdrName {
        RdrName { qual: None, occ: Str::from(occ), ns, exact: true }
    }
    /// GHC's `isSymOcc`.
    pub fn is_sym(&self) -> bool {
        is_sym_occ(&self.occ)
    }
    pub fn is_con(&self) -> bool {
        matches!(self.ns, NameSpace::Data) || (matches!(self.ns, NameSpace::TcClsName))
    }
}

/// GHC's `isSymOcc`/`isLexSym`: the name begins with a symbol character.
pub fn is_sym_occ(s: &str) -> bool {
    match s.chars().next() {
        None => false,
        Some(c) => {
            if c == '(' || c == '[' {
                // special syntax: () [] (,) are not symbolic
                return false;
            }
            !(c.is_alphabetic() || c == '_' || c == '\'' || c == '"' || c.is_numeric())
        }
    }
}

pub type LName = Located<RdrName>;

// ---------------------------------------------------------------------
// Literals

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Lit {
    Char(Str, char),
    CharPrim(Str, char),
    String(Str, String),
    StringPrim(Str, String),
    Int(Str, i128),
    IntPrim(Str, i128),
    WordPrim(Str, i128),
    Int8Prim(Str, i128),
    Int16Prim(Str, i128),
    Int32Prim(Str, i128),
    Int64Prim(Str, i128),
    Word8Prim(Str, i128),
    Word16Prim(Str, i128),
    Word32Prim(Str, i128),
    Word64Prim(Str, i128),
    Integer(Str, i128),
    Rat(FracLit),
    FloatPrim(FracLit),
    DoublePrim(FracLit),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IntegralLit {
    pub src: Str,
    pub neg: bool,
    pub val: i128,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FracLit {
    pub src: Str,
    pub neg: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OverLitVal {
    Integral(IntegralLit),
    Fractional(FracLit),
    IsString(Str, String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverLit {
    pub val: OverLitVal,
}

// ---------------------------------------------------------------------
// Expressions

pub type LExpr = Located<Expr>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LamVariant {
    Single,
    Case,
    Cases,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Boxity {
    Boxed,
    Unboxed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TupArg {
    Present(LExpr),
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DoFlavour {
    DoExpr(Option<Str>),
    MDoExpr(Option<Str>),
    ListComp,
    MonadComp,
    GhciStmt,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ArithSeqInfo {
    From(Box<LExpr>),
    FromThen(Box<LExpr>, Box<LExpr>),
    FromTo(Box<LExpr>, Box<LExpr>),
    FromThenTo(Box<LExpr>, Box<LExpr>, Box<LExpr>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Expr {
    Var(LName),
    UnboundVar(RdrName),
    OverLabel(Str, Str),
    IPVar(Str),
    OverLit(OverLit),
    Lit(Lit),
    Lam(LamVariant, MatchGroup),
    App(Box<LExpr>, Box<LExpr>),
    AppType(Box<LExpr>, Box<LType>),
    OpApp(Box<LExpr>, Box<LExpr>, Box<LExpr>),
    NegApp(Box<LExpr>),
    Par(Box<LExpr>),
    SectionL(Box<LExpr>, Box<LExpr>),
    SectionR(Box<LExpr>, Box<LExpr>),
    ExplicitTuple(Vec<Located<TupArg>>, Boxity),
    ExplicitSum(u32, u32, Box<LExpr>),
    Case(Box<LExpr>, MatchGroup),
    If(Box<LExpr>, Box<LExpr>, Box<LExpr>),
    MultiIf(Vec<LGRHS>),
    Let(LocalBinds, Box<LExpr>),
    Do(DoFlavour, Located<Vec<LStmt>>, ListAnn),
    ExplicitList(Vec<LExpr>),
    RecordCon(LName, Box<RecFields<LExpr>>),
    RecordUpd(Box<LExpr>, RecUpdFields),
    GetField(Box<LExpr>, Located<Str>),
    Projection(Vec<Located<Str>>),
    ExprWithTySig(Box<LExpr>, Box<LSigType>),
    ArithSeq(ArithSeqInfo),
    TypedBracket(Box<LExpr>),
    UntypedBracket(Box<Quote>),
    TypedSplice(Box<LExpr>),
    UntypedSplice(Splice),
    Proc(Box<LPat>, Box<LCmdTop>),
    Static(Box<LExpr>),
    PragE(PragE, Box<LExpr>),
    EmbTy(Box<LType>),
    ForAll(Box<ForAllTelescope>, Box<LExpr>),
    Qual(Located<Vec<LExpr>>, Box<LExpr>),
    /// A function arrow with a multiplicity in an expression: `a %m -> b`
    /// (`None` for `⊸`). An unrestricted arrow is a `PView`.
    FunArr(Option<Box<LExpr>>, Box<LExpr>, Box<LExpr>),

    // Pattern syntax that only exists while the parser has not decided
    // whether it is reading an expression or a pattern.
    PAs(LName, Box<LExpr>),
    PLazy(Box<LExpr>),
    PBang(Box<LExpr>),
    PView(Box<LExpr>, Box<LExpr>),
    POr(Vec<LExpr>),
    PTypeAbs(Box<LType>),
    /// An arrow application `f -< x` (function, argument, higher order,
    /// left to right), valid only as a command.
    PArrApp(Box<LExpr>, Box<LExpr>, bool, bool),
    /// A banana bracket `(| e cmd ... |)`, valid only as a command.
    PArrForm(Box<LExpr>, Vec<LExpr>),
    /// A boxed sum `( e | )` (alternative, arity), which GHC rejects.
    PBoxedSum(u32, u32, Box<LExpr>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PragE {
    Scc(Str, Str), // source text of the pragma, label
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Quote {
    ExpBr(Box<LExpr>, bool), // has e
    PatBr(LPat),
    DecBrL(Vec<LDecl>),
    TypBr(LType),
    VarBr(bool, LName), // True: 'x, False: ''T
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Splice {
    /// `$x` or `$(e)`
    Expr(Box<LExpr>),
    /// `[q|...|]`, quoter and body
    QuasiQuote(Box<(LName, Located<String>)>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecFields<A> {
    pub fields: Vec<Located<RecField<A>>>,
    /// The number of fields before `..`, if there is a `..`.
    pub dotdot: Option<Located<usize>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecField<A> {
    pub lhs: LName, // field label
    pub rhs: A,
    pub pun: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RecUpdFields {
    Regular(Vec<Located<RecField<LExpr>>>),
    /// OverloadedRecordUpdate: field paths
    Overloaded(Vec<Located<RecProjField>>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecProjField {
    pub lhs: Located<Vec<Located<Str>>>,
    pub rhs: LExpr,
    pub pun: bool,
}

// ---------------------------------------------------------------------
// Arrow commands (rarely used; kept minimal)

pub type LCmd = Located<Cmd>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Cmd {
    ArrApp(Box<LExpr>, Box<LExpr>, bool, bool), // f -< arg; higher order?; left to right?
    /// The operator or function, whether it was infix, and the commands.
    ArrForm(Box<LExpr>, bool, Vec<LCmdTop>),
    App(Box<LCmd>, Box<LExpr>),
    Lam(LamVariant, CmdMatchGroup),
    Par(Box<LCmd>),
    Case(Box<LExpr>, CmdMatchGroup),
    If(Box<LExpr>, Box<LCmd>, Box<LCmd>),
    Let(LocalBinds, Box<LCmd>),
    Do(Located<Vec<LCmdStmt>>),
}

pub type LCmdTop = Located<Box<LCmd>>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CmdMatchGroup {
    pub alts: Located<Vec<Located<CmdMatch>>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CmdMatch {
    pub pats: Vec<LPat>,
    pub grhss: Vec<Located<(Vec<LStmt>, LCmd)>>,
    pub binds: LocalBinds,
}

pub type LCmdStmt = Located<CmdStmt>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CmdStmt {
    Bind(LPat, LCmd),
    Body(LCmd),
    Let(LocalBinds),
    Rec(Vec<LCmdStmt>),
}

// ---------------------------------------------------------------------
// Matches and statements

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    FromSource,
    Generated,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MatchGroup {
    pub origin: Origin,
    pub alts: Located<Vec<LMatch>>,
    /// The annotation of the alternatives (case alternatives only).
    pub ann: ListAnn,
}

pub type LMatch = Located<Match>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MatchContext {
    FunRhs { fun: LName, infix: bool, strict: bool },
    CaseAlt,
    LamAlt(LamVariant),
    IfAlt,
    PatBindRhs,
    StmtCtxt,
    RecUpd,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Match {
    pub ctxt: MatchContext,
    pub pats: Located<Vec<LPat>>,
    pub grhss: GRHSs,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GRHSs {
    pub grhss: Vec<LGRHS>,
    pub binds: LocalBinds,
    /// Whether GHC attaches comments to the right-hand sides.
    pub ann: ListAnn,
}

pub type LGRHS = Located<GRHS>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GRHS {
    pub guards: Vec<LStmt>,
    pub body: LExpr,
}

pub type LStmt = Located<Stmt>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransStmt {
    pub form: TransForm,
    pub stmts: Vec<LStmt>,
    pub using: LExpr,
    pub by: Option<LExpr>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Stmt {
    Last(LExpr),
    Bind(LPat, LExpr),
    Body(LExpr),
    Let(LocalBinds),
    Par(Vec<Vec<LStmt>>),
    Trans(Box<TransStmt>),
    Rec(Located<Vec<LStmt>>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransForm {
    Then,
    Group,
}

// ---------------------------------------------------------------------
// Bindings

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LocalBinds {
    Empty,
    /// Value bindings and signatures, each with their location.
    Val(Located<()>, Vec<LBind>, Vec<LSig>),
    IP(Located<()>, Vec<Located<IPBind>>),
}

impl LocalBinds {
    pub fn is_empty(&self) -> bool {
        match self {
            LocalBinds::Empty => true,
            LocalBinds::Val(_, b, s) => b.is_empty() && s.is_empty(),
            LocalBinds::IP(_, b) => b.is_empty(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IPBind {
    pub name: Located<Str>,
    pub expr: LExpr,
}

pub type LBind = Located<Bind>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MultAnn {
    None,
    /// `%1`
    One,
    /// `%m`
    Ty(Box<LType>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Bind {
    Fun { id: LName, matches: MatchGroup },
    Pat { lhs: LPat, mult: MultAnn, rhs: GRHSs },
    PatSyn(PatSynBind),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatSynBind {
    pub id: LName,
    pub args: PatSynArgs,
    pub def: LPat,
    pub dir: PatSynDir,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PatSynArgs {
    Prefix(Vec<LName>),
    Infix(LName, LName),
    Record(Vec<LName>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PatSynDir {
    Unidirectional,
    ImplicitBidirectional,
    ExplicitBidirectional(MatchGroup),
}

pub type LSig = Located<Sig>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Sig {
    TypeSig(Vec<LName>, LSigWcType),
    PatSynSig(Vec<LName>, LSigType),
    ClassOpSig(bool, Vec<LName>, LSigType), // is default
    FixSig(FixitySig),
    InlineSig(LName, InlinePragma),
    SpecSig(LName, Vec<LSigType>, InlinePragma),
    /// A GHC 9.14 `SPECIALISE` pragma of an expression: every form but the
    /// old one with several types.
    SpecSigE(Box<(RuleBndrs, LExpr, InlinePragma)>),
    SpecInstSig(Str, LSigType),
    MinimalSig(Str, Located<BooleanFormula>),
    SCCFunSig(Str, LName, Option<Located<(Str, String)>>),
    CompleteMatchSig(Str, Vec<LName>, Option<LName>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BooleanFormula {
    Var(LName),
    And(Vec<Located<BooleanFormula>>),
    Or(Vec<Located<BooleanFormula>>),
    Parens(Box<Located<BooleanFormula>>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InlinePragma {
    pub src: Str,
    pub kind: InlineSpec,
    pub conlike: bool,
    pub activation: Activation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InlineSpec {
    Inline,
    Inlinable,
    NoInline,
    Opaque,
    NoUserInline,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Activation {
    Always,
    Active(Str, i64),    // [n]
    ActiveBefore(Str, i64), // [~n]
    Never,               // [~]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FixityDir {
    InfixL,
    InfixR,
    InfixN,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FixitySig {
    pub namespace: Option<bool>, // Some(true) = type, Some(false) = data
    pub names: Vec<LName>,
    pub prec: i64,
    pub dir: FixityDir,
}

// ---------------------------------------------------------------------
// Patterns

pub type LPat = Located<Pat>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pat {
    Wild,
    Var(LName),
    Lazy(Box<LPat>),
    As(LName, Box<LPat>),
    Par(Box<LPat>),
    Bang(Box<LPat>),
    List(Vec<LPat>),
    Tuple(Vec<LPat>, Boxity),
    Or(Vec<LPat>),
    Sum(Box<LPat>, u32, u32),
    Con(LName, ConPatDetails),
    View(Box<LExpr>, Box<LPat>),
    Splice(Splice),
    Lit(Lit),
    /// An overloaded literal pattern, with the negation if there is one.
    NPat(Box<Located<OverLit>>, bool),
    NPlusK(LName, Box<Located<OverLit>>),
    Sig(Box<LPat>, Box<LType>),
    EmbTy(Box<LType>),
    Invis(Box<LType>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ConPatDetails {
    /// Type arguments (`@t`) and value arguments.
    Prefix(Vec<LType>, Vec<LPat>),
    Infix(Box<LPat>, Box<LPat>),
    Rec(RecFields<LPat>),
}

// ---------------------------------------------------------------------
// Types

pub type LType = Located<Type>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Promoted {
    NotPromoted,
    IsPromoted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TupleSort {
    Unboxed,
    BoxedOrConstraint,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Arrow {
    Unrestricted,
    Linear,           // %1 -> or ⊸
    Explicit(Box<LType>), // %m ->
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Type {
    ForAll(Box<ForAllTelescope>, Box<LType>),
    Qual(Located<Vec<LType>>, Box<LType>),
    TyVar(Promoted, LName),
    App(Box<LType>, Box<LType>),
    AppKind(Box<LType>, Box<LType>),
    Fun(Arrow, Box<LType>, Box<LType>),
    List(Box<LType>),
    Tuple(TupleSort, Vec<LType>),
    Sum(Vec<LType>),
    Op(Promoted, Box<LType>, Box<LName>, Box<LType>),
    Par(Box<LType>),
    IParam(Located<Str>, Box<LType>),
    Star(bool),
    KindSig(Box<LType>, Box<LType>),
    Splice(Splice),
    Bang(SrcBang, Box<LType>),
    Record(Vec<LConDeclField>),
    ExplicitList(Promoted, Vec<LType>),
    ExplicitTuple(Promoted, Vec<LType>),
    Lit(TyLit),
    Wildcard,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TyLit {
    Num(Str, i128),
    Str(Str, String),
    Char(Str, char),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SrcBang {
    pub unpack: Option<(Str, bool)>, // source text, true = UNPACK, false = NOUNPACK
    pub strict: Option<bool>,       // Some(true) = !, Some(false) = ~
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ForAllTelescope {
    Vis(Vec<LTyVarBndr>),
    Invis(Vec<LTyVarBndr>),
}

pub type LTyVarBndr = Located<TyVarBndr>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BndrFlag {
    Specified,
    Inferred,
    Required,
    /// An invisible binder of a declaration head: `@k`.
    Invisible,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TyVarBndr {
    pub flag: BndrFlag,
    pub name: Option<LName>, // None for wildcard binder `_`
    pub kind: Option<LType>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SigType {
    /// Explicit outer forall binders, if written.
    pub bndrs: Option<Vec<LTyVarBndr>>,
    pub body: LType,
}

pub type LSigType = Located<SigType>;
pub type LSigWcType = LSigType;

pub type LConDeclField = Located<ConDeclField>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConDeclField {
    pub names: Vec<LName>,
    /// The multiplicity of a GHC 9.14 field (`x %1 :: T`): `Linear` or
    /// `Explicit`.
    pub mult: Option<Arrow>,
    pub ty: LType,
}

// ---------------------------------------------------------------------
// Declarations

pub type LDecl = Located<Decl>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Decl {
    TyCl(TyClDecl),
    Inst(InstDecl),
    Deriv(DerivDecl),
    Val(Bind),
    Sig(Sig),
    KindSig(StandaloneKindSig),
    Default(DefaultDecl),
    Foreign(ForeignDecl),
    Warning(WarnDecls),
    Ann(AnnDecl),
    Rule(RuleDecls),
    Splice(SpliceDecl),
    RoleAnnot(RoleAnnotDecl),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpliceDecl {
    pub splice: Splice,
    pub explicit: bool, // $(..) vs bare expression
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TyClDecl {
    Family(Box<FamilyDecl>),
    Syn { name: LName, tyvars: Vec<LTyVarBndr>, infix: bool, rhs: LType },
    Data { name: LName, tyvars: Vec<LTyVarBndr>, infix: bool, defn: Box<DataDefn> },
    Class {
        ctxt: Option<Located<Vec<LType>>>,
        name: LName,
        tyvars: Vec<LTyVarBndr>,
        infix: bool,
        fundeps: Vec<Located<(Vec<LName>, Vec<LName>)>>,
        sigs: Vec<LSig>,
        meths: Vec<LBind>,
        ats: Vec<Located<FamilyDecl>>,
        at_defs: Vec<Located<TyFamInstDecl>>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FamilyInfo {
    Data,
    Open,
    Closed(Option<Vec<Located<TyFamInstEqn>>>), // None = abstract `..`
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FamilyResultSig {
    NoSig,
    Kind(LType),
    Tyvar(LTyVarBndr),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FamilyDecl {
    pub info: FamilyInfo,
    pub top_level: bool,
    pub name: LName,
    pub tyvars: Vec<LTyVarBndr>,
    pub infix: bool,
    pub result: Located<FamilyResultSig>,
    pub injectivity: Option<Located<(LName, Vec<LName>)>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DataDefn {
    pub ctxt: Option<Located<Vec<LType>>>,
    pub ctype: Option<Located<(Str, Option<Str>, Str)>>,
    pub kind_sig: Option<LType>,
    pub cons: DataDefnCons,
    pub derivs: Vec<LDerivingClause>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DataDefnCons {
    NewTypeCon(Box<LConDecl>),
    DataTypeCons(bool, Vec<LConDecl>), // is `type data`
}

impl DataDefnCons {
    pub fn cons(&self) -> &[LConDecl] {
        match self {
            DataDefnCons::NewTypeCon(c) => std::slice::from_ref(c),
            DataDefnCons::DataTypeCons(_, cs) => cs,
        }
    }
    pub fn is_newtype(&self) -> bool {
        matches!(self, DataDefnCons::NewTypeCon(_))
    }
}

pub type LConDecl = Located<ConDecl>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ConDecl {
    H98 {
        name: LName,
        forall: bool,
        ex_tvs: Vec<LTyVarBndr>,
        ctxt: Option<Located<Vec<LType>>>,
        args: ConDetails,
    },
    GADT {
        names: Vec<LName>,
        bndrs: Option<Vec<LTyVarBndr>>,
        /// GHC 9.14's inner binders: the `forall`s right after the outer
        /// ones (`K :: forall k. forall (a :: k) -> ...`).
        inner: Vec<ForAllTelescope>,
        ctxt: Option<Located<Vec<LType>>>,
        args: GADTDetails,
        res_ty: LType,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScaledType {
    pub mult: Arrow,
    pub ty: LType,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ConDetails {
    Prefix(Vec<ScaledType>),
    Infix(ScaledType, ScaledType),
    Rec(Located<Vec<LConDeclField>>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum GADTDetails {
    Prefix(Vec<ScaledType>),
    Rec(Located<Vec<LConDeclField>>),
}

pub type LDerivingClause = Located<DerivingClause>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DerivingClause {
    pub strategy: Option<Located<DerivStrategy>>,
    pub tys: Located<DerivClauseTys>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DerivClauseTys {
    Single(LSigType),
    Multi(Vec<LSigType>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DerivStrategy {
    Stock,
    Anyclass,
    Newtype,
    Via(LSigType),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum InstDecl {
    ClsInst(Box<ClsInstDecl>),
    DataFamInst(Box<DataFamInstDecl>),
    TyFamInst(Box<TyFamInstDecl>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClsInstDecl {
    pub poly_ty: LSigType,
    pub binds: Vec<LBind>,
    pub sigs: Vec<LSig>,
    pub tyfam_insts: Vec<Located<TyFamInstDecl>>,
    pub datafam_insts: Vec<Located<DataFamInstDecl>>,
    pub overlap: Option<Located<(Str, OverlapMode)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverlapMode {
    Overlappable,
    Overlapping,
    Overlaps,
    Incoherent,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TyFamInstEqn {
    pub tycon: LName,
    pub bndrs: Option<Vec<LTyVarBndr>>,
    pub pats: Vec<TypeArg>,
    pub infix: bool,
    pub rhs: LType,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TypeArg {
    Val(LType),
    Ty(Anno, LType), // @k
    Arg(Anno),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TyFamInstDecl {
    pub eqn: TyFamInstEqn,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DataFamInstDecl {
    pub tycon: LName,
    pub bndrs: Option<Vec<LTyVarBndr>>,
    pub pats: Vec<TypeArg>,
    pub infix: bool,
    pub defn: DataDefn,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DerivDecl {
    pub ty: LSigType,
    pub strategy: Option<Located<DerivStrategy>>,
    pub overlap: Option<Located<(Str, OverlapMode)>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StandaloneKindSig {
    pub name: LName,
    pub kind: LSigType,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DefaultDecl {
    pub class: Option<LName>,
    pub tys: Vec<LType>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ForeignDecl {
    Import { name: LName, ty: LSigType, cconv: Str, safety: Option<Str>, entity: Option<Located<(Str, String)>> },
    Export { name: LName, ty: LSigType, cconv: Str, entity: Option<Located<(Str, String)>> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WarnDecls {
    pub src: Str,
    pub decls: Vec<Located<WarnDecl>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WarnDecl {
    pub namespace: Option<bool>,
    pub names: Vec<LName>,
    pub txt: WarningTxt,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WarningTxt {
    pub deprecated: bool,
    pub category: Option<Located<Str>>,
    pub msgs: Vec<Located<(Str, String)>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnnDecl {
    pub src: Str,
    pub provenance: AnnProvenance,
    pub expr: LExpr,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AnnProvenance {
    Value(LName),
    Type(LName),
    Module,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleDecls {
    pub src: Str,
    pub rules: Vec<Located<RuleDecl>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleDecl {
    pub name: Located<(Str, String)>,
    pub act: Activation,
    pub ty_bndrs: Option<Vec<LTyVarBndr>>,
    pub tm_bndrs: Vec<Located<RuleBndr>>,
    pub lhs: LExpr,
    pub rhs: LExpr,
}

/// The binders of a rule or of a GHC 9.14 `SPECIALISE` pragma: `forall a.
/// forall (x :: a).`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuleBndrs {
    pub ty_bndrs: Option<Vec<LTyVarBndr>>,
    pub tm_bndrs: Vec<Located<RuleBndr>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RuleBndr {
    Plain(LName),
    Sig(LName, LType),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoleAnnotDecl {
    pub name: LName,
    pub roles: Vec<Located<Option<Str>>>,
}

// ---------------------------------------------------------------------
// Imports, exports and modules

pub type LImportDecl = Located<ImportDecl>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportQualified {
    Pre,
    Post,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportListKind {
    Exactly,
    EverythingBut,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportDecl {
    pub module: Located<Str>,
    pub pkg_qual: Option<(Str, String)>,
    pub source: bool, // {-# SOURCE #-}
    pub safe: bool,
    pub qualified: ImportQualified,
    pub as_: Option<Located<Str>>,
    pub list: Option<(ImportListKind, Located<Vec<LIE>>)>,
    /// The level of an `ExplicitLevelImports` import (GHC 9.14), before or
    /// after the module name. GHC does not print it.
    pub level: Option<ImportLevelStyle>,
}

/// `splice` or `quote` in an import.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ImportLevel {
    Splice,
    Quote,
}

/// Where the level of an import is: `import splice M` or `import M splice`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ImportLevelStyle {
    Pre(ImportLevel),
    Post(ImportLevel),
}

pub type LIE = Located<IE>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum IEWrappedName {
    Name(LName),
    Pattern(Anno, LName),
    Type(Anno, LName),
    Data(Anno, LName),
}

impl IEWrappedName {
    pub fn name(&self) -> &LName {
        match self {
            IEWrappedName::Name(n) => n,
            IEWrappedName::Pattern(_, n) => n,
            IEWrappedName::Type(_, n) => n,
            IEWrappedName::Data(_, n) => n,
        }
    }
}

pub type LIEWrappedName = Located<IEWrappedName>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum IEWildcard {
    No,
    Wildcard(usize),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum IE {
    Var(LIEWrappedName),
    ThingAbs(LIEWrappedName),
    ThingAll(LIEWrappedName),
    ThingWith(LIEWrappedName, IEWildcard, Vec<LIEWrappedName>),
    Module(Located<Str>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Module {
    pub name: Option<Located<Str>>,
    pub warning: Option<Located<WarningTxt>>,
    pub exports: Option<Located<Vec<LIE>>>,
    pub imports: Vec<LImportDecl>,
    pub decls: Vec<LDecl>,
    /// The span of the whole module.
    pub span: Span,
    /// The span of the `module ... where` header, if present.
    pub header_span: Option<Span>,
}
