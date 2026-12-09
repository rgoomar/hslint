//! The HTML report (`--report`): a port of HLint's `Report` module.

use crate::config::{show_notes, Severity};
use crate::hscolour::hscolour_html;
use crate::idea::{show_src_span, Idea};

const TEMPLATE: &str = include_str!("../data/report_template.html");

/// `escapeHTML` from the extra package.
fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '>' => out.push_str("&gt;"),
            '<' => out.push_str("&lt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn severity_rank(s: Severity) -> i32 {
    match s {
        Severity::Ignore => 0,
        Severity::Suggestion => 1,
        Severity::Warning => 2,
        Severity::Error => 3,
    }
}

/// Names and their counts, from a sorted list.
fn generate_ids(xs: Vec<String>) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for x in xs {
        match out.last_mut() {
            Some((n, k)) if *n == x => *k += 1,
            _ => out.push((x, 1)),
        }
    }
    out
}

fn hint_name(i: &Idea) -> String {
    format!("{}: {}", i.severity, i.hint)
}

/// The report for some ideas.
pub fn report(ideas: &[Idea]) -> String {
    let version = format!("v{}", crate::output::HLINT_VERSION);
    let mut file_names: Vec<String> = ideas.iter().map(|i| i.span.file.to_string()).collect();
    file_names.sort();
    let files = generate_ids(file_names);
    let mut by_hint: Vec<&Idea> = ideas.iter().collect();
    by_hint.sort_by(|a, b| (-severity_rank(a.severity), hint_name(a)).cmp(&(-severity_rank(b.severity), hint_name(b))));
    let hints = generate_ids(by_hint.iter().map(|i| hint_name(i)).collect());
    let list = |mode: &str, xs: &[(String, usize)]| -> Vec<String> {
        xs.iter()
            .enumerate()
            .map(|(i, (name, n))| {
                let id = format!("{}{}", mode, i);
                format!("<li><a id=\"{}\" href=\"javascript:show('{}')\">{} ({})</a></li>", id, id, escape_html(name), n)
            })
            .collect()
    };
    let (content, hint_list, file_list) = if ideas.is_empty() {
        (vec!["No hints".to_string()], vec!["<li>No hints</li>".to_string()], vec!["<li>No files</li>".to_string()])
    } else {
        let index = |xs: &[(String, usize)], x: &str| xs.iter().position(|(n, _)| n == x).unwrap_or(0);
        let content = ideas
            .iter()
            .flat_map(|i| {
                let cls = format!("hint{} file{}", index(&hints, &hint_name(i)), index(&files, &i.span.file));
                write_idea(&cls, i)
            })
            .collect();
        (content, list("hint", &hints), list("file", &files))
    };
    let mut out = String::new();
    for line in TEMPLATE.lines() {
        let replacement = match line.strip_prefix('$') {
            Some("VERSION") => Some(vec![version.clone()]),
            Some("CONTENT") => Some(content.clone()),
            Some("HINTS") => Some(hint_list.clone()),
            Some("FILES") => Some(file_list.clone()),
            _ => None,
        };
        match replacement {
            Some(ls) => {
                for l in ls {
                    out.push_str(&l);
                    out.push('\n');
                }
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

fn write_idea(cls: &str, i: &Idea) -> Vec<String> {
    let mut out = vec![
        format!("<div class=\"{}\">", cls),
        format!("{}<br/>", escape_html(&format!("{}: {}: {}", show_src_span(&i.span), i.severity, i.hint))),
        "Found<br/>".to_string(),
        hscolour_html(&i.from),
    ];
    if let Some(to) = &i.to {
        out.push(format!("Perhaps{}<br/>", if to.is_empty() { " you should remove it." } else { "" }));
        out.push(hscolour_html(to));
    }
    let n = show_notes(&i.notes);
    out.push(if n.is_empty() { String::new() } else { format!("<span class='note'>Note: {}</span>", write_note(&n)) });
    out.push("</div>".to_string());
    out.push(String::new());
    out
}

/// `writeNote`: notes may have `backticks` for code.
fn write_note(s: &str) -> String {
    let parts: Vec<&str> = s.split('`').collect();
    let mut out = String::new();
    let mut k = 0;
    while k < parts.len() {
        if k + 1 < parts.len() {
            out.push_str(&escape_html(parts[k]));
            out.push_str("<tt>");
            out.push_str(&escape_html(parts[k + 1]));
            out.push_str("</tt>");
            k += 2;
        } else {
            out.push_str(&escape_html(parts[k]));
            k += 1;
        }
    }
    out
}
