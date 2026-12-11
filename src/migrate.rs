//! Migrate module-level and declaration-level ignore pragmas
//! (`{-# HLINT ignore ... #-}`, `{-# HSLINT ignore ... #-}`,
//! `{- HLINT ignore ... -}`, `{- HSLINT ignore ... -}`, and
//! `{-# ANN ... "HLint: ignore ..." #-}` / `"HSLint: ignore ..."`) to inline
//! `-- hslint-ignore-next-line`, `-- hslint-ignore-line` (for Haddock-preceded
//! lines), and `-- hslint-disable` / `-- hslint-enable` blocks (for dense runs).

use crate::ast::Decl;
use crate::config::{Classify, Severity};
use crate::hint::{apply_hints_with_local_cls, comment_text, mod_name, read_comment, read_pragma, Hints};
use crate::lexer::{Comment, CommentKind};
use crate::module::{parse_module_ex, ParseFailure, ParseFlags};
use crate::span::Span;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

/// Minimum suppressed lines of the same hint in a dense run before emitting a
/// `-- hslint-disable` / `-- hslint-enable` block (2 lines vs 3+ per-line lines).
const BLOCK_MIN_LINES: usize = 3;

/// Maximum line gap between consecutive suppressed lines of the same hint to
/// group them into one block rather than keeping per-line comments.
const BLOCK_MAX_GAP_LINES: usize = 5;

/// How `--migrate-ignores` outputs or applies migrated files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MigrateMode {
    /// Rewrite files in place (or print to stdout when reading from stdin `-`).
    Write,
    /// Print migrated file contents to stdout without modifying files on disk.
    Stdout,
    /// Report files that have migratable ignores without modifying disk.
    DryRun,
}

impl MigrateMode {
    /// Parse a CLI mode string (supporting prefix matching, empty -> `Write`).
    pub fn parse(s: &str) -> Result<Self, String> {
        let lower = s.to_ascii_lowercase();
        if lower.is_empty() {
            return Ok(Self::Write);
        }
        let modes = [
            ("write", Self::Write),
            ("stdout", Self::Stdout),
            ("dry-run", Self::DryRun),
            ("check", Self::DryRun),
        ];
        let found: Vec<Self> = modes.iter().filter(|(name, _)| name.starts_with(&lower)).map(|(_, m)| *m).collect();
        match found.as_slice() {
            [m] => Ok(*m),
            _ => Err(format!("Could not read {:?}, expected one of: write dry-run check stdout", s)),
        }
    }
}

/// Result of migrating a single Haskell source file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrateResult {
    /// Whether the source text changed.
    pub changed: bool,
    /// The migrated source text.
    pub output: String,
    /// Number of module/declaration-level ignore pragmas removed.
    pub removed_pragmas: usize,
    /// Number of module/declaration-level ignore pragmas kept because they
    /// suppress hints without a placeable span in this file.
    pub kept_pragmas: usize,
    /// Number of inline ignore directives/lines inserted.
    pub inserted_lines: usize,
}

struct LocalEntry {
    span: Span,
    classifiers: Vec<Classify>,
    migratable: bool,
    keep: bool,
}

/// Migrate module- and declaration-level ignore pragmas in `raw_src` into
/// inline `hslint` directives.
///
/// # Errors
///
/// Returns `Err(ParseFailure)` if the module fails to parse.
pub fn migrate_source(flags: &ParseFlags, hints: &Hints, file: &str, raw_src: &str) -> Result<MigrateResult, ParseFailure> {
    let m = parse_module_ex(flags, file, raw_src)?;

    // Collect local pragmas in the exact order `apply_hints` collects them:
    // ANN declarations first, then block comments.
    let mut entries: Vec<LocalEntry> = Vec::new();
    for d in &m.module.decls {
        if let Decl::Ann(a) = &d.node
            && let Some(c) = read_pragma(a)
        {
            let in_file = d.span.is_real() && m.file_name(&d.span) == file;
            let migratable = in_file && c.severity == Severity::Ignore;
            entries.push(LocalEntry { span: d.span, classifiers: vec![c], migratable, keep: !migratable });
        }
    }
    for c in &m.comments {
        if c.kind == CommentKind::Block {
            let cs = read_comment(&m, c);
            if !cs.is_empty() {
                let in_file = c.span.is_real() && m.file_name(&c.span) == file;
                let migratable = in_file && cs.iter().all(|cl| cl.severity == Severity::Ignore);
                entries.push(LocalEntry { span: c.span, classifiers: cs, migratable, keep: !migratable });
            }
        }
    }

    if !entries.iter().any(|e| e.migratable) {
        return Ok(MigrateResult {
            changed: false,
            output: raw_src.to_string(),
            removed_pragmas: 0,
            kept_pragmas: 0,
            inserted_lines: 0,
        });
    }

    let (raw_lines, line_ending, trailing_newline) = split_lines(raw_src);
    let mname = mod_name(&m.module);

    let all_local_cls: Vec<Classify> = entries.iter().flat_map(|e| e.classifiers.iter().cloned()).collect();
    let full_mod_cls = hints.classifiers.for_module(&mname, &all_local_cls);

    let base_local_cls: Vec<Classify> = entries.iter().filter(|e| e.keep).flat_map(|e| e.classifiers.iter().cloned()).collect();
    let base_ideas = apply_hints_with_local_cls(hints, &m, &base_local_cls);

    // Separate ideas actively suppressed by migratable pragmas from ideas that
    // remain active (un-ignored) so block grouping never suppresses active hints.
    let mut placeable = Vec::new();
    let mut unplaceable = Vec::new();
    let mut active_lines_by_hint: FxHashMap<String, Vec<usize>> = FxHashMap::default();
    for idea in base_ideas {
        if idea.severity == Severity::Ignore || !hints.filter.keep(idea.severity, &idea.hint) {
            continue;
        }
        let sev_with = full_mod_cls.classify_severity(idea.severity, &idea.hint, &idea.decl);
        let line_num = if idea.span.is_real() && &*idea.span.file == file {
            usize::try_from(idea.span.sl).ok().filter(|&l| l >= 1 && l <= raw_lines.len())
        } else {
            None
        };
        if sev_with != Severity::Ignore {
            if let Some(l) = line_num {
                active_lines_by_hint.entry(idea.hint).or_default().push(l);
            }
            continue;
        }
        if line_num.is_some() {
            placeable.push(idea);
        } else {
            unplaceable.push(idea);
        }
    }

    // Any pragma matching an unplaceable idea must be kept so migration never
    // exposes hints that cannot be anchored to a line in this file.
    if !unplaceable.is_empty() {
        for idea in &unplaceable {
            for e in &mut entries {
                if e.migratable && !e.keep && classifiers_match(&e.classifiers, &idea.hint, &idea.decl) {
                    e.keep = true;
                }
            }
        }
    }

    let kept_local_cls: Vec<Classify> = entries.iter().filter(|e| e.keep).flat_map(|e| e.classifiers.iter().cloned()).collect();
    let kept_mod_cls = hints.classifiers.for_module(&mname, &kept_local_cls);

    // Group remaining suppressed placeable ideas by 1-based target line.
    let mut per_line: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for idea in placeable {
        if kept_mod_cls.classify_severity(idea.severity, &idea.hint, &idea.decl) == Severity::Ignore {
            continue;
        }
        let line_num = usize::try_from(idea.span.sl).expect("validated positive line number");
        let list = per_line.entry(line_num).or_default();
        if !list.contains(&idea.hint) {
            list.push(idea.hint);
        }
    }
    for list in per_line.values_mut() {
        list.sort();
    }

    let removable_spans: Vec<Span> = entries.iter().filter(|e| e.migratable && !e.keep).map(|e| e.span).collect();
    let removed_pragmas = removable_spans.len();
    let kept_pragmas = entries.iter().filter(|e| e.migratable && e.keep).count();

    if removed_pragmas == 0 && per_line.is_empty() {
        return Ok(MigrateResult {
            changed: false,
            output: raw_src.to_string(),
            removed_pragmas: 0,
            kept_pragmas,
            inserted_lines: 0,
        });
    }

    let is_lhs = file.ends_with(".lhs");
    let file_comments: Vec<&Comment> = m.comments.iter().filter(|c| c.span.is_real() && m.file_name(&c.span) == file).collect();
    let edit_ctx = EditContext {
        raw_lines: &raw_lines,
        line_ending,
        trailing_newline,
        is_lhs,
        active_lines_by_hint: &active_lines_by_hint,
        file_comments: &file_comments,
    };
    let (output, inserted_lines) = apply_edits(&edit_ctx, &removable_spans, per_line);
    let changed = output != raw_src;

    Ok(MigrateResult { changed, output, removed_pragmas, kept_pragmas, inserted_lines })
}

fn classifiers_match(cls: &[Classify], hint: &str, decl: &[String]) -> bool {
    cls.iter().any(|c| {
        crate::inline_ignore::hint_matches(&c.hint, hint)
            && (c.decl.is_empty() || decl.iter().any(|d| crate::hint::wildcard_match(&c.decl, d)))
    })
}

fn split_lines(src: &str) -> (Vec<&str>, &'static str, bool) {
    let line_ending = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let trailing_newline = src.ends_with('\n');
    let mut lines: Vec<&str> = src.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    if trailing_newline && lines.last() == Some(&"") {
        lines.pop();
    }
    (lines, line_ending, trailing_newline)
}

fn col_to_byte(line: &str, target_col: u32) -> usize {
    let mut col = 1u32;
    for (idx, c) in line.char_indices() {
        if col >= target_col {
            return idx;
        }
        col = crate::span::advance_col(col, c);
    }
    line.len()
}

fn is_blank_prefix(prefix: &str, is_lhs: bool) -> bool {
    let trimmed = prefix.trim();
    trimmed.is_empty() || (is_lhs && trimmed == ">")
}

fn is_blank_line(line: &str, is_lhs: bool) -> bool {
    let trimmed = line.trim();
    trimmed.is_empty() || (is_lhs && trimmed == ">")
}

/// Visual indentation width (tabs expanded to 8-column stops, stripping leading
/// `>` for bird-track `.lhs` lines).
fn indent_width(line: &str, is_lhs: bool) -> u32 {
    let s = if is_lhs { line.strip_prefix('>').unwrap_or(line) } else { line };
    let mut col = 1u32;
    for c in s.chars() {
        if c == ' ' || c == '\t' {
            col = crate::span::advance_col(col, c);
        } else {
            break;
        }
    }
    col - 1
}

/// Indentation prefix (including `>` for bird-track `.lhs` lines) for comments
/// placed on their own line alongside `target_line`.
fn comment_prefix(target_line: &str, is_lhs: bool) -> String {
    if is_lhs && target_line.starts_with('>') {
        let after_gt = &target_line[1..];
        let ws_len = after_gt.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
        if ws_len == 0 {
            "> ".to_string()
        } else {
            target_line[..1 + ws_len].to_string()
        }
    } else {
        let ws_len = target_line.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
        target_line[..ws_len].to_string()
    }
}

/// If `line_num` (1-based) is immediately preceded by a Haddock next-decl doc
/// comment (`-- | ...` or `{- | ... -}`), returns the 1-based start line of
/// that Haddock block.
fn haddock_start_before(
    line_num: usize,
    raw_lines: &[&str],
    whole_removed: &[bool],
    is_lhs: bool,
    file_comments: &[&Comment],
) -> Option<usize> {
    // Find the last non-removed line strictly before `line_num`.
    let mut prev = line_num.checked_sub(1)?;
    while prev >= 1 && whole_removed[prev] {
        prev -= 1;
    }
    if prev == 0 {
        return None;
    }

    // Check for a block Haddock comment `{- | ... -}` ending on `prev`.
    for c in file_comments {
        if c.kind == CommentKind::Block && c.span.el as usize == prev {
            let body = comment_text(c);
            if body.trim_start().starts_with('|') {
                return Some(c.span.sl as usize);
            }
        }
    }

    // Check for a `-- |` line Haddock comment (possibly multi-line `-- ...`).
    let mut cur = prev;
    while cur >= 1 {
        if whole_removed[cur] {
            cur -= 1;
            continue;
        }
        let line = raw_lines[cur - 1];
        let stripped = if is_lhs { line.strip_prefix('>').unwrap_or(line) } else { line };
        let trimmed = stripped.trim_start();
        let after_dashes = trimmed.strip_prefix("--")?;
        let after_ws = after_dashes.trim_start();
        if after_ws.starts_with('|') {
            return Some(cur);
        }
        if after_ws.starts_with('^') {
            return None;
        }
        // An inline hslint directive breaks Haddock continuation.
        if file_comments.iter().any(|c| {
            c.kind == CommentKind::Line && c.span.sl as usize == cur && crate::inline_ignore::is_inline_directive_comment(c)
        }) {
            return None;
        }
        cur -= 1;
    }
    None
}

fn has_active_hint_in_range(active_lines_by_hint: &FxHashMap<String, Vec<usize>>, hint: &str, start: usize, end: usize) -> bool {
    active_lines_by_hint.iter().any(|(active_hint, lines)| {
        crate::inline_ignore::hint_matches(hint, active_hint) && lines.iter().any(|&l| l >= start && l <= end)
    })
}

/// Group dense runs of the same hint (>= `BLOCK_MIN_LINES` lines at the same
/// indentation, at most `BLOCK_MAX_GAP_LINES` apart, with no active un-ignored
/// hint of the same name in between) into `(start_line, end_line, hints)` blocks.
fn plan_blocks(
    raw_lines: &[&str],
    whole_removed: &[bool],
    is_lhs: bool,
    per_line: &mut BTreeMap<usize, Vec<String>>,
    active_lines_by_hint: &FxHashMap<String, Vec<usize>>,
    file_comments: &[&Comment],
) -> Vec<(usize, usize, String, Vec<String>)> {
    let n = raw_lines.len();
    let mut lines_by_hint: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (&line_num, hints) in per_line.iter() {
        for h in hints {
            lines_by_hint.entry(h.clone()).or_default().push(line_num);
        }
    }

    // Collect merged blocks keyed by `(block_start, block_end)` -> `(prefix, hints)`.
    let mut merged: BTreeMap<(usize, usize), (String, Vec<String>)> = BTreeMap::new();

    for (hint, lines) in lines_by_hint {
        if lines.len() < BLOCK_MIN_LINES {
            continue;
        }
        let mut run_start = 0usize;
        while run_start < lines.len() {
            let mut run_end = run_start;
            let base_indent = indent_width(raw_lines[lines[run_start] - 1], is_lhs);

            while run_end + 1 < lines.len() {
                let prev_l = lines[run_end];
                let next_l = lines[run_end + 1];
                if next_l - prev_l > BLOCK_MAX_GAP_LINES {
                    break;
                }
                if indent_width(raw_lines[next_l - 1], is_lhs) != base_indent {
                    break;
                }
                let shallower_between = ((prev_l + 1)..next_l)
                    .any(|l| !whole_removed[l] && !is_blank_line(raw_lines[l - 1], is_lhs) && indent_width(raw_lines[l - 1], is_lhs) < base_indent);
                if shallower_between {
                    break;
                }
                if has_active_hint_in_range(active_lines_by_hint, &hint, prev_l, next_l) {
                    break;
                }
                run_end += 1;
            }

            let run = &lines[run_start..=run_end];
            if run.len() >= BLOCK_MIN_LINES {
                let raw_start = run[0];
                let mut block_end = run[run.len() - 1];

                // Extend `block_end` past indented continuation lines of the
                // last declaration/expression in the run so `-- hslint-enable`
                // sits cleanly after its body rather than inside it.
                while block_end < n {
                    let next_l = block_end + 1;
                    if whole_removed[next_l] {
                        block_end = next_l;
                        continue;
                    }
                    if is_blank_line(raw_lines[next_l - 1], is_lhs) {
                        break;
                    }
                    if indent_width(raw_lines[next_l - 1], is_lhs) <= base_indent {
                        break;
                    }
                    if has_active_hint_in_range(active_lines_by_hint, &hint, next_l, next_l) {
                        break;
                    }
                    block_end = next_l;
                }

                // If the first line of the block has a leading Haddock comment,
                // place `-- hslint-disable` above the Haddock block so the doc
                // stays attached to the declaration.
                let block_start = match haddock_start_before(raw_start, raw_lines, whole_removed, is_lhs, file_comments) {
                    Some(hs) if !has_active_hint_in_range(active_lines_by_hint, &hint, hs, raw_start) => hs,
                    _ => raw_start,
                };

                let prefix = comment_prefix(raw_lines[raw_start - 1], is_lhs);
                let entry = merged.entry((block_start, block_end)).or_insert_with(|| (prefix, Vec::new()));
                entry.1.push(hint.clone());

                for &l in run {
                    if let Some(list) = per_line.get_mut(&l) {
                        list.retain(|h| h != &hint);
                        if list.is_empty() {
                            per_line.remove(&l);
                        }
                    }
                }
            }

            run_start = run_end + 1;
        }
    }

    merged
        .into_iter()
        .map(|((start, end), (prefix, mut hints))| {
            hints.sort();
            (start, end, prefix, hints)
        })
        .collect()
}

struct EditContext<'a> {
    raw_lines: &'a [&'a str],
    line_ending: &'a str,
    trailing_newline: bool,
    is_lhs: bool,
    active_lines_by_hint: &'a FxHashMap<String, Vec<usize>>,
    file_comments: &'a [&'a Comment],
}

/// Apply whole-line/inline pragma removals, block `disable`/`enable` comments,
/// `-- hslint-ignore-next-line` comments, and Haddock-preserving trailing
/// `-- hslint-ignore-line` comments.
fn apply_edits(
    ctx: &EditContext<'_>,
    removable_spans: &[Span],
    mut per_line: BTreeMap<usize, Vec<String>>,
) -> (String, usize) {
    let raw_lines = ctx.raw_lines;
    let line_ending = ctx.line_ending;
    let trailing_newline = ctx.trailing_newline;
    let is_lhs = ctx.is_lhs;
    let active_lines_by_hint = ctx.active_lines_by_hint;
    let file_comments = ctx.file_comments;
    let n = raw_lines.len();
    let mut whole_removed = vec![false; n + 1];
    // Inline byte ranges to strip on a line: 1-based line -> Vec<(start_byte, end_byte)>.
    let mut inline_cuts: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();

    for &sp in removable_spans {
        let sl = sp.sl as usize;
        let el = sp.el as usize;
        if sl == 0 || sl > n || el == 0 || el > n || sl > el {
            continue;
        }
        let start_b = col_to_byte(raw_lines[sl - 1], sp.sc);
        let end_b = col_to_byte(raw_lines[el - 1], sp.ec);
        let prefix = &raw_lines[sl - 1][..start_b];
        let suffix = &raw_lines[el - 1][end_b..];
        if is_blank_prefix(prefix, is_lhs) && suffix.trim().is_empty() {
            for slot in &mut whole_removed[sl..=el] {
                *slot = true;
            }
        } else if sl == el {
            inline_cuts.entry(sl).or_default().push((start_b, end_b));
        } else {
            inline_cuts.entry(sl).or_default().push((start_b, raw_lines[sl - 1].len()));
            for slot in &mut whole_removed[(sl + 1)..el] {
                *slot = true;
            }
            inline_cuts.entry(el).or_default().push((0, end_b));
        }
    }

    let blocks = plan_blocks(raw_lines, &whole_removed, is_lhs, &mut per_line, active_lines_by_hint, file_comments);

    let mut before_lines: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut after_lines: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut trailing_on_line: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut inserted_count = 0usize;

    for (start, end, prefix, hints) in blocks {
        let formatted = format_hints(&hints);
        before_lines.entry(start).or_default().push(format!("{prefix}-- hslint-disable {formatted}"));
        after_lines.entry(end).or_default().push(format!("{prefix}-- hslint-enable {formatted}"));
        inserted_count += 2;
    }

    for (line_num, hints) in per_line {
        if haddock_start_before(line_num, raw_lines, &whole_removed, is_lhs, file_comments).is_some() {
            trailing_on_line.insert(line_num, hints);
        } else {
            let prefix = comment_prefix(raw_lines[line_num - 1], is_lhs);
            let formatted = format_hints(&hints);
            before_lines.entry(line_num).or_default().push(format!("{prefix}-- hslint-ignore-next-line {formatted}"));
        }
        inserted_count += 1;
    }

    // Track first `--` line comment start column per line so Haddock trailing
    // ignores can insert `{- hslint-ignore-line ... -}` before existing `--`.
    let mut line_comment_col: FxHashMap<usize, u32> = FxHashMap::default();
    for c in file_comments {
        if c.kind == CommentKind::Line {
            let l = c.span.sl as usize;
            line_comment_col.entry(l).and_modify(|col| *col = (*col).min(c.span.sc)).or_insert(c.span.sc);
        }
    }

    let mut out_lines: Vec<String> = Vec::with_capacity(n + inserted_count);
    let mut prev_was_removed_whole = false;

    for line_num in 1..=n {
        if let Some(lines_before) = before_lines.get(&line_num) {
            out_lines.extend(lines_before.iter().cloned());
            prev_was_removed_whole = false;
        }

        if whole_removed[line_num] {
            prev_was_removed_whole = true;
            if let Some(lines_after) = after_lines.get(&line_num) {
                out_lines.extend(lines_after.iter().cloned());
                prev_was_removed_whole = false;
            }
            continue;
        }

        let mut line = if let Some(cuts) = inline_cuts.get(&line_num) {
            apply_inline_cuts(raw_lines[line_num - 1], cuts)
        } else {
            raw_lines[line_num - 1].to_string()
        };

        if let Some(hints) = trailing_on_line.get(&line_num) {
            line = append_trailing_ignore(&line, hints, line_comment_col.get(&line_num).copied(), inline_cuts.contains_key(&line_num));
        }

        // Avoid leaving a stray leading blank line (when a top-of-file pragma
        // was removed) or a double blank line across a removed pragma.
        if prev_was_removed_whole && line.trim().is_empty() && !before_lines.contains_key(&line_num) && !after_lines.contains_key(&line_num) {
            let at_top = out_lines.is_empty();
            let prev_emitted_blank = out_lines.last().is_some_and(|l| l.trim().is_empty());
            if at_top || prev_emitted_blank {
                prev_was_removed_whole = false;
                continue;
            }
        }

        prev_was_removed_whole = false;
        out_lines.push(line);

        if let Some(lines_after) = after_lines.get(&line_num) {
            out_lines.extend(lines_after.iter().cloned());
        }
    }

    let mut out = out_lines.join(line_ending);
    if trailing_newline && !out.is_empty() {
        out.push_str(line_ending);
    }
    (out, inserted_count)
}

fn append_trailing_ignore(line: &str, hints: &[String], existing_line_comment_col: Option<u32>, had_inline_cuts: bool) -> String {
    let formatted = format_hints(hints);
    if let Some(col) = existing_line_comment_col
        && !had_inline_cuts
    {
        let idx = col_to_byte(line, col);
        let (code, comment) = line.split_at(idx);
        let code_trimmed = code.trim_end_matches([' ', '\t']);
        return format!("{code_trimmed} {{- hslint-ignore-line {formatted} -}} {comment}");
    }
    let trimmed = line.trim_end_matches([' ', '\t']);
    format!("{trimmed} -- hslint-ignore-line {formatted}")
}

fn apply_inline_cuts(line: &str, cuts: &[(usize, usize)]) -> String {
    let mut sorted = cuts.to_vec();
    sorted.sort_unstable();
    let mut out = String::with_capacity(line.len());
    let mut cur = 0usize;
    for (s, e) in sorted {
        let s = s.min(line.len());
        let e = e.min(line.len());
        if s > cur {
            out.push_str(&line[cur..s]);
        }
        cur = cur.max(e);
    }
    if cur < line.len() {
        out.push_str(&line[cur..]);
    }
    // If stripping a leading pragma left a leading semicolon (e.g.
    // `{-# HLINT ignore foo #-};foo = ...`), remove the stray `;` and spaces.
    if out.trim_start().starts_with(';') {
        let trimmed = out.trim_start();
        if let Some(after_semi) = trimmed.strip_prefix(';') {
            let lead_ws = &out[..out.len() - trimmed.len()];
            return format!("{}{}", lead_ws, after_semi.trim_start_matches([' ', '\t'])).trim_end_matches([' ', '\t']).to_string();
        }
    }
    out.trim_end_matches([' ', '\t']).to_string()
}

fn format_hints(hints: &[String]) -> String {
    hints.iter().map(|h| crate::pretty::ppr::show_string(h)).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{parse_args, parse_flags, read_all_settings};
    use crate::hint::apply_hints;
    use crate::span::Loc;
    use std::sync::OnceLock;

    fn default_flags_and_hints() -> &'static (ParseFlags, Hints) {
        static CACHE: OnceLock<(ParseFlags, Hints)> = OnceLock::new();
        CACHE.get_or_init(|| {
            let cmd = parse_args(&[]).expect("default args");
            let (cmd, settings) = read_all_settings(&[], cmd).expect("default settings");
            let flags = parse_flags(&cmd, &settings).expect("default flags");
            let hints = Hints::new(&settings);
            (flags, hints)
        })
    }

    fn lint_active(flags: &ParseFlags, hints: &Hints, file: &str, src: &str) -> Vec<(String, i64)> {
        let m = parse_module_ex(flags, file, src).expect("migrated source must parse");
        apply_hints(hints, &m)
            .into_iter()
            .filter(|i| i.severity != Severity::Ignore)
            .map(|i| (i.hint, i.span.sl))
            .collect()
    }

    #[test]
    fn migrate_mode_parse_accepts_prefixes_and_rejects_unknown() {
        assert_eq!(MigrateMode::parse(""), Ok(MigrateMode::Write));
        assert_eq!(MigrateMode::parse("write"), Ok(MigrateMode::Write));
        assert_eq!(MigrateMode::parse("W"), Ok(MigrateMode::Write));
        assert_eq!(MigrateMode::parse("stdout"), Ok(MigrateMode::Stdout));
        assert_eq!(MigrateMode::parse("s"), Ok(MigrateMode::Stdout));
        assert_eq!(MigrateMode::parse("dry-run"), Ok(MigrateMode::DryRun));
        assert_eq!(MigrateMode::parse("d"), Ok(MigrateMode::DryRun));
        assert_eq!(MigrateMode::parse("check"), Ok(MigrateMode::DryRun));
        assert_eq!(MigrateMode::parse("C"), Ok(MigrateMode::DryRun));
        assert!(MigrateMode::parse("bogus").is_err());
    }

    #[test]
    fn helper_split_lines_col_to_byte_indent_and_inline_cuts() {
        assert_eq!(split_lines("a\nb\n"), (vec!["a", "b"], "\n", true));
        assert_eq!(split_lines("a\nb"), (vec!["a", "b"], "\n", false));
        assert_eq!(split_lines("a\r\nb\r\n"), (vec!["a", "b"], "\r\n", true));
        assert_eq!(split_lines(""), (vec![""], "\n", false));

        // Tab at col 1 advances to col 9 (GHC 8-column stops).
        assert_eq!(col_to_byte("\tfoo", 1), 0);
        assert_eq!(col_to_byte("\tfoo", 9), 1);
        assert_eq!(col_to_byte("λx", 2), "λ".len());

        assert_eq!(indent_width("  foo", false), 2);
        assert_eq!(indent_width("\tfoo", false), 8);
        assert_eq!(indent_width(">   foo", true), 3);

        assert_eq!(apply_inline_cuts("{-# HLINT ignore foo #-};foo = 1", &[(0, 24)]), "foo = 1");
        assert_eq!(apply_inline_cuts("foo = 1 {-# HLINT ignore foo #-}", &[(8, 32)]), "foo = 1");
    }

    #[test]
    fn migrate_source_noop_when_no_pragmas_and_errors_on_parse_failure() {
        let (flags, hints) = default_flags_and_hints();
        let src = "module Test where\nfoo xs = length xs == 0\n";
        let res = migrate_source(flags, hints, "Test.hs", src).expect("migrate");
        assert!(!res.changed);
        assert_eq!(res.output, src);
        assert_eq!(res.removed_pragmas, 0);
        assert_eq!(res.kept_pragmas, 0);
        assert_eq!(res.inserted_lines, 0);

        let bad = "module Test where\nfoo = (\n";
        assert!(migrate_source(flags, hints, "Bad.hs", bad).is_err());
    }

    #[test]
    fn migrate_source_exact_counts_for_single_stale_and_block() {
        let (flags, hints) = default_flags_and_hints();

        // Single pragma -> 1 inline ignore
        let res1 = migrate_source(flags, hints, "T.hs", "{-# HLINT ignore \"Use null\" #-}\nmodule T where\nf xs = length xs == 0\n").expect("ok");
        assert!(res1.changed);
        assert_eq!(res1.removed_pragmas, 1);
        assert_eq!(res1.kept_pragmas, 0);
        assert_eq!(res1.inserted_lines, 1);
        assert!(lint_active(flags, hints, "T.hs", &res1.output).is_empty());

        // Stale pragma -> 0 inline ignores
        let res2 = migrate_source(flags, hints, "T.hs", "{-# HLINT ignore \"Use null\" #-}\nmodule T where\nf = 1\n").expect("ok");
        assert!(res2.changed);
        assert_eq!(res2.removed_pragmas, 1);
        assert_eq!(res2.inserted_lines, 0);
        assert_eq!(res2.output, "module T where\nf = 1\n");

        // Multi-hint merged block: 3 lines each with 2 hints -> 1 merged block (2 inserted lines)
        let src3 = "\
{-# HLINT ignore #-}
module T where
a xs = (length xs == 0)
b xs = (length xs == 0)
c xs = (length xs == 0)
";
        let res3 = migrate_source(flags, hints, "T.hs", src3).expect("ok");
        assert_eq!(res3.removed_pragmas, 1);
        assert_eq!(res3.inserted_lines, 2, "output:\n{}", res3.output);
        assert!(
            res3.output.contains("-- hslint-disable \"Redundant bracket\", \"Use null\""),
            "expected merged disable line:\n{}",
            res3.output
        );
        assert!(
            res3.output.contains("-- hslint-enable \"Redundant bracket\", \"Use null\""),
            "expected merged enable line:\n{}",
            res3.output
        );
        assert!(lint_active(flags, hints, "T.hs", &res3.output).is_empty());
    }

    #[test]
    fn migrate_source_preserves_no_trailing_newline_and_collapses_duplicate_blank_lines() {
        let (flags, hints) = default_flags_and_hints();

        // File without trailing newline
        let no_nl = "{-# HLINT ignore \"Use null\" #-}\nmodule T where\nf xs = length xs == 0";
        let res = migrate_source(flags, hints, "T.hs", no_nl).expect("ok");
        assert!(!res.output.ends_with('\n'), "should preserve absent trailing newline: {:?}", res.output);
        assert_eq!(res.output, "module T where\n-- hslint-ignore-next-line \"Use null\"\nf xs = length xs == 0");

        // Pragma surrounded by blank lines should not leave a double blank line
        let blanks = "module T where\n\n{-# HLINT ignore \"Use null\" #-}\n\nf xs = length xs == 0\n";
        let res2 = migrate_source(flags, hints, "T.hs", blanks).expect("ok");
        assert!(!res2.output.contains("\n\n\n"), "should not leave double blank line:\n{:?}", res2.output);
        assert!(lint_active(flags, hints, "T.hs", &res2.output).is_empty());
    }

    #[test]
    fn migrate_source_handles_multiline_pragmas_and_tabs() {
        let (flags, hints) = default_flags_and_hints();

        let multiline = "{-# HLINT ignore\n    \"Use null\" #-}\nmodule T where\nf xs = do\n\tprint (length xs == 0)\n";
        let res = migrate_source(flags, hints, "T.hs", multiline).expect("ok");
        assert_eq!(res.removed_pragmas, 1);
        assert_eq!(res.inserted_lines, 1);
        assert!(!res.output.contains("HLINT"), "multiline pragma should be fully removed:\n{}", res.output);
        assert!(res.output.contains("\t-- hslint-ignore-next-line \"Use null\"\n\tprint (length xs == 0)"), "tab indent preserved:\n{}", res.output);
        assert!(lint_active(flags, hints, "T.hs", &res.output).is_empty());
    }

    #[test]
    fn migrate_source_block_respects_layout_scope_and_threshold() {
        let (flags, hints) = default_flags_and_hints();

        // Two occurrences (< BLOCK_MIN_LINES=3) stay per-line
        let two = "{-# HLINT ignore \"Use null\" #-}\nmodule T where\na xs = length xs == 0\nb xs = length xs == 0\n";
        let res_two = migrate_source(flags, hints, "T.hs", two).expect("ok");
        assert!(!res_two.output.contains("hslint-disable"), "2 occurrences should not form a block:\n{}", res_two.output);
        assert_eq!(res_two.inserted_lines, 2);

        // Indented lines separated by a shallower top-level decl must NOT merge into one block
        let cross_scope = "\
{-# HLINT ignore \"Use null\" #-}
module T where
f xs = do
  print (length xs == 0)
  print (length xs == 0)
g xs = do
  print (length xs == 0)
";
        let res_cross = migrate_source(flags, hints, "T.hs", cross_scope).expect("ok");
        assert!(!res_cross.output.contains("hslint-disable"), "must not bridge across shallower top-level decl `g`:\n{}", res_cross.output);
        assert_eq!(res_cross.inserted_lines, 3);
        assert!(lint_active(flags, hints, "T.hs", &res_cross.output).is_empty());
    }

    #[test]
    fn migrate_source_haddock_edge_cases() {
        let (flags, hints) = default_flags_and_hints();

        // `-- ^` documents the PREVIOUS item, so the next declaration is NOT preceded by next-decl Haddock
        let prev_doc = "\
{-# HLINT ignore \"Use null\" #-}
module T where
data R = R
  { rA :: Int
  -- ^ doc for rA
  , rB :: Int
  }
foo xs = length xs == 0
";
        let res_prev = migrate_source(flags, hints, "T.hs", prev_doc).expect("ok");
        assert!(res_prev.output.contains("-- hslint-ignore-next-line \"Use null\"\nfoo xs"), "output:\n{}", res_prev.output);

        // Multi-line block Haddock `{- | ... -}` directly above a declaration
        let block_haddock = "\
{-# HLINT ignore \"Use null\" #-}
module T where
{- | Multi-line
   block Haddock
-}
foo xs = length xs == 0
";
        let res_bh = migrate_source(flags, hints, "T.hs", block_haddock).expect("ok");
        assert!(
            res_bh.output.contains("-}\nfoo xs = length xs == 0 -- hslint-ignore-line \"Use null\""),
            "multi-line block Haddock should trigger trailing ignore:\n{}",
            res_bh.output
        );
        assert!(lint_active(flags, hints, "T.hs", &res_bh.output).is_empty());

        // Pragma sitting between Haddock doc and decl gets removed; Haddock is still detected above the removed line
        let pragma_between = "\
module T where
-- | Doc for foo
{-# HLINT ignore foo \"Use null\" #-}
foo xs = length xs == 0
";
        let res_pb = migrate_source(flags, hints, "T.hs", pragma_between).expect("ok");
        assert!(
            res_pb.output.contains("-- | Doc for foo\nfoo xs = length xs == 0 -- hslint-ignore-line \"Use null\""),
            "Haddock above removed pragma should still be preserved:\n{}",
            res_pb.output
        );
        assert!(lint_active(flags, hints, "T.hs", &res_pb.output).is_empty());
    }

    #[test]
    fn haddock_start_before_stops_at_inline_directive() {
        let raw = vec!["-- | Doc", "-- hslint-ignore-next-line \"Eta reduce\"", "foo xs = length xs == 0"];
        let removed = vec![false; 4];
        let dir_comment = Comment {
            kind: CommentKind::Line,
            text: "-- hslint-ignore-next-line \"Eta reduce\"".to_string(),
            span: Span::new(0, Loc::new(2, 1), Loc::new(2, 40)),
            prior_tok: Span::default(),
        };
        let cs = vec![&dir_comment];
        assert_eq!(haddock_start_before(3, &raw, &removed, false, &cs), None);
    }
}
