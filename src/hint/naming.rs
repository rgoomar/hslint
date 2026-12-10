//! `Hint.Naming`: suggest camelCase names.

use super::Ctx;
use crate::ast::*;
use crate::config::Severity;
use crate::hs::decl_name;
use crate::hschar::*;
use crate::idea::Idea;
use crate::pretty::ppr::{show_decl, with_renames};
use rustc_hash::FxHashSet;
use std::collections::HashMap;

fn format_rdr(n: &RdrName) -> String {
    match &n.qual {
        Some(m) => format!("{}.{}", m, n.occ),
        None => n.occ.to_string(),
    }
}

/// The names a declaration defines: `getNames`.
fn get_names(d: &LDecl) -> Vec<String> {
    let mut out: Vec<String> = decl_name(d).into_iter().collect();
    if let Decl::TyCl(TyClDecl::Data { defn, .. }) = &d.node {
        for c in defn.cons.cons() {
            match &c.node {
                ConDecl::H98 { name, .. } => out.push(format_rdr(&name.node)),
                ConDecl::GADT { names, .. } => {
                    out.extend(names.iter().map(|n| format_rdr(&n.node)));
                }
            }
        }
    }
    out
}

pub fn seen_names(m: &Module) -> FxHashSet<String> {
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
    // Fast path for ASCII identifiers (99.9%+ of names) with zero heap allocations.
    if original.is_ascii() {
        let b = original.as_bytes();
        let Some(&first) = b.first() else { return None };
        if !(first.is_ascii_alphabetic() || first == b'_' || first == b'\'') {
            return None;
        }
        // Strip leading '_', ignore '\'', strip trailing '#' then trailing '_'.
        let mut s = b;
        while let Some((&b'_', rest)) = s.split_first() {
            s = rest;
        }
        let mut end = s.len();
        while end > 0 && (s[end - 1] == b'\'' || s[end - 1] == b'#') {
            end -= 1;
        }
        while end > 0 && (s[end - 1] == b'\'' || s[end - 1] == b'_') {
            end -= 1;
        }
        let good = s[..end].iter().all(|&c| c == b'\'' || c.is_ascii_alphanumeric());
        if good {
            return None;
        }
        if !b.iter().any(|c| c.is_ascii_lowercase()) || b.iter().any(|c| c.is_ascii_digit()) {
            return None;
        }
        let prefixes = ["prop_", "case_", "unit_", "test_", "spec_", "scprop_", "hprop_", "tasty_"];
        if prefixes.iter().any(|p| original.starts_with(p)) {
            return None;
        }
    }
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

fn dots(span: crate::span::Span) -> LExpr {
    Located::new(span, Expr::Lit(Lit::String("...".into(), "...".to_string())))
}

fn shorten_grhss_ref(g: &GRHSs) -> GRHSs {
    GRHSs {
        grhss: g
            .grhss
            .iter()
            .map(|x| Located::new(x.span, GRHS { guards: x.node.guards.clone(), body: dots(x.node.body.span) }))
            .collect(),
        binds: g.binds.clone(),
        ann: g.ann,
    }
}

/// `shorten`: replace the right-hand sides with `...` without cloning bodies.
fn shorten(d: &LDecl) -> LDecl {
    match &d.node {
        Decl::Val(Bind::Fun { id, matches }) if matches.origin == Origin::FromSource => {
            let alts = matches
                .alts
                .node
                .iter()
                .map(|m| {
                    Located::new(
                        m.span,
                        Match { ctxt: m.node.ctxt.clone(), pats: m.node.pats.clone(), grhss: shorten_grhss_ref(&m.node.grhss) },
                    )
                })
                .collect();
            Located::new(
                d.span,
                Decl::Val(Bind::Fun {
                    id: id.clone(),
                    matches: MatchGroup { origin: matches.origin, alts: Located::new(matches.alts.span, alts), ann: matches.ann },
                }),
            )
        }
        Decl::Val(Bind::Pat { lhs, mult, rhs }) => {
            Located::new(d.span, Decl::Val(Bind::Pat { lhs: lhs.clone(), mult: mult.clone(), rhs: shorten_grhss_ref(rhs) }))
        }
        _ => d.clone(),
    }
}

pub fn naming_hint(ctx: &Ctx, seen: &FxHashSet<String>, d: &LDecl) -> Vec<Idea> {
    if matches!(d.node, Decl::Foreign(_)) {
        return vec![];
    }
    if !ctx.wanted(Severity::Suggestion, "Use camelCase") {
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
