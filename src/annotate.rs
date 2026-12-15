//! Record which lists GHC would attach comments to.
//!
//! GHC's parser gives each comment to the innermost enclosing node that
//! collects comments. HLint's unification compares the annotations of case
//! alternatives, right-hand sides and statement lists, so a comment there
//! stops a rule from matching. This pass sets `ListAnn::comments` for those
//! lists: a comment inside the list's span but outside every item.

use crate::ast::*;
use crate::lexer::Comment;
use crate::span::Span;
use crate::visit::{walk_expr_mut, MutVisitor};

pub struct Comments {
    spans: Vec<Span>,
}

impl Comments {
    pub fn new(cs: &[Comment]) -> Comments {
        let mut spans: Vec<Span> = cs.iter().map(|c| c.span).collect();
        if !spans.is_sorted_by_key(|s| (s.file, s.sl, s.sc, s.el, s.ec)) {
            spans.sort_unstable_by_key(|s| (s.file, s.sl, s.sc, s.el, s.ec));
        }
        Comments { spans }
    }

    /// Is there a comment inside `outer` for which `in_any_inner(c)` is false?
    /// Zero heap allocations.
    #[inline]
    fn free_in_fn(&self, outer: Span, mut in_any_inner: impl FnMut(&Span) -> bool) -> bool {
        if self.spans.is_empty() || !outer.is_real() {
            return false;
        }
        let start = self.spans.partition_point(|s| (s.file, s.sl, s.sc) < (outer.file, outer.sl, outer.sc));
        for c in &self.spans[start..] {
            if c.file != outer.file || c.start() >= outer.end() {
                break;
            }
            if c.is_subspan_of(&outer) && !in_any_inner(c) {
                return true;
            }
        }
        false
    }
}

struct Annotate<'c> {
    cs: &'c Comments,
}

impl<'c> Annotate<'c> {
    fn alts(&self, mg: &mut MatchGroup) {
        mg.ann.comments = self.cs.free_in_fn(mg.alts.span, |c| mg.alts.node.iter().any(|m| c.is_subspan_of(&m.span)));
        for m in mg.alts.node.iter_mut() {
            let g = &mut m.node.grhss;
            let mut span = Span::default();
            for x in &g.grhss {
                span = span.combine(x.span);
            }
            let binds_span = match &g.binds {
                LocalBinds::Val(l, _, _) | LocalBinds::IP(l, _) => {
                    span = span.combine(l.span);
                    Some(l.span)
                }
                LocalBinds::Empty => None,
            };
            g.ann.comments = self.cs.free_in_fn(span, |c| {
                g.grhss.iter().any(|x| c.is_subspan_of(&x.span)) || binds_span.is_some_and(|bs| c.is_subspan_of(&bs))
            });
        }
    }
}

impl<'c> MutVisitor for Annotate<'c> {
    fn visit_expr(&mut self, e: &mut LExpr) {
        match &mut e.node {
            Expr::Case(_, mg) => self.alts(mg),
            Expr::Lam(LamVariant::Case | LamVariant::Cases, mg) => self.alts(mg),
            Expr::Do(DoFlavour::DoExpr(_) | DoFlavour::MDoExpr(_), stmts, ann) => {
                ann.comments = self.cs.free_in_fn(stmts.span, |c| stmts.node.iter().any(|s| c.is_subspan_of(&s.span)));
            }
            _ => {}
        }
        walk_expr_mut(self, e)
    }
}

pub fn annotate_module(m: &mut Module, comments: &[Comment]) {
    if comments.is_empty() {
        return;
    }
    let cs = Comments::new(comments);
    let mut a = Annotate { cs: &cs };
    for d in m.decls.iter_mut() {
        a.visit_decl(d);
    }
}
