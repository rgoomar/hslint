//! `Hint.Import`: imports that can be combined, and redundant `as`.

use super::{rspan, Ctx};
use crate::ast::*;
use crate::config::Severity;
use crate::idea::{Idea, RType, Refactoring};
use crate::pretty::ppr::{ppr_import, show};

fn show_import(i: &ImportDecl) -> String {
    show(&ppr_import(i))
}

/// `combine`
fn combine(x: &LImportDecl, y: &LImportDecl) -> Option<(LImportDecl, Vec<Refactoring>)> {
    let (xi, yi) = (&x.node, &y.node);
    let qual = xi.qualified == yi.qualified;
    let as_ = match (&xi.as_, &yi.as_) {
        (Some(a), Some(b)) => a.node == b.node,
        (None, None) => true,
        _ => false,
    };
    let specs = xi.list == yi.list;
    let del = |i: &LImportDecl| Refactoring::Delete { rtype: RType::Import, pos: rspan(i.span) };
    if qual && as_ && specs {
        return Some((x.clone(), vec![del(y)]));
    }
    if qual && as_ {
        if let (Some((ImportListKind::Exactly, xs)), Some((ImportListKind::Exactly, ys))) = (&xi.list, &yi.list) {
            let mut all = xs.node.clone();
            all.extend(ys.node.iter().cloned());
            let mut new = xi.clone();
            new.list = Some((ImportListKind::Exactly, crate::hs::noloc(all)));
            let r = Refactoring::Replace { rtype: RType::Import, pos: rspan(x.span), subts: vec![], orig: show_import(&new) };
            return Some((Located::new(x.span, new), vec![r, del(y)]));
        }
    }
    if qual && as_ && (xi.list.is_none() || yi.list.is_none()) {
        let (keep, delete) = if xi.list.is_none() { (x, y) } else { (y, x) };
        return Some((keep.clone(), vec![del(delete)]));
    }
    let ass = [xi.as_.is_some(), yi.as_.is_some()].iter().filter(|b| **b).count();
    if xi.qualified == ImportQualified::Not && qual && specs && ass == 1 {
        let (keep, delete) = if xi.as_.is_some() { (x, y) } else { (y, x) };
        return Some((keep.clone(), vec![del(delete)]));
    }
    None
}

fn simplify_head(x: &LImportDecl, ys: &[LImportDecl]) -> Option<(Vec<LImportDecl>, Vec<Refactoring>)> {
    let (y, rest) = ys.split_first()?;
    match combine(x, y) {
        None => simplify_head(x, rest).map(|(mut v, r)| {
            v.insert(0, y.clone());
            (v, r)
        }),
        Some((xy, rs)) => {
            let mut v = vec![xy];
            v.extend(rest.iter().cloned());
            Some((v, rs))
        }
    }
}

fn simplify(xs: &[LImportDecl]) -> Option<(Vec<LImportDecl>, Vec<Refactoring>)> {
    let (x, rest) = xs.split_first()?;
    match simplify_head(x, rest) {
        None => simplify(rest).map(|(mut v, r)| {
            v.insert(0, x.clone());
            (v, r)
        }),
        Some((ys, rs)) => {
            let deletions: Vec<Refactoring> = rs.iter().filter(|r| matches!(r, Refactoring::Delete { .. })).cloned().collect();
            match simplify(&ys) {
                Some((zs, mut rs2)) => {
                    rs2.extend(deletions);
                    Some((zs, rs2))
                }
                None => Some((ys, rs)),
            }
        }
    }
}

pub fn import_hint(ctx: &Ctx) -> Vec<Idea> {
    let ms = &ctx.m.module.imports;
    let mut keyed: Vec<((String, Option<String>), &LImportDecl)> =
        ms.iter().filter(|i| !i.node.source).map(|i| ((i.node.module.node.to_string(), i.node.pkg_qual.as_ref().map(|p| p.1.clone())), i)).collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = Vec::new();
    let mut k = 0;
    while k < keyed.len() {
        let mut j = k;
        while j < keyed.len() && keyed[j].0 == keyed[k].0 {
            j += 1;
        }
        let group: Vec<LImportDecl> = keyed[k..j].iter().map(|x| x.1.clone()).collect();
        if let Some((x, rs)) = simplify(&group) {
            let f = |is: &[LImportDecl]| is.iter().map(|i| format!("{}\n", show_import(&i.node))).collect::<String>();
            out.push(ctx.raw_idea(Severity::Warning, "Use fewer imports", group[0].span, f(&group), Some(f(&x)), vec![], rs));
        }
        k = j;
    }
    for i in ms {
        if let Some(a) = &i.node.as_ {
            if a.node == i.node.module.node {
                let mut new = i.node.clone();
                new.as_ = None;
                let r = Refactoring::RemoveAsKeyword { pos: rspan(i.span) };
                out.push(ctx.raw_idea(Severity::Suggestion, "Redundant as", i.span, show_import(&i.node), Some(show_import(&new)), vec![], vec![r]));
            }
        }
    }
    out
}
