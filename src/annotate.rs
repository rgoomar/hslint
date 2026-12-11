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
        let mut spans: Vec<Span> = cs
            .iter()
            .filter(|c| !crate::inline_ignore::is_inline_directive_comment(c))
            .map(|c| c.span)
            .collect();
        spans.sort_by_key(|s| (s.file, s.sl, s.sc, s.el, s.ec));
        Comments { spans }
    }

    /// Is there a comment inside `outer` that is outside every `inner`?
    fn free_in(&self, outer: Span, inner: &[Span]) -> bool {
        if self.spans.is_empty() || !outer.is_real() {
            return false;
        }
        let start = self.spans.partition_point(|s| (s.file, s.sl, s.sc) < (outer.file, outer.sl, outer.sc));
        for c in &self.spans[start..] {
            if c.file != outer.file || c.start() >= outer.end() {
                break;
            }
            if c.is_subspan_of(&outer) && !inner.iter().any(|i| c.is_subspan_of(i)) {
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
        let inner: Vec<Span> = mg.alts.node.iter().map(|m| m.span).collect();
        mg.ann.comments = self.cs.free_in(mg.alts.span, &inner);
        for m in mg.alts.node.iter_mut() {
            let g = &mut m.node.grhss;
            let mut span = Span::default();
            for x in &g.grhss {
                span = span.combine(x.span);
            }
            let mut inner: Vec<Span> = g.grhss.iter().map(|x| x.span).collect();
            if let LocalBinds::Val(l, _, _) | LocalBinds::IP(l, _) = &g.binds {
                span = span.combine(l.span);
                inner.push(l.span);
            }
            g.ann.comments = self.cs.free_in(span, &inner);
        }
    }
}

impl<'c> MutVisitor for Annotate<'c> {
    fn visit_expr(&mut self, e: &mut LExpr) {
        match &mut e.node {
            Expr::Case(_, mg) => self.alts(mg),
            Expr::Lam(LamVariant::Case | LamVariant::Cases, mg) => self.alts(mg),
            Expr::Do(DoFlavour::DoExpr(_) | DoFlavour::MDoExpr(_), stmts, ann) => {
                let inner: Vec<Span> = stmts.node.iter().map(|s| s.span).collect();
                ann.comments = self.cs.free_in(stmts.span, &inner);
            }
            _ => {}
        }
        walk_expr_mut(self, e)
    }
}

pub fn annotate_module(m: &mut Module, comments: &[Comment]) {
    let cs = Comments::new(comments);
    if cs.spans.is_empty() {
        return;
    }
    let mut a = Annotate { cs: &cs };
    for d in m.decls.iter_mut() {
        a.visit_decl(d);
    }
}
