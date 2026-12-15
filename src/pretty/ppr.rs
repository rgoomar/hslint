//! GHC's `Outputable` instances for the parsed syntax tree (GHC 9.12), in
//! the default dump style that HLint's `unsafePrettyPrint` uses.

use super::doc::*;
use crate::ast::*;

const TOP_PREC: u8 = 0;
const SIG_PREC: u8 = 1;
const FUN_PREC: u8 = 2;
const OP_PREC: u8 = 2;
const APP_PREC: u8 = 4;

fn t(s: &str) -> Doc {
    text(s)
}
fn bs(a: Doc, b: Doc) -> Doc {
    beside(a, b)
}
fn sp(a: Doc, b: Doc) -> Doc {
    beside_sp(a, b)
}
fn comma() -> Doc {
    char(',')
}
fn dcolon() -> Doc {
    t("::")
}
fn arrow() -> Doc {
    t("->")
}
fn darrow() -> Doc {
    t("=>")
}
fn equals() -> Doc {
    char('=')
}
fn vbar() -> Doc {
    char('|')
}

/// `interpp'SP`: comma-separated with `sep`.
fn interpp_sp_comma(xs: Vec<Doc>) -> Doc {
    sep(punctuate(comma(), xs))
}

/// `interppSP`
fn interpp_sp(xs: Vec<Doc>) -> Doc {
    sep(xs)
}

/// `pprWithCommas`
fn ppr_with_commas(xs: Vec<Doc>) -> Doc {
    fsep(punctuate(comma(), xs))
}

// ---------------------------------------------------------------------
// Names

thread_local! {
    static RENAMES: std::cell::RefCell<Option<std::collections::HashMap<String, String>>> = const { std::cell::RefCell::new(None) };
}

/// Print with some names replaced, as HLint's `replaceNames` does to every
/// `OccName`.
pub fn with_renames<R>(map: std::collections::HashMap<String, String>, f: impl FnOnce() -> R) -> R {
    RENAMES.with(|r| *r.borrow_mut() = Some(map));
    let res = f();
    RENAMES.with(|r| *r.borrow_mut() = None);
    res
}

fn occ_doc(occ: &str) -> Doc {
    RENAMES.with(|r| match &*r.borrow() {
        Some(m) => match m.get(occ) {
            Some(x) => t(x),
            None => t(occ),
        },
        None => t(occ),
    })
}

/// `ppr` of a RdrName.
pub fn ppr_rdr(n: &RdrName) -> Doc {
    match &n.qual {
        Some(m) => bs(bs(t(m), char('.')), occ_doc(&n.occ)),
        None => occ_doc(&n.occ),
    }
}

/// GHC's `isSymOcc` for a RdrName, taking its namespace into account.
pub fn is_sym_rdr(n: &RdrName) -> bool {
    let s: &str = &n.occ;
    // `replaceNames` makes every non-exact name a data constructor name.
    let renaming = !n.exact && RENAMES.with(|r| r.borrow().is_some());
    if n.ns == NameSpace::Data || renaming {
        return s == "->" || s.starts_with(':');
    }
    is_lex_sym(s)
}

fn starts_var_sym(c: char) -> bool {
    "!#$%&*+./<=>?@\\^|~-".contains(c) || (!c.is_ascii() && is_unicode_symbol(c))
}

fn is_unicode_symbol(c: char) -> bool {
    use unicode_general_category::{get_general_category, GeneralCategory::*};
    matches!(get_general_category(c), MathSymbol | CurrencySymbol | ModifierSymbol | OtherSymbol)
}

pub fn is_lex_sym(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if s == "->" || s.starts_with(':') {
        return true;
    }
    if s == "~R#" {
        return true;
    }
    let mut cs = s.chars();
    let c = cs.next().unwrap();
    starts_var_sym(c) && cs.all(|c| c == ':' || starts_var_sym(c))
}

pub fn ppr_prefix_occ(n: &RdrName) -> Doc {
    let d = ppr_rdr(n);
    if is_sym_rdr(n) { parens(d) } else { d }
}

pub fn ppr_infix_occ(n: &RdrName) -> Doc {
    let d = ppr_rdr(n);
    if is_sym_rdr(n) { d } else { bs(bs(char('`'), d), char('`')) }
}

// ---------------------------------------------------------------------
// Literals

fn show_char(c: char) -> String {
    let mut s = String::from("'");
    match c {
        '\'' => s.push_str("\\'"),
        '\\' => s.push_str("\\\\"),
        _ => s.push_str(&show_lit_char(c)),
    }
    s.push('\'');
    s
}

/// Haskell's `showLitChar`.
fn show_lit_char(c: char) -> String {
    match c {
        '\\' => "\\\\".to_string(),
        '\x07' => "\\a".to_string(),
        '\x08' => "\\b".to_string(),
        '\x0c' => "\\f".to_string(),
        '\n' => "\\n".to_string(),
        '\r' => "\\r".to_string(),
        '\t' => "\\t".to_string(),
        '\x0b' => "\\v".to_string(),
        '\x0e' => "\\SO".to_string(),
        '\x7f' => "\\DEL".to_string(),
        c if (c as u32) < 0x20 => {
            const NAMES: [&str; 32] = [
                "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "a", "b", "t", "n", "v", "f", "r", "SO", "SI", "DLE", "DC1",
                "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US",
            ];
            format!("\\{}", NAMES[c as usize])
        }
        c if (c as u32) > 0x7f => format!("\\{}", c as u32),
        c => c.to_string(),
    }
}

/// Haskell's `show` for a String.
pub fn show_string(s: &str) -> String {
    let mut out = String::from("\"");
    let cs: Vec<char> = s.chars().collect();
    for (i, c) in cs.iter().enumerate() {
        match c {
            '"' => out.push_str("\\\""),
            c => {
                let e = show_lit_char(*c);
                out.push_str(&e);
                // protect a following digit after a numeric escape, and
                // "\SO" followed by 'H'
                if let Some(n) = cs.get(i + 1) {
                    if e.starts_with('\\') && e[1..].chars().all(|x| x.is_ascii_digit()) && n.is_ascii_digit() {
                        out.push_str("\\&");
                    }
                    if e == "\\SO" && *n == 'H' {
                        out.push_str("\\&");
                    }
                }
            }
        }
    }
    out.push('"');
    out
}

pub fn ppr_lit(l: &Lit) -> Doc {
    match l {
        Lit::Char(src, c) => if src.is_empty() { t(&show_char(*c)) } else { t(src) },
        Lit::CharPrim(src, c) => if src.is_empty() { t(&format!("{}#", show_char(*c))) } else { t(src) },
        Lit::String(src, s) => {
            if src.is_empty() {
                t(&show_string(s))
            } else if src.starts_with("\"\"\"") {
                vcat(src.split('\n').map(t).collect())
            } else {
                t(src)
            }
        }
        Lit::StringPrim(src, s) => if src.is_empty() { t(&format!("{}#", show_string(s))) } else { t(src) },
        Lit::Int(src, v) | Lit::Integer(src, v) => if src.is_empty() { t(&v.to_string()) } else { t(src) },
        Lit::IntPrim(src, v) => if src.is_empty() { t(&format!("{}#", v)) } else { t(src) },
        Lit::WordPrim(src, v) => if src.is_empty() { t(&format!("{}##", v)) } else { t(src) },
        Lit::Int8Prim(src, v) | Lit::Int16Prim(src, v) | Lit::Int32Prim(src, v) | Lit::Int64Prim(src, v) => {
            if src.is_empty() { t(&v.to_string()) } else { t(src) }
        }
        Lit::Word8Prim(src, v) | Lit::Word16Prim(src, v) | Lit::Word32Prim(src, v) | Lit::Word64Prim(src, v) => {
            if src.is_empty() { t(&v.to_string()) } else { t(src) }
        }
        Lit::Rat(f) => t(&f.src),
        Lit::FloatPrim(f) => t(&format!("{}#", f.src)),
        Lit::DoublePrim(f) => t(&format!("{}##", f.src)),
    }
}

pub fn ppr_overlit(l: &OverLit) -> Doc {
    match &l.val {
        OverLitVal::Integral(i) => {
            if i.src.is_empty() {
                t(&i.val.to_string())
            } else {
                t(&i.src)
            }
        }
        OverLitVal::Fractional(f) => t(&f.src),
        OverLitVal::IsString(src, s) => if src.is_empty() { t(&show_string(s)) } else { t(src) },
    }
}

fn lit_needs_parens(p: u8, l: &Lit) -> bool {
    match l {
        Lit::Int(_, v) | Lit::Integer(_, v) => p > TOP_PREC && *v < 0,
        Lit::Rat(f) => p > TOP_PREC && f.neg,
        _ => false,
    }
}

fn overlit_needs_parens(p: u8, l: &OverLit) -> bool {
    match &l.val {
        OverLitVal::Integral(i) => p > TOP_PREC && i.neg,
        OverLitVal::Fractional(f) => p > TOP_PREC && f.neg,
        OverLitVal::IsString(..) => false,
    }
}

// ---------------------------------------------------------------------
// Expressions

pub fn ppr_lexpr(e: &LExpr) -> Doc {
    ppr_expr(&e.node)
}

fn ppr_infix_expr(e: &Expr) -> Option<Doc> {
    match e {
        Expr::Var(n) => Some(ppr_infix_occ(&n.node)),
        Expr::UnboundVar(n) => Some(ppr_infix_occ(n)),
        _ => None,
    }
}

pub fn ppr_expr(e: &Expr) -> Doc {
    match e {
        Expr::Var(n) => ppr_prefix_occ(&n.node),
        Expr::UnboundVar(n) => ppr_prefix_occ(n),
        Expr::IPVar(n) => bs(char('?'), t(n)),
        Expr::OverLabel(src, l) => bs(char('#'), if src.is_empty() { t(l) } else { t(src) }),
        Expr::Lit(l) => ppr_lit(l),
        Expr::OverLit(l) => ppr_overlit(l),
        Expr::Par(x) => parens(ppr_lexpr(x)),
        Expr::PragE(p, x) => sep(vec![ppr_prag_e(p), ppr_lexpr(x)]),
        Expr::App(..) | Expr::AppType(..) => ppr_apps(e),
        Expr::OpApp(e1, op, e2) => {
            let pp_e1 = ppr_lexpr(e1);
            let pp_e2 = ppr_lexpr(e2);
            match ppr_infix_expr(&op.node) {
                Some(pp_op) => hang(pp_e1, 2, sep(vec![pp_op, nest(2, pp_e2)])),
                None => hang(ppr_lexpr(op), 2, sep(vec![pp_e1, pp_e2])),
            }
        }
        Expr::NegApp(x) => sp(char('-'), ppr_lexpr(x)),
        Expr::SectionL(x, op) => {
            let pp_expr = ppr_lexpr(x);
            match ppr_infix_expr(&op.node) {
                Some(v) => sep(vec![pp_expr, v]),
                None => hang(hsep(vec![t(" \\ x_ ->"), ppr_lexpr(op)]), 4, hsep(vec![pp_expr, t("x_ )")])),
            }
        }
        Expr::SectionR(op, x) => {
            let pp_expr = ppr_lexpr(x);
            match ppr_infix_expr(&op.node) {
                Some(v) => sep(vec![v, pp_expr]),
                None => hang(hsep(vec![t("( \\ x_ ->"), ppr_lexpr(op), t("x_")]), 4, bs(pp_expr, char(')'))),
            }
        }
        Expr::ExplicitTuple(args, boxity) => {
            if args.len() == 1 && *boxity == Boxity::Boxed {
                if let TupArg::Present(x) = &args[0].node {
                    return hsep(vec![t("MkSolo"), ppr_lexpr(x)]);
                }
            }
            let mut docs = Vec::new();
            for (i, a) in args.iter().enumerate() {
                let punc = match args.get(i + 1) {
                    Some(n) => match n.node {
                        TupArg::Present(_) => bs(comma(), char(' ')),
                        TupArg::Missing => comma(),
                    },
                    None => empty(),
                };
                match &a.node {
                    TupArg::Present(x) => docs.push(bs(ppr_lexpr(x), punc)),
                    TupArg::Missing => docs.push(punc),
                }
            }
            tuple_parens(*boxity == Boxity::Unboxed, fcat(docs))
        }
        Expr::ExplicitSum(alt, arity, x) => {
            let bars = |n: u32| hsep((0..n).map(|_| char('|')).collect());
            hsep(vec![t("(#"), bars(alt - 1), ppr_lexpr(x), bars(arity - alt), t("#)")])
        }
        Expr::Lam(variant, mg) => match variant {
            LamVariant::Single => ppr_matches(mg),
            v => sep(vec![sep(vec![lam_case_keyword(*v)]), nest(2, ppr_matches(mg))]),
        },
        Expr::Case(scrut, mg) => {
            let pp_alts = if mg.alts.node.is_empty() { t("{}") } else { nest(2, ppr_matches(mg)) };
            sep(vec![sep(vec![t("case"), nest(4, ppr_lexpr(scrut)), t("of")]), pp_alts])
        }
        Expr::If(c, a, b) => sep(vec![
            hsep(vec![t("if"), nest(2, ppr_lexpr(c)), t("then")]),
            nest(4, ppr_lexpr(a)),
            t("else"),
            nest(4, ppr_lexpr(b)),
        ]),
        Expr::MultiIf(alts) => {
            let docs = alts
                .iter()
                .map(|g| {
                    let guards = interpp_sp_comma(g.node.guards.iter().map(ppr_stmt).collect());
                    let one = vec![guards, sp(t("->"), ppr_lexpr(&g.node.body))];
                    let mut it = one.into_iter();
                    let h = it.next().unwrap();
                    hang(vbar(), 2, hang(h, 2, sep(it.collect())))
                })
                .collect();
            hang(t("if"), 3, vcat(docs))
        }
        Expr::Let(binds, body) => {
            if let Expr::Let(..) = body.node {
                sep(vec![hang(t("let"), 2, hsep(vec![ppr_local_binds(binds), t("in")])), ppr_lexpr(body)])
            } else {
                sep(vec![hang(t("let"), 2, ppr_local_binds(binds)), hang(t("in"), 2, ppr_lexpr(body))])
            }
        }
        Expr::Do(flavour, stmts, _) => ppr_do(flavour, &stmts.node),
        Expr::ExplicitList(es) => brackets(fsep(punctuate(comma(), es.iter().map(ppr_lexpr).collect()))),
        Expr::RecordCon(con, flds) => hang(ppr_rdr(&con.node), 2, ppr_rec_fields_expr(flds)),
        Expr::RecordUpd(x, flds) => {
            let items: Vec<Doc> = match flds {
                RecUpdFields::Regular(fs) => fs.iter().map(|f| ppr_field_bind(&f.node.lhs.node, f.node.pun, || ppr_lexpr(&f.node.rhs))).collect(),
                RecUpdFields::Overloaded(fs) => fs
                    .iter()
                    .map(|f| {
                        let lhs = hcat(punctuate(char('.'), f.node.lhs.node.iter().map(|x| t(&x.node)).collect()));
                        if f.node.pun { lhs } else { sp(lhs, sp(equals(), ppr_lexpr(&f.node.rhs))) }
                    })
                    .collect(),
            };
            hang(ppr_lexpr(x), 2, braces(fsep(punctuate(comma(), items))))
        }
        Expr::GetField(x, f) => bs(bs(ppr_lexpr(x), char('.')), t(&f.node)),
        Expr::Projection(fs) => {
            let mut v = vec![char('.')];
            v.extend(punctuate(char('.'), fs.iter().map(|f| t(&f.node)).collect()));
            parens(hcat(v))
        }
        Expr::ExprWithTySig(x, sig) => hang(sp(nest(2, ppr_lexpr(x)), dcolon()), 4, ppr_sig_type(sig)),
        Expr::ArithSeq(info) => brackets(ppr_arith_seq(info)),
        Expr::TypedSplice(x) => bs(t("$$"), ppr_lexpr(x)),
        Expr::UntypedSplice(s) => ppr_splice(s, true),
        Expr::TypedBracket(x) => sp(sp(t("[||"), ppr_lexpr(x)), t("||]")),
        Expr::UntypedBracket(q) => ppr_quote(q),
        Expr::Proc(p, cmd) => hsep(vec![t("proc"), ppr_lpat(p), t("->"), ppr_cmd(&cmd.node)]),
        Expr::Static(x) => hsep(vec![t("static"), ppr_lexpr(x)]),
        Expr::EmbTy(ty) => hsep(vec![t("type"), ppr_ltype(ty)]),
        Expr::Qual(ctx, body) => {
            let c = match ctx.node.len() {
                0 => sp(parens(empty()), darrow()),
                1 => sp(ppr_lexpr(&ctx.node[0]), darrow()),
                _ => sp(parens(interpp_sp_comma(ctx.node.iter().map(ppr_lexpr).collect())), darrow()),
            };
            sep(vec![c, ppr_lexpr(body)])
        }
        Expr::ForAll(tele, body) => sep(vec![ppr_forall_tele(tele), ppr_lexpr(body)]),
        Expr::FunArr(m, a, b) => {
            let arr = match m {
                None => t("%1 ->"),
                Some(m) => sp(beside(t("%"), ppr_lexpr(m)), arrow()),
            };
            sep(vec![ppr_lexpr(a), sp(arr, ppr_lexpr(b))])
        }
        // Pattern syntax, printed as the pattern would be
        Expr::PAs(n, x) => hcat(vec![ppr_prefix_occ(&n.node), char('@'), ppr_lexpr(x)]),
        Expr::PLazy(x) => bs(char('~'), ppr_lexpr(x)),
        Expr::PBang(x) => bs(char('!'), ppr_lexpr(x)),
        Expr::PView(a, b) => sep(vec![ppr_lexpr(a), sp(arrow(), ppr_lexpr(b))]),
        Expr::POr(xs) => fsep(punctuate(char(';'), xs.iter().map(ppr_lexpr).collect())),
        Expr::PArrApp(f, a, ho, ltr) => {
            let (l, r) = if *ltr { (f, a) } else { (a, f) };
            let op = match (ho, ltr) {
                (false, true) => "-<",
                (false, false) => ">-",
                (true, true) => "-<<",
                (true, false) => ">>-",
            };
            hsep(vec![ppr_lexpr(l), t(op), ppr_lexpr(r)])
        }
        Expr::PBoxedSum(alt, arity, x) => {
            let bars = |n: u32| hsep((0..n).map(|_| char('|')).collect());
            hsep(vec![t("("), bars(alt - 1), ppr_lexpr(x), bars(arity - alt), t(")")])
        }
        Expr::PArrForm(op, xs) => {
            let mut v = vec![t("(|"), ppr_lexpr(op)];
            v.extend(xs.iter().map(ppr_lexpr));
            v.push(t("|)"));
            hsep(v)
        }
        Expr::PTypeAbs(ty) => bs(char('@'), ppr_ltype(ty)),
    }
}

fn lam_case_keyword(v: LamVariant) -> Doc {
    match v {
        LamVariant::Single => t("\\"),
        LamVariant::Case => t("\\case"),
        LamVariant::Cases => t("\\cases"),
    }
}

fn ppr_prag_e(p: &PragE) -> Doc {
    match p {
        PragE::Scc(src, lbl) => {
            let s = if src.is_empty() { t("{-# SCC") } else { t(src) };
            sp(sp(s, t(lbl)), t("#-}"))
        }
    }
}

fn tuple_parens(unboxed: bool, d: Doc) -> Doc {
    if unboxed { sp(sp(t("(#"), d), t("#)")) } else { parens(d) }
}

fn ppr_apps(e: &Expr) -> Doc {
    let mut args: Vec<Doc> = Vec::new();
    let mut cur = e;
    loop {
        match cur {
            Expr::App(f, x) => {
                args.push(ppr_lexpr(x));
                cur = &f.node;
            }
            Expr::AppType(f, ty) => {
                args.push(bs(t("@"), ppr_ltype(ty)));
                cur = &f.node;
            }
            _ => break,
        }
    }
    args.reverse();
    hang(ppr_expr(cur), 2, fsep(args))
}

fn ppr_arith_seq(info: &ArithSeqInfo) -> Doc {
    let dd = || t(" .. ");
    match info {
        ArithSeqInfo::From(a) => hcat(vec![ppr_lexpr(a), dd()]),
        ArithSeqInfo::FromThen(a, b) => hcat(vec![ppr_lexpr(a), comma(), char(' '), ppr_lexpr(b), dd()]),
        ArithSeqInfo::FromTo(a, b) => hcat(vec![ppr_lexpr(a), dd(), ppr_lexpr(b)]),
        ArithSeqInfo::FromThenTo(a, b, c) => hcat(vec![ppr_lexpr(a), comma(), char(' '), ppr_lexpr(b), dd(), ppr_lexpr(c)]),
    }
}

pub fn ppr_splice(s: &Splice, dollar: bool) -> Doc {
    match s {
        Splice::Expr(e) => {
            if dollar {
                bs(t("$"), ppr_lexpr(e))
            } else {
                ppr_lexpr(e)
            }
        }
        Splice::QuasiQuote(b) => hcat(vec![char('['), ppr_rdr(&b.0.node), vbar(), t(&b.1.node), t("|]")]),
    }
}

fn th_brackets(kind: Doc, body: Doc) -> Doc {
    sp(sp(bs(bs(char('['), kind), vbar()), body), t("|]"))
}

fn ppr_quote(q: &Quote) -> Doc {
    match q {
        Quote::ExpBr(e, _) => th_brackets(empty(), ppr_lexpr(e)),
        Quote::PatBr(p) => th_brackets(char('p'), ppr_lpat(p)),
        Quote::DecBrL(ds) => th_brackets(char('d'), vcat(ds.iter().map(ppr_ldecl).collect())),
        Quote::TypBr(ty) => th_brackets(char('t'), ppr_ltype(ty)),
        Quote::VarBr(true, n) => bs(char('\''), ppr_prefix_occ(&n.node)),
        Quote::VarBr(false, n) => bs(t("''"), ppr_prefix_occ(&n.node)),
    }
}

fn ppr_field_bind(lhs: &RdrName, pun: bool, rhs: impl FnOnce() -> Doc) -> Doc {
    let l = ppr_prefix_occ(lhs);
    if pun { l } else { sp(l, sp(equals(), rhs())) }
}

fn ppr_rec_fields_expr(f: &RecFields<LExpr>) -> Doc {
    let mut items: Vec<Doc> = Vec::new();
    let n = f.dotdot.as_ref().map(|d| d.node).unwrap_or(f.fields.len());
    for x in f.fields.iter().take(n) {
        items.push(ppr_field_bind(&x.node.lhs.node, x.node.pun, || ppr_lexpr(&x.node.rhs)));
    }
    if f.dotdot.is_some() {
        items.push(t(".."));
    }
    braces(fsep(punctuate(comma(), items)))
}

fn ppr_rec_fields_pat(f: &RecFields<LPat>) -> Doc {
    let mut items: Vec<Doc> = Vec::new();
    let n = f.dotdot.as_ref().map(|d| d.node).unwrap_or(f.fields.len());
    for x in f.fields.iter().take(n) {
        items.push(ppr_field_bind(&x.node.lhs.node, x.node.pun, || ppr_lpat(&x.node.rhs)));
    }
    if f.dotdot.is_some() {
        items.push(t(".."));
    }
    braces(fsep(punctuate(comma(), items)))
}

// ---------------------------------------------------------------------
// Matches, GRHSs and statements

#[derive(Clone, Copy, PartialEq)]
pub enum Ctx {
    FunRhs,
    CaseAlt,
    LamAlt,
    IfAlt,
    PatBindRhs,
    StmtCtxt,
}

pub fn ctx_of(m: &MatchContext) -> Ctx {
    match m {
        MatchContext::FunRhs { .. } => Ctx::FunRhs,
        MatchContext::CaseAlt => Ctx::CaseAlt,
        MatchContext::LamAlt(_) => Ctx::LamAlt,
        MatchContext::IfAlt => Ctx::IfAlt,
        MatchContext::PatBindRhs => Ctx::PatBindRhs,
        MatchContext::StmtCtxt => Ctx::StmtCtxt,
        MatchContext::RecUpd => Ctx::PatBindRhs,
    }
}

fn match_separator(c: Ctx) -> Doc {
    match c {
        Ctx::FunRhs | Ctx::PatBindRhs => t("="),
        Ctx::StmtCtxt => t("<-"),
        _ => t("->"),
    }
}

pub fn ppr_matches(mg: &MatchGroup) -> Doc {
    vcat(mg.alts.node.iter().map(|m| ppr_match(&m.node)).collect())
}

pub fn ppr_match(m: &Match) -> Doc {
    let pats = &m.pats.node;
    let (herald, other): (Doc, &[LPat]) = match &m.ctxt {
        MatchContext::FunRhs { fun, infix, strict } => {
            if *strict {
                (bs(char('!'), ppr_prefix_occ(&fun.node)), &pats[..])
            } else if !*infix {
                (ppr_prefix_occ(&fun.node), &pats[..])
            } else if pats.len() >= 2 {
                let pp_infix = sp(sp(ppr_parend_lpat(OP_PREC, &pats[0]), ppr_infix_occ(&fun.node)), ppr_parend_lpat(OP_PREC, &pats[1]));
                if pats.len() == 2 { (pp_infix, &[][..]) } else { (parens(pp_infix), &pats[2..]) }
            } else {
                (ppr_prefix_occ(&fun.node), &pats[..])
            }
        }
        MatchContext::LamAlt(LamVariant::Single) => (char('\\'), &pats[..]),
        MatchContext::LamAlt(LamVariant::Cases) => {
            if pats.is_empty() {
                (empty(), &[][..])
            } else {
                (ppr_parend_lpat(APP_PREC, &pats[0]), &pats[1..])
            }
        }
        _ => match pats.len() {
            0 => (empty(), &[][..]),
            _ => (ppr_lpat(&pats[0]), &[][..]),
        },
    };
    let mut hd = vec![herald];
    hd.extend(other.iter().map(|p| nest(2, ppr_parend_lpat(APP_PREC, p))));
    sep(vec![sep(hd), nest(2, ppr_grhss(ctx_of(&m.ctxt), &m.grhss))])
}

pub fn ppr_grhss(ctx: Ctx, g: &GRHSs) -> Doc {
    let body = vcat(g.grhss.iter().map(|x| ppr_grhs(ctx, &x.node)).collect());
    if matches!(g.binds, LocalBinds::Empty) {
        body
    } else {
        above(body, above(t("where"), nest(4, ppr_local_binds(&g.binds))))
    }
}

pub fn ppr_grhs(ctx: Ctx, g: &GRHS) -> Doc {
    let rhs = sp(match_separator(ctx), ppr_lexpr(&g.body));
    if g.guards.is_empty() {
        rhs
    } else {
        sep(vec![sp(vbar(), interpp_sp_comma(g.guards.iter().map(ppr_stmt).collect())), rhs])
    }
}

pub fn ppr_stmt(s: &LStmt) -> Doc {
    match &s.node {
        Stmt::Last(e) => ppr_lexpr(e),
        Stmt::Bind(p, e) => hsep(vec![ppr_lpat(p), t("<-"), ppr_lexpr(e)]),
        Stmt::Let(b) => hsep(vec![t("let"), ppr_local_binds(b)]),
        Stmt::Body(e) => ppr_lexpr(e),
        Stmt::Par(blocks) => sep(punctuate(t(" | "), blocks.iter().map(|b| interpp_sp_comma(b.iter().map(ppr_stmt).collect())).collect())),
        Stmt::Trans(ts) => {
            let mut v: Vec<Doc> = ts.stmts.iter().map(ppr_stmt).collect();
            let pby = match &ts.by {
                None => empty(),
                Some(b) => sp(t("by"), ppr_lexpr(b)),
            };
            v.push(match ts.form {
                TransForm::Then => sep(vec![t("then"), nest(2, ppr_lexpr(&ts.using)), nest(2, pby)]),
                TransForm::Group => sep(vec![t("then group"), nest(2, pby), nest(2, sp(t("using"), ppr_lexpr(&ts.using)))]),
            });
            sep(punctuate(comma(), v))
        }
        Stmt::Rec(stmts) => sp(t("rec"), vcat(vec![vcat(stmts.node.iter().map(ppr_stmt).collect())])),
    }
}

pub fn ppr_do(flavour: &DoFlavour, stmts: &[LStmt]) -> Doc {
    let prefix = |m: &Option<crate::span::Str>| match m {
        Some(m) => bs(t(m), char('.')),
        None => empty(),
    };
    match flavour {
        DoFlavour::DoExpr(m) => sp(bs(prefix(m), t("do")), vcat(stmts.iter().map(ppr_stmt).collect())),
        DoFlavour::MDoExpr(m) => sp(bs(prefix(m), t("mdo")), vcat(stmts.iter().map(ppr_stmt).collect())),
        DoFlavour::GhciStmt => sp(t("do"), vcat(stmts.iter().map(ppr_stmt).collect())),
        DoFlavour::ListComp | DoFlavour::MonadComp => brackets(ppr_comp(stmts)),
    }
}

fn ppr_comp(stmts: &[LStmt]) -> Doc {
    if let Some((last, init)) = stmts.split_last() {
        if let Stmt::Last(body) = &last.node {
            if init.is_empty() {
                return ppr_lexpr(body);
            }
            return hang(sp(ppr_lexpr(body), vbar()), 2, interpp_sp_comma(init.iter().map(ppr_stmt).collect()));
        }
    }
    interpp_sp_comma(stmts.iter().map(ppr_stmt).collect())
}

fn ppr_cmd_match(herald: Doc, m: &Located<CmdMatch>) -> Doc {
    let mut hd = vec![herald];
    hd.extend(m.node.pats.iter().map(|p| ppr_parend_lpat(APP_PREC, p)));
    let rhs: Vec<Doc> = m
        .node
        .grhss
        .iter()
        .map(|g| {
            let (guards, c) = &g.node;
            if guards.is_empty() {
                sp(arrow(), ppr_cmd(c))
            } else {
                sep(vec![sp(vbar(), interpp_sp_comma(guards.iter().map(ppr_stmt).collect())), sp(arrow(), ppr_cmd(c))])
            }
        })
        .collect();
    sep(vec![hsep(hd), nest(2, vcat(rhs))])
}

pub fn ppr_cmd(c: &LCmd) -> Doc {
    match &c.node {
        Cmd::Par(c) => parens(ppr_cmd(c)),
        Cmd::App(..) => {
            // `collect_args`
            let mut args = Vec::new();
            let mut f = c;
            while let Cmd::App(g, e) = &f.node {
                args.push(ppr_lexpr(e));
                f = g;
            }
            args.reverse();
            hang(ppr_cmd(f), 2, sep(args))
        }
        Cmd::ArrApp(f, a, ho, ltr) => {
            let (l, r) = if *ltr { (f, a) } else { (a, f) };
            let op = match (ho, ltr) {
                (false, true) => "-<",
                (false, false) => ">-",
                (true, true) => "-<<",
                (true, false) => ">>-",
            };
            hsep(vec![ppr_lexpr(l), t(op), ppr_lexpr(r)])
        }
        Cmd::Do(stmts) => sp(
            t("do"),
            vcat(
                stmts
                    .node
                    .iter()
                    .map(|s| match &s.node {
                        CmdStmt::Body(c) => ppr_cmd(c),
                        CmdStmt::Bind(p, c) => hsep(vec![ppr_lpat(p), t("<-"), ppr_cmd(c)]),
                        CmdStmt::Let(b) => hsep(vec![t("let"), ppr_local_binds(b)]),
                        CmdStmt::Rec(_) => t("rec"),
                    })
                    .collect(),
            ),
        ),
        Cmd::If(e, a, b) => sep(vec![hsep(vec![t("if"), nest(2, ppr_lexpr(e)), t("then")]), nest(4, ppr_cmd(a)), t("else"), nest(4, ppr_cmd(b))]),
        Cmd::Let(b, c) => sep(vec![hang(t("let"), 2, ppr_local_binds(b)), hang(t("in"), 2, ppr_cmd(c))]),
        Cmd::ArrForm(op, infix, cs) => {
            let infix_ok = match &op.node {
                Expr::Var(v) => cs.len() == 2 && (*infix || is_sym_rdr(&v.node)),
                _ => false,
            };
            if let (true, Expr::Var(v)) = (infix_ok, &op.node) {
                hang(ppr_cmd(&cs[0].node), 4, sep(vec![ppr_infix_occ(&v.node), ppr_cmd(&cs[1].node)]))
            } else {
                hang(sp(t("(|"), ppr_lexpr(op)), 4, sp(sep(cs.iter().map(|c| ppr_cmd(&c.node)).collect()), t("|)")))
            }
        }
        Cmd::Lam(_, mg) => vcat(mg.alts.node.iter().map(|m| ppr_cmd_match(char('\\'), m)).collect()),
        Cmd::Case(e, mg) => hang(
            hsep(vec![t("case"), ppr_lexpr(e), t("of")]),
            2,
            vcat(mg.alts.node.iter().map(|m| ppr_cmd_match(empty(), m)).collect()),
        ),
    }
}

// ---------------------------------------------------------------------
// Bindings and signatures

pub fn ppr_local_binds(b: &LocalBinds) -> Doc {
    match b {
        LocalBinds::Empty => empty(),
        LocalBinds::Val(_, binds, sigs) => vcat(ppr_binds_for_user(binds, sigs)),
        LocalBinds::IP(_, binds) => vcat(
            binds
                .iter()
                .map(|x| sp(sp(bs(char('?'), t(&x.node.name.node)), equals()), ppr_lexpr(&x.node.expr)))
                .collect(),
        ),
    }
}

/// `pprLHsBindsForUser`: signatures and bindings sorted by location.
pub fn ppr_binds_for_user(binds: &[LBind], sigs: &[LSig]) -> Vec<Doc> {
    let mut decls: Vec<(crate::span::Span, Doc)> = Vec::new();
    for s in sigs {
        decls.push((s.span, ppr_sig(&s.node)));
    }
    for b in binds {
        decls.push((b.span, ppr_bind(&b.node)));
    }
    // leftmost_smallest: by start position, then end position (smallest
    // first). Unhelpful spans sort after real ones.
    decls.sort_by(|a, b| {
        let ka = (!a.0.is_real(), a.0.sl, a.0.sc, a.0.el, a.0.ec);
        let kb = (!b.0.is_real(), b.0.sl, b.0.sc, b.0.el, b.0.ec);
        ka.cmp(&kb)
    });
    decls.into_iter().map(|x| x.1).collect()
}

pub fn ppr_bind(b: &Bind) -> Doc {
    match b {
        Bind::Fun { matches, .. } => ppr_matches(matches),
        Bind::Pat { lhs, mult, rhs } => {
            let m = match mult {
                MultAnn::None => empty(),
                MultAnn::One => t("%1"),
                MultAnn::Ty(ty) => beside(t("%"), ppr_ltype(ty)),
            };
            sp(m, sep(vec![ppr_lpat(lhs), nest(2, ppr_grhss(Ctx::PatBindRhs, rhs))]))
        }
        Bind::PatSyn(ps) => ppr_patsyn(ps),
    }
}

fn ppr_patsyn(ps: &PatSynBind) -> Doc {
    let lhs = match &ps.args {
        PatSynArgs::Prefix(vs) => hsep(std::iter::once(ppr_prefix_occ(&ps.id.node)).chain(vs.iter().map(|v| ppr_rdr(&v.node))).collect()),
        PatSynArgs::Infix(a, b) => hsep(vec![ppr_rdr(&a.node), ppr_infix_occ(&ps.id.node), ppr_rdr(&b.node)]),
        PatSynArgs::Record(vs) => hsep(vec![
            ppr_prefix_occ(&ps.id.node),
            braces(sep(punctuate(comma(), vs.iter().map(|v| ppr_rdr(&v.node)).collect()))),
        ]),
    };
    let ppr_lhs = sp(t("pattern"), lhs);
    match &ps.dir {
        PatSynDir::Unidirectional => sp(sp(ppr_lhs, t("<-")), ppr_lpat(&ps.def)),
        PatSynDir::ImplicitBidirectional => sp(sp(ppr_lhs, equals()), ppr_lpat(&ps.def)),
        PatSynDir::ExplicitBidirectional(mg) => above(
            sp(sp(sp(ppr_lhs, t("<-")), ppr_lpat(&ps.def)), t("where")),
            nest(2, ppr_matches(mg)),
        ),
    }
}

fn ppr_var_sig(vars: &[LName], ty: Doc) -> Doc {
    let pprvars = hsep(punctuate(comma(), vars.iter().map(|v| ppr_prefix_occ(&v.node)).collect()));
    sep(vec![sp(pprvars, dcolon()), nest(2, ty)])
}

fn ppr_activation(a: &Activation) -> Doc {
    match a {
        Activation::Always => empty(),
        Activation::Active(src, n) => brackets(if src.is_empty() { t(&n.to_string()) } else { t(src) }),
        Activation::ActiveBefore(src, n) => brackets(bs(char('~'), if src.is_empty() { t(&n.to_string()) } else { t(src) })),
        Activation::Never => brackets(char('~')),
    }
}

fn inline_name(k: InlineSpec) -> &'static str {
    match k {
        InlineSpec::Inline => "INLINE",
        InlineSpec::Inlinable => "INLINABLE",
        InlineSpec::NoInline => "NOINLINE",
        InlineSpec::Opaque => "OPAQUE",
        InlineSpec::NoUserInline => "",
    }
}

fn ppr_inline(p: &InlinePragma) -> Doc {
    // pprInline: the activation and CONLIKE, the name is in the prefix
    let conlike = if p.conlike { t("CONLIKE") } else { empty() };
    let act = match (&p.kind, &p.activation) {
        (InlineSpec::NoInline, Activation::Never) => empty(),
        (InlineSpec::Opaque, _) => empty(),
        (_, a) => ppr_activation(a),
    };
    sp(conlike, act)
}

pub fn ppr_sig(s: &Sig) -> Doc {
    match s {
        Sig::TypeSig(vars, ty) => ppr_var_sig(vars, ppr_sig_type(ty)),
        Sig::ClassOpSig(dflt, vars, ty) => {
            if *dflt {
                sp(t("default"), ppr_var_sig(vars, ppr_sig_type(ty)))
            } else {
                ppr_var_sig(vars, ppr_sig_type(ty))
            }
        }
        Sig::PatSynSig(names, ty) => sp(t("pattern"), ppr_var_sig(names, ppr_sig_type(ty))),
        Sig::FixSig(f) => ppr_fixity_sig(f),
        Sig::InlineSig(n, p) => {
            let pfx = if p.src.is_empty() { sp(t("{-#"), t(inline_name(p.kind))) } else { t(&p.src) };
            sp(sp(sp(pfx, ppr_inline(p)), ppr_prefix_occ(&n.node)), t("#-}"))
        }
        Sig::SpecSig(n, tys, p) => {
            let pfx = if p.src.is_empty() { t("{-# SPECIALISE") } else { t(&p.src) };
            // `pprInline` leaves the keyword to the pragma's source text
            let pp_inl = ppr_activation(&p.activation);
            let body = sp(pp_inl, ppr_var_sig(std::slice::from_ref(n), interpp_sp_comma(tys.iter().map(ppr_sig_type).collect())));
            sp(sp(pfx, body), t("#-}"))
        }
        Sig::SpecSigE(bx_) => {
            let (b, e, p) = &**bx_;
            let pfx = if p.src.is_empty() { t("{-# SPECIALISE") } else { t(&p.src) };
            // `pprInline` leaves the keyword to the pragma's source text
            let pp_inl = ppr_activation(&p.activation);
            let body = sp(pp_inl, hang(ppr_rule_bndrs(&b.ty_bndrs, &b.tm_bndrs), 2, ppr_lexpr(e)));
            sp(sp(pfx, body), t("#-}"))
        }
        Sig::SpecInstSig(src, ty) => sp(sp(t(src), sp(t("instance"), ppr_sig_type(ty))), t("#-}")),
        Sig::MinimalSig(src, bf) => sp(sp(t(src), ppr_boolformula(&bf.node)), t("#-}")),
        Sig::SCCFunSig(src, n, lbl) => {
            let l = match lbl {
                Some(l) => t(&l.node.0),
                None => empty(),
            };
            sp(sp(t(src), sp(ppr_rdr(&n.node), l)), t("#-}"))
        }
        Sig::CompleteMatchSig(src, cs, ty) => {
            let names = hsep(punctuate(comma(), cs.iter().map(|c| ppr_rdr(&c.node)).collect()));
            let opt = match ty {
                Some(tc) => sp(dcolon(), ppr_rdr(&tc.node)),
                None => empty(),
            };
            sp(sp(t(src), sp(names, opt)), t("#-}"))
        }
    }
}

fn ppr_boolformula(b: &BooleanFormula) -> Doc {
    match b {
        BooleanFormula::Var(n) => ppr_prefix_occ(&n.node),
        BooleanFormula::And(xs) => fsep(punctuate(comma(), xs.iter().map(|x| ppr_boolformula(&x.node)).collect())),
        BooleanFormula::Or(xs) => fsep(punctuate(t(" |"), xs.iter().map(|x| ppr_boolformula(&x.node)).collect())),
        BooleanFormula::Parens(x) => parens(ppr_boolformula(&x.node)),
    }
}

fn ppr_fixity_sig(f: &FixitySig) -> Doc {
    let dir = match f.dir {
        FixityDir::InfixL => "infixl",
        FixityDir::InfixR => "infixr",
        FixityDir::InfixN => "infix",
    };
    let fix = hsep(vec![t(dir), t(&f.prec.to_string())]);
    let ns = match f.namespace {
        Some(true) => t("type"),
        Some(false) => t("data"),
        None => empty(),
    };
    let ops = hsep(punctuate(comma(), f.names.iter().map(|n| ppr_infix_occ(&n.node)).collect()));
    sep(vec![fix, ns, ops])
}

// ---------------------------------------------------------------------
// Patterns

pub fn ppr_lpat(p: &LPat) -> Doc {
    ppr_pat(&p.node)
}

pub fn pat_needs_parens(p: u8, pat: &Pat) -> bool {
    match pat {
        Pat::NPlusK(..) => p > OP_PREC,
        Pat::Or(_) => p > TOP_PREC,
        Pat::Splice(_) => false,
        Pat::Con(_, d) => match d {
            ConPatDetails::Prefix(ts, args) => p >= APP_PREC && (!args.is_empty() || !ts.is_empty()),
            ConPatDetails::Infix(..) => p >= OP_PREC,
            ConPatDetails::Rec(_) => false,
        },
        Pat::Sig(..) => p >= SIG_PREC,
        Pat::View(..) => true,
        Pat::EmbTy(_) => true,
        Pat::Invis(_) => false,
        Pat::Tuple(ps, Boxity::Boxed) if ps.len() == 1 => p >= APP_PREC,
        Pat::Lit(l) => lit_needs_parens(p, l),
        Pat::NPat(l, neg) => {
            // NPat with a negation prints a '-'; a literal is negative if
            // its source is negative
            *neg && p > TOP_PREC || overlit_needs_parens(p, &l.node)
        }
        _ => false,
    }
}

pub fn ppr_parend_lpat(prec: u8, p: &LPat) -> Doc {
    ppr_parend_pat(prec, &p.node)
}

pub fn ppr_parend_pat(prec: u8, p: &Pat) -> Doc {
    if pat_needs_parens(prec, p) { parens(ppr_pat(p)) } else { ppr_pat(p) }
}

pub fn ppr_pat(p: &Pat) -> Doc {
    match p {
        Pat::Var(n) => ppr_prefix_occ(&n.node),
        Pat::Wild => char('_'),
        Pat::Lazy(x) => bs(char('~'), ppr_parend_lpat(APP_PREC, x)),
        Pat::Bang(x) => bs(char('!'), ppr_parend_lpat(APP_PREC, x)),
        Pat::As(n, x) => hcat(vec![ppr_prefix_occ(&n.node), char('@'), ppr_parend_lpat(APP_PREC, x)]),
        Pat::View(e, x) => hcat(vec![ppr_lexpr(e), t(" -> "), ppr_lpat(x)]),
        Pat::Par(x) => parens(ppr_lpat(x)),
        Pat::Lit(l) => ppr_lit(l),
        Pat::NPat(l, neg) => {
            if *neg {
                bs(char('-'), ppr_overlit(&l.node))
            } else {
                ppr_overlit(&l.node)
            }
        }
        Pat::NPlusK(n, k) => hcat(vec![ppr_rdr(&n.node), char('+'), ppr_overlit(&k.node)]),
        Pat::Splice(s) => ppr_splice(s, true),
        Pat::Sig(x, ty) => sp(sp(ppr_lpat(x), dcolon()), ppr_ltype(ty)),
        Pat::List(ps) => brackets(interpp_sp_comma(ps.iter().map(ppr_lpat).collect())),
        Pat::Or(ps) => fsep(punctuate(char(';'), ps.iter().map(ppr_lpat).collect())),
        Pat::Tuple(ps, bx) => {
            if ps.len() == 1 && *bx == Boxity::Boxed {
                return hcat(vec![t("MkSolo"), ppr_parend_lpat(APP_PREC, &ps[0])]);
            }
            tuple_parens(*bx == Boxity::Unboxed, ppr_with_commas(ps.iter().map(ppr_lpat).collect()))
        }
        Pat::Sum(x, alt, arity) => {
            // `sumParens (pprAlternative ppr pat alt arity)`
            let mut v: Vec<Doc> = (1..*alt).map(|_| vbar()).collect();
            v.push(ppr_lpat(x));
            v.extend((*alt..*arity).map(|_| vbar()));
            sp(sp(t("(#"), fsep(v)), t("#)"))
        }
        Pat::Con(c, details) => match details {
            ConPatDetails::Infix(a, b) => sp(sp(ppr_lpat(a), ppr_infix_occ(&c.node)), ppr_lpat(b)),
            ConPatDetails::Prefix(tys, args) => {
                let mut v = vec![fsep(tys.iter().map(|ty| bs(char('@'), ppr_ltype(ty))).collect())];
                v.extend(args.iter().map(|a| ppr_parend_lpat(APP_PREC, a)));
                sp(ppr_prefix_occ(&c.node), fsep(v))
            }
            ConPatDetails::Rec(f) => sp(ppr_prefix_occ(&c.node), ppr_rec_fields_pat(f)),
        },
        Pat::EmbTy(ty) => sp(t("type"), ppr_ltype(ty)),
        Pat::Invis(ty) => {
            let d = ppr_ltype(ty);
            let d = if type_needs_parens(APP_PREC, &ty.node) { parens(d) } else { d };
            bs(char('@'), d)
        }
    }
}

// ---------------------------------------------------------------------
// Types

pub fn ppr_ltype(ty: &LType) -> Doc {
    ppr_type(&ty.node)
}

pub fn ppr_sig_type(s: &LSigType) -> Doc {
    let outer = match &s.node.bndrs {
        None => empty(),
        Some(bs_) => ppr_forall_tele(&ForAllTelescope::Invis(bs_.clone())),
    };
    sp(outer, ppr_ltype(&s.node.body))
}

pub fn ppr_tv_bndr(b: &TyVarBndr) -> Doc {
    let var = match &b.name {
        Some(n) => ppr_rdr(&n.node),
        None => char('_'),
    };
    let d = match &b.kind {
        None => var,
        Some(k) => hsep(vec![var, dcolon(), ppr_ltype(k)]),
    };
    match b.flag {
        BndrFlag::Inferred => braces(d),
        BndrFlag::Invisible => beside(char('@'), if b.kind.is_some() { parens(d) } else { d }),
        _ => {
            if b.kind.is_some() {
                parens(d)
            } else {
                d
            }
        }
    }
}

pub fn ppr_forall_tele(tele: &ForAllTelescope) -> Doc {
    let (bndrs, sepd) = match tele {
        ForAllTelescope::Vis(b) => (b, bs(char(' '), arrow())),
        ForAllTelescope::Invis(b) => (b, char('.')),
    };
    if bndrs.is_empty() {
        return empty();
    }
    bs(sp(t("forall"), interpp_sp(bndrs.iter().map(|b| ppr_tv_bndr(&b.node)).collect())), sepd)
}

pub fn ppr_context_always(ctx: &[LType]) -> Doc {
    match ctx.len() {
        0 => sp(parens(empty()), darrow()),
        1 => sp(ppr_ltype(&ctx[0]), darrow()),
        _ => sp(parens(interpp_sp_comma(ctx.iter().map(ppr_ltype).collect())), darrow()),
    }
}

fn ppr_context(ctx: &Option<Located<Vec<LType>>>) -> Doc {
    match ctx {
        None => empty(),
        Some(c) => ppr_context_always(&c.node),
    }
}

fn ppr_arrow(a: &Arrow) -> Doc {
    match a {
        Arrow::Unrestricted => arrow(),
        Arrow::Linear => t("%1 ->"),
        Arrow::Explicit(m) => sp(bs(t("%"), ppr_ltype(m)), arrow()),
    }
}

/// The binders of a rule: `forall a. forall (x :: a).`
fn ppr_rule_bndrs(ty_bndrs: &Option<Vec<LTyVarBndr>>, tm_bndrs: &[Located<RuleBndr>]) -> Doc {
    let fa_ty = match ty_bndrs {
        None => empty(),
        Some(b) => bs(sp(t("forall"), fsep(b.iter().map(|x| ppr_tv_bndr(&x.node)).collect())), char('.')),
    };
    let fa_tm = if ty_bndrs.is_none() && tm_bndrs.is_empty() {
        empty()
    } else {
        let bndrs = tm_bndrs
            .iter()
            .map(|b| match &b.node {
                RuleBndr::Plain(n) => ppr_rdr(&n.node),
                RuleBndr::Sig(n, ty) => parens(bs(bs(ppr_rdr(&n.node), dcolon()), ppr_ltype(ty))),
            })
            .collect();
        bs(sp(t("forall"), fsep(bndrs)), char('.'))
    };
    sp(fa_ty, fa_tm)
}

/// GHC 9.14's `pprHsMultAnn` for the multiplicity of a field.
pub fn ppr_mult_ann(m: &Arrow) -> Doc {
    match m {
        Arrow::Unrestricted => empty(),
        Arrow::Linear => t("%1"),
        Arrow::Explicit(m) => bs(t("%"), ppr_ltype(m)),
    }
}

fn ppr_occ_with_tick(infix: bool, prom: Promoted, n: &RdrName) -> Doc {
    let d = if infix { ppr_infix_occ(n) } else { ppr_prefix_occ(n) };
    if prom == Promoted::IsPromoted { bs(char('\''), d) } else { d }
}

pub fn ppr_con_decl_fields(fields: &[LConDeclField]) -> Doc {
    braces(sep(punctuate(
        comma(),
        fields
            .iter()
            .map(|f| {
                let names = if f.node.names.len() == 1 {
                    ppr_prefix_occ(&f.node.names[0].node)
                } else {
                    sep(punctuate(comma(), f.node.names.iter().map(|n| ppr_prefix_occ(&n.node)).collect()))
                };
                let names = match &f.node.mult {
                    Some(m) => sp(names, ppr_mult_ann(m)),
                    None => names,
                };
                sp(sp(names, dcolon()), ppr_ltype(&f.node.ty))
            })
            .collect(),
    )))
}

fn ppr_src_bang(b: &SrcBang) -> Doc {
    let unpack = match &b.unpack {
        Some((_, true)) => t("{-# UNPACK #-}"),
        Some((_, false)) => t("{-# NOUNPACK #-}"),
        None => empty(),
    };
    let strict = match b.strict {
        Some(true) => char('!'),
        Some(false) => char('~'),
        None => empty(),
    };
    sp(unpack, strict)
}

fn maybe_add_space(tys: &[LType], d: Doc) -> Doc {
    // Add a space if the first element is a promoted constructor or a
    // character literal, so that '[ 'a] does not read as a char.
    let needs = match tys.first().map(|t| &t.node) {
        Some(Type::TyVar(Promoted::IsPromoted, _)) => true,
        Some(Type::ExplicitList(Promoted::IsPromoted, _)) | Some(Type::ExplicitTuple(Promoted::IsPromoted, _)) => true,
        Some(Type::Lit(TyLit::Char(..))) => true,
        _ => false,
    };
    if needs { bs(char(' '), d) } else { d }
}

pub fn ppr_type(ty: &Type) -> Doc {
    match ty {
        Type::ForAll(tele, body) => sep(vec![ppr_forall_tele(tele), ppr_ltype(body)]),
        Type::Qual(ctx, body) => sep(vec![ppr_context_always(&ctx.node), ppr_ltype(body)]),
        Type::Bang(b, x) => bs(ppr_src_bang(b), ppr_ltype(x)),
        Type::Record(fs) => ppr_con_decl_fields(fs),
        Type::TyVar(prom, n) => ppr_occ_with_tick(false, *prom, &n.node),
        Type::Fun(arr, a, b) => sep(vec![ppr_ltype(a), sp(ppr_arrow(arr), ppr_ltype(b))]),
        Type::Tuple(sort, tys) => {
            if tys.len() == 1 && *sort == TupleSort::BoxedOrConstraint {
                return sep(vec![t("Solo"), ppr_ltype(&tys[0])]);
            }
            tuple_parens(*sort == TupleSort::Unboxed, ppr_with_commas(tys.iter().map(ppr_ltype).collect()))
        }
        Type::Sum(tys) => {
            let mut v = Vec::new();
            for (i, x) in tys.iter().enumerate() {
                if i > 0 {
                    v.push(vbar());
                }
                v.push(ppr_ltype(x));
            }
            tuple_parens(true, fsep(v))
        }
        Type::KindSig(a, k) => sp(sp(ppr_ltype(a), dcolon()), ppr_ltype(k)),
        Type::List(a) => brackets(ppr_ltype(a)),
        Type::IParam(n, a) => sp(sp(bs(char('?'), t(&n.node)), dcolon()), ppr_ltype(a)),
        Type::Splice(s) => ppr_splice(s, true),
        Type::ExplicitList(prom, tys) => {
            let d = interpp_sp_comma(tys.iter().map(ppr_ltype).collect());
            if *prom == Promoted::IsPromoted {
                bs(char('\''), brackets(maybe_add_space(tys, d)))
            } else {
                brackets(d)
            }
        }
        Type::ExplicitTuple(prom, tys) => {
            let d = if tys.len() == 1 {
                sep(vec![t("MkSolo"), ppr_ltype(&tys[0])])
            } else {
                parens(maybe_add_space(tys, interpp_sp_comma(tys.iter().map(ppr_ltype).collect())))
            };
            if *prom == Promoted::IsPromoted { bs(char('\''), d) } else { d }
        }
        Type::Lit(l) => match l {
            TyLit::Num(src, v) => if src.is_empty() { t(&v.to_string()) } else { t(src) },
            TyLit::Str(src, s) => if src.is_empty() { t(&show_string(s)) } else { t(src) },
            TyLit::Char(src, c) => if src.is_empty() { t(&show_char(*c)) } else { t(src) },
        },
        Type::Wildcard => char('_'),
        Type::Star(u) => char(if *u { '★' } else { '*' }),
        Type::App(f, a) => hsep(vec![ppr_ltype(f), ppr_ltype(a)]),
        Type::AppKind(f, k) => sp(ppr_ltype(f), bs(char('@'), ppr_ltype(k))),
        Type::Op(prom, a, op, b) => sep(vec![ppr_ltype(a), sep(vec![ppr_occ_with_tick(true, *prom, &op.node), ppr_ltype(b)])]),
        Type::Par(x) => parens(ppr_ltype(x)),
    }
}

pub fn type_needs_parens(p: u8, ty: &Type) -> bool {
    match ty {
        Type::ForAll(..) | Type::Qual(..) => p >= FUN_PREC,
        Type::Bang(..) => p > TOP_PREC,
        Type::Record(_) => false,
        Type::TyVar(..) => false,
        Type::Fun(..) => p >= FUN_PREC,
        Type::Tuple(TupleSort::BoxedOrConstraint, ts) if ts.len() == 1 => p >= APP_PREC,
        Type::Tuple(..) | Type::Sum(_) => false,
        Type::KindSig(..) => p >= SIG_PREC,
        Type::List(_) => false,
        Type::IParam(..) => p > TOP_PREC,
        Type::Splice(_) => false,
        Type::ExplicitList(..) | Type::ExplicitTuple(..) => false,
        Type::Lit(TyLit::Num(_, v)) => p > TOP_PREC && *v < 0,
        Type::Lit(_) => false,
        Type::Wildcard | Type::Star(_) => false,
        Type::App(..) | Type::AppKind(..) => p >= APP_PREC,
        Type::Op(..) => p >= OP_PREC,
        Type::Par(_) => false,
    }
}

// ---------------------------------------------------------------------
// Declarations

pub fn ppr_ldecl(d: &LDecl) -> Doc {
    ppr_decl(&d.node)
}

fn ppr_decl_head(name: &RdrName, tyvars: &[LTyVarBndr], infix: bool, ctxt: &Option<Located<Vec<LType>>>) -> Doc {
    let tvs: Vec<Doc> = tyvars.iter().map(|b| ppr_tv_bndr(&b.node)).collect();
    let pp_tyvars = if tvs.is_empty() {
        ppr_prefix_occ(name)
    } else if infix && tvs.len() >= 3 {
        let mut it = tvs.into_iter();
        let l = it.next().unwrap();
        let r = it.next().unwrap();
        let rest: Vec<Doc> = it.collect();
        hsep(vec![char('('), l, ppr_infix_occ(name), r, char(')'), hsep(rest)])
    } else if infix {
        let mut it = tvs.into_iter();
        let l = it.next().unwrap();
        let rest: Vec<Doc> = it.collect();
        hsep(vec![l, ppr_infix_occ(name), hsep(rest)])
    } else {
        hsep(vec![ppr_prefix_occ(name), hsep(tvs)])
    };
    hsep(vec![ppr_context(ctxt), pp_tyvars])
}

fn ppr_con_decl(c: &ConDecl) -> Doc {
    match c {
        ConDecl::H98 { name, ex_tvs, ctxt, args, .. } => {
            let forall = if ex_tvs.is_empty() { empty() } else { ppr_forall_tele(&ForAllTelescope::Invis(ex_tvs.clone())) };
            let head = sp(forall, ppr_context(ctxt));
            let details = match args {
                ConDetails::Infix(a, b) => hsep(vec![ppr_ltype(&a.ty), ppr_infix_occ(&name.node), ppr_ltype(&b.ty)]),
                ConDetails::Prefix(tys) => {
                    let mut v = vec![ppr_prefix_occ(&name.node)];
                    v.extend(tys.iter().map(|x| ppr_ltype(&x.ty)));
                    hsep(v)
                }
                ConDetails::Rec(fs) => sp(ppr_prefix_occ(&name.node), ppr_con_decl_fields(&fs.node)),
            };
            sep(vec![head, details])
        }
        ConDecl::GADT { names, bndrs, inner, ctxt, args, res_ty } => {
            let names_d = ppr_with_commas(names.iter().map(|n| ppr_prefix_occ(&n.node)).collect());
            let outer = match bndrs {
                None => empty(),
                Some(b) => ppr_forall_tele(&ForAllTelescope::Invis(b.clone())),
            };
            let outer = if inner.is_empty() { outer } else { sp(outer, hsep(inner.iter().map(ppr_forall_tele).collect())) };
            let mut argv: Vec<Doc> = match args {
                GADTDetails::Prefix(ts) => ts.iter().map(|x| sp(ppr_ltype(&x.ty), ppr_arrow(&x.mult))).collect(),
                GADTDetails::Rec(fs) => vec![sp(ppr_con_decl_fields(&fs.node), arrow())],
            };
            argv.push(ppr_ltype(res_ty));
            sp(sp(names_d, dcolon()), sep(vec![sp(outer, ppr_context(ctxt)), sep(argv)]))
        }
    }
}

fn ppr_deriv_strategy(s: &DerivStrategy) -> Doc {
    match s {
        DerivStrategy::Stock => t("stock"),
        DerivStrategy::Anyclass => t("anyclass"),
        DerivStrategy::Newtype => t("newtype"),
        DerivStrategy::Via(ty) => sp(t("via"), ppr_sig_type(ty)),
    }
}

fn ppr_deriving(d: &DerivingClause) -> Doc {
    let (before, after) = match &d.strategy {
        Some(s) if matches!(s.node, DerivStrategy::Via(_)) => (empty(), ppr_deriv_strategy(&s.node)),
        Some(s) => (ppr_deriv_strategy(&s.node), empty()),
        None => (empty(), empty()),
    };
    let tys = match &d.tys.node {
        DerivClauseTys::Single(ty) => ppr_sig_type(ty),
        DerivClauseTys::Multi(tys) => parens(interpp_sp_comma(tys.iter().map(ppr_sig_type).collect())),
    };
    hsep(vec![t("deriving"), before, tys, after])
}

fn ppr_data_defn(pp_hdr: impl Fn(&Option<Located<Vec<LType>>>) -> Doc, defn: &DataDefn) -> Doc {
    let cons = defn.cons.cons();
    let (is_type_data, is_new) = match &defn.cons {
        DataDefnCons::NewTypeCon(_) => (false, true),
        DataDefnCons::DataTypeCons(td, _) => (*td, false),
    };
    let pp_type = if is_type_data { t("type") } else { empty() };
    let pp_nd = if is_new { t("newtype") } else { t("data") };
    let pp_ct = match &defn.ctype {
        Some(c) => {
            let (src, hdr, ct) = &c.node;
            let h = match hdr {
                Some(h) => t(h),
                None => empty(),
            };
            sp(sp(sp(t(src), h), t(ct)), t("#-}"))
        }
        None => empty(),
    };
    let pp_sig = match &defn.kind_sig {
        Some(k) => sp(dcolon(), ppr_ltype(k)),
        None => empty(),
    };
    let header = sp(sp(sp(sp(pp_type, pp_nd), pp_ct), pp_hdr(&defn.ctxt)), pp_sig);
    let pp_derivings = vcat(defn.derivs.iter().map(|d| ppr_deriving(&d.node)).collect());
    if cons.is_empty() {
        return sp(header, pp_derivings);
    }
    let pp_condecls = if matches!(cons[0].node, ConDecl::GADT { .. }) {
        hang(t("where"), 2, vcat(cons.iter().map(|c| ppr_con_decl(&c.node)).collect()))
    } else {
        sp(equals(), sep(punctuate(t(" |"), cons.iter().map(|c| ppr_con_decl(&c.node)).collect())))
    };
    hang(header, 2, above(pp_condecls, pp_derivings))
}

fn ppr_fam_inst_lhs(tycon: &RdrName, bndrs: &Option<Vec<LTyVarBndr>>, pats: &[TypeArg], infix: bool, ctxt: &Option<Located<Vec<LType>>>) -> Doc {
    let outer = match bndrs {
        None => empty(),
        Some(b) => bs(sp(t("forall"), interpp_sp(b.iter().map(|x| ppr_tv_bndr(&x.node)).collect())), char('.')),
    };
    hsep(vec![outer, ppr_context(ctxt), ppr_args_app(tycon, infix, pats)])
}

fn ppr_type_arg(a: &TypeArg) -> Doc {
    match a {
        TypeArg::Val(ty) => ppr_parend_type(APP_PREC, ty),
        TypeArg::Ty(_, ty) => bs(char('@'), ppr_parend_type(APP_PREC, ty)),
        TypeArg::Arg(_) => empty(),
    }
}

fn ppr_parend_type(p: u8, ty: &LType) -> Doc {
    if type_needs_parens(p, &ty.node) { parens(ppr_ltype(ty)) } else { ppr_ltype(ty) }
}

/// `pprHsArgsApp`
fn ppr_args_app(thing: &RdrName, infix: bool, args: &[TypeArg]) -> Doc {
    if infix {
        if let [TypeArg::Val(a), TypeArg::Val(b), rest @ ..] = args {
            let inner = hsep(vec![ppr_ltype(a), ppr_infix_occ(thing), ppr_ltype(b)]);
            if rest.is_empty() {
                return inner;
            }
            let mut v = vec![parens(inner)];
            v.extend(rest.iter().map(ppr_type_arg));
            return hsep(v);
        }
    }
    let mut v = vec![ppr_prefix_occ(thing)];
    v.extend(args.iter().map(ppr_type_arg));
    hsep(v)
}

fn ppr_tyfam_inst_eqn(e: &TyFamInstEqn) -> Doc {
    sp(sp(ppr_fam_inst_lhs(&e.tycon.node, &e.bndrs, &e.pats, e.infix, &None), equals()), ppr_ltype(&e.rhs))
}

fn ppr_family(f: &FamilyDecl) -> Doc {
    let flavour = match f.info {
        FamilyInfo::Data => t("data"),
        _ => t("type"),
    };
    let top = if f.top_level { t("family") } else { empty() };
    let kind = match &f.result.node {
        FamilyResultSig::NoSig => empty(),
        FamilyResultSig::Kind(k) => sp(dcolon(), ppr_ltype(k)),
        FamilyResultSig::Tyvar(b) => sp(t("="), ppr_tv_bndr(&b.node)),
    };
    let inj = match &f.injectivity {
        Some(i) => hsep(vec![vbar(), ppr_rdr(&i.node.0.node), t("->"), hsep(i.node.1.iter().map(|n| ppr_rdr(&n.node)).collect())]),
        None => empty(),
    };
    let (pp_where, pp_eqns) = match &f.info {
        FamilyInfo::Closed(eqns) => (
            t("where"),
            match eqns {
                None => t(".."),
                Some(es) => vcat(es.iter().map(|e| ppr_tyfam_inst_eqn(&e.node)).collect()),
            },
        ),
        _ => (empty(), empty()),
    };
    let head = ppr_decl_head(&f.name.node, &f.tyvars, f.infix, &None);
    vcat(vec![sp(sp(sp(sp(sp(flavour, top), head), kind), inj), pp_where), nest(2, pp_eqns)])
}

fn ppr_overlap(o: &Option<Located<(crate::span::Str, OverlapMode)>>) -> Doc {
    match o {
        None => empty(),
        Some(o) => sp(t(&o.node.0), t("#-}")),
    }
}

pub fn ppr_decl(d: &Decl) -> Doc {
    match d {
        Decl::TyCl(tc) => match tc {
            TyClDecl::Family(f) => ppr_family(f),
            TyClDecl::Syn { name, tyvars, infix, rhs } => {
                hang(sp(sp(t("type"), ppr_decl_head(&name.node, tyvars, *infix, &None)), equals()), 4, ppr_ltype(rhs))
            }
            TyClDecl::Data { name, tyvars, infix, defn } => {
                ppr_data_defn(|ctxt| ppr_decl_head(&name.node, tyvars, *infix, ctxt), defn)
            }
            TyClDecl::Class { ctxt, name, tyvars, infix, fundeps, sigs, meths, ats, at_defs } => {
                let fds = if fundeps.is_empty() {
                    empty()
                } else {
                    let mut v = vec![vbar()];
                    v.extend(punctuate(
                        comma(),
                        fundeps
                            .iter()
                            .map(|fd| {
                                hsep(vec![
                                    interpp_sp(fd.node.0.iter().map(|n| ppr_rdr(&n.node)).collect()),
                                    arrow(),
                                    interpp_sp(fd.node.1.iter().map(|n| ppr_rdr(&n.node)).collect()),
                                ])
                            })
                            .collect(),
                    ));
                    hsep(v)
                };
                let top = sp(sp(t("class"), ppr_decl_head(&name.node, tyvars, *infix, ctxt)), fds);
                if sigs.is_empty() && meths.is_empty() && ats.is_empty() && at_defs.is_empty() {
                    return top;
                }
                let mut items: Vec<Doc> = ats.iter().map(|a| ppr_family(&a.node)).collect();
                items.extend(at_defs.iter().map(|a| sp(t("type"), ppr_tyfam_inst_eqn(&a.node.eqn))));
                items.extend(ppr_binds_for_user(meths, sigs));
                vcat(vec![sp(top, t("where")), nest(2, vcat(items))])
            }
        },
        Decl::Inst(i) => match i {
            InstDecl::ClsInst(c) => {
                let top = sp(sp(t("instance"), ppr_overlap(&c.overlap)), ppr_sig_type(&c.poly_ty));
                if c.sigs.is_empty() && c.tyfam_insts.is_empty() && c.datafam_insts.is_empty() && c.binds.is_empty() {
                    return top;
                }
                let mut items: Vec<Doc> = c.tyfam_insts.iter().map(|x| sp(t("type"), ppr_tyfam_inst_eqn(&x.node.eqn))).collect();
                items.extend(c.datafam_insts.iter().map(|x| ppr_datafam(&x.node, false)));
                items.extend(ppr_binds_for_user(&c.binds, &c.sigs));
                vcat(vec![sp(top, t("where")), nest(2, vcat(items))])
            }
            InstDecl::TyFamInst(tfi) => sp(sp(t("type"), t("instance")), ppr_tyfam_inst_eqn(&tfi.eqn)),
            InstDecl::DataFamInst(dfi) => ppr_datafam(dfi, true),
        },
        Decl::Deriv(dd) => {
            let strat = match &dd.strategy {
                Some(s) => ppr_deriv_strategy(&s.node),
                None => empty(),
            };
            hsep(vec![t("deriving"), strat, t("instance"), ppr_overlap(&dd.overlap), ppr_sig_type(&dd.ty)])
        }
        Decl::Val(b) => ppr_bind(b),
        Decl::Sig(s) => ppr_sig(s),
        Decl::KindSig(k) => sp(sp(sp(t("type"), ppr_prefix_occ(&k.name.node)), t("::")), ppr_sig_type(&k.kind)),
        Decl::Default(dd) => {
            let tys = parens(interpp_sp_comma(dd.tys.iter().map(ppr_ltype).collect()));
            match &dd.class {
                Some(c) => sp(t("default"), sp(ppr_rdr(&c.node), tys)),
                None => sp(t("default"), tys),
            }
        }
        Decl::Foreign(f) => match f {
            ForeignDecl::Import { name, ty, cconv, safety, entity } => {
                let saf = match safety {
                    Some(s) => t(s),
                    None => t("safe"),
                };
                let ent = match entity {
                    Some(e) => t(&e.node.0),
                    None => empty(),
                };
                hang(hsep(vec![t("foreign import"), sp(sp(t(cconv), saf), ent), ppr_rdr(&name.node)]), 2, sp(dcolon(), ppr_sig_type(ty)))
            }
            ForeignDecl::Export { name, ty, cconv, entity } => {
                let ent = match entity {
                    Some(e) => t(&e.node.0),
                    None => empty(),
                };
                hang(hsep(vec![t("foreign export"), sp(t(cconv), ent), ppr_rdr(&name.node)]), 2, sp(dcolon(), ppr_sig_type(ty)))
            }
        },
        Decl::Warning(w) => {
            let ds: Vec<Doc> = w
                .decls
                .iter()
                .map(|x| {
                    let ns = match x.node.namespace {
                        Some(true) => t("type"),
                        Some(false) => t("data"),
                        None => empty(),
                    };
                    let names = hsep(punctuate(comma(), x.node.names.iter().map(|n| ppr_rdr(&n.node)).collect()));
                    sp(sp(ns, names), ppr_warning_txt(&x.node.txt))
                })
                .collect();
            sp(sp(t(&w.src), vcat(punctuate(char(';'), ds))), t("#-}"))
        }
        Decl::Ann(a) => {
            let prov = match &a.provenance {
                AnnProvenance::Module => t("ANN module"),
                AnnProvenance::Value(n) => sp(t("ANN"), ppr_rdr(&n.node)),
                AnnProvenance::Type(n) => sp(t("ANN type"), ppr_rdr(&n.node)),
            };
            hsep(vec![t("{-#"), prov, ppr_lexpr(&a.expr), t("#-}")])
        }
        Decl::Rule(r) => {
            let rules: Vec<Doc> = r
                .rules
                .iter()
                .map(|x| {
                    let rd = &x.node;
                    let name = t(&rd.name.node.0);
                    sep(vec![
                        sp(name, ppr_activation(&rd.act)),
                        nest(4, sp(ppr_rule_bndrs(&rd.ty_bndrs, &rd.tm_bndrs), ppr_lexpr(&rd.lhs))),
                        nest(6, sp(equals(), ppr_lexpr(&rd.rhs))),
                    ])
                })
                .collect();
            sp(sp(t(&r.src), vcat(punctuate(char(';'), rules))), t("#-}"))
        }
        Decl::Splice(s) => ppr_splice(&s.splice, s.explicit),
        Decl::RoleAnnot(r) => hsep(vec![
            t("type role"),
            ppr_prefix_occ(&r.name.node),
            hsep(r.roles.iter().map(|x| match &x.node {
                Some(s) => t(s),
                None => char('_'),
            }).collect()),
        ]),
    }
}

fn ppr_datafam(d: &DataFamInstDecl, top: bool) -> Doc {
    ppr_data_defn(
        |ctxt| {
            let kw = if top { t("instance") } else { empty() };
            sp(kw, ppr_fam_inst_lhs(&d.tycon.node, &d.bndrs, &d.pats, d.infix, ctxt))
        },
        &d.defn,
    )
}

pub fn ppr_warning_txt(w: &WarningTxt) -> Doc {
    let msgs: Vec<Doc> = w.msgs.iter().map(|m| t(&m.node.0)).collect();
    let body = if msgs.len() == 1 { msgs.into_iter().next().unwrap() } else { brackets(fsep(punctuate(comma(), msgs))) };
    let _ = w.deprecated;
    body
}

// ---------------------------------------------------------------------
// Imports and exports

pub fn ppr_ie_wrapped(w: &IEWrappedName) -> Doc {
    match w {
        IEWrappedName::Name(n) => ppr_prefix_occ(&n.node),
        IEWrappedName::Pattern(_, n) => sp(t("pattern"), ppr_prefix_occ(&n.node)),
        IEWrappedName::Type(_, n) => sp(t("type"), ppr_prefix_occ(&n.node)),
        IEWrappedName::Data(_, n) => sp(t("data"), ppr_prefix_occ(&n.node)),
    }
}

pub fn ppr_ie(ie: &IE) -> Doc {
    match ie {
        IE::Var(w) | IE::ThingAbs(w) => sep(vec![ppr_ie_wrapped(&w.node)]),
        IE::ThingAll(w) => sep(vec![hcat(vec![ppr_ie_wrapped(&w.node), t("(..)")])]),
        IE::ThingWith(w, wc, withs) => {
            let mut items: Vec<Doc> = withs.iter().map(|x| ppr_ie_wrapped(&x.node)).collect();
            if let IEWildcard::Wildcard(pos) = wc {
                let pos = (*pos).min(items.len());
                items.insert(pos, t(".."));
            }
            sep(vec![bs(ppr_ie_wrapped(&w.node), parens(fsep(punctuate(comma(), items))))])
        }
        IE::Module(m) => sep(vec![sp(t("module"), t(&m.node))]),
    }
}

pub fn ppr_import(i: &ImportDecl) -> Doc {
    let src = if i.source { t("{-# SOURCE #-}") } else { empty() };
    let safe = if i.safe { t("safe") } else { empty() };
    let qual_pre = if i.qualified == ImportQualified::Pre { t("qualified") } else { empty() };
    let qual_post = if i.qualified == ImportQualified::Post { t("qualified") } else { empty() };
    let pkg = match &i.pkg_qual {
        Some((src, _)) => t(src),
        None => empty(),
    };
    let as_ = match &i.as_ {
        Some(a) => sp(t("as"), t(&a.node)),
        None => empty(),
    };
    let spec = match &i.list {
        None => empty(),
        Some((kind, ies)) => {
            let list = if ies.node.is_empty() {
                t("()")
            } else {
                sp(sp(char('('), interpp_sp_comma(ies.node.iter().map(|x| ppr_ie(&x.node)).collect())), char(')'))
            };
            match kind {
                ImportListKind::Exactly => list,
                ImportListKind::EverythingBut => sp(t("hiding"), list),
            }
        }
    };
    hang(hsep(vec![t("import"), src, empty(), safe, qual_pre, pkg, t(&i.module.node), qual_post, as_]), 4, spec)
}

/// Render a document as HLint's `unsafePrettyPrint` does.
pub fn show(d: &Doc) -> String {
    render(d)
}

/// An error message as GHC lays it out: indented by four columns under the
/// location. The indentation is removed again, as `ghc_error` adds it.
pub fn show_msg(d: Doc) -> String {
    let s = render(&nest(4, d));
    s.split('\n').map(|l| l.strip_prefix("    ").unwrap_or(l)).collect::<Vec<_>>().join("\n")
}

/// GHC's `quotes`: a document in `...' quotes, unless its text starts or
/// ends with a quote.
pub fn ghc_quotes(d: Doc) -> Doc {
    let s = render(&d);
    if !s.is_empty() && (s.starts_with('\'') || s.ends_with('\'')) {
        d
    } else {
        beside(beside(char('`'), d), char('\''))
    }
}

/// `text prefix <+> doc` as an error message.
pub fn msg_with(prefix: &str, d: Doc) -> String {
    show_msg(sp(t(prefix), d))
}

pub fn show_expr(e: &LExpr) -> String {
    render(&ppr_lexpr(e))
}

pub fn show_pat(p: &LPat) -> String {
    render(&ppr_lpat(p))
}

pub fn show_type(t: &LType) -> String {
    render(&ppr_ltype(t))
}

pub fn show_decl(d: &LDecl) -> String {
    render(&ppr_ldecl(d))
}
