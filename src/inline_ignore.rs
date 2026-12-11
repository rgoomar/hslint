//! Inline line-level and block-level ignore directives (an hslint extension).
//!
//! Supported forms (case-insensitive prefix and keyword):
//! - Line comments (`-- hslint: ...` or `-- hslint-...`):
//!   - `-- hslint: ignore ["Hint", ...]` / `-- hslint-ignore ["Hint", ...]`
//!     (same line if trailing on code, next line if standalone)
//!   - `-- hslint: ignore-line ["Hint", ...]` / `-- hslint-ignore-line` / `-- hslint-disable-line`
//!   - `-- hslint: ignore-next-line ["Hint", ...]` / `-- hslint-ignore-next-line` / `-- hslint-disable-next-line`
//!   - `-- hslint: disable ["Hint", ...]` / `-- hslint-disable ["Hint", ...]`
//!   - `-- hslint: enable ["Hint", ...]` / `-- hslint-enable ["Hint", ...]`
//! - Block comments (`{- ... -}` or `{-# ... #-}`):
//!   - `{- hslint: <directive> ... -}` / `{- hslint-<directive> ... -}` (and `{-# ... #-}`)
//!   - `{- HSLINT ignore-line|ignore-next-line|disable-line|disable-next-line|disable|enable ... -}`
//!
//! Hint names may be quoted (`"Use null"`, comma- or whitespace-separated) or a
//! single unquoted name (`Use null`). A trailing `-- reason` explains why the
//! hint is ignored. Omitting hint names applies to all hints.

use crate::config::Severity;
use crate::idea::{ISpan, Idea};
use crate::lexer::{Comment, CommentKind};
use crate::module::ModuleEx;
use crate::span::Span;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;

/// The action of an inline ignore directive comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectiveKind {
    /// Targets the current line when trailing after code, or the next
    /// non-directive line when on its own line.
    IgnoreAuto,
    /// Always targets the comment's start line.
    IgnoreLine,
    /// Always targets the next non-directive line after the comment.
    IgnoreNextLine,
    /// Disables matching hints from this line onward until re-enabled or EOF.
    Disable,
    /// Re-enables matching hints (or all hints if empty) from this line onward.
    Enable,
}

/// A parsed inline ignore directive from a single comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineDirective {
    pub kind: DirectiveKind,
    /// Hint names to match; empty means all hints.
    pub hints: Vec<String>,
    pub span: Span,
    /// Whether code or another comment precedes this comment on `span.sl`.
    pub trailing: bool,
}

/// A syntax error in an inline ignore directive comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectiveError {
    pub span: Span,
    pub text: String,
    pub message: String,
}

/// Returns whether a comment is recognized as an inline ignore directive
/// (including malformed directives with a recognized directive keyword).
#[must_use]
pub fn is_inline_directive_comment(c: &Comment) -> bool {
    parse_directive_body(c).is_some()
}

/// Parse a comment into an inline directive, returning `None` if the comment is
/// not an inline ignore directive (for example, ordinary prose or a classic
/// HLint module/declaration pragma).
fn parse_directive_body(c: &Comment) -> Option<Result<(DirectiveKind, Vec<String>), String>> {
    match c.kind {
        CommentKind::Line => {
            let body = c.text.strip_prefix("--")?;
            parse_colon_directive(body).or_else(|| parse_hyphen_directive(body))
        }
        CommentKind::Block => {
            let inner = c.text.strip_prefix("{-")?.strip_suffix("-}")?;
            let inner = if let Some(after_hash) = inner.strip_prefix('#') {
                after_hash.strip_suffix('#')?
            } else {
                inner
            };
            parse_colon_directive(inner)
                .or_else(|| parse_hyphen_directive(inner))
                .or_else(|| parse_block_keyword_directive(inner))
        }
    }
}

fn parse_directive_keyword(kw: &str) -> Option<DirectiveKind> {
    match kw.to_ascii_lowercase().as_str() {
        "ignore" => Some(DirectiveKind::IgnoreAuto),
        "ignore-line" | "disable-line" => Some(DirectiveKind::IgnoreLine),
        "ignore-next-line" | "disable-next-line" => Some(DirectiveKind::IgnoreNextLine),
        "disable" => Some(DirectiveKind::Disable),
        "enable" => Some(DirectiveKind::Enable),
        _ => None,
    }
}

/// Parse `<ws>hslint:<ws><keyword>[<ws><hints>]` where `<keyword>` is one of
/// the inline/block directive keywords.
fn parse_colon_directive(s: &str) -> Option<Result<(DirectiveKind, Vec<String>), String>> {
    let s = s.trim_start();
    let after_prefix = strip_prefix_ascii_ci(s, "hslint:")?;
    let rest = after_prefix.trim_start();
    let (kw, after_kw) = split_keyword(rest);
    let kind = parse_directive_keyword(kw)?;
    Some(parse_hint_list(after_kw).map(|hints| (kind, hints)))
}

/// Parse `<ws>hslint-<keyword>[:][<ws><hints>]` (oxlint/eslint style).
fn parse_hyphen_directive(s: &str) -> Option<Result<(DirectiveKind, Vec<String>), String>> {
    let s = s.trim_start();
    let after_prefix = strip_prefix_ascii_ci(s, "hslint-")?;
    let end = after_prefix.find(|c: char| !c.is_ascii_alphanumeric() && c != '-').unwrap_or(after_prefix.len());
    let (kw, rest) = after_prefix.split_at(end);
    let after_kw = if let Some(after_colon) = rest.strip_prefix(':') {
        if !after_colon.is_empty() && !after_colon.starts_with(char::is_whitespace) {
            return None;
        }
        after_colon
    } else if rest.is_empty() || rest.starts_with(char::is_whitespace) {
        rest
    } else {
        return None;
    };
    let kind = parse_directive_keyword(kw)?;
    Some(parse_hint_list(after_kw).map(|hints| (kind, hints)))
}

/// Parse `<ws>HSLINT<ws>(ignore-line|ignore-next-line|disable-line|disable-next-line|disable|enable)[<ws><hints>]`
/// in block comments without a colon. Module/declaration-level
/// `HLINT|HSLINT ignore|warn|suggest|error` returns `None` so the pragma
/// classifier handles it unchanged.
fn parse_block_keyword_directive(s: &str) -> Option<Result<(DirectiveKind, Vec<String>), String>> {
    let s = s.trim_start();
    let after_prefix = strip_prefix_ascii_ci(s, "hslint")?;
    let first = after_prefix.chars().next()?;
    if !first.is_whitespace() {
        return None;
    }
    let rest = after_prefix.trim_start();
    let (kw, after_kw) = split_keyword(rest);
    let kind = match parse_directive_keyword(kw)? {
        DirectiveKind::IgnoreAuto => return None,
        other => other,
    };
    Some(parse_hint_list(after_kw).map(|hints| (kind, hints)))
}

fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() < prefix.len() || !s.is_char_boundary(prefix.len()) {
        return None;
    }
    let (head, tail) = s.split_at(prefix.len());
    if head.eq_ignore_ascii_case(prefix) { Some(tail) } else { None }
}

fn split_keyword(s: &str) -> (&str, &str) {
    let end = s.find(|c: char| !c.is_ascii_alphanumeric() && c != '-').unwrap_or(s.len());
    let (kw, rest) = s.split_at(end);
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return ("", s);
    }
    (kw, rest)
}

/// Parse hint names after the directive keyword.
fn parse_hint_list(s: &str) -> Result<Vec<String>, String> {
    let rest = s.trim_start();
    if rest.is_empty() || rest.starts_with("--") {
        return Ok(Vec::new());
    }
    if rest.starts_with('"') {
        let mut hints = Vec::new();
        let mut cur = rest;
        loop {
            let (parsed, after) = parse_quoted_hint(cur)?;
            hints.push(parsed);
            cur = after.trim_start();
            if cur.is_empty() || cur.starts_with("--") {
                break;
            }
            if let Some(after_comma) = cur.strip_prefix(',') {
                cur = after_comma.trim_start();
                if !cur.starts_with('"') {
                    return Err("expected a quoted hint name after ','".to_string());
                }
            } else if cur.starts_with('"') {
                continue;
            } else {
                return Err("expected ',', another quoted hint name, or '--' comment after hint name".to_string());
            }
        }
        Ok(hints)
    } else {
        // Single unquoted hint name, stopping before a trailing `--` reason comment.
        let body = strip_trailing_reason(rest).trim();
        if body.is_empty() {
            Ok(Vec::new())
        } else {
            Ok(vec![body.to_string()])
        }
    }
}

fn strip_trailing_reason(s: &str) -> &str {
    let bytes = s.as_bytes();
    for i in 1..bytes.len().saturating_sub(1) {
        if bytes[i] == b'-' && bytes[i + 1] == b'-' && bytes[i - 1].is_ascii_whitespace() {
            return &s[..i];
        }
    }
    s
}

/// Parse a double-quoted Haskell-style string from the start of `s`, returning
/// the decoded string and the remaining slice after the closing quote.
fn parse_quoted_hint(s: &str) -> Result<(String, &str), String> {
    let inner = s.strip_prefix('"').ok_or_else(|| "expected opening '\"'".to_string())?;
    let mut out = String::new();
    let mut chars = inner.char_indices().peekable();
    while let Some((idx, c)) = chars.next() {
        match c {
            '"' => return Ok((out, &inner[idx + 1..])),
            '\\' => {
                let (_, e) = chars.next().ok_or_else(|| "unterminated escape in quoted hint name".to_string())?;
                match e {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    'r' => out.push('\r'),
                    '&' => {}
                    d if d.is_ascii_digit() => {
                        let mut n = d.to_digit(10).expect("ascii digit");
                        while let Some(&(_, next_c)) = chars.peek() {
                            if let Some(digit) = next_c.to_digit(10) {
                                n = n.saturating_mul(10).saturating_add(digit);
                                chars.next();
                            } else {
                                break;
                            }
                        }
                        let ch = char::from_u32(n).ok_or_else(|| format!("invalid character escape '\\{n}'"))?;
                        out.push(ch);
                    }
                    other => return Err(format!("unknown escape '\\{other}' in quoted hint name")),
                }
            }
            ch => out.push(ch),
        }
    }
    Err("unterminated quoted hint name".to_string())
}

/// HLint's hint-name matching rule: exact match, or prefix before `':'`
/// (e.g. `"Parse error"` matches `"Parse error: ..."`).
#[must_use]
pub fn hint_matches(pattern: &str, hint: &str) -> bool {
    pattern.is_empty()
        || pattern == hint
        || (hint.len() > pattern.len() && hint.starts_with(pattern) && hint.as_bytes()[pattern.len()] == b':')
}

/// Line-level ignore targets for one line: either all hints or a specific list.
#[derive(Clone, Debug, Default)]
struct LineIgnore {
    all: bool,
    hints: Vec<String>,
}

impl LineIgnore {
    fn add(&mut self, hints: &[String]) {
        if hints.is_empty() {
            self.all = true;
            self.hints.clear();
        } else if !self.all {
            for h in hints {
                if !self.hints.contains(h) {
                    self.hints.push(h.clone());
                }
            }
        }
    }

    fn matches(&self, hint: &str) -> bool {
        self.all || self.hints.iter().any(|p| hint_matches(p, hint))
    }
}

/// Active block-ignore state from a line onward.
#[derive(Clone, Debug, Default)]
struct BlockState {
    all_disabled: bool,
    disabled: Vec<String>,
    enabled: Vec<String>,
}

impl BlockState {
    fn apply_disable(&mut self, hints: &[String]) {
        if hints.is_empty() {
            self.all_disabled = true;
            self.disabled.clear();
            self.enabled.clear();
        } else if self.all_disabled {
            self.enabled.retain(|e| !hints.iter().any(|h| h == e));
        } else {
            for h in hints {
                if !self.disabled.contains(h) {
                    self.disabled.push(h.clone());
                }
            }
        }
    }

    fn apply_enable(&mut self, hints: &[String]) {
        if hints.is_empty() {
            self.all_disabled = false;
            self.disabled.clear();
            self.enabled.clear();
        } else if self.all_disabled {
            for h in hints {
                if !self.enabled.contains(h) {
                    self.enabled.push(h.clone());
                }
            }
        } else {
            self.disabled.retain(|d| !hints.iter().any(|h| h == d));
        }
    }

    fn matches(&self, hint: &str) -> bool {
        if self.all_disabled {
            !self.enabled.iter().any(|p| hint_matches(p, hint))
        } else {
            self.disabled.iter().any(|p| hint_matches(p, hint))
        }
    }
}

#[derive(Clone, Debug)]
struct BlockSegment {
    start_line: u32,
    state: BlockState,
}

#[derive(Clone, Debug, Default)]
struct FileIgnores {
    lines: FxHashMap<u32, LineIgnore>,
    blocks: Vec<BlockSegment>,
}

impl FileIgnores {
    fn is_ignored(&self, line: u32, hint: &str) -> bool {
        if let Some(li) = self.lines.get(&line)
            && li.matches(hint)
        {
            return true;
        }
        if !self.blocks.is_empty() {
            let idx = self.blocks.partition_point(|seg| seg.start_line <= line);
            if idx > 0 && self.blocks[idx - 1].state.matches(hint) {
                return true;
            }
        }
        false
    }
}

/// Compiled inline ignores for a parsed module.
#[derive(Clone, Debug, Default)]
pub struct InlineIgnores {
    files: Vec<(Arc<str>, FileIgnores)>,
    errors: Vec<DirectiveError>,
}

impl InlineIgnores {
    /// Extract and compile all inline ignore directives from a module's comments.
    #[must_use]
    pub fn from_module(m: &ModuleEx) -> Self {
        let mut by_file: FxHashMap<u32, Vec<InlineDirective>> = FxHashMap::default();
        let mut errors = Vec::new();
        // Track lines that already had an earlier comment in the same file so
        // trailing directives after `{-# LANGUAGE ... #-}` or block comments
        // are recognized as trailing rather than standalone.
        let mut seen_comment_line: FxHashSet<(u32, u32)> = FxHashSet::default();

        for c in &m.comments {
            // `Lexer` initializes `last_tok_span` to a zero-width point at (1, 1)
            // before any real token is lexed, so require a non-empty span.
            let trailing = (c.prior_tok.is_real()
                && c.prior_tok.start() < c.prior_tok.end()
                && c.prior_tok.file == c.span.file
                && c.prior_tok.el == c.span.sl)
                || seen_comment_line.contains(&(c.span.file, c.span.sl));
            for line in c.span.sl..=c.span.el {
                seen_comment_line.insert((c.span.file, line));
            }
            if let Some(parsed) = parse_directive_body(c) {
                match parsed {
                    Ok((kind, hints)) => {
                        by_file.entry(c.span.file).or_default().push(InlineDirective { kind, hints, span: c.span, trailing });
                    }
                    Err(message) => {
                        errors.push(DirectiveError { span: c.span, text: c.text.clone(), message });
                    }
                }
            }
        }

        if by_file.is_empty() && errors.is_empty() {
            return Self::default();
        }

        let mut files = Vec::with_capacity(by_file.len());
        for (file_id, mut dirs) in by_file {
            dirs.sort_by_key(|d| (d.span.sl, d.span.sc));

            let mut standalone_lines: FxHashSet<u32> = FxHashSet::default();
            for d in &dirs {
                if !d.trailing {
                    for line in d.span.sl..=d.span.el {
                        standalone_lines.insert(line);
                    }
                }
            }

            let mut fi = FileIgnores::default();
            let mut block_state = BlockState::default();

            for d in &dirs {
                match d.kind {
                    DirectiveKind::IgnoreAuto => {
                        let target = if d.trailing {
                            d.span.sl
                        } else {
                            next_non_directive_line(d.span.el, &standalone_lines)
                        };
                        fi.lines.entry(target).or_default().add(&d.hints);
                    }
                    DirectiveKind::IgnoreLine => {
                        fi.lines.entry(d.span.sl).or_default().add(&d.hints);
                    }
                    DirectiveKind::IgnoreNextLine => {
                        let target = next_non_directive_line(d.span.el, &standalone_lines);
                        fi.lines.entry(target).or_default().add(&d.hints);
                    }
                    DirectiveKind::Disable => {
                        block_state.apply_disable(&d.hints);
                        push_segment(&mut fi.blocks, d.span.sl, block_state.clone());
                    }
                    DirectiveKind::Enable => {
                        block_state.apply_enable(&d.hints);
                        push_segment(&mut fi.blocks, d.span.el, block_state.clone());
                    }
                }
            }

            let file_name = m.files.get(file_id as usize).cloned().unwrap_or_else(|| Arc::from(""));
            files.push((file_name, fi));
        }

        InlineIgnores { files, errors }
    }

    /// True when the module has no inline ignore directives and no directive errors.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.errors.is_empty()
    }

    /// Returns whether an idea at `span` with hint name `hint` is suppressed by
    /// an inline line or block ignore.
    #[must_use]
    pub fn is_ignored(&self, span: &ISpan, hint: &str) -> bool {
        if self.files.is_empty() || !span.is_real() {
            return false;
        }
        let Ok(line) = u32::try_from(span.sl) else {
            return false;
        };
        for (file, fi) in &self.files {
            if **file == *span.file {
                return fi.is_ignored(line, hint);
            }
        }
        false
    }

    /// Convert any malformed inline ignore directives into `Severity::Error` ideas.
    #[must_use]
    pub fn error_ideas(&self, m: &ModuleEx, module_name: &str) -> Vec<Idea> {
        let module = if module_name.is_empty() { vec![] } else { vec![module_name.to_string()] };
        self.errors
            .iter()
            .map(|e| Idea {
                module: module.clone(),
                decl: vec![],
                severity: Severity::Error,
                hint: format!("Invalid inline ignore directive: {}", e.message),
                span: m.ispan(e.span),
                from: e.text.clone(),
                to: None,
                notes: vec![],
                refactorings: vec![],
            })
            .collect()
    }
}

fn next_non_directive_line(end_line: u32, standalone_lines: &FxHashSet<u32>) -> u32 {
    let mut target = end_line.saturating_add(1);
    while standalone_lines.contains(&target) {
        target = target.saturating_add(1);
    }
    target
}

fn push_segment(blocks: &mut Vec<BlockSegment>, start_line: u32, state: BlockState) {
    if let Some(last) = blocks.last_mut()
        && last.start_line == start_line
    {
        last.state = state;
        return;
    }
    blocks.push(BlockSegment { start_line, state });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::span::NO_SPAN;

    fn line_comment(text: &str) -> Comment {
        Comment { kind: CommentKind::Line, text: text.to_string(), span: NO_SPAN, prior_tok: NO_SPAN }
    }

    fn block_comment(text: &str) -> Comment {
        Comment { kind: CommentKind::Block, text: text.to_string(), span: NO_SPAN, prior_tok: NO_SPAN }
    }

    #[test]
    fn parses_line_directives() {
        assert_eq!(parse_directive_body(&line_comment("-- hslint: ignore")), Some(Ok((DirectiveKind::IgnoreAuto, vec![]))));
        assert_eq!(
            parse_directive_body(&line_comment("-- hslint: ignore \"Use null\"")),
            Some(Ok((DirectiveKind::IgnoreAuto, vec!["Use null".to_string()])))
        );
        assert_eq!(
            parse_directive_body(&line_comment("-- hslint: ignore \"Use null\", \"Redundant bracket\" -- reason")),
            Some(Ok((DirectiveKind::IgnoreAuto, vec!["Use null".to_string(), "Redundant bracket".to_string()])))
        );
        assert_eq!(
            parse_directive_body(&line_comment("-- hslint: ignore Use null -- reason")),
            Some(Ok((DirectiveKind::IgnoreAuto, vec!["Use null".to_string()])))
        );
        assert_eq!(
            parse_directive_body(&line_comment("-- hslint: disable \"Monad law, left identity\"")),
            Some(Ok((DirectiveKind::Disable, vec!["Monad law, left identity".to_string()])))
        );
        assert_eq!(parse_directive_body(&line_comment("-- hslint: enable")), Some(Ok((DirectiveKind::Enable, vec![]))));
        assert_eq!(
            parse_directive_body(&line_comment("-- hslint-ignore-next-line \"Use null\"")),
            Some(Ok((DirectiveKind::IgnoreNextLine, vec!["Use null".to_string()])))
        );
        assert_eq!(
            parse_directive_body(&line_comment("-- hslint-ignore-next-line: \"Use null\"")),
            Some(Ok((DirectiveKind::IgnoreNextLine, vec!["Use null".to_string()])))
        );
        assert_eq!(
            parse_directive_body(&line_comment("-- hslint-disable-line \"Use null\"")),
            Some(Ok((DirectiveKind::IgnoreLine, vec!["Use null".to_string()])))
        );
        assert_eq!(
            parse_directive_body(&line_comment("-- hslint-disable \"Use null\"")),
            Some(Ok((DirectiveKind::Disable, vec!["Use null".to_string()])))
        );
        assert_eq!(parse_directive_body(&line_comment("-- hslint-enable")), Some(Ok((DirectiveKind::Enable, vec![]))));
    }

    #[test]
    fn ignores_prose_hlint_prefix_and_module_level_pragmas() {
        assert_eq!(parse_directive_body(&line_comment("-- HLint does not resolve")), None);
        assert_eq!(parse_directive_body(&line_comment("-- hslint: see issue #42")), None);
        assert_eq!(parse_directive_body(&line_comment("-- hslint-unknown \"Use null\"")), None);
        assert_eq!(parse_directive_body(&line_comment("-- hlint: ignore \"Use null\"")), None);
        assert_eq!(parse_directive_body(&line_comment("-- hlint-ignore-next-line \"Use null\"")), None);
        assert_eq!(parse_directive_body(&block_comment("{-# HLINT ignore \"Use null\" #-}")), None);
        assert_eq!(parse_directive_body(&block_comment("{-# HSLINT ignore \"Use null\" #-}")), None);
        assert_eq!(parse_directive_body(&block_comment("{- HLINT ignore foo \"Use null\" -}")), None);
        assert_eq!(parse_directive_body(&block_comment("{- HLINT disable \"Use null\" -}")), None);
        assert_eq!(
            parse_directive_body(&block_comment("{- HSLINT disable \"Use null\" -}")),
            Some(Ok((DirectiveKind::Disable, vec!["Use null".to_string()])))
        );
        assert_eq!(
            parse_directive_body(&block_comment("{- hslint: ignore \"Use null\" -}")),
            Some(Ok((DirectiveKind::IgnoreAuto, vec!["Use null".to_string()])))
        );
    }

    #[test]
    fn detects_malformed_quoted_directives() {
        assert!(matches!(parse_directive_body(&line_comment("-- hslint: ignore \"unterminated")), Some(Err(_))));
        assert!(matches!(parse_directive_body(&line_comment("-- hslint: ignore \"Use null\",")), Some(Err(_))));
        assert!(matches!(parse_directive_body(&line_comment("-- hslint: ignore \"Use null\" trailing")), Some(Err(_))));
    }
}
