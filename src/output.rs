//! Machine-readable output formats other than HLint's JSON: Code Climate
//! issues (`--cc`, a port of HLint's `CC` module) and SARIF (`--sarif`, a
//! port of its `SARIF` module).

use crate::config::Severity;
use crate::idea::{ISpan, Idea};
use std::fmt::Write;

/// The HLint version reported in SARIF and `--numeric-version` output:
/// hslint implements the rules of HLint 3.11.
pub const HLINT_VERSION: &str = "3.11";

/// A JSON string, escaped as aeson does.
fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A JSON object from fields that are already encoded.
fn object(fields: &[(&str, String)]) -> String {
    let parts: Vec<String> = fields.iter().map(|(k, v)| format!("{}:{}", json_str(k), v)).collect();
    format!("{{{}}}", parts.join(","))
}

/// An aeson `object`, whose keys are sorted.
fn sorted_object(fields: &[(&str, String)]) -> String {
    let mut fs = fields.to_vec();
    fs.sort_by(|a, b| a.0.cmp(b.0));
    object(&fs)
}

/// The Code Climate issues for some ideas, each followed by a NUL and a
/// newline (`printIssue . fromIdea`).
pub fn show_cc(ideas: &[Idea]) -> String {
    let mut out = String::new();
    for i in ideas {
        out.push_str(&cc_issue(i));
        out.push_str("\0\n");
    }
    out
}

fn cc_issue(i: &Idea) -> String {
    let mut content = String::new();
    let block = |out: &mut String, s: &str| {
        out.push_str("```\n");
        out.push_str(s);
        out.push_str("\n```\n");
    };
    content.push_str("Found\n\n");
    block(&mut content, &i.from);
    content.push('\n');
    match &i.to {
        None => content.push_str("remove it.\n"),
        Some(to) => {
            content.push_str("Perhaps\n\n");
            block(&mut content, to);
        }
    }
    if !i.notes.is_empty() {
        content.push_str("\nApplying this change:\n\n");
        for n in &i.notes {
            content.push_str(&format!("* {}\n", n));
        }
    }
    let check_name: String = i
        .hint
        .split_whitespace()
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(c) => c.to_uppercase().chain(cs).collect::<String>(),
                None => String::new(),
            }
        })
        .collect();
    let points = match i.severity {
        Severity::Ignore => 0,
        Severity::Suggestion => 50000,
        Severity::Warning => 250000,
        Severity::Error => 500000,
    };
    let path = i.span.file.strip_prefix("./").unwrap_or(&i.span.file);
    let pos = |line: i64, col: i64| sorted_object(&[("line", line.to_string()), ("column", col.to_string())]);
    let location = sorted_object(&[
        ("path", json_str(path)),
        ("positions", sorted_object(&[("begin", pos(i.span.sl, i.span.sc)), ("end", pos(i.span.el, i.span.ec))])),
    ]);
    sorted_object(&[
        ("type", json_str("issue")),
        ("check_name", json_str(&format!("HLint/{}", check_name))),
        ("description", json_str(&i.hint)),
        ("content", sorted_object(&[("body", json_str(&content))])),
        ("categories", format!("[{}]", json_str("Style"))),
        ("location", location),
        ("remediation_points", points.to_string()),
    ])
}

/// The SARIF log for some ideas.
pub fn show_sarif(ideas: &[Idea]) -> String {
    let tool = object(&[(
        "driver",
        object(&[
            ("name", json_str("hlint")),
            ("version", json_str(HLINT_VERSION)),
            ("informationUri", json_str("https://github.com/ndmitchell/hlint")),
        ]),
    )]);
    let results: Vec<String> = ideas.iter().map(sarif_result).collect();
    let run = object(&[("tool", tool), ("results", format!("[{}]", results.join(",")))]);
    object(&[
        ("version", json_str("2.1.0")),
        ("$schema", json_str("https://raw.githubusercontent.com/oasis-tcs/sarif-spec/master/Schemata/sarif-schema-2.1.0.json")),
        ("runs", format!("[{}]", run)),
    ])
}

fn region(s: &ISpan) -> String {
    object(&[
        ("startLine", s.sl.to_string()),
        ("startColumn", s.sc.to_string()),
        ("endLine", s.el.to_string()),
        ("endColumn", s.ec.to_string()),
    ])
}

fn sarif_result(i: &Idea) -> String {
    let level = match i.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Suggestion => "note",
        Severity::Ignore => "none",
    };
    let uri = object(&[("uri", json_str(&i.span.file))]);
    let mut loc = vec![("physicalLocation", object(&[("artifactLocation", uri.clone()), ("region", region(&i.span))]))];
    if let ([m], [d]) = (i.module.as_slice(), i.decl.as_slice()) {
        loc.push((
            "logicalLocations",
            format!("[{}]", object(&[("name", json_str(d)), ("fullyQualifiedName", json_str(&format!("{}.{}", m, d)))])),
        ));
    }
    let mut replacement = vec![("deletedRegion", region(&i.span))];
    if let Some(to) = &i.to {
        replacement.push(("insertedContent", object(&[("text", json_str(to))])));
    }
    let change = object(&[("artifactLocation", uri), ("replacements", format!("[{}]", object(&replacement)))]);
    let fix = object(&[("description", object(&[("text", json_str(&i.hint))])), ("artifactChanges", format!("[{}]", change))]);
    object(&[
        ("message", object(&[("text", json_str(&i.show_text()))])),
        ("level", json_str(level)),
        ("locations", format!("[{}]", object(&loc))),
        ("fixes", format!("[{}]", fix)),
        ("ruleId", json_str(&i.hint)),
    ])
}
