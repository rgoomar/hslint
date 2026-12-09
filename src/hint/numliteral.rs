//! `Hint.NumLiteral`: suggest underscores in long numeric literals.

use super::{rspan, Ctx};
use crate::ast::*;
use crate::config::{Note, Severity};
use crate::hs::{decl_exprs, noloc, universe_expr};
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::ppr::show_expr;

fn chunk_join(s: &[char], n: usize) -> String {
    s.chunks(n).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join("_")
}

fn underscore_from_right(s: &str, n: usize) -> String {
    let cs: Vec<char> = s.chars().collect();
    if cs.len() < 5 {
        return s.to_string();
    }
    let rev: Vec<char> = cs.into_iter().rev().collect();
    chunk_join(&rev, n).chars().rev().collect()
}

/// `addUnderscore`
pub fn add_underscore(s: &str) -> String {
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", s),
    };
    let (prefix, digits, is_digit): (&str, &str, fn(char) -> bool) = if let Some(d) = rest.strip_prefix("0b") {
        ("0b", d, |c| c == '0' || c == '1')
    } else if let Some(d) = rest.strip_prefix("0B") {
        ("0B", d, |c| c == '0' || c == '1')
    } else if let Some(d) = rest.strip_prefix("0o") {
        ("0o", d, |c| ('0'..='7').contains(&c))
    } else if let Some(d) = rest.strip_prefix("0O") {
        ("0O", d, |c| ('0'..='7').contains(&c))
    } else if let Some(d) = rest.strip_prefix("0x") {
        ("0x", d, |c| c.is_ascii_hexdigit())
    } else if let Some(d) = rest.strip_prefix("0X") {
        ("0X", d, |c| c.is_ascii_hexdigit())
    } else {
        ("", rest, |c| c.is_ascii_digit())
    };
    let cs: Vec<char> = digits.chars().collect();
    let mut i = 0;
    while i < cs.len() && is_digit(cs[i]) {
        i += 1;
    }
    let int_part: String = cs[..i].iter().collect();
    let mut dec_sep = "";
    let mut frac_part = String::new();
    let mut j = i;
    if j < cs.len() && cs[j] == '.' {
        dec_sep = ".";
        j += 1;
        let st = j;
        while j < cs.len() && is_digit(cs[j]) {
            j += 1;
        }
        frac_part = cs[st..j].iter().collect();
    }
    let tail: Vec<char> = cs[j..].to_vec();
    let k = tail.iter().position(|c| c.is_ascii_digit()).unwrap_or(tail.len());
    let exp_sep: String = tail[..k].iter().collect();
    let exp: String = tail[k..].iter().collect();
    let chunk = if prefix.is_empty() { 3 } else { 4 };
    let fp: Vec<char> = frac_part.chars().collect();
    format!(
        "{}{}{}{}{}{}{}",
        sign,
        prefix,
        underscore_from_right(&int_part, chunk),
        dec_sep,
        chunk_join(&fp, chunk),
        exp_sep,
        underscore_from_right(&exp, 3)
    )
}

pub fn num_literal_hint(ctx: &Ctx, d: &LDecl) -> Vec<Idea> {
    let mut out = Vec::new();
    for top in decl_exprs(d) {
        for x in universe_expr(top) {
            let Expr::OverLit(ol) = &x.node else { continue };
            let src = match &ol.val {
                OverLitVal::Integral(i) => i.src.as_str(),
                OverLitVal::Fractional(f) => f.src.as_str(),
                OverLitVal::IsString(..) => continue,
            };
            if src.is_empty() || src.contains('_') {
                continue;
            }
            let new = add_underscore(src);
            if new == src {
                continue;
            }
            let mut ol2 = ol.clone();
            match &mut ol2.val {
                OverLitVal::Integral(i) => i.src = new.as_str().into(),
                OverLitVal::Fractional(f) => f.src = new.as_str().into(),
                _ => {}
            }
            let y = noloc(Expr::OverLit(ol2));
            let r = Refactoring::Replace { rtype: RType::Expr, pos: rspan(x.span), subts: vec![("a".into(), rspan(y.span))], orig: "a".into() };
            let mut i = ctx.raw_idea(Severity::Suggestion, "Use underscore", x.span, show_expr(x), Some(show_expr(&y)), vec![], vec![r]);
            i.notes = vec![Note::RequiresExtension("NumericUnderscores".into())];
            out.push(i);
        }
    }
    out
}
