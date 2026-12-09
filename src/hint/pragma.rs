//! `Hint.Pragma`: duplicated LANGUAGE pragmas and OPTIONS_GHC flags that
//! are extensions.

use super::{rspan, Ctx};
use crate::config::Severity;
use crate::idea::{Idea, Refactoring};
use crate::lexer::Comment;
use crate::pragmas::{flags, language_pragmas, module_pragmas};

fn mk_language(exts: &[String]) -> String {
    format!("{{-# LANGUAGE {} #-}}", exts.join(", "))
}

fn nub_ord(xs: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in xs {
        if !out.contains(x) {
            out.push(x.clone());
        }
    }
    out
}

fn unlines(xs: &[&str]) -> String {
    let mut s = String::new();
    for x in xs {
        s.push_str(x);
        s.push('\n');
    }
    s
}

fn language_dupes(ctx: &Ctx, lang: &[(&Comment, Vec<String>)], out: &mut Vec<Idea>) {
    for (k, (a, les)) in lang.iter().enumerate() {
        let nub = nub_ord(les);
        if nub != *les {
            let new = mk_language(&nub);
            let r = Refactoring::ModifyComment { pos: rspan(a.span), new: new.clone() };
            out.push(ctx.raw_idea(Severity::Warning, "Use fewer LANGUAGE pragmas", a.span, a.text.clone(), Some(new), vec![], vec![r]));
        } else {
            for (b, les2) in &lang[k + 1..] {
                if les.iter().any(|x| les2.contains(x)) {
                    let mut all = les.clone();
                    all.extend(les2.iter().cloned());
                    let new = mk_language(&nub_ord(&all));
                    let rs = vec![
                        Refactoring::ModifyComment { pos: rspan(a.span), new: new.clone() },
                        Refactoring::ModifyComment { pos: rspan(b.span), new: String::new() },
                    ];
                    out.push(ctx.raw_idea(Severity::Warning, "Use fewer LANGUAGE pragmas", a.span, unlines(&[&a.text, &b.text]), Some(new), vec![], rs));
                }
            }
        }
    }
}

fn str_to_language(x: &str) -> Option<Vec<String>> {
    if x == "-cpp" {
        return Some(vec!["CPP".to_string()]);
    }
    if let Some(e) = x.strip_prefix("-X") {
        return Some(vec![e.to_string()]);
    }
    if x == "-fglasgow-exts" {
        return Some(crate::header::glasgow_exts().iter().map(|e| e.show().to_string()).collect());
    }
    None
}

pub fn pragma_hint(ctx: &Ctx) -> Vec<Idea> {
    let ps = module_pragmas(ctx.m);
    let opts = flags(&ps);
    let lang = language_pragmas(&ps);
    let mut out = Vec::new();
    language_dupes(ctx, &lang, &mut out);
    // optToPragma
    let ls: Vec<String> = lang.iter().flat_map(|(_, xs)| xs.iter().cloned()).collect();
    let mut olds: Vec<&Comment> = Vec::new();
    let mut news: Vec<Option<String>> = Vec::new();
    let mut nss: Vec<String> = Vec::new();
    let mut rs: Vec<Refactoring> = Vec::new();
    for (c, fl) in &opts {
        let vs: Vec<Option<Vec<String>>> = fl.iter().map(|f| str_to_language(f)).collect();
        if !vs.iter().any(|v| v.is_some()) {
            continue;
        }
        let ns: Vec<String> = vs.iter().flatten().flat_map(|v| v.iter().filter(|x| !ls.contains(x)).cloned()).collect();
        let keep: Vec<String> = vs.iter().zip(fl.iter()).filter(|(v, _)| v.is_none()).map(|(_, f)| f.clone()).collect();
        let new = if keep.is_empty() { None } else { Some(format!("{{-# OPTIONS_GHC {} #-}}", keep.join(" "))) };
        let mut parts: Vec<String> = ns.iter().map(|n| mk_language(std::slice::from_ref(n))).collect();
        parts.push(new.clone().unwrap_or_default());
        let parts: Vec<String> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        rs.push(Refactoring::ModifyComment { pos: rspan(c.span), new: parts.join("\n") });
        olds.push(c);
        news.push(new);
        nss.extend(ns);
    }
    if let Some(first) = olds.first() {
        let mut ns2 = nub_ord(&nss);
        for l in &ls {
            if let Some(p) = ns2.iter().position(|x| x == l) {
                ns2.remove(p);
            }
        }
        let mut ys: Vec<String> = Vec::new();
        if !ns2.is_empty() {
            ys.push(mk_language(&ns2));
        }
        ys.extend(news.into_iter().flatten());
        let from = unlines(&olds.iter().map(|c| c.text.as_str()).collect::<Vec<_>>());
        let to = unlines(&ys.iter().map(|s| s.as_str()).collect::<Vec<_>>());
        out.push(ctx.raw_idea(Severity::Warning, "Use LANGUAGE pragmas", first.span, from, Some(to), vec![], rs));
    }
    out
}
