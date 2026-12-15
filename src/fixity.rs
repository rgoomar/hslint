//! Re-associating operator applications with fixities, as HLint's
//! `GHC.Util.Fixity` does (GHC's `mkOpAppRn` without errors).

use crate::ast::*;
use crate::visit::{walk_expr_mut, walk_pat_mut, MutVisitor};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Assoc {
    Left,
    Right,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fixity {
    pub prec: i64,
    pub dir: FixityDir,
}

pub type FixityInfo = (String, Assoc, i64);

pub const DEFAULT_FIXITY: Fixity = Fixity { prec: 9, dir: FixityDir::InfixL };
pub const NEGATE_FIXITY: Fixity = Fixity { prec: 6, dir: FixityDir::InfixL };

fn fx(dir: FixityDir, p: i64, names: &[&str], out: &mut Vec<(String, Fixity)>) {
    for n in names {
        out.push((n.to_string(), Fixity { prec: p, dir }));
    }
}

use FixityDir::{InfixL as L, InfixN as N, InfixR as R};

/// ghc-lib-parser-ex's `baseFixities`.
pub fn base_fixities() -> Vec<(String, Fixity)> {
    let mut v = Vec::new();
    // preludeFixities
    fx(R, 9, &["."], &mut v);
    fx(L, 9, &["!!"], &mut v);
    fx(R, 8, &["^", "^^", "**"], &mut v);
    fx(L, 7, &["*", "/", "quot", "rem", "div", "mod", ":%", "%"], &mut v);
    fx(L, 6, &["+", "-"], &mut v);
    fx(R, 5, &[":", "++"], &mut v);
    fx(N, 4, &["==", "/=", "<", "<=", ">=", ">", "elem", "notElem"], &mut v);
    fx(R, 3, &["&&"], &mut v);
    fx(R, 2, &["||"], &mut v);
    fx(L, 1, &[">>", ">>="], &mut v);
    fx(R, 1, &["=<<"], &mut v);
    fx(R, 0, &["$", "$!", "seq"], &mut v);
    // base
    fx(R, 9, &["Compose"], &mut v);
    fx(L, 9, &["!", "//", "!:"], &mut v);
    fx(L, 8, &["shift", "rotate", "shiftL", "shiftR", "rotateL", "rotateR"], &mut v);
    fx(L, 7, &[".&."], &mut v);
    fx(L, 6, &["xor"], &mut v);
    fx(N, 6, &[":+"], &mut v);
    fx(R, 6, &["<>"], &mut v);
    fx(L, 5, &[".|."], &mut v);
    fx(R, 5, &["+:+", "<++", "<+>", "<|"], &mut v);
    fx(N, 5, &["\\\\"], &mut v);
    fx(L, 4, &["<$>", "<$", "$>", "<*>", "<*", "*>", "<**>", "<$!>"], &mut v);
    fx(N, 4, &["elemP", "notElemP", ":~:", ":~~:"], &mut v);
    fx(L, 3, &["<|>"], &mut v);
    fx(R, 3, &["&&&", "***"], &mut v);
    fx(R, 2, &["+++", "|||"], &mut v);
    fx(L, 1, &["&"], &mut v);
    fx(R, 1, &["<=<", ">=>", ">>>", "<<<", "^<<", "<<^", "^>>", ">>^"], &mut v);
    fx(L, 0, &["on"], &mut v);
    fx(R, 0, &["par", "pseq"], &mut v);
    v
}

/// HLint's `defaultFixities`: custom, base, lens and other fixities.
pub fn default_fixities() -> Vec<(String, Fixity)> {
    let mut v = Vec::new();
    // customFixities
    fx(L, 1, &["`on`"], &mut v);
    v.extend(base_fixities());
    // lensFixities
    fx(R, 4, &["%%@~", "<%@~", "%%~", "<+~", "<*~", "<-~", "<//~", "<^~", "<^^~", "<**~"], &mut v);
    fx(N, 4, &["%%@=", "<%@=", "%%=", "<+=", "<*=", "<-=", "<//=", "<^=", "<^^=", "<**="], &mut v);
    fx(R, 2, &["<<~"], &mut v);
    fx(R, 9, &["#."], &mut v);
    fx(L, 8, &[".#"], &mut v);
    fx(R, 8, &["^!", "^@!"], &mut v);
    fx(L, 1, &["&", "<&>", "??"], &mut v);
    fx(L, 8, &["^.", "^@."], &mut v);
    fx(R, 9, &["<.>", "<.", ".>"], &mut v);
    fx(R, 4, &["%@~", ".~", "+~", "*~", "-~", "//~", "^~", "^^~", "**~", "&&~", "<>~", "||~", "%~"], &mut v);
    fx(N, 4, &["%@=", ".=", "+=", "*=", "-=", "//=", "^=", "^^=", "**=", "&&=", "<>=", "||=", "%="], &mut v);
    fx(R, 2, &["<~"], &mut v);
    fx(R, 2, &["`zoom`", "`magnify`"], &mut v);
    fx(L, 8, &["^..", "^?", "^?!", "^@..", "^@?", "^@?!"], &mut v);
    fx(L, 8, &["^#"], &mut v);
    fx(R, 4, &["<#~", "#~", "#%~", "<#%~", "#%%~"], &mut v);
    fx(N, 4, &["<#=", "#=", "#%=", "<#%=", "#%%="], &mut v);
    fx(L, 9, &[":>"], &mut v);
    fx(R, 4, &["</>~", "<</>~", "<.>~", "<<.>~"], &mut v);
    fx(N, 4, &["</>=", "<</>=", "<.>=", "<<.>="], &mut v);
    fx(R, 4, &[".|.~", ".&.~", "<.|.~", "<.&.~"], &mut v);
    fx(N, 4, &[".|.=", ".&.=", "<.|.=", "<.&.="], &mut v);
    // otherFixities
    fx(
        N,
        1,
        &[
            "shouldBe", "shouldSatisfy", "shouldStartWith", "shouldEndWith", "shouldContain", "shouldMatchList", "shouldReturn",
            "shouldNotBe", "shouldNotSatisfy", "shouldNotContain", "shouldNotReturn", "shouldThrow",
        ],
        &mut v,
    );
    fx(R, 0, &["==>"], &mut v);
    fx(N, 4, &["==="], &mut v);
    fx(N, 4, &["==."], &mut v);
    fx(R, 5, &["\\/"], &mut v);
    fx(R, 6, &["/\\"], &mut v);
    fx(R, 6, &[":*:"], &mut v);
    v
}

pub fn fixity_info_to_fixity(f: &FixityInfo) -> (String, Fixity) {
    let dir = match f.1 {
        Assoc::Left => L,
        Assoc::Right => R,
        Assoc::None => N,
    };
    (f.0.clone(), Fixity { prec: f.2, dir })
}

/// A fixity table: the first fixity for a name wins.
#[derive(Clone, Debug)]
pub struct FixityTable {
    map: FxHashMap<String, Fixity>,
}

impl FixityTable {
    pub fn new(fixities: &[(String, Fixity)]) -> FixityTable {
        let src: Vec<(String, Fixity)> = if fixities.is_empty() { base_fixities() } else { fixities.to_vec() };
        let mut map = FxHashMap::with_capacity_and_hasher(src.len(), Default::default());
        for (n, f) in src {
            map.entry(n).or_insert(f);
        }
        FixityTable { map }
    }
    #[inline]
    pub fn lookup(&self, name: &str) -> Fixity {
        *self.map.get(name).unwrap_or(&DEFAULT_FIXITY)
    }
}

/// Lookup combining module-local fixity declarations (checked first) with a
/// shared pre-built `FixityTable` — zero HashMap rebuilding per file.
pub struct FixityLookup<'a> {
    local: &'a [(String, Fixity)],
    base: &'a FixityTable,
}

impl<'a> FixityLookup<'a> {
    #[inline]
    pub fn new(local: &'a [(String, Fixity)], base: &'a FixityTable) -> Self {
        Self { local, base }
    }
    #[inline]
    pub fn lookup(&self, name: &str) -> Fixity {
        for (n, f) in self.local {
            if n == name {
                return *f;
            }
        }
        self.base.lookup(name)
    }
}

/// The fixity declarations at the top level of a module.
pub fn fixities_from_module(m: &Module) -> Vec<(String, Fixity)> {
    let mut v = Vec::new();
    for d in &m.decls {
        if let Decl::Sig(Sig::FixSig(fs)) = &d.node {
            for n in &fs.names {
                v.push((n.node.occ.to_string(), Fixity { prec: fs.prec, dir: fs.dir }));
            }
        }
    }
    v
}

/// GHC's `compareFixity`: (error, associate right).
fn compare_fixity(f1: Fixity, f2: Fixity) -> (bool, bool) {
    use std::cmp::Ordering::*;
    match f1.prec.cmp(&f2.prec) {
        Greater => (false, false),
        Less => (false, true),
        Equal => match (f1.dir, f2.dir) {
            (R, R) => (false, true),
            (L, L) => (false, false),
            _ => (true, false),
        },
    }
}

fn op_fixity(table: &FixityLookup<'_>, op: &LExpr) -> Fixity {
    match &op.node {
        Expr::Var(n) => table.lookup(&n.node.occ),
        _ => DEFAULT_FIXITY,
    }
}

fn mk_op_app(table: &FixityLookup<'_>, span: crate::span::Span, e1: Box<LExpr>, op2: Box<LExpr>, fix2: Fixity, e2: Box<LExpr>) -> LExpr {
    match e1.node {
        Expr::OpApp(e11, op1, e12) => {
            let (nofix, assoc_right) = compare_fixity(op_fixity(table, &op1), fix2);
            if !nofix && assoc_right {
                let loc2 = e12.span.combine(e2.span);
                let inner = mk_op_app(table, loc2, e12, op2, fix2, e2);
                return Located::new(span, Expr::OpApp(e11, op1, Box::new(inner)));
            }
            let e1 = Box::new(Located::new(e1.span, Expr::OpApp(e11, op1, e12)));
            Located::new(span, Expr::OpApp(e1, op2, e2))
        }
        Expr::NegApp(neg_arg) => {
            let (nofix, assoc_right) = compare_fixity(NEGATE_FIXITY, fix2);
            if !nofix && assoc_right {
                let loc2 = neg_arg.span.combine(e2.span);
                let inner = mk_op_app(table, loc2, neg_arg, op2, fix2, e2);
                return Located::new(span, Expr::NegApp(Box::new(inner)));
            }
            let e1 = Box::new(Located::new(e1.span, Expr::NegApp(neg_arg)));
            Located::new(span, Expr::OpApp(e1, op2, e2))
        }
        node => {
            let e1 = Box::new(Located::new(e1.span, node));
            Located::new(span, Expr::OpApp(e1, op2, e2))
        }
    }
}

fn mk_con_op_pat(table: &FixityLookup<'_>, op2: LName, fix2: Fixity, p1: Box<LPat>, p2: Box<LPat>) -> Pat {
    match p1.node {
        Pat::Con(op1, ConPatDetails::Infix(p11, p12)) => {
            let fix1 = table.lookup(&op1.node.occ);
            let (nofix, assoc_right) = compare_fixity(fix1, fix2);
            if nofix {
                let p1 = Box::new(Located::new(p1.span, Pat::Con(op1, ConPatDetails::Infix(p11, p12))));
                return Pat::Con(op2, ConPatDetails::Infix(p1, p2));
            }
            if assoc_right {
                let inner = mk_con_op_pat(table, op2, fix2, p12, p2);
                return Pat::Con(op1, ConPatDetails::Infix(p11, Box::new(Located::new(p1.span, inner))));
            }
            let p1 = Box::new(Located::new(p1.span, Pat::Con(op1, ConPatDetails::Infix(p11, p12))));
            Pat::Con(op2, ConPatDetails::Infix(p1, p2))
        }
        node => {
            let p1 = Box::new(Located::new(p1.span, node));
            Pat::Con(op2, ConPatDetails::Infix(p1, p2))
        }
    }
}

/// Fused single-pass fixity re-association for both expressions and patterns.
/// Fast-skips binary `OpApp` / `Infix` nodes whose LHS cannot re-associate
/// (eliminating >90% of unboxing/reboxing and fixity table lookups).
struct FixityFix<'a> {
    table: &'a FixityLookup<'a>,
}

impl<'a> MutVisitor for FixityFix<'a> {
    fn visit_expr(&mut self, e: &mut LExpr) {
        walk_expr_mut(self, e);
        if let Expr::OpApp(l, op, _) = &e.node {
            let needs_reassoc = match &l.node {
                Expr::OpApp(_, op1, _) => {
                    let fix1 = op_fixity(self.table, op1);
                    let fix2 = op_fixity(self.table, op);
                    let (nofix, assoc_right) = compare_fixity(fix1, fix2);
                    !nofix && assoc_right
                }
                Expr::NegApp(_) => {
                    let fix2 = op_fixity(self.table, op);
                    let (nofix, assoc_right) = compare_fixity(NEGATE_FIXITY, fix2);
                    !nofix && assoc_right
                }
                _ => false,
            };
            if needs_reassoc {
                let span = e.span;
                let node = std::mem::replace(&mut e.node, Expr::ExplicitList(Vec::new()));
                if let Expr::OpApp(l, op, r) = node {
                    let fix = op_fixity(self.table, &op);
                    *e = mk_op_app(self.table, span, l, op, fix, r);
                }
            }
        }
    }

    fn visit_pat(&mut self, p: &mut LPat) {
        walk_pat_mut(self, p);
        if let Pat::Con(op2, ConPatDetails::Infix(p1, _)) = &p.node {
            if let Pat::Con(op1, ConPatDetails::Infix(..)) = &p1.node {
                let fix1 = self.table.lookup(&op1.node.occ);
                let fix2 = self.table.lookup(&op2.node.occ);
                let (nofix, assoc_right) = compare_fixity(fix1, fix2);
                if !nofix && assoc_right {
                    let node = std::mem::replace(&mut p.node, Pat::Wild);
                    if let Pat::Con(op, ConPatDetails::Infix(p1, p2)) = node {
                        p.node = mk_con_op_pat(self.table, op, fix2, p1, p2);
                    }
                }
            }
        }
    }
}

/// Re-associate operators in expressions and patterns in a single pass.
pub fn apply_fixities_module(table: &FixityTable, m: &mut Module) {
    apply_fixities_module_with_local(&[], table, m);
}

pub fn apply_fixities_module_with_local(local: &[(String, Fixity)], base: &FixityTable, m: &mut Module) {
    let lookup = FixityLookup::new(local, base);
    let mut ff = FixityFix { table: &lookup };
    for d in m.decls.iter_mut() {
        ff.visit_decl(d);
    }
}

pub fn apply_fixities_expr(table: &FixityTable, e: &mut LExpr) {
    let lookup = FixityLookup::new(&[], table);
    let mut ff = FixityFix { table: &lookup };
    ff.visit_expr(e);
}

pub fn apply_fixities_decl(table: &FixityTable, d: &mut LDecl) {
    let lookup = FixityLookup::new(&[], table);
    let mut ff = FixityFix { table: &lookup };
    ff.visit_decl(d);
}
