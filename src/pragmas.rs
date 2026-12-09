//! Comments attached to the module and its first declaration, as GHC's
//! parser allocates them, and the pragmas among them
//! (`GHC.Util.ApiAnnotation`).

use crate::lexer::{Comment, CommentKind};
use crate::module::ModuleEx;
use crate::span::Span;

fn inside(c: &Span, outer: &Span) -> bool {
    outer.is_real() && c.is_subspan_of(outer)
}

/// The comments GHC gives the module (`modComments`) and the first
/// declaration (`firstDeclComments`), each in source order.
pub fn mod_and_first_decl_comments(m: &ModuleEx) -> (Vec<&Comment>, Vec<&Comment>) {
    let md = &m.module;
    // Comments inside imports and the export list are taken by those nodes.
    let mut taken: Vec<Span> = md.imports.iter().map(|i| i.span).collect();
    if let Some(e) = &md.exports {
        taken.push(e.span);
    }
    let free = |c: &&Comment| !taken.iter().any(|t| inside(&c.span, t));
    match md.decls.first() {
        None => (m.comments.iter().filter(free).collect(), vec![]),
        Some(d) => {
            // `RealSrcSpan` order: the file name, then the positions. Text
            // included by the C preprocessor has another file name.
            let key = |s: &Span| (m.file_name(s), s.sl, s.sc, s.el, s.ec);
            let dk = key(&d.span);
            let before: Vec<&Comment> = m.comments.iter().filter(|c| key(&c.span) <= dk).filter(free).collect();
            // splitPriorComments: the comments directly above the
            // declaration belong to it.
            let mut later_start_line = d.span.sl;
            let mut k = before.len();
            while k > 0 {
                let c = before[k - 1];
                let directly_above = later_start_line as i64 - c.span.el as i64 == 1;
                let own_line = c.prior_tok.el != c.span.sl;
                if directly_above && own_line {
                    later_start_line = c.span.sl;
                    k -= 1;
                } else {
                    break;
                }
            }
            (before[..k].to_vec(), before[k..].to_vec())
        }
    }
}

/// `pragmas`: the `{-# ... #-}` comments, with their trimmed contents, in
/// reverse order as HLint gives them.
pub fn pragmas<'a>(cs: &[&'a Comment]) -> Vec<(&'a Comment, String)> {
    let mut out = Vec::new();
    for c in cs.iter().rev() {
        if c.kind != CommentKind::Block {
            continue;
        }
        let body = crate::hint::comment_text(c);
        if let Some(rest) = body.strip_prefix('#').and_then(|r| r.strip_suffix('#')) {
            out.push((*c, rest.trim().to_string()));
        }
    }
    out
}

/// `pragmas (modComments m) ++ pragmas (firstDeclComments m)`
pub fn module_pragmas(m: &ModuleEx) -> Vec<(&Comment, String)> {
    let (a, b) = mod_and_first_decl_comments(m);
    let mut v = pragmas(&a);
    v.extend(pragmas(&b));
    v
}

pub fn strip_prefix_ci<'a>(pref: &str, s: &'a str) -> Option<&'a str> {
    let n = pref.chars().count();
    let split = s.char_indices().nth(n).map(|(i, _)| i).unwrap_or(s.len());
    if s.chars().count() < n {
        return None;
    }
    let (a, rest) = s.split_at(split);
    if a.to_lowercase() == pref.to_lowercase() { Some(rest) } else { None }
}

/// `languagePragmas`
pub fn language_pragmas<'a>(ps: &[(&'a Comment, String)]) -> Vec<(&'a Comment, Vec<String>)> {
    ps.iter()
        .filter_map(|(c, s)| strip_prefix_ci("LANGUAGE ", s).map(|rest| (*c, rest.split(',').map(|x| x.trim().to_string()).collect())))
        .collect()
}

/// `flags`
pub fn flags<'a>(ps: &[(&'a Comment, String)]) -> Vec<(&'a Comment, Vec<String>)> {
    ps.iter()
        .filter_map(|(c, s)| {
            strip_prefix_ci("OPTIONS_GHC ", s)
                .or_else(|| strip_prefix_ci("OPTIONS ", s))
                .map(|rest| (*c, rest.split_whitespace().map(|x| x.to_string()).collect()))
        })
        .collect()
}

/// All the extension names in the module's LANGUAGE pragmas.
pub fn language_pragma_names(m: &ModuleEx) -> Vec<String> {
    language_pragmas(&module_pragmas(m)).into_iter().flat_map(|(_, xs)| xs).collect()
}

/// `pragmaOn`: the last of the extension and its `No` form wins.
pub fn pragma_on(ext: &str, m: &ModuleEx) -> bool {
    let no = format!("No{}", ext);
    language_pragma_names(m).into_iter().filter(|x| x == ext || *x == no).last().map(|x| x == ext).unwrap_or(false)
}
