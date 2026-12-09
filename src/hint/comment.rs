//! `Hint.Comment`: comments that look like broken pragmas.

use super::{rspan, Ctx};
use crate::config::Severity;
use crate::hschar::is_alpha_num;
use crate::idea::{Idea, Refactoring};
use crate::lexer::CommentKind;

const DIRECTIVES: [&str; 15] = [
    "LANGUAGE", "OPTIONS_GHC", "INCLUDE", "WARNING", "DEPRECATED", "MINIMAL", "INLINE", "NOINLINE", "INLINABLE", "CONLIKE", "LINE", "SPECIALIZE",
    "SPECIALISE", "UNPACK", "NOUNPACK",
];

pub fn comment_hint(ctx: &Ctx) -> Vec<Idea> {
    let mut out = Vec::new();
    for c in &ctx.m.comments {
        if c.kind != CommentKind::Block {
            continue;
        }
        let s = super::comment_text(c);
        let name: String = s.trim_start_matches(crate::hschar::is_space).chars().take_while(|x| is_alpha_num(*x) || *x == '_').collect();
        let new = if s.ends_with('#') && !s.starts_with('#') {
            Some(("Fix pragma markup", format!("#{}", s)))
        } else if DIRECTIVES.contains(&name.as_str()) || name == "SOURCE" {
            Some(("Use pragma syntax", format!("# {} #", s.trim_matches(crate::hschar::is_space))))
        } else {
            None
        };
        if let Some((msg, s2)) = new {
            let f = |x: &str| format!("{{-{}-}}", x);
            let r = Refactoring::ModifyComment { pos: rspan(c.span), new: f(&s2) };
            out.push(ctx.raw_idea(Severity::Suggestion, msg, c.span, f(s), Some(f(&s2)), vec![], vec![r]));
        }
    }
    out
}
