//! A port of GHC's lexer (`GHC.Parser.Lexer`), including the layout
//! algorithm. The parser pulls one token at a time; layout contexts are
//! pushed by the lexer after layout keywords and popped either by the
//! lexer (at the start of a less-indented line) or by the parser, for the
//! `parse-error(t)` rule.

use crate::exts::{Ext, ExtSet};
use crate::span::{advance_col, Loc, Span, Str};
use unicode_general_category::{get_general_category, GeneralCategory};

#[derive(Clone, Debug)]
pub enum Tok {
    // keywords
    As,
    Case,
    Class,
    Data,
    Default,
    Deriving,
    Do(Option<Str>),
    Else,
    Hiding,
    Foreign,
    If,
    Import,
    In,
    Infix,
    Infixl,
    Infixr,
    Instance,
    Let,
    Module,
    Newtype,
    Of,
    Qualified,
    Then,
    Type,
    Where,
    Forall,
    Export,
    Label,
    Dynamic,
    Safe,
    Interruptible,
    Unsafe,
    StdCallConv,
    CCallConv,
    CApiConv,
    PrimCallConv,
    JavaScriptCallConv,
    Mdo(Option<Str>),
    Family,
    Role,
    Group,
    By,
    Using,
    Pattern,
    Static,
    Stock,
    Anyclass,
    Via,
    Unit,
    Signature,
    Dependency,
    Requires,
    Lcase,
    Lcases,
    Proc,
    Rec,
    /// `splice` and `quote`, the import levels of `ExplicitLevelImports`
    Splice,
    Quote,

    // pragmas (the source text of the opening, e.g. "{-# INLINE")
    InlinePrag(Str, InlineKind, bool), // bool: conlike
    OpaquePrag(Str),
    SpecPrag(Str),
    SpecInlinePrag(Str, bool),
    SourcePrag(Str),
    RulesPrag(Str),
    WarningPrag(Str),
    DeprecatedPrag(Str),
    SccPrag(Str),
    UnpackPrag(Str),
    NounpackPrag(Str),
    AnnPrag(Str),
    CompletePrag(Str),
    MinimalPrag(Str),
    OverlappablePrag(Str),
    OverlappingPrag(Str),
    OverlapsPrag(Str),
    IncoherentPrag(Str),
    CtypePrag(Str),
    ClosePrag,

    // reserved symbols
    DotDot,
    Colon,
    DColon,
    Equal,
    Lam,
    Vbar,
    LArrow,
    RArrow,
    DArrow,
    Lolly,
    Minus,
    PrefixMinus,
    Bang,
    Tilde,
    At,
    TypeApp,
    Percent,
    Star(bool), // unicode?
    Dot,
    Proj(bool),
    LArrowTail,
    RArrowTail,
    LLArrowTail,
    RRArrowTail,

    // special symbols
    OCurly,
    CCurly,
    VOCurly,
    VCCurly,
    OBrack,
    CBrack,
    OParen,
    CParen,
    OUbxParen,
    CUbxParen,
    OParenBar,
    CParenBar,
    Semi,
    Comma,
    Underscore,
    Backquote,
    SimpleQuote,

    VarId(Str),
    ConId(Str),
    VarSym(Str),
    ConSym(Str),
    QVarId(Str, Str),
    QConId(Str, Str),
    QVarSym(Str, Str),
    QConSym(Str, Str),

    DupIpVarId(Str),
    LabelVarId(Str, Str), // source text, label

    Char(Str, char),
    String(Str, String),
    StringMulti(Str, String),
    Integer(Str, Integer),
    Rational(Str),
    PrimChar(Str, char),
    PrimString(Str, String),
    PrimInt(Str, Integer),
    PrimWord(Str, Integer),
    PrimIntN(Str, Integer, u8),
    PrimWordN(Str, Integer, u8),
    PrimFloat(Str),
    PrimDouble(Str),

    OpenExpQuote(bool), // has 'e'
    OpenPatQuote,
    OpenDecQuote,
    OpenTypQuote,
    CloseQuote,
    OpenTExpQuote(bool),
    CloseTExpQuote,
    Dollar,
    DollarDollar,
    TyQuote,
    QuasiQuote(Box<(Str, String, Span)>),       // quoter, body, body span
    QQuasiQuote(Box<(Str, Str, String, Span)>), // qualifier, quoter, body

    Eof,
}

impl Tok {
    #[inline(always)]
    fn has_payload(&self) -> bool {
        matches!(
            self,
            Tok::Do(_)
                | Tok::Mdo(_)
                | Tok::InlinePrag(..)
                | Tok::OpaquePrag(_)
                | Tok::SpecPrag(_)
                | Tok::SpecInlinePrag(..)
                | Tok::SourcePrag(_)
                | Tok::RulesPrag(_)
                | Tok::WarningPrag(_)
                | Tok::DeprecatedPrag(_)
                | Tok::SccPrag(_)
                | Tok::UnpackPrag(_)
                | Tok::NounpackPrag(_)
                | Tok::AnnPrag(_)
                | Tok::CompletePrag(_)
                | Tok::MinimalPrag(_)
                | Tok::OverlappablePrag(_)
                | Tok::OverlappingPrag(_)
                | Tok::OverlapsPrag(_)
                | Tok::IncoherentPrag(_)
                | Tok::CtypePrag(_)
                | Tok::Star(_)
                | Tok::Proj(_)
                | Tok::VarId(_)
                | Tok::ConId(_)
                | Tok::VarSym(_)
                | Tok::ConSym(_)
                | Tok::QVarId(..)
                | Tok::QConId(..)
                | Tok::QVarSym(..)
                | Tok::QConSym(..)
                | Tok::DupIpVarId(_)
                | Tok::LabelVarId(..)
                | Tok::Char(..)
                | Tok::String(..)
                | Tok::StringMulti(..)
                | Tok::Integer(..)
                | Tok::Rational(_)
                | Tok::PrimChar(..)
                | Tok::PrimString(..)
                | Tok::PrimInt(..)
                | Tok::PrimWord(..)
                | Tok::PrimIntN(..)
                | Tok::PrimWordN(..)
                | Tok::PrimFloat(_)
                | Tok::PrimDouble(_)
                | Tok::OpenExpQuote(_)
                | Tok::OpenTExpQuote(_)
                | Tok::QuasiQuote(_)
                | Tok::QQuasiQuote(_)
        )
    }

    #[cold]
    fn eq_payload(&self, other: &Self) -> bool {
        match (self, other) {
            (Tok::Do(a), Tok::Do(b)) | (Tok::Mdo(a), Tok::Mdo(b)) => a == b,
            (Tok::InlinePrag(a1, a2, a3), Tok::InlinePrag(b1, b2, b3)) => a1 == b1 && a2 == b2 && a3 == b3,
            (Tok::SpecInlinePrag(a1, a2), Tok::SpecInlinePrag(b1, b2)) => a1 == b1 && a2 == b2,
            (Tok::OpaquePrag(a), Tok::OpaquePrag(b))
            | (Tok::SpecPrag(a), Tok::SpecPrag(b))
            | (Tok::SourcePrag(a), Tok::SourcePrag(b))
            | (Tok::RulesPrag(a), Tok::RulesPrag(b))
            | (Tok::WarningPrag(a), Tok::WarningPrag(b))
            | (Tok::DeprecatedPrag(a), Tok::DeprecatedPrag(b))
            | (Tok::SccPrag(a), Tok::SccPrag(b))
            | (Tok::UnpackPrag(a), Tok::UnpackPrag(b))
            | (Tok::NounpackPrag(a), Tok::NounpackPrag(b))
            | (Tok::AnnPrag(a), Tok::AnnPrag(b))
            | (Tok::CompletePrag(a), Tok::CompletePrag(b))
            | (Tok::MinimalPrag(a), Tok::MinimalPrag(b))
            | (Tok::OverlappablePrag(a), Tok::OverlappablePrag(b))
            | (Tok::OverlappingPrag(a), Tok::OverlappingPrag(b))
            | (Tok::OverlapsPrag(a), Tok::OverlapsPrag(b))
            | (Tok::IncoherentPrag(a), Tok::IncoherentPrag(b))
            | (Tok::CtypePrag(a), Tok::CtypePrag(b))
            | (Tok::VarId(a), Tok::VarId(b))
            | (Tok::ConId(a), Tok::ConId(b))
            | (Tok::VarSym(a), Tok::VarSym(b))
            | (Tok::ConSym(a), Tok::ConSym(b))
            | (Tok::DupIpVarId(a), Tok::DupIpVarId(b))
            | (Tok::Rational(a), Tok::Rational(b))
            | (Tok::PrimFloat(a), Tok::PrimFloat(b))
            | (Tok::PrimDouble(a), Tok::PrimDouble(b)) => a == b,
            (Tok::Star(a), Tok::Star(b))
            | (Tok::Proj(a), Tok::Proj(b))
            | (Tok::OpenExpQuote(a), Tok::OpenExpQuote(b))
            | (Tok::OpenTExpQuote(a), Tok::OpenTExpQuote(b)) => a == b,
            (Tok::QVarId(a1, a2), Tok::QVarId(b1, b2))
            | (Tok::QConId(a1, a2), Tok::QConId(b1, b2))
            | (Tok::QVarSym(a1, a2), Tok::QVarSym(b1, b2))
            | (Tok::QConSym(a1, a2), Tok::QConSym(b1, b2))
            | (Tok::LabelVarId(a1, a2), Tok::LabelVarId(b1, b2)) => a1 == b1 && a2 == b2,
            (Tok::Char(a1, a2), Tok::Char(b1, b2)) | (Tok::PrimChar(a1, a2), Tok::PrimChar(b1, b2)) => a1 == b1 && a2 == b2,
            (Tok::String(a1, a2), Tok::String(b1, b2))
            | (Tok::StringMulti(a1, a2), Tok::StringMulti(b1, b2))
            | (Tok::PrimString(a1, a2), Tok::PrimString(b1, b2)) => a1 == b1 && a2 == b2,
            (Tok::Integer(a1, a2), Tok::Integer(b1, b2))
            | (Tok::PrimInt(a1, a2), Tok::PrimInt(b1, b2))
            | (Tok::PrimWord(a1, a2), Tok::PrimWord(b1, b2)) => a1 == b1 && a2 == b2,
            (Tok::PrimIntN(a1, a2, a3), Tok::PrimIntN(b1, b2, b3))
            | (Tok::PrimWordN(a1, a2, a3), Tok::PrimWordN(b1, b2, b3)) => a1 == b1 && a2 == b2 && a3 == b3,
            (Tok::QuasiQuote(a), Tok::QuasiQuote(b)) => a == b,
            (Tok::QQuasiQuote(a), Tok::QQuasiQuote(b)) => a == b,
            _ => false,
        }
    }
}

impl PartialEq for Tok {
    #[inline(always)]
    fn eq(&self, other: &Self) -> bool {
        if std::mem::discriminant(self) != std::mem::discriminant(other) {
            return false;
        }
        if other.has_payload() { self.eq_payload(other) } else { true }
    }
}

pub type Integer = i128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineKind {
    Inline,
    Inlinable,
    NoInline,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
    /// Byte offsets of the token in the source.
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommentKind {
    Line,
    Block,
}

#[derive(Clone, Debug)]
pub struct Comment {
    pub kind: CommentKind,
    /// The full text, including the delimiters (`--`, `{-`, `-}`).
    pub text: String,
    pub span: Span,
    /// Span of the last real token before this comment.
    pub prior_tok: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctx {
    Layout(u32, bool), // offset, generate semicolons
    NoLayout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LexState {
    Zero,
    Bol,
    Layout,
    LayoutDo,
    LayoutIf,
    LayoutLeft,
}

#[derive(Clone, Debug)]
pub struct LexError {
    pub loc: Loc,
    /// The end of the error's span.
    pub end: Loc,
    pub file: u32,
    pub msg: String,
    /// GHC's diagnostic code.
    pub code: u32,
}

/// Haskell's `show` for a character.
pub fn hs_show_char(c: char) -> String {
    match c {
        '\'' => "'\\''".to_string(),
        '"' => "'\"'".to_string(),
        _ => {
            let s = crate::pretty::ppr::show_string(&c.to_string());
            format!("'{}'", &s[1..s.len() - 1])
        }
    }
}

/// The parts of the lexer state that change as tokens are produced, saved
/// and restored for backtracking.
#[derive(Clone)]
pub struct LexerSnapshot {
    pos: usize,
    line: u32,
    col: u32,
    file: u32,
    states: Vec<LexState>,
    ctx: Vec<Ctx>,
    last_tok_lam: bool,
    last_tok_span: Span,
    ncomments: usize,
    nnonfatal: usize,
    pending: Vec<LexError>,
    in_rule_prag: bool,
    alr: Option<Box<Alr>>,
}

/// The state of the alternative layout rule (`AlternativeLayoutRule`).
#[derive(Clone)]
struct Alr {
    pending: Vec<Token>,
    next: Option<Token>,
    last_span: Span,
    ctx: Vec<AlrCtx>,
    expecting: Option<AlrLayout>,
    just_closed_let: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AlrLayout {
    Let,
    Where,
    Of,
    Do,
}

#[derive(Clone, Copy)]
enum AlrCtx {
    /// Contains commas, is a `let`.
    NoLayout(bool, bool),
    Layout(AlrLayout, u32),
}

fn is_alr_open(t: &Tok) -> bool {
    matches!(t, Tok::Case | Tok::If | Tok::Then | Tok::OParen | Tok::OBrack | Tok::OCurly | Tok::OUbxParen)
}

fn is_alr_close(t: &Tok) -> bool {
    matches!(t, Tok::Of | Tok::Then | Tok::Else | Tok::CParen | Tok::CBrack | Tok::CCurly | Tok::CUbxParen)
}

fn alr_contains_commas(t: &Tok) -> bool {
    matches!(t, Tok::OParen | Tok::OBrack | Tok::OCurly | Tok::OUbxParen)
}

pub struct Lexer<'a> {
    pub src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: u32,
    col: u32,
    pub file: u32,
    pub files: Vec<String>,
    states: Vec<LexState>,
    pub ctx: Vec<Ctx>,
    pub exts: ExtSet,
    last_tok_lam: bool,
    pub last_tok_span: Span,
    pub comments: Vec<Comment>,
    /// Errors GHC reports with `addError`: parsing goes on, and the last
    /// error is reported if parsing does not fail later.
    pub nonfatal: Vec<LexError>,
    /// Fatal errors of expressions that may still become patterns (GHC
    /// reports them only once it builds the expression as an expression).
    pub pending: Vec<LexError>,
    /// Lex strings as GHC 9.12.3 and 9.14 do, with only the string rules
    /// in multiline strings and tabs in gaps. Set for GHC 9.14. HLint
    /// 3.10's lexer (GHC 9.12.1) crashes on some multiline strings;
    /// `parse_module` lexes such a file again with this set.
    pub strings_9_12_3: bool,
    in_rule_prag: bool,
    alr: Option<Box<Alr>>,
}

/// Whether a non-ASCII character is a symbol in GHC's lexer.
pub fn is_symbol(c: char) -> bool {
    !c.is_ascii() && uni_class(c) == UniClass::Symbol
}

const IDCHAR_LUT: [bool; 256] = {
    let mut t = [false; 256];
    let mut i = 0;
    while i < 128 {
        let b = i as u8;
        t[i] = b.is_ascii_alphanumeric() || b == b'_' || b == b'\'';
        i += 1;
    }
    t
};

const SYM_LUT: [bool; 256] = {
    let mut t = [false; 256];
    let syms = b"!#$%&*+./<=>?@\\^|-~:";
    let mut i = 0;
    while i < syms.len() {
        t[syms[i] as usize] = true;
        i += 1;
    }
    t
};

/// Return true if all bytes in `s` are ASCII (< 0x80) and contain no `'\t'` or `'\n'`.
/// Uses NEON on aarch64 (16 bytes/iter) and SWAR u64 fallback elsewhere.
#[inline]
fn is_plain_ascii_line(s: &[u8]) -> bool {
    let mut i = 0;
    #[cfg(target_arch = "aarch64")]
    // SAFETY: NEON is always available on aarch64, and `i + 16 <= s.len()` guarantees
    // `s.as_ptr().add(i)` is valid for a 16-byte unaligned read.
    unsafe {
        use std::arch::aarch64::*;
        let tab = vdupq_n_u8(b'\t');
        let nl = vdupq_n_u8(b'\n');
        let hi = vdupq_n_u8(0x80);
        while i + 16 <= s.len() {
            let v = vld1q_u8(s.as_ptr().add(i));
            let bad = vorrq_u8(vorrq_u8(vceqq_u8(v, tab), vceqq_u8(v, nl)), vandq_u8(v, hi));
            if vmaxvq_u8(bad) != 0 {
                return false;
            }
            i += 16;
        }
    }
    while i + 8 <= s.len() {
        let w = u64::from_ne_bytes(s[i..i + 8].try_into().unwrap());
        if (w & 0x8080_8080_8080_8080) != 0 {
            return false;
        }
        let xt = w ^ 0x0909_0909_0909_0909;
        let has_t = xt.wrapping_sub(0x0101_0101_0101_0101) & !xt & 0x8080_8080_8080_8080;
        let xn = w ^ 0x0a0a_0a0a_0a0a_0a0a;
        let has_n = xn.wrapping_sub(0x0101_0101_0101_0101) & !xn & 0x8080_8080_8080_8080;
        if (has_t | has_n) != 0 {
            return false;
        }
        i += 8;
    }
    while i < s.len() {
        let b = s[i];
        if b >= 0x80 || b == b'\t' || b == b'\n' {
            return false;
        }
        i += 1;
    }
    true
}

/// Count consecutive ASCII space (`0x20`) bytes starting at `pos`.
#[inline]
fn count_ascii_spaces(bytes: &[u8], pos: usize) -> usize {
    let s = &bytes[pos..];
    let mut i = 0;
    #[cfg(target_arch = "aarch64")]
    // SAFETY: NEON is always available on aarch64, and `i + 16 <= s.len()` guarantees
    // `s.as_ptr().add(i)` is valid for a 16-byte unaligned read.
    unsafe {
        use std::arch::aarch64::*;
        let sp = vdupq_n_u8(b' ');
        while i + 16 <= s.len() {
            let v = vld1q_u8(s.as_ptr().add(i));
            if vminvq_u8(vceqq_u8(v, sp)) != 0xff {
                break;
            }
            i += 16;
        }
    }
    while i < s.len() && s[i] == b' ' {
        i += 1;
    }
    i
}

/// Scan idchars starting at `p`, returning `(end, all_ascii)`.
#[inline]
fn scan_idchars(bytes: &[u8], src: &str, mut p: usize) -> (usize, bool) {
    let len = bytes.len();
    while p < len {
        let b = bytes[p];
        if IDCHAR_LUT[b as usize] {
            p += 1;
        } else if b < 0x80 {
            return (p, true);
        } else {
            return (scan_idchars_utf8(src, p), false);
        }
    }
    (p, true)
}

#[cold]
fn scan_idchars_utf8(src: &str, mut p: usize) -> usize {
    for ch in src[p..].chars() {
        if is_idchar(ch) {
            p += ch.len_utf8();
        } else {
            break;
        }
    }
    p
}

/// Scan symbol chars starting at `p`, returning `(end, all_ascii)`.
#[inline]
fn scan_symchars(bytes: &[u8], src: &str, mut p: usize) -> (usize, bool) {
    let len = bytes.len();
    while p < len {
        let b = bytes[p];
        if SYM_LUT[b as usize] {
            p += 1;
        } else if b < 0x80 {
            return (p, true);
        } else {
            return (scan_symchars_utf8(src, p), false);
        }
    }
    (p, true)
}

#[cold]
fn scan_symchars_utf8(src: &str, mut p: usize) -> usize {
    for ch in src[p..].chars() {
        if is_symbol_char(ch) {
            p += ch.len_utf8();
        } else {
            break;
        }
    }
    p
}

#[inline]
fn is_symbol_char(c: char) -> bool {
    if c.is_ascii() {
        matches!(
            c,
            '!' | '#' | '$' | '%' | '&' | '*' | '+' | '.' | '/' | '<' | '=' | '>' | '?' | '@' | '\\' | '^' | '|' | '-' | '~' | ':'
        )
    } else {
        uni_class(c) == UniClass::Symbol
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum UniClass {
    Upper,
    Lower,
    IdChar,
    Digit,
    Symbol,
    Space,
    Graphic,
    NonGraphic,
}

fn uni_class(c: char) -> UniClass {
    use GeneralCategory::*;
    match get_general_category(c) {
        UppercaseLetter | TitlecaseLetter => UniClass::Upper,
        LowercaseLetter | OtherLetter => UniClass::Lower,
        ModifierLetter | NonspacingMark => UniClass::IdChar,
        SpacingMark | EnclosingMark => UniClass::Graphic,
        DecimalNumber | LetterNumber | OtherNumber => UniClass::Digit,
        ConnectorPunctuation | DashPunctuation | OtherPunctuation | MathSymbol | CurrencySymbol
        | ModifierSymbol | OtherSymbol => UniClass::Symbol,
        OpenPunctuation | ClosePunctuation | InitialPunctuation | FinalPunctuation => UniClass::Graphic,
        SpaceSeparator => UniClass::Space,
        _ => UniClass::NonGraphic,
    }
}

/// GHC's `adjustChar`: the character Alex sees, with characters outside
/// ASCII replaced by the code of their class. Text read with
/// `alexGetChar` (such as an `OPTIONS_GHC` pragma) keeps these codes.
pub fn squash_char(c: char) -> char {
    if c <= '\x07' {
        return '\0';
    }
    if c.is_ascii() {
        return c;
    }
    match uni_class(c) {
        UniClass::Upper => '\x01',
        UniClass::Lower => '\x02',
        UniClass::Digit => '\x03',
        UniClass::Symbol => '\x04',
        UniClass::Space => '\x05',
        UniClass::Graphic => '\x06',
        UniClass::IdChar => '\x07',
        UniClass::NonGraphic => '\0',
    }
}

#[inline]
pub fn is_large(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_uppercase() } else { uni_class(c) == UniClass::Upper }
}
#[inline]
pub fn is_small(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_lowercase() || c == '_' } else { uni_class(c) == UniClass::Lower }
}
#[inline]
pub fn is_idchar(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphanumeric() || c == '_' || c == '\''
    } else {
        matches!(uni_class(c), UniClass::Upper | UniClass::Lower | UniClass::IdChar | UniClass::Digit)
    }
}
#[inline]
fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

/// Haskell's `isAlphaNum`, used by the whitespace-sensitive operator rules.
fn hs_is_alphanum(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphanumeric()
    } else {
        use GeneralCategory::*;
        matches!(
            get_general_category(c),
            UppercaseLetter | LowercaseLetter | TitlecaseLetter | ModifierLetter | OtherLetter | DecimalNumber
                | LetterNumber | OtherNumber
        )
    }
}

/// `setLineAndFile`: the file name of a line pragma, with each backslash
/// escaping the following character.
fn decode_line_file(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cs = s.chars();
    while let Some(c) = cs.next() {
        if c == '\\' {
            if let Some(d) = cs.next() {
                out.push(d);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// GHC's `advanceSrcLoc`.
fn advance_loc(l: Loc, c: char) -> Loc {
    if c == '\n' {
        Loc::new(l.line + 1, 1)
    } else {
        Loc::new(l.line, advance_col(l.col, c))
    }
}

fn is_double_smart_quote(c: char) -> bool {
    matches!(c, '\u{201C}' | '\u{201D}')
}

fn is_single_smart_quote(c: char) -> bool {
    matches!(c, '\u{2018}' | '\u{2019}')
}

fn is_smart_quote(c: char) -> bool {
    is_double_smart_quote(c) || is_single_smart_quote(c)
}

/// GHC's `$whitechar`, which does not include tabs (they are lexed by a
/// separate rule).
/// The code of the error that stands for a crash of GHC 9.12.1's lexer
/// (`alex rule requiring context was invoked by alexScan`, GHC #25609).
pub const LEXER_CRASH: u32 = u32::MAX;

/// White space between tokens: GHC's `$whitechar` and tabs, which the
/// lexer skips with a warning. Unicode spaces count.
pub fn is_white(c: char) -> bool {
    c == '\t' || is_whitechar(c)
}

/// GHC's `$whitechar`. GHC 9.14 adds tabs (GHC #26415).
pub fn is_whitechar(c: char) -> bool {
    matches!(c, ' ' | '\n' | '\r' | '\x0c' | '\x0b') || (c == '\t' && crate::ghc::is_914()) || (!c.is_ascii() && uni_class(c) == UniClass::Space)
}

/// GHC's `$white_no_nl`: `$whitechar` without newlines.
fn is_white_no_nl(c: char) -> bool {
    c != '\n' && is_whitechar(c)
}

fn is_graphic(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_graphic()
    } else {
        !matches!(uni_class(c), UniClass::NonGraphic | UniClass::Space)
    }
}

#[inline]
fn reserved_word(s: &str, exts: &ExtSet) -> Option<Tok> {
    let b = s.as_bytes();
    if b.len() == 1 {
        return if b[0] == b'_' { Some(Tok::Underscore) } else { None };
    }
    if b.len() < 2 || b.len() > 13 || !b[0].is_ascii_lowercase() {
        return None;
    }
    let t = match s {
        "_" => Tok::Underscore,
        "as" => Tok::As,
        "case" => Tok::Case,
        "class" => Tok::Class,
        "data" => Tok::Data,
        "default" => Tok::Default,
        "deriving" => Tok::Deriving,
        "do" => Tok::Do(None),
        "else" => Tok::Else,
        "hiding" => Tok::Hiding,
        "if" => Tok::If,
        "import" => Tok::Import,
        "in" => Tok::In,
        "infix" => Tok::Infix,
        "infixl" => Tok::Infixl,
        "infixr" => Tok::Infixr,
        "instance" => Tok::Instance,
        "let" => Tok::Let,
        "module" => Tok::Module,
        "newtype" => Tok::Newtype,
        "of" => Tok::Of,
        "qualified" => Tok::Qualified,
        "then" => Tok::Then,
        "type" => Tok::Type,
        "where" => Tok::Where,
        "forall" => Tok::Forall,
        "family" => Tok::Family,
        "role" => Tok::Role,
        "stock" => Tok::Stock,
        "anyclass" => Tok::Anyclass,
        "via" => Tok::Via,
        "unit" => Tok::Unit,
        "dependency" => Tok::Dependency,
        "signature" => Tok::Signature,
        "mdo" if exts.has(Ext::RecursiveDo) => Tok::Mdo(None),
        "pattern" if exts.has(Ext::PatternSynonyms) => Tok::Pattern,
        "static" if exts.has(Ext::StaticPointers) => Tok::Static,
        "group" if exts.has(Ext::TransformListComp) => Tok::Group,
        "by" if exts.has(Ext::TransformListComp) => Tok::By,
        "using" if exts.has(Ext::TransformListComp) => Tok::Using,
        "foreign" if exts.has(Ext::ForeignFunctionInterface) => Tok::Foreign,
        "export" if exts.has(Ext::ForeignFunctionInterface) => Tok::Export,
        "label" if exts.has(Ext::ForeignFunctionInterface) => Tok::Label,
        "dynamic" if exts.has(Ext::ForeignFunctionInterface) => Tok::Dynamic,
        "safe" if exts.has(Ext::ForeignFunctionInterface) => Tok::Safe,
        "interruptible" if exts.has(Ext::InterruptibleFFI) => Tok::Interruptible,
        "unsafe" if exts.has(Ext::ForeignFunctionInterface) => Tok::Unsafe,
        "stdcall" if exts.has(Ext::ForeignFunctionInterface) => Tok::StdCallConv,
        "ccall" if exts.has(Ext::ForeignFunctionInterface) => Tok::CCallConv,
        "capi" if exts.has(Ext::CApiFFI) => Tok::CApiConv,
        "prim" if exts.has(Ext::ForeignFunctionInterface) => Tok::PrimCallConv,
        "javascript" if exts.has(Ext::ForeignFunctionInterface) => Tok::JavaScriptCallConv,
        "rec" if exts.has(Ext::Arrows) || exts.has(Ext::RecursiveDo) => Tok::Rec,
        "proc" if exts.has(Ext::Arrows) => Tok::Proc,
        "splice" if exts.has(Ext::ExplicitLevelImports) => Tok::Splice,
        "quote" if exts.has(Ext::ExplicitLevelImports) => Tok::Quote,
        _ => return None,
    };
    Some(t)
}

fn reserved_sym(s: &str, exts: &ExtSet) -> Option<Tok> {
    let unicode = exts.has(Ext::UnicodeSyntax);
    let t = match s {
        ".." => Tok::DotDot,
        ":" => Tok::Colon,
        "::" => Tok::DColon,
        "=" => Tok::Equal,
        "\\" => Tok::Lam,
        "|" => Tok::Vbar,
        "<-" => Tok::LArrow,
        "->" => Tok::RArrow,
        "=>" => Tok::DArrow,
        "-" if !exts.has(Ext::LexicalNegation) => Tok::Minus,
        "*" if exts.has(Ext::StarIsType) => Tok::Star(false),
        "-<" if exts.has(Ext::Arrows) => Tok::LArrowTail,
        ">-" if exts.has(Ext::Arrows) => Tok::RArrowTail,
        "-<<" if exts.has(Ext::Arrows) => Tok::LLArrowTail,
        ">>-" if exts.has(Ext::Arrows) => Tok::RRArrowTail,
        "∷" if unicode => Tok::DColon,
        "⇒" if unicode => Tok::DArrow,
        "∀" if unicode => Tok::Forall,
        "→" if unicode => Tok::RArrow,
        "←" if unicode => Tok::LArrow,
        "⊸" if unicode => Tok::Lolly,
        "⤙" if unicode && exts.has(Ext::Arrows) => Tok::LArrowTail,
        "⤚" if unicode && exts.has(Ext::Arrows) => Tok::RArrowTail,
        "⤛" if unicode && exts.has(Ext::Arrows) => Tok::LLArrowTail,
        "⤜" if unicode && exts.has(Ext::Arrows) => Tok::RRArrowTail,
        "★" if unicode && exts.has(Ext::StarIsType) => Tok::Star(true),
        _ => return None,
    };
    Some(t)
}

enum PragKind {
    Token(Tok, usize),
    Line(usize),
    Column(usize, u32),
    Comment,
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum OpWs {
    Prefix,
    Suffix,
    TightInfix,
    LooseInfix,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str, file_name: &str, exts: ExtSet) -> Lexer<'a> {
        Lexer {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
            file: 0,
            files: vec![file_name.to_string()],
            states: vec![LexState::Zero, LexState::Bol],
            ctx: Vec::new(),
            exts,
            last_tok_lam: false,
            // GHC's initial previous-token span is a point at (1,1)
            last_tok_span: Span::point(0, Loc::new(1, 1)),
            comments: Vec::new(),
            nonfatal: Vec::new(),
            pending: Vec::new(),
            strings_9_12_3: crate::ghc::is_914(),
            in_rule_prag: false,
            alr: if exts.has(Ext::AlternativeLayoutRule) {
                let l = Loc::new(1, 1);
                Some(Box::new(Alr {
                    pending: Vec::new(),
                    next: None,
                    last_span: Span::point(0, l),
                    ctx: Vec::new(),
                    expecting: None,
                    just_closed_let: false,
                }))
            } else {
                None
            },
        }
    }

    pub fn snapshot(&self) -> LexerSnapshot {
        LexerSnapshot {
            pos: self.pos,
            line: self.line,
            col: self.col,
            file: self.file,
            states: self.states.clone(),
            ctx: self.ctx.clone(),
            last_tok_lam: self.last_tok_lam,
            last_tok_span: self.last_tok_span,
            ncomments: self.comments.len(),
            nnonfatal: self.nonfatal.len(),
            pending: self.pending.clone(),
            in_rule_prag: self.in_rule_prag,
            alr: self.alr.clone(),
        }
    }

    pub fn restore(&mut self, s: LexerSnapshot) {
        self.pos = s.pos;
        self.line = s.line;
        self.col = s.col;
        self.file = s.file;
        self.states = s.states;
        self.ctx = s.ctx;
        self.last_tok_lam = s.last_tok_lam;
        self.last_tok_span = s.last_tok_span;
        self.comments.truncate(s.ncomments);
        self.nonfatal.truncate(s.nnonfatal);
        self.pending = s.pending;
        self.in_rule_prag = s.in_rule_prag;
        self.alr = s.alr;
    }

    #[inline]
    fn loc(&self) -> Loc {
        Loc::new(self.line, self.col)
    }

    #[inline]
    fn char_at(&self, pos: usize) -> Option<char> {
        if pos >= self.bytes.len() {
            return None;
        }
        let b = self.bytes[pos];
        if b < 0x80 { Some(b as char) } else { self.src[pos..].chars().next() }
    }

    #[inline]
    pub fn peek_byte(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    #[inline]
    pub fn peek_nonspace_byte(&self) -> Option<u8> {
        let mut p = self.pos;
        while p < self.bytes.len() && self.bytes[p] == b' ' {
            p += 1;
        }
        self.bytes.get(p).copied()
    }

    fn byte_at(&self, pos: usize) -> u8 {
        if pos < self.bytes.len() { self.bytes[pos] } else { 0 }
    }

    /// Advance over one character, updating the location.
    #[inline]
    fn bump(&mut self) -> Option<char> {
        let c = self.char_at(self.pos)?;
        self.pos += c.len_utf8();
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col = advance_col(self.col, c);
        }
        Some(c)
    }

    fn bump_n(&mut self, nbytes: usize) {
        let end = self.pos + nbytes;
        while self.pos < end {
            self.bump();
        }
    }

    fn span_from(&self, start: Loc) -> Span {
        Span::new(self.file, start, self.loc())
    }

    fn err<T>(&self, loc: Loc, msg: impl Into<String>) -> Result<T, LexError> {
        Err(LexError { loc, end: loc, file: self.file, msg: msg.into(), code: 21231 })
    }

    /// GHC's `reportLexError` at a character: from `loc` to `end`, where
    /// the lexer got stuck on `c`. A NUL is how GHC sees bad UTF-8.
    fn char_err<T>(&self, loc: Loc, end: Loc, c: char) -> Result<T, LexError> {
        if c == '\0' {
            return self.err_code(end, end, 21231, "lexical error (UTF-8 decoding error)");
        }
        self.err_code(loc, end, 21231, format!("lexical error at character {}", hs_show_char(c)))
    }

    fn err_code<T>(&self, loc: Loc, end: Loc, code: u32, msg: impl Into<String>) -> Result<T, LexError> {
        Err(LexError { loc, end, file: self.file, msg: msg.into(), code })
    }

    /// A non-fatal error over the token from `start` to here.
    fn add_error(&mut self, start: Loc, code: u32, msg: &str) {
        let e = LexError { loc: start, end: self.loc(), file: self.file, msg: msg.to_string(), code };
        self.nonfatal.push(e);
    }

    /// GHC's `PsErrUnicodeCharLooksLike`.
    fn smart_quote_error<T>(&self, c: char, at: Loc) -> Result<T, LexError> {
        let (ch, name) = if is_single_smart_quote(c) { ('\'', "Single Quote") } else { ('"', "Quotation Mark") };
        let msg = format!(
            "Unicode character '{}' ({}) looks like '{}' ({}), but it is not",
            c,
            hs_show_char(c),
            ch,
            name
        );
        self.err_code(at, at, 31623, msg)
    }


    /// GHC's `reportLexError` for a token that does not lex: from the start
    /// of the token to where lexing failed, naming the character there.
    fn lex_fail<T>(&self, start: Loc) -> Result<T, LexError> {
        let here = self.loc();
        match self.char_at(self.pos) {
            None => self.err_code(start, here, 21231, "lexical error at end of input"),
            Some(c) => self.char_err(start, here, c),
        }
    }

    fn top_state(&self) -> LexState {
        *self.states.last().unwrap_or(&LexState::Zero)
    }

    fn push_state(&mut self, s: LexState) {
        self.states.push(s);
    }

    fn pop_state(&mut self) {
        self.states.pop();
    }

    /// Pop the current layout context, for the parser's `parse-error(t)`
    /// rule. Returns false if the current context is not implicit.
    pub fn pop_context(&mut self) -> bool {
        self.ctx.pop().is_some()
    }

    pub fn in_implicit_layout(&self) -> bool {
        matches!(self.ctx.last(), Some(Ctx::Layout(..)))
    }

    /// Push a layout context (used by the parser when it must open a block
    /// by hand, as GHC does with `pushModuleContext`).
    pub fn push_layout_state(&mut self) {
        self.push_state(LexState::Layout);
    }

    pub fn push_ctx(&mut self, c: Ctx) {
        self.ctx.push(c)
    }

    pub fn pop_ctx_raw(&mut self) {
        self.ctx.pop();
    }

    fn get_offside(&self) -> (std::cmp::Ordering, bool) {
        let offs = self.col;
        match self.ctx.last() {
            Some(Ctx::Layout(n, gen_semic)) => (offs.cmp(n), *gen_semic),
            _ => (std::cmp::Ordering::Greater, false),
        }
    }

    fn preceded_by_closing_token(&self, pos: usize) -> bool {
        if pos == 0 {
            return false;
        }
        // previous char
        let prev = self.src[..pos].chars().next_back().unwrap_or('\n');
        match prev {
            '}' => {
                // decodePrevNChars 1 buf /= "-": the char before '}' is not '-'
                let before = &self.src[..pos - 1];
                before.chars().next_back() != Some('-')
            }
            ')' | ']' | '"' | '\'' | '_' | '⟧' | '⦈' => true,
            c => hs_is_alphanum(c),
        }
    }

    fn followed_by_opening_token(&self, pos: usize) -> bool {
        match self.char_at(pos) {
            None => false,
            Some('{') => self.byte_at(pos + 1) != b'-',
            Some('(') | Some('[') | Some('"') | Some('\'') | Some('_') | Some('⟦') | Some('⦇') => true,
            Some(c) => hs_is_alphanum(c),
        }
    }

    fn op_ws(&self, start: usize, end: usize) -> OpWs {
        match (self.preceded_by_closing_token(start), self.followed_by_opening_token(end)) {
            (false, true) => OpWs::Prefix,
            (true, false) => OpWs::Suffix,
            (true, true) => OpWs::TightInfix,
            (false, false) => OpWs::LooseInfix,
        }
    }

    fn make(&mut self, tok: Tok, start: Loc, start_byte: usize) -> Token {
        let span = self.span_from(start);
        self.last_tok_lam = tok == Tok::Lam;
        let t = Token { tok, span, start: start_byte as u32, end: self.pos as u32 };
        self.last_tok_span = span;
        t
    }

    fn virt(&mut self, tok: Tok) -> Token {
        self.last_tok_lam = false;
        let l = self.loc();
        Token { tok, span: Span::point(self.file, l), start: self.pos as u32, end: self.pos as u32 }
    }

    fn maybe_layout(&mut self, t: &Tok) {
        if self.exts.has(Ext::AlternativeLayoutRule) {
            return;
        }
        match t {
            Tok::Do(_) | Tok::Mdo(_) => self.push_state(LexState::LayoutDo),
            Tok::Of | Tok::Lcase | Tok::Lcases | Tok::Let | Tok::Where | Tok::Rec => {
                self.push_state(LexState::Layout)
            }
            Tok::If => self.push_state(LexState::LayoutIf),
            _ => {}
        }
    }

    /// Skip whitespace and comments. Returns Ok(true) if a newline was
    /// crossed while in state 0 (which begins the `bol` state).
    #[inline]
    fn advance_line_bytes(&mut self, len: usize) {
        if len == 0 {
            return;
        }
        if is_plain_ascii_line(&self.bytes[self.pos..self.pos + len]) {
            self.pos += len;
            self.col += len as u32;
        } else {
            self.bump_n(len);
        }
    }

    fn skip_white_and_comments(&mut self) -> Result<(), LexError> {
        loop {
            if self.pos >= self.bytes.len() {
                return Ok(());
            }
            let b = self.bytes[self.pos];
            if b == b' ' {
                let n = count_ascii_spaces(self.bytes, self.pos);
                self.pos += n;
                self.col += n as u32;
                continue;
            }
            if b == b'\n' {
                self.pos += 1;
                self.line += 1;
                self.col = 1;
                if self.top_state() == LexState::Zero {
                    self.push_state(LexState::Bol);
                }
                continue;
            }
            if b == b'\t' {
                self.pos += 1;
                self.col = advance_col(self.col, '\t');
                continue;
            }
            if b < 0x80 {
                if matches!(b, b'\r' | 0x0c | 0x0b) {
                    self.pos += 1;
                    self.col += 1;
                    continue;
                }
                if b != b'-' && b != b'{' && b != b'#' {
                    return Ok(());
                }
            } else {
                let c = self.char_at(self.pos).unwrap();
                if is_white_no_nl(c) {
                    self.bump();
                    continue;
                }
                return Ok(());
            }
            let c = b as char;
            if c == '-' && self.byte_at(self.pos + 1) == b'-' && self.is_line_comment() {
                self.lex_line_comment();
                continue;
            }
            if c == '{' && self.byte_at(self.pos + 1) == b'-' {
                if self.byte_at(self.pos + 2) != b'#' {
                    self.lex_nested_comment(2)?;
                    continue;
                }
                match self.classify_pragma() {
                    PragKind::Line(end) => {
                        self.do_line_pragma(end)?;
                        continue;
                    }
                    PragKind::Column(end, n) if self.top_state() == LexState::Zero => {
                        self.bump_n(end - self.pos);
                        self.col = n;
                        continue;
                    }
                    PragKind::Comment if self.top_state() == LexState::Zero => {
                        self.lex_nested_comment(3)?;
                        continue;
                    }
                    _ => return Ok(()),
                }
            }
            // `#!` lines and `# line` pragmas at the beginning of a line
            if c == '#' && self.col == 1 {
                if self.top_state() == LexState::Bol
                    || matches!(self.top_state(), LexState::Layout | LexState::LayoutDo | LexState::LayoutIf)
                {
                    let layout = self.top_state() != LexState::Bol;
                    if self.try_hash_line(layout)? {
                        continue;
                    }
                }
            }
            return Ok(());
        }
    }

    /// At "--": decide whether this is a line comment (not an operator).
    fn is_line_comment(&self) -> bool {
        let mut p = self.pos + 2;
        while self.byte_at(p) == b'-' {
            p += 1;
        }
        match self.char_at(p) {
            None => true,
            Some('\n') => true,
            Some(c) => !is_symbol_char(c),
        }
    }

    fn lex_line_comment(&mut self) {
        let start = self.loc();
        let sb = self.pos;
        let len = memchr::memchr(b'\n', &self.bytes[self.pos..]).unwrap_or(self.bytes.len() - self.pos);
        self.advance_line_bytes(len);
        let text = self.src[sb..self.pos].to_string();
        let span = self.span_from(start);
        self.comments.push(Comment { kind: CommentKind::Line, text, span, prior_tok: self.last_tok_span });
    }

    /// Lex a nested comment starting at the current position, whose opening
    /// is `open_len` bytes long.
    fn lex_nested_comment(&mut self, open_len: usize) -> Result<(), LexError> {
        let start = self.loc();
        let sb = self.pos;
        self.pos += open_len;
        self.col += open_len as u32;
        let mut depth = 1;
        loop {
            let rest = &self.bytes[self.pos..];
            let Some(off) = memchr::memchr3(b'{', b'-', b'\n', rest) else {
                self.advance_line_bytes(rest.len());
                return self.err_code(start, self.loc(), 21231, "unterminated `{-' at end of input");
            };
            self.advance_line_bytes(off);
            let b = self.bytes[self.pos];
            if b == b'\n' {
                self.pos += 1;
                self.line += 1;
                self.col = 1;
            } else if b == b'-' && self.byte_at(self.pos + 1) == b'}' {
                self.pos += 2;
                self.col += 2;
                depth -= 1;
                if depth == 0 {
                    break;
                }
            } else if b == b'{' && self.byte_at(self.pos + 1) == b'-' {
                self.pos += 2;
                self.col += 2;
                depth += 1;
            } else {
                self.pos += 1;
                self.col += 1;
            }
        }
        let text = self.src[sb..self.pos].to_string();
        let span = self.span_from(start);
        self.comments.push(Comment { kind: CommentKind::Block, text, span, prior_tok: self.last_tok_span });
        Ok(())
    }

    /// `# line` pragmas, `#!` and `#pragma` lines at the start of a line.
    /// A `#` at the start of a line. In the `bol` state GHC skips `#!` and
    /// `#pragma` lines, and reads `#line` or `#` and a digit as a line
    /// pragma; in the layout states any `#` (or `#line`) starts one.
    fn try_hash_line(&mut self, layout: bool) -> Result<bool, LexError> {
        let rest = &self.src[self.pos..];
        let line_end = rest.find('\n').map(|i| self.pos + i).unwrap_or(self.src.len());
        let line = &self.src[self.pos..line_end];
        let skip_line = |lx: &mut Self| {
            if line_end < lx.src.len() {
                lx.bump_n(line_end + 1 - lx.pos);
            } else {
                lx.bump_n(line_end - lx.pos);
            }
        };
        if !layout && (line.starts_with("#!") || line.starts_with("#pragma")) {
            // `.* \n`: only a whole line
            if line_end < self.src.len() {
                skip_line(self);
                return Ok(true);
            }
            return Ok(false);
        }
        let prefix = if line.starts_with("#line") { 5 } else { 1 };
        if !layout && prefix == 1 && !line[1..].starts_with(|c: char| c.is_ascii_digit()) {
            return Ok(false);
        }
        // `line_prag1`: `@decimal $white_no_nl+ \" [$graphic \ ]* \"`
        self.bump_n(prefix);
        while let Some(c) = self.char_at(self.pos).filter(|c| *c == '\t' || is_white_no_nl(*c)) {
            self.bump_n(c.len_utf8());
        }
        let ds = self.pos;
        let mut r = ds;
        while self.byte_at(r).is_ascii_digit() {
            r += 1;
        }
        let digits_end = r;
        while let Some(c) = self.char_at(r).filter(|c| is_white_no_nl(*c)) {
            r += c.len_utf8();
        }
        let mut quoted = None;
        if r > digits_end && digits_end > ds && self.byte_at(r) == b'"' {
            let fs = r + 1;
            let mut q = fs;
            let mut last = None;
            while let Some(c) = self.char_at(q) {
                if c == '"' {
                    last = Some(q);
                } else if !(is_graphic(c) || c == ' ') {
                    break;
                }
                q += c.len_utf8();
            }
            quoted = last.map(|e| (fs, e));
        }
        let Some((fs, fe)) = quoted else {
            // `failLinePrag1`
            let here = self.loc();
            return match self.char_at(self.pos) {
                None => self.err_code(here, here, 21231, "lexical error in pragma at end of input"),
                Some('\0') => self.err_code(here, here, 21231, "lexical error in pragma (UTF-8 decoding error)"),
                Some(c) => self.err_code(here, here, 21231, format!("lexical error in pragma at character {}", hs_show_char(c))),
            };
        };
        let n: u32 = self.src[ds..digits_end].parse().unwrap_or(1);
        let fname = decode_line_file(&self.src[fs..fe]);
        // `line_prag1a`: the rest of the line is ignored
        skip_line(self);
        self.set_line_and_file(n, &fname);
        Ok(true)
    }

    fn set_line_and_file(&mut self, line: u32, fname: &str) {
        // The line number applies to the line after the pragma.
        self.line = line;
        self.col = 1;
        let idx = match self.files.iter().position(|f| f == fname) {
            Some(i) => i,
            None => {
                self.files.push(fname.to_string());
                self.files.len() - 1
            }
        };
        self.file = idx as u32;
    }

    /// Produce the next token for the parser.
    pub fn next_token(&mut self) -> Result<Token, LexError> {
        if self.alr.is_some() {
            return self.lex_token_alr();
        }
        self.lex_token()
    }

    /// `lexTokenAlr`
    fn lex_token_alr(&mut self) -> Result<Token, LexError> {
        let pending = {
            let a = self.alr.as_mut().unwrap();
            if a.pending.is_empty() {
                None
            } else {
                Some(a.pending.remove(0))
            }
        };
        let t = match pending {
            Some(t) => t,
            None => {
                let next = self.alr.as_mut().unwrap().next.take();
                let t = match next {
                    Some(t) => t,
                    None => self.lex_token()?,
                };
                self.alr_token(t)
            }
        };
        let a = self.alr.as_mut().unwrap();
        a.last_span = t.span;
        let exp = match t.tok {
            Tok::Where => Some(AlrLayout::Where),
            Tok::Let => Some(AlrLayout::Let),
            Tok::Of | Tok::Lcase | Tok::Lcases => Some(AlrLayout::Of),
            Tok::Do(_) | Tok::Mdo(_) | Tok::Rec => Some(AlrLayout::Do),
            _ => None,
        };
        if exp.is_some() {
            a.expecting = exp;
        }
        Ok(t)
    }

    /// `alternativeLayoutRuleToken`
    fn alr_token(&mut self, t: Token) -> Token {
        let transitional = self.exts.has(Ext::AlternativeLayoutRuleTransitional);
        let a = self.alr.as_mut().unwrap();
        let just_closed_let = a.just_closed_let;
        a.just_closed_let = false;
        let last = a.last_span;
        let this_col = t.span.sc;
        let new_line = t.span.sl > last.el;
        let tstart = t.start;
        let virt_at = move |tok: Tok, s: Span| Token { tok, span: s, start: tstart, end: tstart };
        let this_point = Span::point(t.span.file, Loc::new(t.span.sl, t.span.sc));
        if let (Tok::OCurly, Some(layout)) = (&t.tok, a.expecting) {
            a.expecting = None;
            a.ctx.push(AlrCtx::NoLayout(true, layout == AlrLayout::Let));
            return t;
        }
        if let Some(exp) = a.expecting {
            a.expecting = None;
            match a.ctx.last() {
                Some(AlrCtx::Layout(_, col)) if !(this_col > *col || (this_col == *col && exp == AlrLayout::Do)) => {
                    a.pending = vec![virt_at(Tok::VCCurly, last)];
                    a.next = Some(t);
                    return virt_at(Tok::VOCurly, last);
                }
                _ => {
                    a.ctx.push(AlrCtx::Layout(exp, this_col));
                    let s = t.span;
                    a.next = Some(t);
                    return virt_at(Tok::VOCurly, s);
                }
            }
        }
        let top = a.ctx.last().copied();
        match (&t.tok, top) {
            (Tok::Eof, Some(AlrCtx::Layout(..))) => {
                a.ctx.pop();
                let s = t.span;
                a.next = Some(t);
                return virt_at(Tok::VCCurly, s);
            }
            (Tok::Eof, _) => return t,
            (Tok::In, _) if just_closed_let => return t,
            (Tok::In, Some(AlrCtx::Layout(AlrLayout::Let, _))) if new_line => {
                a.ctx.pop();
                let s = t.span;
                a.pending = vec![t];
                return virt_at(Tok::VCCurly, s);
            }
            (Tok::Where | Tok::Vbar, Some(AlrCtx::Layout(_, col))) if new_line && this_col == col && transitional => {
                a.ctx.pop();
                a.next = Some(t);
                return virt_at(Tok::VCCurly, last);
            }
            (_, Some(AlrCtx::Layout(_, col))) if new_line && this_col == col => {
                a.next = Some(t);
                return virt_at(Tok::Semi, this_point);
            }
            (_, Some(AlrCtx::Layout(_, col))) if new_line && this_col < col => {
                a.ctx.pop();
                a.next = Some(t);
                return virt_at(Tok::VCCurly, last);
            }
            _ => {}
        }
        if is_alr_close(&t.tok) {
            match top {
                Some(AlrCtx::Layout(..)) => {
                    a.ctx.pop();
                    let s = t.span;
                    a.next = Some(t);
                    return virt_at(Tok::VCCurly, s);
                }
                Some(AlrCtx::NoLayout(_, is_let)) => {
                    a.ctx.pop();
                    if is_alr_open(&t.tok) {
                        a.ctx.push(AlrCtx::NoLayout(alr_contains_commas(&t.tok), false));
                    }
                    if is_let {
                        a.just_closed_let = true;
                    }
                    return t;
                }
                None => {
                    if is_alr_open(&t.tok) {
                        a.ctx.push(AlrCtx::NoLayout(alr_contains_commas(&t.tok), false));
                    }
                    return t;
                }
            }
        }
        if is_alr_open(&t.tok) {
            a.ctx.push(AlrCtx::NoLayout(alr_contains_commas(&t.tok), false));
            return t;
        }
        match (&t.tok, top) {
            (Tok::In, Some(AlrCtx::Layout(AlrLayout::Let, _))) => {
                a.ctx.pop();
                let s = t.span;
                a.pending = vec![t];
                virt_at(Tok::VCCurly, s)
            }
            (Tok::In, Some(AlrCtx::Layout(..))) => {
                a.ctx.pop();
                let s = t.span;
                a.next = Some(t);
                virt_at(Tok::VCCurly, s)
            }
            (Tok::Comma, Some(AlrCtx::Layout(..))) if {
                let n = a.ctx.len();
                a.ctx[..n - 1].iter().rev().find_map(|c| if let AlrCtx::NoLayout(b, _) = c { Some(*b) } else { None }).unwrap_or(false)
            } => {
                a.ctx.pop();
                let s = t.span;
                a.next = Some(t);
                virt_at(Tok::VCCurly, s)
            }
            (Tok::Where, Some(AlrCtx::Layout(AlrLayout::Do, _))) => {
                a.ctx.pop();
                let s = t.span;
                a.pending = vec![t];
                virt_at(Tok::VCCurly, s)
            }
            _ => t,
        }
    }

    fn lex_token(&mut self) -> Result<Token, LexError> {
        loop {
            match self.top_state() {
                LexState::Bol => {
                    self.skip_white_and_comments()?;
                    // the smart quote rule matches a character, which beats
                    // the empty match of `do_bol`
                    if let Some(c) = self.char_at(self.pos).filter(|c| is_smart_quote(*c)) {
                        let here = self.loc();
                        return self.smart_quote_error(c, here);
                    }
                    if self.pos >= self.bytes.len() {
                        // EOF in bol: do_bol at eof compares column; GHC
                        // treats EOF via alexEOF before do_bol? The `()`
                        // rule is tried first, so offside processing
                        // happens at EOF too.
                    }
                    // do_bol
                    let (ord, gen_semic) = if self.pos >= self.bytes.len() {
                        // At EOF the column is that of the end position.
                        self.get_offside()
                    } else {
                        self.get_offside()
                    };
                    match ord {
                        std::cmp::Ordering::Less => {
                            self.ctx.pop();
                            return Ok(self.virt(Tok::VCCurly));
                        }
                        std::cmp::Ordering::Equal if gen_semic => {
                            self.pop_state();
                            return Ok(self.virt(Tok::Semi));
                        }
                        _ => {
                            self.pop_state();
                            continue;
                        }
                    }
                }
                LexState::Layout | LexState::LayoutDo | LexState::LayoutIf => {
                    self.skip_white_and_comments()?;
                    if let Some(c) = self.char_at(self.pos).filter(|c| is_smart_quote(*c)) {
                        let here = self.loc();
                        return self.smart_quote_error(c, here);
                    }
                    let st = self.top_state();
                    if self.byte_at(self.pos) == b'{' && self.byte_at(self.pos + 1) != b'-' {
                        // hopefully_open_brace
                        let relaxed = self.exts.has(Ext::RelaxedLayout);
                        let offset = self.col;
                        let ok = relaxed
                            || match self.ctx.last() {
                                Some(Ctx::Layout(prev, _)) => *prev < offset,
                                _ => true,
                            };
                        if !ok {
                            let l = self.loc();
                            return self.err_code(l, Loc::new(l.line, l.col + 1), 16849, "Missing block");
                        }
                        self.pop_state();
                        let start = self.loc();
                        let sb = self.pos;
                        self.bump();
                        self.ctx.push(Ctx::NoLayout);
                        return Ok(self.make(Tok::OCurly, start, sb));
                    }
                    if st == LexState::LayoutIf {
                        if self.byte_at(self.pos) == b'|' {
                            let next = self.char_at(self.pos + 1);
                            let not_sym = match next {
                                Some(c) => !"!#$%&*+./<=>?@\\^|-~".contains(c),
                                None => true,
                            };
                            if not_sym {
                                // new_layout_context True dontGenerateSemic ITvbar
                                self.pop_state();
                                let start = self.loc();
                                let sb = self.pos;
                                self.bump();
                                let offset = start.col;
                                self.new_layout_context(true, false, offset);
                                return Ok(self.make(Tok::Vbar, start, sb));
                            }
                        }
                        self.pop_state();
                        continue;
                    }
                    // new_layout_context
                    let strict = st == LexState::Layout;
                    self.pop_state();
                    let offset = self.col;
                    let t = self.virt(Tok::VOCurly);
                    self.new_layout_context(strict, true, offset);
                    return Ok(t);
                }
                LexState::LayoutLeft => {
                    self.pop_state();
                    self.push_state(LexState::Bol);
                    return Ok(self.virt(Tok::VCCurly));
                }
                LexState::Zero => {
                    self.skip_white_and_comments()?;
                    if self.top_state() != LexState::Zero {
                        continue;
                    }
                    return self.lex_token0();
                }
            }
        }
    }

    fn new_layout_context(&mut self, strict: bool, gen_semic: bool, offset: u32) {
        let nondecreasing = self.exts.has(Ext::NondecreasingIndentation);
        let strict2 = strict || !nondecreasing;
        match self.ctx.last() {
            Some(Ctx::Layout(prev, _)) if (strict2 && *prev >= offset) || (!strict2 && *prev > offset) => {
                self.push_state(LexState::LayoutLeft);
            }
            _ => {
                self.ctx.push(Ctx::Layout(offset, gen_semic));
            }
        }
    }

    fn lex_token0(&mut self) -> Result<Token, LexError> {
        let start = self.loc();
        let sb = self.pos;
        if self.pos >= self.bytes.len() {
            let span = Span::point(self.file, start);
            return Ok(Token { tok: Tok::Eof, span, start: sb as u32, end: sb as u32 });
        }
        let b = self.bytes[self.pos];
        // Fast ASCII single-byte dispatch for the ~90% most common tokens.
        match b {
            b'a'..=b'z' | b'A'..=b'Z' => return self.lex_ident(start, sb),
            b'0'..=b'9' => return self.lex_number(start, sb, false),
            b')' => { self.pos += 1; self.col += 1; return Ok(self.make(Tok::CParen, start, sb)); }
            b',' => { self.pos += 1; self.col += 1; return Ok(self.make(Tok::Comma, start, sb)); }
            b';' => { self.pos += 1; self.col += 1; return Ok(self.make(Tok::Semi, start, sb)); }
            b']' => { self.pos += 1; self.col += 1; return Ok(self.make(Tok::CBrack, start, sb)); }
            b'`' => { self.pos += 1; self.col += 1; return Ok(self.make(Tok::Backquote, start, sb)); }
            b'}' => { self.pos += 1; self.col += 1; self.ctx.pop(); return Ok(self.make(Tok::CCurly, start, sb)); }
            b'"' => return self.lex_string(start, sb),
            b'\'' => return self.lex_quote(start, sb),
            b'!' | b'$' | b'%' | b'&' | b'*' | b'+' | b'.' | b'/' | b'<' | b'=' | b'>' | b'@' | b'\\' | b'^' | b'~' | b':' => {
                return self.lex_symbol(start, sb);
            }
            _ => {}
        }
        let c = if b < 0x80 { b as char } else { self.char_at(self.pos).unwrap() };
        let exts = self.exts;

        // Pragmas
        if c == '{' && self.byte_at(self.pos + 1) == b'-' && self.byte_at(self.pos + 2) == b'#' {
            return self.lex_pragma(start, sb);
        }
        if c == '#' && self.byte_at(self.pos + 1) == b'-' && self.byte_at(self.pos + 2) == b'}' {
            self.bump_n(3);
            self.in_rule_prag = false;
            return Ok(self.make(Tok::ClosePrag, start, sb));
        }

        // TH quotes
        if c == '[' {
            let rest = &self.src[self.pos..];
            if rest.starts_with("[||") {
                self.bump_n(3);
                return Ok(self.make(Tok::OpenTExpQuote(false), start, sb));
            }
            if rest.starts_with("[|") {
                self.bump_n(2);
                return Ok(self.make(Tok::OpenExpQuote(false), start, sb));
            }
            if exts.has(Ext::TemplateHaskellQuotes) {
                if rest.starts_with("[e||") {
                    self.bump_n(4);
                    return Ok(self.make(Tok::OpenTExpQuote(true), start, sb));
                }
                if rest.starts_with("[e|") {
                    self.bump_n(3);
                    return Ok(self.make(Tok::OpenExpQuote(true), start, sb));
                }
                if rest.starts_with("[p|") {
                    self.bump_n(3);
                    return Ok(self.make(Tok::OpenPatQuote, start, sb));
                }
                if rest.starts_with("[d|") {
                    self.bump_n(3);
                    let t = self.make(Tok::OpenDecQuote, start, sb);
                    self.push_state(LexState::Layout);
                    return Ok(t);
                }
                if rest.starts_with("[t|") {
                    self.bump_n(3);
                    return Ok(self.make(Tok::OpenTypQuote, start, sb));
                }
            }
            if exts.has(Ext::QuasiQuotes) {
                if let Some(t) = self.try_quasiquote(start, sb)? {
                    return Ok(t);
                }
            }
        }
        if c == '|' {
            let rest = &self.src[self.pos..];
            if rest.starts_with("||]") {
                // "||]" vs operator "||": the TH close takes precedence only
                // by longest match; "||]" is 3 chars, varsym "||" is 2.
                self.bump_n(3);
                return Ok(self.make(Tok::CloseTExpQuote, start, sb));
            }
            if rest.starts_with("|]") {
                self.bump_n(2);
                return Ok(self.make(Tok::CloseQuote, start, sb));
            }
            if exts.has(Ext::Arrows) && rest.starts_with("|)") {
                self.bump_n(2);
                return Ok(self.make(Tok::CParenBar, start, sb));
            }
        }
        if c == '(' && exts.has(Ext::Arrows) && self.byte_at(self.pos + 1) == b'|' {
            let next = self.char_at(self.pos + 2);
            let not_sym = match next {
                Some(c) => !"!#$%&*+./<=>?@\\^|-~".contains(c),
                None => true,
            };
            if not_sym {
                self.bump_n(2);
                return Ok(self.make(Tok::OParenBar, start, sb));
            }
        }
        if !c.is_ascii() && exts.has(Ext::UnicodeSyntax) {
            match c {
                '⟦' if exts.has(Ext::TemplateHaskellQuotes) => {
                    self.bump();
                    return Ok(self.make(Tok::OpenExpQuote(false), start, sb));
                }
                '⟧' if exts.has(Ext::TemplateHaskellQuotes) => {
                    self.bump();
                    return Ok(self.make(Tok::CloseQuote, start, sb));
                }
                '⦇' if exts.has(Ext::Arrows) => {
                    self.bump();
                    return Ok(self.make(Tok::OParenBar, start, sb));
                }
                '⦈' if exts.has(Ext::Arrows) => {
                    self.bump();
                    return Ok(self.make(Tok::CParenBar, start, sb));
                }
                _ => {}
            }
        }

        // Implicit parameters
        if c == '?' && exts.has(Ext::ImplicitParams) {
            if let Some(n) = self.char_at(self.pos + 1) {
                if is_small(n) {
                    // ?varid: but only if the longest match is not an operator
                    let mut p = self.pos + 1;
                    while let Some(ch) = self.char_at(p) {
                        if is_idchar(ch) {
                            p += ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    let name = self.src[self.pos + 1..p].to_string();
                    self.bump_n(p - self.pos);
                    return Ok(self.make(Tok::DupIpVarId(Str::from(name)), start, sb));
                }
            }
        }
        // Overloaded labels
        if c == '#' && exts.has(Ext::OverloadedLabels) {
            if let Some(n) = self.char_at(self.pos + 1) {
                if is_idchar(n) {
                    let mut p = self.pos + 1;
                    while let Some(ch) = self.char_at(p) {
                        if is_idchar(ch) {
                            p += ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    // Only if this is the longest match vs. an operator
                    let name = self.src[self.pos + 1..p].to_string();
                    self.bump_n(p - self.pos);
                    return Ok(self.make(Tok::LabelVarId(Str::from(name.clone()), Str::from(name)), start, sb));
                }
                if n == '"' {
                    // #"string" label
                    let save = self.snapshot();
                    self.bump();
                    self.bump();
                    match self.lex_string_body() {
                        Ok(Some((s, _))) => {
                            let src = Str::from(&self.src[sb + 1..self.pos]);
                            return Ok(self.make(Tok::LabelVarId(src, Str::from(s)), start, sb));
                        }
                        _ => self.restore(save),
                    }
                }
            }
        }
        // Unboxed parens
        if exts.has(Ext::UnboxedTuples) || exts.has(Ext::UnboxedSums) {
            if c == '(' && self.byte_at(self.pos + 1) == b'#' {
                // "(#" but not "(##)" style operator sections? GHC: "(#" token
                // always when UnboxedParens.
                self.bump_n(2);
                return Ok(self.make(Tok::OUbxParen, start, sb));
            }
            if c == '#' && self.byte_at(self.pos + 1) == b')' {
                self.bump_n(2);
                return Ok(self.make(Tok::CUbxParen, start, sb));
            }
        }

        match c {
            '(' => {
                self.bump();
                return Ok(self.make(Tok::OParen, start, sb));
            }
            ')' => {
                self.bump();
                return Ok(self.make(Tok::CParen, start, sb));
            }
            '[' => {
                self.bump();
                return Ok(self.make(Tok::OBrack, start, sb));
            }
            ']' => {
                self.bump();
                return Ok(self.make(Tok::CBrack, start, sb));
            }
            ',' => {
                self.bump();
                return Ok(self.make(Tok::Comma, start, sb));
            }
            ';' => {
                self.bump();
                return Ok(self.make(Tok::Semi, start, sb));
            }
            '`' => {
                self.bump();
                return Ok(self.make(Tok::Backquote, start, sb));
            }
            '{' => {
                self.bump();
                self.ctx.push(Ctx::NoLayout);
                return Ok(self.make(Tok::OCurly, start, sb));
            }
            '}' => {
                self.bump();
                self.ctx.pop();
                return Ok(self.make(Tok::CCurly, start, sb));
            }
            _ => {}
        }

        // A floating literal may start with numeric spacers (`@numspc
        // @decimal ...`), which wins over an identifier when longer.
        if c == '_' {
            if let Some(end) = self.leading_numspc_float(self.pos) {
                let mut q = self.pos + 1;
                while let Some(ch) = self.char_at(q) {
                    if is_idchar(ch) {
                        q += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if end > q {
                    let src = Str::from(&self.src[self.pos..end]);
                    self.bump_n(end - self.pos);
                    if !exts.has(Ext::NumericUnderscores) {
                        self.add_error(start, 62330, "Illegal underscores in floating literals");
                    }
                    return Ok(self.make(Tok::Rational(src), start, sb));
                }
            }
        }

        // Identifiers (possibly qualified)
        if is_large(c) || is_small(c) {
            return self.lex_ident(start, sb);
        }

        // Numbers
        if is_digit(c) {
            return self.lex_number(start, sb, false);
        }
        if c == '-' {
            if let Some(d) = self.char_at(self.pos + 1) {
                if is_digit(d) && !self.preceded_by_closing_token(self.pos) {
                    let neg_lit_ok = exts.has(Ext::NegativeLiterals) || exts.has(Ext::LexicalNegation);
                    let neg_hash_ok = exts.has(Ext::MagicHash) || exts.has(Ext::ExtendedLiterals);
                    if neg_lit_ok || neg_hash_ok {
                        let save = self.snapshot();
                        let r = self.lex_number(start, sb, true)?;
                        // Only accept if allowed for this literal kind
                        let ok = match &r.tok {
                            Tok::Integer(..) | Tok::Rational(..) => neg_lit_ok,
                            Tok::PrimInt(..) | Tok::PrimFloat(..) | Tok::PrimDouble(..) => exts.has(Ext::MagicHash),
                            Tok::PrimIntN(..) | Tok::PrimWordN(..) => exts.has(Ext::ExtendedLiterals),
                            Tok::PrimWord(..) => false,
                            _ => false,
                        };
                        if ok {
                            return Ok(r);
                        }
                        self.restore(save);
                    }
                }
            }
        }

        // Strings and chars
        if c == '"' {
            return self.lex_string(start, sb);
        }
        if c == '\'' {
            return self.lex_quote(start, sb);
        }

        // Symbols
        if is_symbol_char(c) {
            return self.lex_symbol(start, sb);
        }

        if is_smart_quote(c) {
            return self.smart_quote_error(c, start);
        }
        self.char_err(start, start, c)
    }

    /// Whether a string that does not lex matches GHC's smart quote rules:
    /// `\" @stringchar* \\? $unigraphic` ending with a smart quote. `p` is
    /// just after the opening quote.
    fn string_smart_quote(&self, mut p: usize) -> bool {
        loop {
            let c = match self.char_at(p) {
                Some(c) => c,
                None => return false,
            };
            if is_smart_quote(c) {
                return true;
            }
            if c == '\\' {
                let n = match self.char_at(p + 1) {
                    Some(n) => n,
                    None => return false,
                };
                if is_smart_quote(n) {
                    return true;
                }
                if is_whitechar(n) {
                    // a gap
                    let mut q = p + 1;
                    while let Some(w) = self.char_at(q).filter(|w| is_whitechar(*w)) {
                        q += w.len_utf8();
                    }
                    if self.char_at(q) != Some('\\') {
                        return false;
                    }
                    p = q + 1;
                    continue;
                }
                if "abfnrtv\\\"'&^ox".contains(n) || n.is_ascii_uppercase() || n.is_ascii_digit() {
                    p += 1 + n.len_utf8();
                    continue;
                }
                return false;
            }
            if c == '"' || c == '\n' || c == '\t' || !(is_graphic(c) || c == ' ' || (!c.is_ascii() && uni_class(c) == UniClass::Space)) {
                return false;
            }
            p += c.len_utf8();
        }
    }

    fn try_quasiquote(&mut self, start: Loc, sb: usize) -> Result<Option<Token>, LexError> {
        // "[" @varid "|"  or "[" @qvarid "|"
        let mut p = self.pos + 1;
        let mut quals: Vec<&str> = Vec::new();
        let name_start = p;
        loop {
            let seg_start = p;
            match self.char_at(p) {
                Some(c) if is_large(c) => {
                    p += c.len_utf8();
                    while let Some(ch) = self.char_at(p) {
                        if is_idchar(ch) {
                            p += ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    if self.byte_at(p) == b'.' {
                        quals.push(&self.src[seg_start..p]);
                        p += 1;
                        continue;
                    } else {
                        return Ok(None);
                    }
                }
                Some(c) if is_small(c) => {
                    p += c.len_utf8();
                    while let Some(ch) = self.char_at(p) {
                        if is_idchar(ch) {
                            p += ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    break;
                }
                _ => return Ok(None),
            }
        }
        if self.byte_at(p) != b'|' {
            return Ok(None);
        }
        let full = &self.src[name_start..p];
        let (qual, quoter) = if quals.is_empty() {
            (None, full.to_string())
        } else {
            let qlen: usize = quals.iter().map(|q| q.len() + 1).sum::<usize>() - 1;
            (Some(full[..qlen].to_string()), full[qlen + 1..].to_string())
        };
        // quoter must not be a keyword? GHC lexes [e|, [p|, [d|, [t| as
        // quotes first (handled earlier). Other varids are fine.
        self.bump_n(p + 1 - self.pos);
        let body_start = self.loc();
        let bstart = self.pos;
        // Read until "|]"
        loop {
            match self.char_at(self.pos) {
                None => return self.err_code(body_start, self.loc(), 21231, "unterminated quasiquotation at end of input"),
                Some('|') if self.byte_at(self.pos + 1) == b']' => break,
                Some(_) => {
                    self.bump();
                }
            }
        }
        let body = self.src[bstart..self.pos].to_string();
        let body_span = self.span_from(body_start);
        self.bump_n(2);
        let tok = match qual {
            None => Tok::QuasiQuote(Box::new((Str::from(quoter), body, body_span))),
            Some(q) => Tok::QQuasiQuote(Box::new((Str::from(q), Str::from(quoter), body, body_span))),
        };
        Ok(Some(self.make(tok, start, sb)))
    }

    /// Classify the pragma starting at the current position ("{-#").
    fn classify_pragma(&self) -> PragKind {
        let mut p = self.pos + 3;
        while let Some(c) = self.char_at(p) {
            if is_whitechar(c) {
                p += c.len_utf8();
            } else {
                break;
            }
        }
        let w1s = p;
        while let Some(c) = self.char_at(p) {
            if is_pragmachar(c) {
                p += c.len_utf8();
            } else {
                break;
            }
        }
        let w1e = p;
        if w1s == w1e {
            return PragKind::Comment;
        }
        let word1 = canonical_prag(&self.src[w1s..w1e].to_lowercase());
        let sb = self.pos;
        // two-word pragmas
        let mut q = w1e;
        let mut had_ws = false;
        while let Some(c) = self.char_at(q) {
            if is_whitechar(c) {
                q += c.len_utf8();
                had_ws = true;
            } else {
                break;
            }
        }
        if had_ws {
            let w2s = q;
            while let Some(c) = self.char_at(q) {
                if is_pragmachar(c) {
                    q += c.len_utf8();
                } else {
                    break;
                }
            }
            if q > w2s {
                let next_ok = match self.char_at(q) {
                    Some(c) => !(hs_is_alphanum(c) || c == '_'),
                    None => true,
                };
                let word2 = canonical_prag(&self.src[w2s..q].to_lowercase());
                let two = format!("{} {}", word1, word2);
                let tok_text = Str::from(&self.src[sb..q]);
                let tok = match two.as_str() {
                    "inline conlike" => Some(Tok::InlinePrag(tok_text, InlineKind::Inline, true)),
                    "notinline conlike" => Some(Tok::InlinePrag(tok_text, InlineKind::NoInline, true)),
                    "specialize inline" => Some(Tok::SpecInlinePrag(tok_text, true)),
                    "specialize notinline" => Some(Tok::SpecInlinePrag(tok_text, false)),
                    _ => None,
                };
                if let (Some(t), true) = (tok, next_ok) {
                    return PragKind::Token(t, q);
                }
            }
        }
        let next_ok = match self.char_at(w1e) {
            Some(c) => !(hs_is_alphanum(c) || c == '_'),
            None => true,
        };
        if !next_ok {
            return PragKind::Comment;
        }
        let text = Str::from(&self.src[sb..w1e]);
        let tok = match word1.as_str() {
            "line" => return PragKind::Line(w1e),
            "column" => {
                let mut r = w1e;
                while let Some(c) = self.char_at(r) {
                    if is_whitechar(c) {
                        r += 1
                    } else {
                        break;
                    }
                }
                let ds = r;
                while self.byte_at(r).is_ascii_digit() {
                    r += 1;
                }
                let n: u32 = self.src[ds..r].parse().unwrap_or(1);
                while let Some(c) = self.char_at(r) {
                    if is_whitechar(c) {
                        r += 1
                    } else {
                        break;
                    }
                }
                if self.src[r..].starts_with("#-}") {
                    r += 3;
                }
                return PragKind::Column(r, n);
            }
            "rules" => Tok::RulesPrag(text),
            "inline" => Tok::InlinePrag(text, InlineKind::Inline, false),
            "inlinable" | "inlineable" => Tok::InlinePrag(text, InlineKind::Inlinable, false),
            "notinline" => Tok::InlinePrag(text, InlineKind::NoInline, false),
            "opaque" => Tok::OpaquePrag(text),
            "specialize" => Tok::SpecPrag(text),
            "source" => Tok::SourcePrag(text),
            "warning" => Tok::WarningPrag(text),
            "deprecated" => Tok::DeprecatedPrag(text),
            "scc" => Tok::SccPrag(text),
            "unpack" => Tok::UnpackPrag(text),
            "nounpack" => Tok::NounpackPrag(text),
            "ann" => Tok::AnnPrag(text),
            "minimal" => Tok::MinimalPrag(text),
            "overlaps" => Tok::OverlapsPrag(text),
            "overlappable" => Tok::OverlappablePrag(text),
            "overlapping" => Tok::OverlappingPrag(text),
            "incoherent" => Tok::IncoherentPrag(text),
            "ctype" => Tok::CtypePrag(text),
            "complete" => Tok::CompletePrag(text),
            _ => return PragKind::Comment,
        };
        PragKind::Token(tok, w1e)
    }

    fn lex_pragma(&mut self, start: Loc, sb: usize) -> Result<Token, LexError> {
        match self.classify_pragma() {
            PragKind::Token(t, end) => {
                if matches!(t, Tok::RulesPrag(_)) {
                    self.in_rule_prag = true;
                }
                self.bump_n(end - self.pos);
                Ok(self.make(t, start, sb))
            }
            // Comments, LINE and COLUMN pragmas are consumed by
            // skip_white_and_comments in state 0.
            _ => self.err(start, "unexpected pragma"),
        }
    }

    /// Process a `{-# LINE n "file" #-}` pragma; `w1e` is the end of "LINE".
    /// GHC's `line_prag2` state reads `@decimal $white_no_nl+ "file"`, then
    /// `line_prag2a` wants only `#-}` (or `-}`) after whitespace and
    /// comments.
    fn do_line_pragma(&mut self, w1e: usize) -> Result<(), LexError> {
        self.bump_n(w1e - self.pos);
        self.skip_pragma_white()?;
        // `@decimal $white_no_nl+ \" [$graphic \ ]* \"`, stuck at the first
        // character that does not fit
        let start = self.loc();
        let sp = self.pos;
        let mut r = self.pos;
        let stuck = 'scan: {
            if !self.byte_at(r).is_ascii_digit() {
                break 'scan Some(r);
            }
            while self.byte_at(r).is_ascii_digit() || (self.byte_at(r) == b'_' && {
                let mut q = r;
                while self.byte_at(q) == b'_' {
                    q += 1;
                }
                self.byte_at(q).is_ascii_digit()
            }) {
                r += 1;
            }
            let ws = r;
            while let Some(c) = self.char_at(r).filter(|c| is_white_no_nl(*c)) {
                r += c.len_utf8();
            }
            if r == ws || self.byte_at(r) != b'"' {
                break 'scan Some(r);
            }
            // the file name runs to the last quote that only graphic
            // characters and spaces lead to
            let fs = r + 1;
            let mut q = fs;
            let mut last = None;
            while let Some(c) = self.char_at(q) {
                if c == '"' {
                    last = Some(q);
                } else if !(is_graphic(c) || c == ' ') {
                    break;
                }
                q += c.len_utf8();
            }
            match last {
                Some(e) => {
                    r = e + 1;
                    None
                }
                None => Some(q),
            }
        };
        if let Some(at) = stuck {
            self.advance_to(at);
            let here = self.loc();
            return match self.char_at(at) {
                None => self.err_code(start, here, 21231, "lexical error at end of input"),
                Some(c) => self.char_err(start, here, c),
            };
        }
        let text = &self.src[sp..r];
        let digits: String = text.chars().take_while(|c| c.is_ascii_digit() || *c == '_').filter(|c| *c != '_').collect();
        let n: u32 = digits.parse().unwrap_or(u32::MAX);
        let q1 = text.find('"').unwrap();
        let fname = decode_line_file(&text[q1 + 1..text.len() - 1]);
        self.advance_to(r);
        // `setLineAndFile`
        let idx = match self.files.iter().position(|f| *f == fname) {
            Some(i) => i,
            None => {
                self.files.push(fname.clone());
                self.files.len() - 1
            }
        };
        self.file = idx as u32;
        self.line = n.wrapping_sub(1);
        self.skip_pragma_white()?;
        if self.src[self.pos..].starts_with("#-}") {
            self.bump_n(3);
        } else if self.src[self.pos..].starts_with("-}") {
            self.bump_n(2);
        } else {
            let here = self.loc();
            return match self.char_at(self.pos) {
                None => self.err_code(here, here, 21231, "lexical error at end of input"),
                Some(c) => self.char_err(here, here, c),
            };
        }
        Ok(())
    }

    /// The rules of every lexer state that skip: whitespace other than
    /// newlines, tabs and comments.
    fn skip_pragma_white(&mut self) -> Result<(), LexError> {
        loop {
            match self.char_at(self.pos) {
                Some(c) if c == '\t' || is_white_no_nl(c) => {
                    self.bump();
                }
                Some('-') if self.byte_at(self.pos + 1) == b'-' && self.is_line_comment() => self.lex_line_comment(),
                Some('{') if self.byte_at(self.pos + 1) == b'-' && self.byte_at(self.pos + 2) != b'#' => self.lex_nested_comment(2)?,
                _ => return Ok(()),
            }
        }
    }

    fn lex_ident(&mut self, start: Loc, sb: usize) -> Result<Token, LexError> {
        let exts = self.exts;
        let bytes = self.bytes;
        let b0 = bytes[self.pos];
        // Fast straight-line path for ASCII lowercase/underscore varids (~70% of all identifiers).
        if b0 < 0x80 && !b0.is_ascii_uppercase() {
            let p = self.pos;
            let (q, all_ascii) = scan_idchars(bytes, self.src, p + 1);
            let plain = &self.src[p..q];
            if exts.has(Ext::MagicHash) && q < bytes.len() && bytes[q] == b'#' {
                let mut end = q;
                while end < bytes.len() && bytes[end] == b'#' {
                    end += 1;
                }
                let t = Tok::VarId(Str::from(&self.src[p..end]));
                if all_ascii {
                    let n = end - p;
                    self.pos = end;
                    self.col += n as u32;
                } else {
                    self.bump_n(end - p);
                }
                return Ok(self.make(t, start, sb));
            }
            if all_ascii {
                let n = q - p;
                self.pos = q;
                self.col += n as u32;
            } else {
                self.bump_n(q - p);
            }
            let t = if plain.len() > 13 {
                Tok::VarId(Str::from(plain))
            } else if plain == "case" {
                let t = if self.last_tok_lam { Tok::Lcase } else { Tok::Case };
                self.maybe_layout(&t);
                t
            } else if plain == "cases" {
                let t = if self.last_tok_lam && exts.has(Ext::LambdaCase) {
                    Tok::Lcases
                } else {
                    Tok::VarId(Str::from(plain))
                };
                self.maybe_layout(&t);
                t
            } else {
                match reserved_word(plain, &exts) {
                    Some(k) => {
                        self.maybe_layout(&k);
                        k
                    }
                    None => Tok::VarId(Str::from(plain)),
                }
            };
            return Ok(self.make(t, start, sb));
        }
        let magic = exts.has(Ext::MagicHash);
        // Scan qualified segments: (@conid \.)+ followed by varid/conid/sym/do/mdo
        let mut p = self.pos;
        let mut all_ascii = true;
        let mut qual_end: Option<usize> = None; // position of last dot
        loop {
            let b0 = bytes[p];
            let (large, first_len) = if b0 < 0x80 {
                (b0.is_ascii_uppercase(), 1)
            } else {
                all_ascii = false;
                let c = self.char_at(p).unwrap();
                (is_large(c), c.len_utf8())
            };
            if large {
                let (end_seg, seg_ascii) = scan_idchars(bytes, self.src, p + first_len);
                all_ascii &= seg_ascii;
                p = end_seg;
                // Try to continue a qualified name
                if p < bytes.len() && bytes[p] == b'.' && p + 1 < bytes.len() {
                    let nb = bytes[p + 1];
                    if nb < 0x80 {
                        if nb.is_ascii_uppercase() {
                            qual_end = Some(p);
                            p += 1;
                            continue;
                        }
                        if nb.is_ascii_lowercase() || nb == b'_' {
                            let vs = p + 1;
                            let (mut q, qa) = scan_idchars(bytes, self.src, vs + 1);
                            all_ascii &= qa;
                            let name = &self.src[vs..q];
                            let qual = &self.src[self.pos..p];
                            if name == "do" {
                                let t = Tok::Do(Some(Str::from(qual)));
                                if all_ascii { let n = q - self.pos; self.pos = q; self.col += n as u32; } else { self.bump_n(q - self.pos); }
                                self.maybe_layout(&t);
                                return Ok(self.make(t, start, sb));
                            }
                            if name == "mdo" && exts.has(Ext::RecursiveDo) {
                                let t = Tok::Mdo(Some(Str::from(qual)));
                                if all_ascii { let n = q - self.pos; self.pos = q; self.col += n as u32; } else { self.bump_n(q - self.pos); }
                                self.maybe_layout(&t);
                                return Ok(self.make(t, start, sb));
                            }
                            if magic {
                                while q < bytes.len() && bytes[q] == b'#' {
                                    q += 1;
                                }
                            }
                            let t = Tok::QVarId(Str::from(qual), Str::from(&self.src[vs..q]));
                            if all_ascii { let n = q - self.pos; self.pos = q; self.col += n as u32; } else { self.bump_n(q - self.pos); }
                            return Ok(self.make(t, start, sb));
                        }
                        if SYM_LUT[nb as usize] {
                            let os = p + 1;
                            let (q, qa) = scan_symchars(bytes, self.src, os);
                            all_ascii &= qa;
                            let op = &self.src[os..q];
                            let qual = &self.src[self.pos..p];
                            let t = if op.starts_with(':') {
                                Tok::QConSym(Str::from(qual), Str::from(op))
                            } else {
                                Tok::QVarSym(Str::from(qual), Str::from(op))
                            };
                            if all_ascii { let n = q - self.pos; self.pos = q; self.col += n as u32; } else { self.bump_n(q - self.pos); }
                            return Ok(self.make(t, start, sb));
                        }
                    } else if let Some(n) = self.char_at(p + 1) {
                        if is_large(n) {
                            qual_end = Some(p);
                            p += 1;
                            continue;
                        }
                        if is_small(n) {
                            let vs = p + 1;
                            let mut q = scan_idchars_utf8(self.src, vs + n.len_utf8());
                            let name = &self.src[vs..q];
                            let qual = &self.src[self.pos..p];
                            if name == "do" {
                                self.bump_n(q - self.pos);
                                let t = Tok::Do(Some(Str::from(qual)));
                                self.maybe_layout(&t);
                                return Ok(self.make(t, start, sb));
                            }
                            if name == "mdo" && exts.has(Ext::RecursiveDo) {
                                self.bump_n(q - self.pos);
                                let t = Tok::Mdo(Some(Str::from(qual)));
                                self.maybe_layout(&t);
                                return Ok(self.make(t, start, sb));
                            }
                            if magic {
                                while self.byte_at(q) == b'#' {
                                    q += 1;
                                }
                            }
                            let t = Tok::QVarId(Str::from(qual), Str::from(&self.src[vs..q]));
                            self.bump_n(q - self.pos);
                            return Ok(self.make(t, start, sb));
                        }
                        if is_symbol_char(n) {
                            let os = p + 1;
                            let q = scan_symchars_utf8(self.src, os);
                            let op = &self.src[os..q];
                            let qual = &self.src[self.pos..p];
                            let t = if op.starts_with(':') {
                                Tok::QConSym(Str::from(qual), Str::from(op))
                            } else {
                                Tok::QVarSym(Str::from(qual), Str::from(op))
                            };
                            self.bump_n(q - self.pos);
                            return Ok(self.make(t, start, sb));
                        }
                    }
                }
                // conid or qconid ends here
                let mut end = p;
                if magic {
                    while end < bytes.len() && bytes[end] == b'#' {
                        end += 1;
                    }
                }
                let t = match qual_end {
                    None => Tok::ConId(Str::from(&self.src[self.pos..end])),
                    Some(qe) => Tok::QConId(Str::from(&self.src[self.pos..qe]), Str::from(&self.src[qe + 1..end])),
                };
                if all_ascii {
                    let n = end - self.pos;
                    self.pos = end;
                    self.col += n as u32;
                } else {
                    self.bump_n(end - self.pos);
                }
                return Ok(self.make(t, start, sb));
            } else {
                // varid (unqualified, since qualified varids are handled above)
                debug_assert!(qual_end.is_none());
                let (q, qa) = scan_idchars(bytes, self.src, p + first_len);
                all_ascii &= qa;
                let plain = &self.src[p..q];
                let mut end = q;
                if magic {
                    while end < bytes.len() && bytes[end] == b'#' {
                        end += 1;
                    }
                }
                if end > q {
                    let t = Tok::VarId(Str::from(&self.src[p..end]));
                    if all_ascii {
                        let n = end - self.pos;
                        self.pos = end;
                        self.col += n as u32;
                    } else {
                        self.bump_n(end - self.pos);
                    }
                    return Ok(self.make(t, start, sb));
                }
                if all_ascii {
                    let n = q - self.pos;
                    self.pos = q;
                    self.col += n as u32;
                } else {
                    self.bump_n(q - self.pos);
                }
                let t = match plain {
                    "case" => {
                        let t = if self.last_tok_lam { Tok::Lcase } else { Tok::Case };
                        self.maybe_layout(&t);
                        t
                    }
                    "cases" => {
                        let t = if self.last_tok_lam && exts.has(Ext::LambdaCase) {
                            Tok::Lcases
                        } else {
                            Tok::VarId(Str::from(plain))
                        };
                        self.maybe_layout(&t);
                        t
                    }
                    _ => match reserved_word(plain, &exts) {
                        Some(k) => {
                            self.maybe_layout(&k);
                            k
                        }
                        None => Tok::VarId(Str::from(plain)),
                    },
                };
                return Ok(self.make(t, start, sb));
            }
        }
    }

    fn lex_symbol(&mut self, start: Loc, sb: usize) -> Result<Token, LexError> {
        let (p, all_ascii) = scan_symchars(self.bytes, self.src, self.pos);
        let s = &self.src[self.pos..p];
        let exts = self.exts;
        let ws = self.op_ws(self.pos, p);
        let tok = if let Some(t) = reserved_sym(s, &exts) {
            t
        } else if s.starts_with(':') {
            Tok::ConSym(Str::from(s))
        } else {
            match ws {
                OpWs::Prefix => match s {
                    "@" => Tok::TypeApp,
                    "%" if exts.has(Ext::LinearTypes) => Tok::Percent,
                    "$" if exts.has(Ext::TemplateHaskellQuotes) => Tok::Dollar,
                    "$$" if exts.has(Ext::TemplateHaskellQuotes) => Tok::DollarDollar,
                    "-" => Tok::PrefixMinus,
                    "." if exts.has(Ext::OverloadedRecordDot) => Tok::Proj(true),
                    "." => Tok::Dot,
                    "!" => Tok::Bang,
                    "~" => Tok::Tilde,
                    _ => Tok::VarSym(Str::from(s)),
                },
                OpWs::Suffix => match s {
                    "@" => {
                        // `errSuffixAt`: up to the first character after the
                        // spaces that follow the `@`
                        let mut l = start;
                        let mut q = p;
                        while let Some(ch) = self.char_at(q) {
                            l = advance_loc(l, ch);
                            q += ch.len_utf8();
                            if ch != ' ' {
                                break;
                            }
                        }
                        return self.err_code(
                            start,
                            l,
                            33856,
                            "The symbol '@' occurs as a suffix.\nFor an as-pattern, there must not be any whitespace surrounding '@'.",
                        );
                    }
                    "." => Tok::Dot,
                    _ => Tok::VarSym(Str::from(s)),
                },
                OpWs::TightInfix => match s {
                    "@" => Tok::At,
                    "." if exts.has(Ext::OverloadedRecordDot) => Tok::Proj(false),
                    "." => Tok::Dot,
                    _ => Tok::VarSym(Str::from(s)),
                },
                OpWs::LooseInfix => match s {
                    "." => Tok::Dot,
                    _ => Tok::VarSym(Str::from(s)),
                },
            }
        };
        if all_ascii {
            let n = p - self.pos;
            self.pos = p;
            self.col += n as u32;
        } else {
            self.bump_n(p - self.pos);
        }
        Ok(self.make(tok, start, sb))
    }

    /// The end of `@numspc @decimal \. @decimal @exponent? | @numspc
    /// @decimal @exponent` starting at `p`.
    fn leading_numspc_float(&self, p: usize) -> Option<usize> {
        let mut q = p;
        while self.byte_at(q) == b'_' {
            q += 1;
        }
        let de = self.scan_digits(q, 10);
        if de == q {
            return None;
        }
        let mut end = de;
        let mut frac = false;
        if self.byte_at(end) == b'.' {
            let fe = self.scan_digits(end + 1, 10);
            if fe > end + 1 {
                end = fe;
                frac = true;
            }
        }
        let mut es = end;
        while self.byte_at(es) == b'_' {
            es += 1;
        }
        if matches!(self.byte_at(es), b'e' | b'E') {
            let mut r = es + 1;
            if matches!(self.byte_at(r), b'+' | b'-') {
                r += 1;
            }
            let ee = self.scan_digits(r, 10);
            if ee > r {
                return Some(ee);
            }
        }
        if frac {
            Some(end)
        } else {
            None
        }
    }

    fn scan_digits(&self, mut p: usize, radix: u32) -> usize {
        // $digit (@numspc $digit)*
        let isd = |c: u8| (c as char).is_digit(radix);
        if !isd(self.byte_at(p)) {
            return p;
        }
        p += 1;
        loop {
            let mut q = p;
            while self.byte_at(q) == b'_' {
                q += 1;
            }
            if isd(self.byte_at(q)) {
                p = q + 1;
            } else {
                return p;
            }
        }
    }

    fn lex_number(&mut self, start: Loc, sb: usize, negative: bool) -> Result<Token, LexError> {
        let exts = self.exts;
        let p0 = if negative { self.pos + 1 } else { self.pos };
        let numspc_after = |s: &Self, p: usize| -> usize {
            let mut q = p;
            while s.byte_at(q) == b'_' {
                q += 1;
            }
            q
        };
        // Determine literal kind
        let b0 = self.byte_at(p0);
        let b1 = self.byte_at(p0 + 1).to_ascii_lowercase();
        let mut radix = 10u32;
        let mut digits_start = p0;
        let mut end;
        let mut is_frac = false;
        if b0 == b'0' && (b1 == b'x' || b1 == b'o' || (b1 == b'b' && exts.has(Ext::BinaryLiterals))) {
            let r = match b1 {
                b'x' => 16,
                b'o' => 8,
                _ => 2,
            };
            let ds = numspc_after(self, p0 + 2);
            let de = self.scan_digits(ds, r);
            if de > ds {
                radix = r;
                digits_start = ds;
                end = de;
                // hex float
                if r == 16 && exts.has(Ext::HexFloatLiterals) {
                    // @hexadecimal \. @hexadecimal @bin_exponent? | @hexadecimal @bin_exponent
                    let mut q = end;
                    let mut frac = false;
                    if self.byte_at(q) == b'.' {
                        let fe = self.scan_digits(q + 1, 16);
                        if fe > q + 1 {
                            q = fe;
                            frac = true;
                        }
                    }
                    // exponent
                    let es = numspc_after(self, q);
                    let mut has_exp = false;
                    if matches!(self.byte_at(es), b'p' | b'P') {
                        let mut r2 = es + 1;
                        if matches!(self.byte_at(r2), b'+' | b'-') {
                            r2 += 1;
                        }
                        let ee = self.scan_digits(r2, 10);
                        if ee > r2 {
                            q = ee;
                            has_exp = true;
                        }
                    }
                    if frac || has_exp {
                        end = q;
                        is_frac = true;
                    }
                }
            } else {
                // just "0"
                end = self.scan_digits(p0, 10);
            }
        } else {
            end = self.scan_digits(p0, 10);
            // floating point: @decimal \. @decimal @exponent? | @decimal @exponent
            let mut q = end;
            let mut frac = false;
            if self.byte_at(q) == b'.' {
                let fe = self.scan_digits(q + 1, 10);
                if fe > q + 1 {
                    q = fe;
                    frac = true;
                }
            }
            let es = numspc_after(self, q);
            if matches!(self.byte_at(es), b'e' | b'E') {
                let mut r2 = es + 1;
                if matches!(self.byte_at(r2), b'+' | b'-') {
                    r2 += 1;
                }
                let ee = self.scan_digits(r2, 10);
                if ee > r2 {
                    q = ee;
                    frac = true;
                }
            }
            if frac {
                end = q;
                is_frac = true;
            }
        }
        // MagicHash suffixes
        let magic = exts.has(Ext::MagicHash);
        let mut hashes = 0;
        if magic && self.byte_at(end) == b'#' {
            hashes = 1;
            if self.byte_at(end + 1) == b'#' {
                hashes = 2;
            }
        }
        // ExtendedLiterals: @decimal \# $idchar+
        if !is_frac && exts.has(Ext::ExtendedLiterals) && self.byte_at(end) == b'#' {
            let mut q = end + 1;
            while let Some(ch) = self.char_at(q) {
                if is_idchar(ch) {
                    q += ch.len_utf8();
                } else {
                    break;
                }
            }
            if q > end + 1 && self.byte_at(end + 1) != b'#' {
                let suffix = &self.src[end + 1..q];
                let src = Str::from(&self.src[self.pos..q]);
                let val = parse_int(&self.src[digits_start..end], radix, negative);
                let tok = match suffix {
                    "Word" => Some(Tok::PrimWord(src, val)),
                    "Word8" => Some(Tok::PrimWordN(src, val, 8)),
                    "Word16" => Some(Tok::PrimWordN(src, val, 16)),
                    "Word32" => Some(Tok::PrimWordN(src, val, 32)),
                    "Word64" => Some(Tok::PrimWordN(src, val, 64)),
                    "Int" => Some(Tok::PrimInt(src, val)),
                    "Int8" => Some(Tok::PrimIntN(src, val, 8)),
                    "Int16" => Some(Tok::PrimIntN(src, val, 16)),
                    "Int32" => Some(Tok::PrimIntN(src, val, 32)),
                    "Int64" => Some(Tok::PrimIntN(src, val, 64)),
                    _ => None,
                };
                if let Some(t) = tok {
                    // Longest match: ExtendedLiterals rule is longer than #/##
                    self.bump_n(q - self.pos);
                    return Ok(self.make(t, start, sb));
                }
                // `tok_prim_num_ext` with an unknown suffix: `srcParseFail`
                let text = self.src[self.pos..q].to_string();
                self.bump_n(q - self.pos);
                return self.err_code(start, self.loc(), 58481, format!("parse error on input {}", crate::parser::ascii_quotes(&text)));
            }
        }
        let underscores = !exts.has(Ext::NumericUnderscores) && self.src[self.pos..end].contains('_');
        if is_frac {
            let src = Str::from(&self.src[self.pos..end]);
            let tok = match hashes {
                0 => Tok::Rational(src),
                1 => Tok::PrimFloat(src),
                _ => Tok::PrimDouble(src),
            };
            self.bump_n(end + hashes - self.pos);
            if underscores {
                self.add_error(start, 62330, "Illegal underscores in floating literals");
            }
            return Ok(self.make(tok, start, sb));
        }
        let val = parse_int(&self.src[digits_start..end], radix, negative);
        let tok = match hashes {
            0 => Tok::Integer(Str::from(&self.src[self.pos..end]), val),
            1 => Tok::PrimInt(Str::from(&self.src[self.pos..end + 1]), val),
            _ => {
                if negative {
                    // negative primword is not a token: lex as primint '#'
                    Tok::PrimInt(Str::from(&self.src[self.pos..end + 1]), val)
                } else {
                    Tok::PrimWord(Str::from(&self.src[self.pos..end + 2]), val)
                }
            }
        };
        let consumed = match &tok {
            Tok::PrimWord(..) => end + 2,
            Tok::PrimInt(..) => end + 1,
            _ => end,
        };
        self.bump_n(consumed - self.pos);
        if underscores {
            self.add_error(start, 62330, "Illegal underscores in integer literals");
        }
        Ok(self.make(tok, start, sb))
    }

    /// Lex the body of a string literal after the opening quote. Returns
    /// the decoded string and whether it is followed by '#'.
    fn lex_string_body(&mut self) -> Result<Option<(String, bool)>, LexError> {
        let mut out = String::new();
        loop {
            let rest = &self.bytes[self.pos..];
            if let Some(off) = memchr::memchr3(b'"', b'\\', b'\n', rest) {
                if off > 0 {
                    let chunk = &rest[..off];
                    if chunk.iter().all(|&b| (0x20..0x7f).contains(&b)) {
                        out.push_str(&self.src[self.pos..self.pos + off]);
                        self.pos += off;
                        self.col += off as u32;
                    }
                }
            }
            match self.char_at(self.pos) {
                None | Some('\n') => return Ok(None),
                Some('"') => {
                    self.pos += 1;
                    self.col += 1;
                    let hash = self.exts.has(Ext::MagicHash) && self.byte_at(self.pos) == b'#';
                    return Ok(Some((out, hash)));
                }
                Some('\\') => {
                    // gap or escape
                    if let Some(n) = self.char_at(self.pos + 1) {
                        if self.is_gap_white(n) {
                            self.bump();
                            while let Some(c) = self.char_at(self.pos) {
                                if self.is_gap_white(c) {
                                    self.bump();
                                } else {
                                    break;
                                }
                            }
                            if self.char_at(self.pos) == Some('\\') {
                                self.bump();
                                continue;
                            }
                            return Ok(None);
                        }
                        if n == '&' {
                            self.bump();
                            self.bump();
                            continue;
                        }
                    }
                    self.bump();
                    let ep = self.pos;
                    match self.lex_escape()? {
                        Some(c) => out.push(c),
                        None => {
                            // the lexer is stuck after the longest prefix of
                            // an escape
                            let stuck = self.escape_prefix_end(ep);
                            while self.pos < stuck {
                                self.bump();
                            }
                            return Ok(None);
                        }
                    }
                }
                // not a `@stringchar`: the lexer is stuck here
                Some(c) if !(is_graphic(c) || c == ' ' || (!c.is_ascii() && uni_class(c) == UniClass::Space)) => return Ok(None),
                Some(c) => {
                    self.bump();
                    out.push(c);
                }
            }
        }
    }

    /// GHC's `LexNumEscapeRange`, at the digit that is out of range.
    fn escape_range_error<T>(&self, d: char) -> Result<T, LexError> {
        let l = self.loc();
        self.err_code(l, l, 21231, format!("numeric escape sequence out of range at character {}", hs_show_char(d)))
    }

    /// After a backslash: decode an escape.
    fn lex_escape(&mut self) -> Result<Option<char>, LexError> {
        let c = match self.char_at(self.pos) {
            None => return Ok(None),
            Some(c) => c,
        };
        let simple = match c {
            'a' => Some('\x07'),
            'b' => Some('\x08'),
            'f' => Some('\x0c'),
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            'v' => Some('\x0b'),
            '\\' => Some('\\'),
            '"' => Some('"'),
            '\'' => Some('\''),
            _ => None,
        };
        if let Some(s) = simple {
            self.bump();
            return Ok(Some(s));
        }
        if c == '^' {
            self.bump();
            let d = match self.char_at(self.pos) {
                Some(d) => d,
                None => return Ok(None),
            };
            if d.is_ascii_uppercase() || "@[\\]^_".contains(d) {
                self.bump();
                return Ok(char::from_u32((d as u32) - 64));
            }
            return Ok(None);
        }
        if c.is_ascii_digit() {
            let mut v: u32 = 0;
            while let Some(d) = self.char_at(self.pos) {
                if let Some(x) = d.to_digit(10) {
                    v = v.saturating_mul(10).saturating_add(x);
                    if v > 0x10FFFF {
                        return self.escape_range_error(d);
                    }
                    self.bump();
                } else {
                    break;
                }
            }
            return Ok(char::from_u32(v).or(Some('\u{FFFD}')));
        }
        if c == 'o' || c == 'x' {
            let radix = if c == 'o' { 8 } else { 16 };
            if self.char_at(self.pos + 1).map(|d| d.is_digit(radix)) != Some(true) {
                return Ok(None);
            }
            self.bump();
            let mut v: u32 = 0;
            while let Some(d) = self.char_at(self.pos) {
                if let Some(x) = d.to_digit(radix) {
                    v = v.saturating_mul(radix).saturating_add(x);
                    if v > 0x10FFFF {
                        return self.escape_range_error(d);
                    }
                    self.bump();
                } else {
                    break;
                }
            }
            return Ok(char::from_u32(v).or(Some('\u{FFFD}')));
        }
        // ASCII names, longest first
        const NAMES: &[(&str, u32)] = &[
            ("NUL", 0), ("SOH", 1), ("STX", 2), ("ETX", 3), ("EOT", 4), ("ENQ", 5), ("ACK", 6), ("BEL", 7),
            ("BS", 8), ("HT", 9), ("LF", 10), ("VT", 11), ("FF", 12), ("CR", 13), ("SO", 14), ("SI", 15),
            ("DLE", 16), ("DC1", 17), ("DC2", 18), ("DC3", 19), ("DC4", 20), ("NAK", 21), ("SYN", 22),
            ("ETB", 23), ("CAN", 24), ("EM", 25), ("SUB", 26), ("ESC", 27), ("FS", 28), ("GS", 29), ("RS", 30),
            ("US", 31), ("SP", 32), ("DEL", 127),
        ];
        let rest = &self.src[self.pos..];
        let mut best: Option<(&str, u32)> = None;
        for (n, v) in NAMES {
            if rest.starts_with(n) && best.map(|b| b.0.len() < n.len()).unwrap_or(true) {
                best = Some((n, *v));
            }
        }
        if let Some((n, v)) = best {
            self.bump_n(n.len());
            return Ok(char::from_u32(v));
        }
        Ok(None)
    }

    fn lex_string(&mut self, start: Loc, sb: usize) -> Result<Token, LexError> {
        if self.exts.has(Ext::MultilineStrings) && self.src[self.pos..].starts_with("\"\"\"") {
            return self.lex_multiline_string(start, sb);
        }
        self.bump(); // opening quote
        match self.lex_string_body()? {
            Some((s, hash)) => {
                if hash {
                    self.bump();
                    let src = Str::from(&self.src[sb..self.pos]);
                    return Ok(self.make(Tok::PrimString(src, s), start, sb));
                }
                let src = Str::from(&self.src[sb..self.pos]);
                Ok(self.make(Tok::String(src, s), start, sb))
            }
            None => {
                if self.string_smart_quote(sb + 1) {
                    let c = self.src[sb + 1..].chars().find(|c| is_smart_quote(*c)).unwrap_or('\u{201D}');
                    return self.smart_quote_error(c, start);
                }
                self.lex_fail(start)
            }
        }
    }

    fn lex_multiline_string(&mut self, start: Loc, sb: usize) -> Result<Token, LexError> {
        self.bump_n(3);
        // GHC 9.12's `tok_string_multi` runs `alexScan` in the
        // `string_multi_content` state, where the rules without a start code
        // (whitespace and line comments) also apply. A comment can run over
        // the closing quotes.
        let mut p = self.pos;
        let fixed = self.strings_9_12_3;
        let content_end = loop {
            // GHC 9.12.1 crashes when the scan reaches a comment rule whose
            // condition reads the lexer state: `{-`, or `-- ` and a Haddock
            // symbol
            if !fixed && (self.src[p..].starts_with("{-") || (self.src[p..].starts_with("-- ") && matches!(self.byte_at(p + 3), b'|' | b'^' | b'*' | b'$'))) {
                let here = self.loc();
                return self.err_code(here, here, LEXER_CRASH, "alex rule requiring context was invoked by alexScan");
            }
            let a = match self.ml_content_len(p) {
                Ok(e) => e - p,
                Err(at) => {
                    self.advance_to(at);
                    let d = self.char_at(at).unwrap_or('0');
                    return self.escape_range_error(d);
                }
            };
            let mut best = (a, 12u8, false);
            if let Some(b) = self.ml_bare_quotes_len(p) {
                if b > best.0 {
                    best = (b, 13, false);
                }
            }
            // GHC 9.12.3 lexes the content with the string rules alone
            if let Some((len, rule, skip)) = if fixed { None } else { self.ml_global_rule(p) } {
                if len > best.0 || (len == best.0 && rule < best.1) {
                    best = (len, rule, skip);
                }
            }
            let (len, _, skip) = best;
            if skip {
                p += len;
                continue;
            }
            let i1 = p + len;
            if self.src[i1..].starts_with("\"\"\"") {
                break i1;
            }
            if i1 >= self.src.len() {
                // `checkSmartQuotes`: the first double smart quote,
                // skipping escapes
                let mut l = start;
                let mut it = self.src[sb..].chars();
                while let Some(c) = it.next() {
                    if c == '\\' {
                        l = advance_loc(l, c);
                        if let Some(d) = it.next() {
                            l = advance_loc(l, d);
                        }
                        continue;
                    }
                    if is_double_smart_quote(c) {
                        return self.smart_quote_error(c, l);
                    }
                    l = advance_loc(l, c);
                }
                self.advance_to(i1);
                let here = self.loc();
                return self.err_code(here, here, 21231, "lexical error at end of input");
            }
            if len == 0 || (!fixed && self.byte_at(i1) == b'\t') {
                self.advance_to(i1);
                return self.lex_fail(self.loc());
            }
            p = i1;
        };
        self.advance_to(content_end + 3);
        let src = &self.src[sb..self.pos];
        let body = &src[3..src.len() - 3];
        let decoded = process_multiline_string(body);
        Ok(self.make(Tok::StringMulti(Str::from(src), decoded), start, sb))
    }

    /// Move forward to byte offset `p`, keeping the location.
    fn advance_to(&mut self, p: usize) {
        while self.pos < p {
            self.bump();
        }
    }

    /// The end of the longest match of the multiline string content rule,
    /// `@stringchar* ($nl ([\  $tab] | @gap)* @stringchar*)*`, from `p`; or
    /// where a numeric escape goes out of range.
    fn ml_content_len(&self, p: usize) -> Result<usize, usize> {
        let mut q = p;
        // after a newline, where tabs may come before the text
        let mut indent = false;
        while let Some(c) = self.char_at(q) {
            match c {
                '\n' | '\r' | '\x0c' => {
                    q += 1;
                    indent = true;
                }
                ' ' => q += 1,
                '\t' if indent => q += 1,
                '\\' => {
                    if let Some(e) = self.gap_end(q) {
                        q = e;
                    } else {
                        match self.escape_end(q)? {
                            Some(e) => {
                                q = e;
                                indent = false;
                            }
                            None => break,
                        }
                    }
                }
                '"' => break,
                c if is_graphic(c) || (!c.is_ascii() && uni_class(c) == UniClass::Space) => {
                    q += c.len_utf8();
                    indent = false;
                }
                _ => break,
            }
        }
        Ok(q)
    }

    /// `@gap` at `p` (a backslash): its end.
    /// White space in a string gap. GHC 9.12.3 and 9.14 allow tabs (GHC
    /// #26415).
    fn is_gap_white(&self, c: char) -> bool {
        is_whitechar(c) || (c == '\t' && self.strings_9_12_3)
    }

    fn gap_end(&self, p: usize) -> Option<usize> {
        let mut q = p + 1;
        let mut any = false;
        while let Some(c) = self.char_at(q).filter(|c| self.is_gap_white(*c)) {
            q += c.len_utf8();
            any = true;
        }
        (any && self.byte_at(q) == b'\\').then_some(q + 1)
    }

    /// `@escape` at `p` (a backslash): the end of the longest escape, or
    /// where a numeric escape goes out of range.
    fn escape_end(&self, p: usize) -> Result<Option<usize>, usize> {
        let b = |q: usize| self.byte_at(q);
        // `@decimal`, `@octal`, `@hexadecimal`: digits with `_` between
        let number = |q: usize, radix: u32| -> Result<Option<usize>, usize> {
            if !(b(q) as char).is_digit(radix) {
                return Ok(None);
            }
            let mut v: u32 = 0;
            let mut e = q;
            let mut r = q;
            loop {
                let d = (b(r) as char).to_digit(radix);
                let Some(d) = d else { break };
                v = v.saturating_mul(radix).saturating_add(d);
                if v > 0x10FFFF {
                    return Err(r);
                }
                r += 1;
                e = r;
                while b(r) == b'_' {
                    r += 1;
                }
            }
            Ok(Some(e))
        };
        match b(p + 1) {
            b'a' | b'b' | b'f' | b'n' | b'r' | b't' | b'v' | b'\\' | b'"' | b'\'' | b'&' => Ok(Some(p + 2)),
            b'0'..=b'9' => number(p + 1, 10),
            b'o' => number(p + 2, 8),
            b'x' => number(p + 2, 16),
            b'^' => Ok(matches!(b(p + 2), b'A'..=b'Z' | b'@' | b'[' | b'\\' | b']' | b'^' | b'_').then_some(p + 3)),
            _ => {
                const NAMES: &[&str] = &[
                    "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "HT", "LF", "VT", "FF", "CR", "SO", "SI", "DLE",
                    "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US", "SP", "DEL",
                ];
                let rest = &self.src[p + 1..];
                Ok(NAMES.iter().filter(|n| rest.starts_with(*n)).map(|n| p + 1 + n.len()).max())
            }
        }
    }

    /// `(\" | \"\") / ([\n .] # \")`: bare quotes inside a multiline string.
    fn ml_bare_quotes_len(&self, p: usize) -> Option<usize> {
        let b = |q: usize| self.byte_at(q);
        if b(p) != b'"' {
            return None;
        }
        if b(p + 1) == b'"' {
            (p + 2 < self.src.len() && b(p + 2) != b'"').then_some(2)
        } else {
            (p + 1 < self.src.len()).then_some(1)
        }
    }

    /// The rules without a start code that match at `p`: the longest, as
    /// (length, rule number, skipped). Rules whose predicate needs the
    /// lexer state (block and Haddock comments) make GHC's `alexScan` fail,
    /// so they are left out.
    fn ml_global_rule(&self, p: usize) -> Option<(usize, u8, bool)> {
        let rest = &self.src[p..];
        let line_end = |from: usize| -> usize { self.src[from..].find('\n').map_or(self.src.len(), |e| from + e) };
        let at_eol = |q: usize| q >= self.src.len() || self.byte_at(q) == b'\n';
        let is_sym = |c: char| is_symbol_char(c) && !matches!(c, '_' | '"' | '\'');
        let mut cands: Vec<(usize, u8, bool)> = Vec::new();
        // `$white_no_nl+ ;`
        let w: usize = rest.chars().take_while(|c| is_white_no_nl(*c)).map(char::len_utf8).sum();
        if w > 0 {
            cands.push((w, 0, true));
        }
        // `$tab`
        if rest.starts_with('\t') {
            cands.push((1, 1, false));
        }
        if rest.starts_with("--") {
            let c2 = rest[2..].chars().next();
            // `"-- " ~$docsym .*`
            if rest.starts_with("-- ") {
                if let Some(c) = rest[3..].chars().next() {
                    if c != '\n' && !matches!(c, '|' | '^' | '*' | '$') {
                        cands.push((line_end(p + 3) - p, 3, false));
                    }
                }
            }
            // `"--" [^$symbol \ ] .*`
            if let Some(c) = c2 {
                if c != '\n' && c != ' ' && !is_sym(c) {
                    cands.push((line_end(p + 2) - p, 4, false));
                }
            }
            // `"---"\-* ~$symbol .*`
            if rest.starts_with("---") {
                let d = p + 2 + rest[2..].bytes().take_while(|b| *b == b'-').count();
                if let Some(c) = self.char_at(d) {
                    if c != '\n' && !is_sym(c) {
                        cands.push((line_end(d) - p, 6, false));
                    }
                }
            }
            // `"--"\-* / { atEOL }`
            let d = p + 2 + rest[2..].bytes().take_while(|b| *b == b'-').count();
            if at_eol(d) {
                cands.push((d - p, 7, false));
            }
            // `"-- " / { atEOL }`
            if rest.starts_with("-- ") && at_eol(p + 3) {
                cands.push((3, 8, false));
            }
        }
        // `$unigraphic / { isSmartQuote }`
        if let Some(c) = rest.chars().next().filter(|c| is_smart_quote(*c)) {
            cands.push((c.len_utf8(), 9, false));
        }
        cands.into_iter().max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)))
    }

    fn lex_quote(&mut self, start: Loc, sb: usize) -> Result<Token, LexError> {
        // char literal: ' @char ' (#)?
        let save = self.snapshot();
        self.bump();
        let ch = match self.char_at(self.pos) {
            Some('\\') => {
                self.bump();
                if self.char_at(self.pos) == Some('&') {
                    None
                } else {
                    self.lex_escape()?
                }
            }
            Some('\'') | Some('\n') | None => None,
            Some(c) if is_graphic(c) || c == ' ' || (!c.is_ascii() && uni_class(c) == UniClass::Space) => {
                self.bump();
                Some(c)
            }
            Some(_) => None,
        };
        if let Some(c) = ch {
            if self.char_at(self.pos) == Some('\'') {
                self.bump();
                if self.exts.has(Ext::MagicHash) && self.byte_at(self.pos) == b'#' {
                    self.bump();
                    let src = Str::from(&self.src[sb..self.pos]);
                    return Ok(self.make(Tok::PrimChar(src, c), start, sb));
                }
                let src = Str::from(&self.src[sb..self.pos]);
                return Ok(self.make(Tok::Char(src, c), start, sb));
            }
        }
        self.restore(save);
        // '' type quote
        if self.byte_at(self.pos + 1) == b'\'' {
            self.bump_n(2);
            return Ok(self.make(Tok::TyQuote, start, sb));
        }
        // simple quote: followed by graphic (not backslash) or space
        match self.char_at(self.pos + 1) {
            Some(c) if (is_graphic(c) && c != '\\') || c == ' ' => {
                self.bump();
                Ok(self.make(Tok::SimpleQuote, start, sb))
            }
            _ => {
                // No rule matches: GHC's lexer gets stuck after the longest
                // prefix of `' @char '` it can read.
                let p = self.pos + 1;
                let stuck = if self.char_at(p) == Some('\\') {
                    if let Some(c) = self.char_at(p + 1).filter(|c| is_smart_quote(*c)) {
                        return self.smart_quote_error(c, start);
                    }
                    self.escape_prefix_end(p + 1)
                } else {
                    p
                };
                let mut l = start;
                for c in self.src[self.pos..stuck].chars() {
                    l = advance_loc(l, c);
                }
                match self.char_at(stuck) {
                    None => self.err_code(start, l, 21231, "lexical error at end of input"),
                    Some(c) => self.char_err(start, l, c),
                }
            }
        }
    }

    /// The end of the longest prefix of a character escape (after the
    /// backslash) starting at `p`.
    fn escape_prefix_end(&self, p: usize) -> usize {
        const ASCII: &[&str] = &[
            "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "HT", "LF", "VT", "FF", "CR", "SO", "SI", "DLE", "DC1",
            "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US", "SP", "DEL",
        ];
        let b = |q: usize| self.byte_at(q);
        match b(p) {
            b'a' | b'b' | b'f' | b'n' | b'r' | b't' | b'v' | b'\\' | b'"' | b'\'' => p + 1,
            b'^' => {
                if matches!(b(p + 1), b'@'..=b'_') {
                    p + 2
                } else {
                    p + 1
                }
            }
            b'0'..=b'9' => {
                let mut q = p;
                while b(q).is_ascii_digit() {
                    q += 1;
                }
                q
            }
            b'o' | b'x' => {
                let radix = if b(p) == b'o' { 8 } else { 16 };
                let mut q = p + 1;
                while (b(q) as char).is_digit(radix) {
                    q += 1;
                }
                q
            }
            b'A'..=b'Z' => {
                let mut q = p;
                while b(q).is_ascii_uppercase() || b(q).is_ascii_digit() {
                    let pre = &self.src[p..q + 1];
                    if !ASCII.iter().any(|n| n.starts_with(pre)) {
                        break;
                    }
                    q += 1;
                }
                q
            }
            _ => p,
        }
    }
}

fn is_pragmachar(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphanumeric() || c == '_'
    } else {
        matches!(uni_class(c), UniClass::Upper | UniClass::Lower | UniClass::IdChar | UniClass::Digit)
    }
}

fn canonical_prag(s: &str) -> String {
    match s {
        "noinline" => "notinline".to_string(),
        "specialise" => "specialize".to_string(),
        "constructorlike" => "conlike".to_string(),
        _ => s.to_string(),
    }
}

fn parse_int(digits: &str, radix: u32, negative: bool) -> Integer {
    let mut v: i128 = 0;
    for c in digits.chars() {
        if c == '_' {
            continue;
        }
        if let Some(d) = c.to_digit(radix) {
            // Haskell literals are unbounded; saturate to keep the sign right
            v = v.saturating_mul(radix as i128).saturating_add(d as i128);
        }
    }
    if negative { -v } else { v }
}

/// Decode a multiline string body (GHC proposal 569), approximately:
/// common indentation is removed and a leading/trailing newline dropped.
fn process_multiline_string(body: &str) -> String {
    let lines: Vec<&str> = body.split('\n').collect();
    let indent = lines
        .iter()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or(0);
    let mut out: Vec<String> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if i == 0 {
            out.push(l.to_string());
        } else if l.len() >= indent {
            out.push(l[indent..].to_string());
        } else {
            out.push(l.trim_start().to_string());
        }
    }
    let mut s = out.join("\n");
    if s.starts_with('\n') {
        s.remove(0);
    }
    if s.ends_with('\n') {
        s.pop();
    }
    s
}
