//! `Hint.Naming`: suggest camelCase names.

use super::Ctx;
use crate::ast::*;
use crate::config::Severity;
use crate::hs::decl_name;
use crate::hschar::*;
use crate::idea::Idea;
use crate::pretty::ppr::{show_decl, with_renames};
use std::collections::{HashMap, HashSet};

/// The names a declaration defines: `getNames`.
fn get_names(d: &LDecl) -> Vec<String> {
    let mut out: Vec<String> = decl_name(d).into_iter().collect();
    if let Decl::TyCl(TyClDecl::Data { defn, .. }) = &d.node {
        for c in defn.cons.cons() {
            match &c.node {
                // `unsafePrettyPrint`, which shows a qualifier
                ConDecl::H98 { name, .. } => out.push(crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(&name.node))),
                ConDecl::GADT { names, .. } => {
                    out.extend(names.iter().map(|n| crate::pretty::ppr::show(&crate::pretty::ppr::ppr_rdr(&n.node))))
                }
            }
        }
    }
    out
}

pub fn seen_names(m: &Module) -> HashSet<String> {
    m.decls.iter().flat_map(get_names).collect()
}

fn is_sym(s: &str) -> bool {
    match s.chars().next() {
        Some(c) => !(is_alpha(c) || c == '_' || c == '\''),
        None => false,
    }
}

/// `suggestName`
pub fn suggest_name(original: &str) -> Option<String> {
    let drp = |c: char, s: &[char]| -> Vec<char> { s.iter().copied().skip_while(|x| *x == c).collect() };
    let chars: Vec<char> = original.chars().collect();
    let s1 = drp('_', &chars);
    let s2: Vec<char> = s1.into_iter().filter(|c| *c != '\'').rev().collect();
    let s3 = drp('#', &s2);
    let s4 = drp('_', &s3);
    let good = s4.iter().all(|c| is_alpha_num(*c));
    let prefixes = ["prop_", "case_", "unit_", "test_", "spec_", "scprop_", "hprop_", "tasty_"];
    if is_sym(original)
        || good
        || !chars.iter().any(|c| is_lower(*c))
        || chars.iter().any(|c| is_digit(*c))
        || prefixes.iter().any(|p| original.starts_with(p))
    {
        return None;
    }
    let us: String = chars.iter().take_while(|c| **c == '_').collect();
    let ys: Vec<char> = chars.iter().copied().skip_while(|c| *c == '_').collect();
    fn g(x: &[char]) -> String {
        let s: String = x.iter().collect();
        if s == "_" || s == "'" || s == "_'" {
            return s;
        }
        match x {
            [a, y, rest @ ..] if (*a == '_' || *a == '\'') && is_alpha_num(*y) => {
                let mut out = String::new();
                out.push(to_upper(*y));
                out.push_str(&g(rest));
                out
            }
            [y, rest @ ..] => {
                if is_alpha_num(*y) {
                    let mut out = String::new();
                    out.push(*y);
                    out.push_str(&g(rest));
                    out
                } else {
                    g(rest)
                }
            }
            [] => String::new(),
        }
    }
    Some(format!("{}{}", us, g(&ys)))
}

fn dots() -> LExpr {
    crate::hs::noloc(Expr::Lit(Lit::String("...".into(), "...".to_string())))
}

fn shorten_grhss(g: &mut GRHSs) {
    for x in g.grhss.iter_mut() {
        let span = x.node.body.span;
        x.node.body = dots();
        x.node.body.span = span;
    }
}

/// `shorten`: replace the right-hand sides with `...`.
fn shorten(d: &LDecl) -> LDecl {
    let mut d = d.clone();
    match &mut d.node {
        Decl::Val(Bind::Fun { matches, .. }) if matches.origin == Origin::FromSource => {
            for m in matches.alts.node.iter_mut() {
                shorten_grhss(&mut m.node.grhss);
            }
        }
        Decl::Val(Bind::Pat { rhs, .. }) => shorten_grhss(rhs),
        _ => {}
    }
    d
}

pub fn naming_hint(ctx: &Ctx, seen: &HashSet<String>, d: &LDecl) -> Vec<Idea> {
    if matches!(d.node, Decl::Foreign(_)) {
        return vec![];
    }
    let mut names = get_names(d);
    let mut uniq = Vec::new();
    for n in names.drain(..) {
        if !uniq.contains(&n) {
            uniq.push(n);
        }
    }
    let suggested: Vec<(String, String)> =
        uniq.into_iter().filter_map(|o| suggest_name(&o).map(|s| (o, s))).filter(|(_, s)| !seen.contains(s)).collect();
    if suggested.is_empty() {
        return vec![];
    }
    let short = shorten(d);
    let from = show_decl(&short);
    let map: HashMap<String, String> = suggested.into_iter().collect();
    let to = with_renames(map, || show_decl(&short));
    vec![ctx.raw_idea(Severity::Suggestion, "Use camelCase", d.span, from, Some(to), vec![], vec![])]
}
