//! Summaries of the available hints (`--generate-summary`,
//! `--generate-summary-json` and `--generate-config`): a port of HLint's
//! `Summary` module.
//!
//! As in HLint, the built-in hints are described by running the test cases
//! in `src/Hint/*.hs`, so they are only found when run from HLint's source
//! tree.

use crate::config::{HintRule, Setting, Severity};
use crate::hint::{apply_hints, Hints, ALL_BUILTINS};
use crate::idea::Idea;
use crate::module::{parse_module_ex, ParseFlags};
use crate::pretty::ppr::{ppr_lexpr, show};
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct BuiltinKey {
    name: String,
    severity: u8,
    refactoring: bool,
    category: String,
}

#[derive(Clone)]
struct Example {
    context: String,
    from: String,
    to: Option<String>,
}

struct BuiltinHint {
    key: BuiltinKey,
    severity: Severity,
    examples: Vec<Example>,
}

fn severity_rank(s: Severity) -> u8 {
    match s {
        Severity::Ignore => 0,
        Severity::Suggestion => 1,
        Severity::Warning => 2,
        Severity::Error => 3,
    }
}

/// `parseTestFile`: the inputs of the test cases in a hint's source file.
fn test_inputs(src: &str) -> Vec<String> {
    let lines: Vec<String> = src.lines().map(|l| l.strip_prefix("# ").unwrap_or(l).to_string()).collect();
    let mut out = Vec::new();
    let mut in_test = false;
    let mut i = 0;
    let mut pending: Option<String> = None;
    loop {
        let x = match pending.take() {
            Some(x) => x,
            None => {
                if i >= lines.len() {
                    break;
                }
                i += 1;
                lines[i - 1].clone()
            }
        };
        if !in_test {
            in_test = x.starts_with("<TEST>");
            continue;
        }
        if x.starts_with("</TEST>") {
            in_test = false;
            continue;
        }
        if let Some(k) = x.find("@NoRefactor") {
            let mut y = x[..k].trim_end().to_string();
            if x.ends_with('\\') {
                y.push('\\');
            }
            pending = Some(y);
            continue;
        }
        if x.is_empty() || x.starts_with("-- ") {
            continue;
        }
        if let Some(y) = x.strip_suffix('\\') {
            if i < lines.len() {
                i += 1;
                pending = Some(format!("{}\n{}", y, lines[i - 1]));
                continue;
            }
        }
        out.push(test_input(&x));
    }
    out
}

/// `parseTest`: the input of a test, before any ` -- ` expected output.
fn test_input(x: &str) -> String {
    if let Some(r) = x.strip_prefix("<COMMENT>") {
        return format!("--{}", test_input(r));
    }
    let b = x.as_bytes();
    let mut k = 0;
    while k < b.len() {
        if b[k..].starts_with(b" --") && (k + 3 == b.len() || b[k + 3] == b' ') {
            return x[..k].to_string();
        }
        k += 1;
    }
    x.to_string()
}

/// `mkBuiltinSummary`
fn builtin_summary(flags: &ParseFlags) -> Vec<BuiltinHint> {
    let mut out = Vec::new();
    for b in ALL_BUILTINS {
        let category = b.name();
        let file = format!("src/Hint/{}.hs", category);
        let src = match std::fs::read_to_string(&file) {
            Ok(s) => s,
            Err(_) => {
                println!("Couldn't find source hint file {}, some hints will be missing", file);
                continue;
            }
        };
        let mut hints = Hints::new(&[]);
        hints.builtin = vec![b];
        hints.filter.show_all = true;
        // `Map.fromListWith (<>)`: later examples first
        let mut map: BTreeMap<BuiltinKey, (Severity, Vec<Example>)> = BTreeMap::new();
        for inp in test_inputs(&src) {
            let m = match parse_module_ex(flags, &file, &inp) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let ideas: Vec<Idea> = apply_hints(&hints, &[], &m);
            for i in ideas {
                let to = i.to.map(|x| if x.starts_with("Combine with ") { x.replace('\\', "/") } else { x });
                let key = BuiltinKey {
                    name: i.hint.clone(),
                    severity: severity_rank(i.severity),
                    refactoring: !i.refactorings.is_empty(),
                    category: category.to_string(),
                };
                let e = map.entry(key).or_insert((i.severity, Vec::new()));
                e.1.insert(0, Example { context: inp.clone(), from: i.from, to });
            }
        }
        out.extend(map.into_iter().map(|(key, (severity, examples))| BuiltinHint { key, severity, examples }));
    }
    out
}

/// A JSON string, escaped as aeson does.
fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn rule_lhs(r: &HintRule) -> String {
    show(&ppr_lexpr(&r.lhs))
}

fn rule_rhs(r: &HintRule) -> String {
    show(&ppr_lexpr(&r.rhs))
}

fn rules(settings: &[Setting]) -> Vec<&HintRule> {
    settings
        .iter()
        .filter_map(|s| match s {
            Setting::MatchExp(r) => Some(r),
            _ => None,
        })
        .collect()
}

/// `generateJsonSummary`
pub fn json_summary(flags: &ParseFlags, settings: &[Setting]) -> String {
    let builtins: Vec<String> = builtin_summary(flags)
        .iter()
        .map(|h| {
            let examples: Vec<String> = h
                .examples
                .iter()
                .map(|e| {
                    let to = e.to.as_deref().map(json).unwrap_or_else(|| "null".to_string());
                    format!("{{\"context\":{},\"from\":{},\"to\":{}}}", json(&e.context), json(&e.from), to)
                })
                .collect();
            format!(
                "{{\"name\":{},\"severity\":{},\"refactoring\":{},\"category\":{},\"examples\":[{}]}}",
                json(&h.key.name),
                json(&h.severity.to_string()),
                h.key.refactoring,
                json(&h.key.category),
                examples.join(",")
            )
        })
        .collect();
    let lhs_rhs: Vec<String> = rules(settings)
        .iter()
        .map(|r| format!("{{\"lhs\":{},\"name\":{},\"rhs\":{}}}", json(&rule_lhs(r)), json(&r.name), json(&rule_rhs(r))))
        .collect();
    format!("{{\"builtin_rules\":[{}],\"lhs_rhs_rules\":[{}]}}", builtins.join(","), lhs_rhs.join(","))
}

/// `generateExhaustiveConfig`
pub fn exhaustive_config(flags: &ParseFlags, settings: &[Setting], severity: Severity) -> String {
    let mut out = String::from(
        "# HLint configuration file\n# https://github.com/ndmitchell/hlint\n##########################\n\n# This file contains a template configuration file, which is typically\n# placed as .hlint.yaml in the root of your project\n\n# All built-in hints\n",
    );
    let line = |n: &str| format!("- {}: {{name: {}}}\n", severity, json(n));
    let mut names: Vec<String> = builtin_summary(flags).into_iter().map(|h| h.key.name).collect();
    names.sort();
    names.dedup();
    for n in &names {
        out.push_str(&line(n));
    }
    out.push_str("\n# All LHS/RHS hints\n");
    let mut names: Vec<String> = rules(settings).iter().map(|r| r.name.clone()).collect();
    names.sort();
    names.dedup();
    for n in &names {
        out.push_str(&line(n));
    }
    out
}

/// Code for a cell: `<code>` if it is one line, otherwise `<pre>`.
fn haskell(s: &str) -> Vec<String> {
    if s.contains('\n') {
        vec!["<pre>".into(), s.into(), "</pre>".into()]
    } else {
        vec!["<code>".into(), s.into(), "</code>".into(), "<br>".into()]
    }
}

fn row(xs: Vec<String>) -> Vec<String> {
    let mut v = vec!["<tr>".to_string()];
    v.extend(xs);
    v.push("</tr>".to_string());
    v
}

fn table_header() -> Vec<String> {
    let mut v = vec!["<table>".to_string()];
    v.extend(row(vec!["<th>Hint Name</th>".into(), "<th>Hint</th>".into(), "<th>Severity</th>".into()]));
    v
}

/// `generateMdSummary`
pub fn md_summary(flags: &ParseFlags, settings: &[Setting]) -> String {
    let mut lines: Vec<String> =
        vec!["# Summary of Hints".into(), "".into(), "This page is auto-generated from `hlint --generate-summary`.".into()];
    let mut by_category: BTreeMap<String, Vec<BuiltinHint>> = BTreeMap::new();
    for h in builtin_summary(flags) {
        // `Map.fromListWith (<>)`: later hints first
        by_category.entry(h.key.category.clone()).or_default().insert(0, h);
    }
    for (group, hints) in by_category {
        lines.push(String::new());
        lines.push(format!("## Builtin {}", group));
        lines.push(String::new());
        lines.extend(table_header());
        for h in hints {
            let e = &h.examples[0];
            let to = match e.to.as_deref() {
                None => String::new(),
                Some("") => "Perhaps you should remove it.".to_string(),
                Some(s) => s.to_string(),
            };
            let mut cell = vec![format!("<td>{}</td>", h.key.name), "<td>".to_string(), "Example: ".to_string()];
            cell.extend(haskell(&e.context));
            cell.push("Found:".into());
            cell.extend(haskell(&e.from));
            cell.push("Suggestion:".into());
            cell.extend(haskell(&to));
            if !h.key.refactoring {
                cell.push("Does not support refactoring.".into());
            }
            cell.push("</td>".into());
            cell.push(format!("<td>{}</td>", h.severity));
            lines.extend(row(cell));
        }
        lines.push("</table>".into());
    }
    lines.extend(["".to_string(), "## Configured hints".to_string(), "".to_string()]);
    lines.extend(table_header());
    for r in rules(settings) {
        let mut cell = vec![format!("<td>{}</td>", r.name), "<td>".to_string(), "LHS:".to_string()];
        cell.extend(haskell(&rule_lhs(r)));
        cell.push("RHS:".into());
        cell.extend(haskell(&rule_rhs(r)));
        cell.push("</td>".into());
        cell.push(format!("<td>{}</td>", r.severity));
        lines.extend(row(cell));
    }
    lines.push("</table>".into());
    let mut out = lines.join("\n");
    out.push('\n');
    out
}
