//! `Hint.Export`: modules without an explicit export list.

use super::Ctx;
use crate::ast::*;
use crate::config::{Note, Severity};
use crate::idea::Idea;
use crate::pretty::doc::*;
use crate::pretty::ppr::{ppr_ie, ppr_warning_txt};
use crate::span::{Loc, Span};

/// GHC's `ppr` of a module with no imports or declarations.
fn show_module_header(name: &str, warning: Option<&WarningTxt>, exports: Option<&[LIE]>) -> String {
    let modname = hsep(vec![text("module"), text(name)]);
    let header = |rest: Doc| match warning {
        None => hsep(vec![modname.clone(), rest]),
        Some(w) => vcat(vec![modname.clone(), ppr_warning_txt(w), rest]),
    };
    let d = match exports {
        None => header(text("where")),
        Some(es) => vcat(vec![
            header(text("(")),
            nest(8, fsep(punctuate(text(","), es.iter().map(|e| ppr_ie(&e.node)).collect()))),
            nest(4, text(") where")),
        ]),
    };
    render(&d)
}

pub fn export_hint(ctx: &Ctx) -> Vec<Idea> {
    let m = &ctx.m.module;
    let Some(name) = &m.name else { return vec![] };
    let span = Span::point(0, Loc::new(1, 1));
    let warning = m.warning.as_ref().map(|w| &w.node);
    match &m.exports {
        None => {
            if !ctx.wanted(Severity::Ignore, "Use module export list") {
                return vec![];
            }
            let r = vec![crate::hs::noloc(IE::Module(name.clone()))];
            let mut i = ctx.raw_idea(
                Severity::Ignore,
                "Use module export list",
                span,
                show_module_header(&name.node, warning, None),
                Some(show_module_header(&name.node, warning, Some(&r))),
                vec![],
                vec![],
            );
            i.notes = vec![Note::Note("an explicit list is usually better".to_string())];
            vec![i]
        }
        Some(es) => {
            let names: Vec<&str> = es
                .node
                .iter()
                .filter_map(|x| match &x.node {
                    IE::Module(n) => Some(n.node.as_str()),
                    _ => None,
                })
                .collect();
            if !names.contains(&name.node.as_str()) || !ctx.wanted(Severity::Ignore, "Use explicit module export list") {
                return vec![];
            }
            let dots = crate::hs::noloc(IE::Var(crate::hs::noloc(IEWrappedName::Name(crate::hs::noloc(RdrName::var(" ... "))))));
            let mut exports2 = vec![dots];
            exports2.extend(es.node.iter().filter(|x| !matches!(&x.node, IE::Module(n) if n.node == name.node)).cloned());
            vec![ctx.raw_idea(
                Severity::Ignore,
                "Use explicit module export list",
                span,
                show_module_header(&name.node, warning, Some(&es.node)),
                Some(show_module_header(&name.node, warning, Some(&exports2))),
                vec![],
                vec![],
            )]
        }
    }
}
