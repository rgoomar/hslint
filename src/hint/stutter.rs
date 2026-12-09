//! `Hint.Stutter`: a type qualified by a module alias that repeats it, as
//! in `Map.Map`.

use super::Ctx;
use crate::ast::*;
use crate::config::{Note, Severity};
use crate::hs::{decl_types, universe_type};
use crate::idea::Idea;
use crate::pretty::ppr::show_type;
use crate::scope::{imported_unqualified, poss_modules};

pub fn stutter_hint(ctx: &Ctx, d: &LDecl) -> Vec<Idea> {
    let mut out = Vec::new();
    for top in decl_types(d) {
        for t in universe_type(top) {
            let Type::TyVar(promoted, lname) = &t.node else { continue };
            let name = &lname.node;
            let Some(q) = &name.qual else { continue };
            if name.exact || *q != name.occ {
                continue;
            }
            let unq = RdrName { qual: None, occ: name.occ.clone(), ns: name.ns, exact: false };
            let imported = imported_unqualified(ctx.scope, &unq);
            let poss = poss_modules(ctx.scope, name);
            if imported.iter().any(|m| !poss.contains(m)) {
                continue;
            }
            let note = if !imported.is_empty() {
                format!("{} is already in scope unqualified", name.occ)
            } else if poss.len() == 1 {
                format!("requires importing {} ({})", poss[0], name.occ)
            } else {
                format!("requires importing {} unqualified", name.occ)
            };
            let to = Located::new(t.span, Type::TyVar(*promoted, Located::new(lname.span, unq)));
            out.push(ctx.raw_idea(Severity::Suggestion, "Redundant module qualifier", t.span, show_type(t), Some(show_type(&to)), vec![Note::Note(note)], vec![]));
        }
    }
    out
}
