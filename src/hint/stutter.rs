//! `Hint.Stutter`: a type qualified by a module alias that repeats it, as
//! in `Map.Map`.

use super::Ctx;
use crate::ast::*;
use crate::config::{Note, Severity};
use crate::hs::for_each_decl_type;
use crate::idea::Idea;
use crate::pretty::ppr::show_type;
use crate::scope::{imported_unqualified, poss_modules};
use crate::visit::{walk_type, Visitor};

pub fn stutter_hint(ctx: &Ctx, d: &LDecl) -> Vec<Idea> {
    if !ctx.want(super::want::STUTTER) {
        return Vec::new();
    }
    struct V<'c, 'a> {
        ctx: &'c Ctx<'a>,
        out: Vec<Idea>,
    }
    impl<'a> Visitor<'a> for V<'_, '_> {
        fn visit_type(&mut self, t: &'a LType) {
            if let Type::TyVar(promoted, lname) = &t.node {
                let name = &lname.node;
                if let Some(q) = &name.qual {
                    if !name.exact && *q == name.occ {
                        let unq = RdrName { qual: None, occ: name.occ.clone(), ns: name.ns, exact: false };
                        let imported = imported_unqualified(self.ctx.scope, &unq);
                        let poss = poss_modules(self.ctx.scope, name);
                        if !imported.iter().any(|m| !poss.contains(m)) {
                            let note = if !imported.is_empty() {
                                format!("{} is already in scope unqualified", name.occ)
                            } else if poss.len() == 1 {
                                format!("requires importing {} ({})", poss[0], name.occ)
                            } else {
                                format!("requires importing {} unqualified", name.occ)
                            };
                            let to = Located::new(t.span, Type::TyVar(*promoted, Located::new(lname.span, unq)));
                            self.out.push(self.ctx.raw_idea(
                                Severity::Suggestion,
                                "Redundant module qualifier",
                                t.span,
                                show_type(t),
                                Some(show_type(&to)),
                                vec![Note::Note(note)],
                                vec![],
                            ));
                        }
                    }
                }
            }
            walk_type(self, t);
        }
    }
    let mut v = V { ctx, out: Vec::new() };
    for_each_decl_type(d, |top| v.visit_type(top));
    v.out
}
