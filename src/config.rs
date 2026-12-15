//! HLint configuration: settings types (`Config.Type`) and reading YAML
//! configuration files (`Config.Yaml`).

use crate::ast::*;
use crate::exts::{config_extensions, ExtSet};
use crate::fixity::{default_fixities, Assoc, FixityInfo, FixityTable};
use crate::scope::Scope;
use crate::span::Str;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::OnceLock;
use yaml_rust2::parser::{Event, MarkedEventReceiver, Parser as YParser};
use yaml_rust2::scanner::{Marker, TScalarStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Severity {
    Ignore,
    Suggestion,
    Warning,
    Error,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Severity::Ignore => "Ignore",
            Severity::Suggestion => "Suggestion",
            Severity::Warning => "Warning",
            Severity::Error => "Error",
        };
        f.write_str(s)
    }
}

pub fn get_severity(s: &str) -> Option<Severity> {
    match s {
        "ignore" => Some(Severity::Ignore),
        "warn" | "warning" => Some(Severity::Warning),
        "suggest" | "suggestion" | "hint" => Some(Severity::Suggestion),
        "error" => Some(Severity::Error),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Note {
    IncreasesLaziness,
    DecreasesLaziness,
    RemovesError(String),
    ValidInstance(String, String),
    RequiresExtension(String),
    Note(String),
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Note::IncreasesLaziness => f.write_str("increases laziness"),
            Note::DecreasesLaziness => f.write_str("decreases laziness"),
            Note::RemovesError(x) => write!(f, "removes error {}", x),
            Note::ValidInstance(x, y) => write!(f, "requires a valid `{}` instance for `{}`", x, y),
            Note::RequiresExtension(x) => write!(f, "may require `{{-# LANGUAGE {} #-}}` adding to the top of the file", x),
            Note::Note(x) => f.write_str(x),
        }
    }
}

/// `showNotes`
pub fn show_notes(ns: &[Note]) -> String {
    ns.iter().filter(|n| !matches!(n, Note::ValidInstance(..))).map(|n| n.to_string()).collect::<Vec<_>>().join(", ")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Classify {
    pub severity: Severity,
    pub hint: String,
    pub module: String,
    pub decl: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HintRule {
    pub severity: Severity,
    pub name: String,
    pub notes: Vec<Note>,
    pub scope: Scope,
    pub lhs: LExpr,
    pub rhs: LExpr,
    pub side: Option<LExpr>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RestrictType {
    Module,
    Extension,
    Flag,
    Function,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum RestrictIdents {
    NoRestrict,
    Forbid(Vec<String>),
    Only(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportStyle {
    Qualified,
    Unqualified,
    Explicit,
    ExplicitOrQualified,
    Unrestricted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualifiedStyle {
    Pre,
    Post,
    Unrestricted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestrictTypeApp {
    Required(i64),
    Forbidden,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Restrict {
    pub rtype: RestrictType,
    pub default: bool,
    pub name: Vec<String>,
    pub as_: Vec<String>,
    pub as_required: Option<bool>,
    pub import_style: Option<ImportStyle>,
    pub qualified_style: Option<QualifiedStyle>,
    pub type_app: Option<RestrictTypeApp>,
    pub within: Vec<(String, String)>,
    pub idents: RestrictIdents,
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SmellType {
    LongFunctions,
    LongTypeLists,
    ManyArgFunctions,
    ManyImports,
    ManyExplicitImports,
}

#[derive(Clone, Debug)]
pub enum Setting {
    Classify(Classify),
    MatchExp(HintRule),
    Restrict(Restrict),
    Argument(String),
    Smell(SmellType, i64),
    Builtin(String),
    Infix(FixityInfo),
}

pub const DEFAULT_HINT_NAME: &str = "Use alternative";

/// `isUnifyVar`: single letters (or `?`) are unification variables.
pub fn is_unify_var(s: &str) -> bool {
    let mut cs = s.chars();
    match (cs.next(), cs.next()) {
        (None, _) => false,
        (Some(c), None) => c == '?' || c.is_alphabetic(),
        _ => s.chars().all(|c| c == '?'),
    }
}

// ---------------------------------------------------------------------
// YAML values, following the `yaml` package's conversion to aeson values

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    fn short(&self) -> String {
        match self {
            Value::Null => "Null".into(),
            Value::Bool(b) => format!("Bool {}", if *b { "True" } else { "False" }),
            Value::Number(n) => format!("Number {}", n),
            Value::String(s) => format!("String {:?}", s),
            Value::Array(_) => "Array".into(),
            Value::Object(_) => "Object".into(),
        }
    }
}

/// `Data.Yaml.encode`: a value as libyaml writes it in block style.
pub fn encode_yaml(v: &Value) -> String {
    let mut out = String::new();
    match v {
        Value::Array(xs) if !xs.is_empty() => yaml_seq(xs, 0, &mut out),
        Value::Object(kvs) if !kvs.is_empty() => yaml_map(kvs, 0, &mut out),
        _ => {
            out.push_str(&yaml_scalar(v));
            out.push('\n');
        }
    }
    out
}

fn yaml_indent(n: usize, out: &mut String) {
    for _ in 0..n {
        out.push(' ');
    }
}

/// A block sequence whose dashes are at column `indent`; the first dash
/// is written at the current position.
fn yaml_seq(xs: &[Value], indent: usize, out: &mut String) {
    for (i, x) in xs.iter().enumerate() {
        if i > 0 {
            yaml_indent(indent, out);
        }
        out.push_str("- ");
        match x {
            Value::Array(ys) if !ys.is_empty() => yaml_seq(ys, indent + 2, out),
            Value::Object(kvs) if !kvs.is_empty() => yaml_map(kvs, indent + 2, out),
            _ => {
                out.push_str(&yaml_scalar(x));
                out.push('\n');
            }
        }
    }
}

/// A block mapping whose keys are at column `indent`, sorted as aeson
/// orders them; the first key is written at the current position.
fn yaml_map(kvs: &[(String, Value)], indent: usize, out: &mut String) {
    let mut kvs: Vec<&(String, Value)> = kvs.iter().collect();
    kvs.sort_by(|a, b| a.0.cmp(&b.0));
    for (i, (k, v)) in kvs.into_iter().enumerate() {
        if i > 0 {
            yaml_indent(indent, out);
        }
        out.push_str(&yaml_string(k));
        out.push(':');
        match v {
            // libyaml writes a sequence in a mapping without indenting it
            Value::Array(ys) if !ys.is_empty() => {
                out.push('\n');
                yaml_indent(indent, out);
                yaml_seq(ys, indent, out);
            }
            Value::Object(m) if !m.is_empty() => {
                out.push('\n');
                yaml_indent(indent + 2, out);
                yaml_map(m, indent + 2, out);
            }
            _ => {
                out.push(' ');
                out.push_str(&yaml_scalar(v));
                out.push('\n');
            }
        }
    }
}

fn yaml_scalar(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.clone(),
        Value::String(s) => yaml_string(s),
        Value::Array(_) => "[]".to_string(),
        Value::Object(_) => "{}".to_string(),
    }
}

/// A string scalar: plain when Data.Yaml asks for it and libyaml allows
/// it, otherwise single quoted.
fn yaml_string(s: &str) -> String {
    const SPECIAL: &[&str] = &[
        "y", "Y", "yes", "Yes", "YES", "n", "N", "no", "No", "NO", "true", "True", "TRUE", "false", "False", "FALSE", "on", "On", "ON",
        "off", "Off", "OFF", "null", "Null", "NULL", "~", "*",
    ];
    let b = s.as_bytes();
    let plain = !s.is_empty()
        && !SPECIAL.contains(&s)
        && !is_number(s)
        && !s.starts_with(|c: char| "#,[]{}&*!|>'\"%@`".contains(c))
        && !((s.starts_with('-') || s.starts_with('?') || s.starts_with(':')) && (b.len() == 1 || b[1] == b' '))
        && !s.contains(": ")
        && !s.ends_with(':')
        && !s.contains(" #")
        && !s.starts_with(' ')
        && !s.ends_with(' ')
        && !s.chars().any(|c| c.is_control());
    if plain {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "''"))
    }
}

fn is_number(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = 0;
    if b.first().is_some_and(|&c| c == b'-' || c == b'+') {
        i += 1;
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return false;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let d2 = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == d2 {
            return false;
        }
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
            i += 1;
        }
        let d3 = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == d3 {
            return false;
        }
    }
    i == b.len()
}

/// `textToValue` from the yaml package.
fn text_to_value(style: TScalarStyle, tag: Option<&yaml_rust2::parser::Tag>, t: String) -> Value {
    match style {
        TScalarStyle::SingleQuoted | TScalarStyle::DoubleQuoted | TScalarStyle::Folded => return Value::String(t),
        _ => {}
    }
    if let Some(tag) = tag {
        if tag.suffix == "str" {
            return Value::String(t);
        }
    }
    match t.as_str() {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "y" | "Y" | "yes" | "Yes" | "YES" | "on" | "On" | "ON" | "true" | "True" | "TRUE" => return Value::Bool(true),
        "n" | "N" | "no" | "No" | "NO" | "off" | "Off" | "OFF" | "false" | "False" | "FALSE" => return Value::Bool(false),
        _ => {}
    }
    if is_number(&t) {
        return Value::Number(t);
    }
    Value::String(t)
}

enum Frame {
    Seq(usize, Vec<Value>),
    Map(usize, Vec<(String, Value)>, Option<String>),
}

struct Builder {
    stack: Vec<Frame>,
    anchors: FxHashMap<usize, Value>,
    root: Option<Value>,
    base_dir: std::path::PathBuf,
    error: Option<String>,
}

impl Builder {
    fn push_value(&mut self, v: Value) {
        match self.stack.last_mut() {
            None => self.root = Some(v),
            Some(Frame::Seq(_, xs)) => xs.push(v),
            Some(Frame::Map(_, kvs, key)) => match key.take() {
                None => {
                    let k = match v {
                        Value::String(s) | Value::Number(s) => s,
                        Value::Bool(b) => b.to_string(),
                        Value::Null => String::new(),
                        _ => String::new(),
                    };
                    *key = Some(k);
                }
                Some(k) if k == "<<" => {
                    // a merge key: existing keys take precedence
                    let objs: Vec<Value> = match v {
                        Value::Array(xs) => xs,
                        v => vec![v],
                    };
                    for o in objs {
                        if let Value::Object(mkvs) = o {
                            for (mk, mv) in mkvs {
                                if !kvs.iter().any(|(kk, _)| *kk == mk) {
                                    kvs.push((mk, mv));
                                }
                            }
                        }
                    }
                }
                Some(k) => {
                    // later keys replace earlier ones
                    if let Some(p) = kvs.iter().position(|(kk, _)| *kk == k) {
                        kvs.remove(p);
                    }
                    kvs.push((k, v));
                }
            },
        }
    }
}

impl MarkedEventReceiver for Builder {
    fn on_event(&mut self, ev: Event, _mark: Marker) {
        match ev {
            Event::Scalar(s, style, anchor, tag) => {
                if let Some(t) = &tag {
                    if t.suffix == "include" {
                        let path = self.base_dir.join(&s);
                        let v = match std::fs::read_to_string(&path) {
                            Ok(txt) => match parse_yaml_value(&txt, path.parent().unwrap_or(&self.base_dir)) {
                                Ok(v) => v,
                                Err(e) => {
                                    self.error = Some(e);
                                    Value::Null
                                }
                            },
                            Err(e) => {
                                self.error = Some(format!("{}: {}", path.display(), e));
                                Value::Null
                            }
                        };
                        if anchor > 0 {
                            self.anchors.insert(anchor, v.clone());
                        }
                        self.push_value(v);
                        return;
                    }
                }
                let v = text_to_value(style, tag.as_ref(), s);
                if anchor > 0 {
                    self.anchors.insert(anchor, v.clone());
                }
                self.push_value(v);
            }
            Event::Alias(id) => {
                let v = self.anchors.get(&id).cloned().unwrap_or(Value::Null);
                self.push_value(v);
            }
            Event::SequenceStart(anchor, _) => self.stack.push(Frame::Seq(anchor, Vec::new())),
            Event::SequenceEnd => {
                if let Some(Frame::Seq(anchor, xs)) = self.stack.pop() {
                    let v = Value::Array(xs);
                    if anchor > 0 {
                        self.anchors.insert(anchor, v.clone());
                    }
                    self.push_value(v);
                }
            }
            Event::MappingStart(anchor, _) => self.stack.push(Frame::Map(anchor, Vec::new(), None)),
            Event::MappingEnd => {
                if let Some(Frame::Map(anchor, kvs, _)) = self.stack.pop() {
                    let v = Value::Object(kvs);
                    if anchor > 0 {
                        self.anchors.insert(anchor, v.clone());
                    }
                    self.push_value(v);
                }
            }
            _ => {}
        }
    }
}

pub fn parse_yaml_value(src: &str, base_dir: &std::path::Path) -> Result<Value, String> {
    let mut b = Builder { stack: Vec::new(), anchors: FxHashMap::default(), root: None, base_dir: base_dir.to_path_buf(), error: None };
    let mut p = YParser::new_from_str(src);
    p.load(&mut b, false).map_err(|e| e.to_string())?;
    if let Some(e) = b.error {
        return Err(e);
    }
    Ok(b.root.unwrap_or(Value::Null))
}

// ---------------------------------------------------------------------
// Parsing configuration values

pub struct ConfigError(pub String);

type CResult<T> = Result<T, ConfigError>;

/// Stack-linked path chain, zero-allocation on the happy path; only walked
/// when formatting a YAML decoding error.
enum PathStep<'a> {
    Root(&'a Value),
    Key(&'a PathStep<'a>, &'a str, &'a Value),
    Idx(&'a PathStep<'a>, usize, &'a Value),
}

#[derive(Clone, Copy)]
struct Val<'a> {
    v: &'a Value,
    path: &'a PathStep<'a>,
}

impl<'a> Val<'a> {
    fn collect_path(&self) -> Vec<(String, &'a Value)> {
        let mut out = Vec::new();
        let mut cur = self.path;
        loop {
            match cur {
                PathStep::Root(v) => {
                    out.push(("root".to_string(), *v));
                    break;
                }
                PathStep::Key(prev, k, v) => {
                    out.push(((*k).to_string(), *v));
                    cur = prev;
                }
                PathStep::Idx(prev, i, v) => {
                    out.push((i.to_string(), *v));
                    cur = prev;
                }
            }
        }
        out.reverse();
        out
    }

    /// `parseFail`: the message, where it happened, and a smallish but
    /// relevant context, as aeson reports a failed parse.
    #[cold]
    fn fail<T>(&self, msg: &str) -> CResult<T> {
        let path = self.collect_path();
        let steps: Vec<&str> = path.iter().map(|(k, _)| k.as_str()).collect();
        let context = path.iter().map(|(_, v)| encode_yaml(v)).find(|x| x.len() <= 250).unwrap_or_else(|| encode_yaml(self.v));
        let context = if context.len() > 250 {
            let mut k = 250;
            while !context.is_char_boundary(k) {
                k -= 1;
            }
            format!("{}...", &context[..k])
        } else {
            context
        };
        Err(ConfigError(format!(
            "Aeson exception:\nError in $: Error when decoding YAML, {}\nAlong path: {}\nWhen at: {}\n{}",
            msg,
            steps.join(" "),
            self.v.short().split_whitespace().next().unwrap_or(""),
            context
        )))
    }

    /// Recursively flatten nested YAML arrays and visit each leaf with its
    /// stack-linked path (zero heap allocation on the happy path).
    fn for_each_array<F>(&self, f: &mut F) -> CResult<()>
    where
        F: FnMut(Val<'_>) -> CResult<()>,
    {
        match self.v {
            Value::Array(xs) => {
                for (i, x) in xs.iter().enumerate() {
                    let step = PathStep::Idx(self.path, i, x);
                    Val { v: x, path: &step }.for_each_array(f)?;
                }
                Ok(())
            }
            _ => f(*self),
        }
    }

    fn object(&self) -> CResult<&'a [(String, Value)]> {
        match self.v {
            Value::Object(kvs) => Ok(kvs),
            _ => self.fail("Expected an Object"),
        }
    }

    fn object1_entry(&self) -> CResult<(&'a str, &'a Value)> {
        let kvs = self.object()?;
        if kvs.len() != 1 {
            return self.fail(&format!("Expected exactly one key but got {}", kvs.len()));
        }
        let (k, v) = &kvs[0];
        Ok((k.as_str(), v))
    }

    fn str_ref(&self) -> CResult<&'a str> {
        match self.v {
            Value::String(s) => Ok(s.as_str()),
            _ => self.fail("Expected a String"),
        }
    }

    fn string(&self) -> CResult<String> {
        self.str_ref().map(|s| s.to_string())
    }

    fn int(&self) -> CResult<i64> {
        match self.v {
            Value::Number(n) => match n.parse::<i64>() {
                Ok(i) => Ok(i),
                Err(_) => self.fail("Expected an Int"),
            },
            _ => self.fail("Expected an Int"),
        }
    }

    fn bool(&self) -> CResult<bool> {
        match self.v {
            Value::Bool(b) => Ok(*b),
            _ => self.fail("Expected a Bool"),
        }
    }

    fn array_string(&self) -> CResult<Vec<String>> {
        let mut out = Vec::new();
        self.for_each_array(&mut |v| {
            out.push(v.string()?);
            Ok(())
        })?;
        Ok(out)
    }

    fn field_raw(&self, key: &str) -> CResult<Option<(&'a str, &'a Value)>> {
        let kvs = self.object()?;
        Ok(kvs.iter().find(|(k, _)| k == key).map(|(k, v)| (k.as_str(), v)))
    }

    fn has_field(&self, key: &str) -> CResult<bool> {
        Ok(self.field_raw(key)?.is_some())
    }

    fn with_field_opt<T>(&self, key: &str, f: impl FnOnce(Val<'_>) -> CResult<T>) -> CResult<Option<T>> {
        match self.field_raw(key)? {
            Some((k, v)) => {
                let step = PathStep::Key(self.path, k, v);
                Ok(Some(f(Val { v, path: &step })?))
            }
            None => Ok(None),
        }
    }

    fn with_field<T>(&self, key: &str, f: impl FnOnce(Val<'_>) -> CResult<T>) -> CResult<T> {
        match self.field_raw(key)? {
            Some((k, v)) => {
                let step = PathStep::Key(self.path, k, v);
                f(Val { v, path: &step })
            }
            None => self.fail(&format!("Expected a field named {}", key)),
        }
    }

    fn allow_fields(&self, allow: &[&str]) -> CResult<()> {
        let kvs = self.object()?;
        if kvs.iter().all(|(k, _)| allow.contains(&k.as_str())) {
            return Ok(());
        }
        let bad: Vec<&str> = kvs.iter().map(|(k, _)| k.as_str()).filter(|k| !allow.contains(k)).collect();
        self.fail(&format!("Not allowed keys: {}, Allowed keys: {}", bad.join(" "), allow.join(" ")))
    }
}

fn config_ext_set() -> ExtSet {
    static EXTS: OnceLock<ExtSet> = OnceLock::new();
    *EXTS.get_or_init(|| ExtSet::from_list(&config_extensions()))
}

thread_local! {
    static CONFIG_FIXITIES: FixityTable = FixityTable::new(&default_fixities());
}

/// Fast-path single ASCII identifier expression (`lhs: fmap`, `side: noTypeCheck`)
/// without creating a full `Lexer`/`Parser` and running fixities.
fn fast_var_expr(s: &str) -> Option<LExpr> {
    let (qual, occ) = fast_within_name(s)?;
    let ns = if occ.as_bytes()[0].is_ascii_uppercase() { NameSpace::Data } else { NameSpace::Var };
    let rdr = if qual.is_empty() {
        RdrName::unqual(occ, ns)
    } else {
        RdrName::qual(qual, occ, ns)
    };
    Some(crate::hs::noloc(Expr::Var(crate::hs::noloc(rdr))))
}

/// Fast-path simple imports like `import Foo.Bar`, `import qualified Foo.Bar`,
/// and `import Foo.Bar as Baz` (covers ~90% of `data/hlint.yaml` imports).
fn fast_import_decl(s: &str) -> Option<ImportDecl> {
    let rest = s.trim().strip_prefix("import")?.trim_start();
    if rest.is_empty() || rest.as_bytes().iter().any(|&b| matches!(b, b'(' | b')' | b'"' | b'{' | b'-' | b';')) {
        return None;
    }
    let mut parts = rest.split_ascii_whitespace();
    let mut cur = parts.next()?;
    let qualified = if cur == "qualified" {
        cur = parts.next()?;
        ImportQualified::Pre
    } else {
        ImportQualified::Not
    };
    if matches!(cur, "safe" | "hiding" | "qualified" | "splice" | "quote") {
        return None;
    }
    let is_mod_name = |m: &str| {
        !m.is_empty()
            && m.split('.').all(|seg| {
                let sb = seg.as_bytes();
                !sb.is_empty() && sb[0].is_ascii_uppercase() && sb[1..].iter().all(|&c| is_ident_cont_ascii(c))
            })
    };
    if !is_mod_name(cur) {
        return None;
    }
    let module = cur;
    let as_ = match parts.next() {
        None => None,
        Some("as") => {
            let alias = parts.next()?;
            if !is_mod_name(alias) || parts.next().is_some() {
                return None;
            }
            Some(crate::hs::noloc(Str::from(alias)))
        }
        _ => return None,
    };
    Some(ImportDecl {
        module: crate::hs::noloc(Str::from(module)),
        pkg_qual: None,
        source: false,
        safe: false,
        qualified,
        as_,
        list: None,
        level: None,
    })
}

fn parse_ghc_expr(v: &Val) -> CResult<LExpr> {
    let s = v.str_ref()?;
    if let Some(e) = fast_var_expr(s) {
        return Ok(e);
    }
    match crate::parser::parse_expression(s, config_ext_set()) {
        Ok(mut e) => {
            CONFIG_FIXITIES.with(|t| crate::fixity::apply_fixities_expr(t, &mut e));
            Ok(e)
        }
        Err(e) => v.fail(&format!("Failed to parse <interactive>:{}:{}: error: {}, when parsing:\n {}", e.span.sl, e.span.sc, e.msg, s)),
    }
}

fn parse_ghc_import(v: &Val) -> CResult<ImportDecl> {
    let s = v.str_ref()?;
    if let Some(i) = fast_import_decl(s) {
        return Ok(i);
    }
    match crate::parser::parse_import(s, config_ext_set()) {
        Ok(i) => Ok(i.node),
        Err(e) => v.fail(&format!("Failed to parse <interactive>:{}:{}: error: {}, when parsing:\n {}", e.span.sl, e.span.sc, e.msg, s)),
    }
}

fn parse_ghc_decl(v: &Val) -> CResult<LDecl> {
    let s = v.str_ref()?;
    match crate::parser::parse_decl(s, config_ext_set()) {
        Ok(d) => Ok(d),
        Err(e) => v.fail(&format!("Failed to parse <interactive>:{}:{}: error: {}, when parsing:\n {}", e.span.sl, e.span.sc, e.msg, s)),
    }
}

#[derive(Clone, Debug)]
pub struct Package {
    pub name: String,
    pub modules: Vec<ImportDecl>,
}

#[derive(Clone, Debug)]
pub enum GroupImport {
    Package(String),
    Import(ImportDecl),
}

#[derive(Clone, Debug)]
pub enum GroupRule {
    Rule(HintRule),
    Classify(Classify),
}

#[derive(Clone, Debug)]
pub struct Group {
    pub name: String,
    pub enabled: bool,
    pub imports: Vec<GroupImport>,
    pub rules: Vec<GroupRule>,
}

#[derive(Clone, Debug)]
pub enum ConfigItem {
    Package(Package),
    Group(Group),
    Settings(Vec<Setting>),
}

fn get_restrict_type(s: &str) -> Option<RestrictType> {
    match s {
        "modules" => Some(RestrictType::Module),
        "extensions" => Some(RestrictType::Extension),
        "flags" => Some(RestrictType::Flag),
        "functions" => Some(RestrictType::Function),
        _ => None,
    }
}

fn get_smell_type(s: &str) -> Option<SmellType> {
    match s {
        "long functions" => Some(SmellType::LongFunctions),
        "long type lists" => Some(SmellType::LongTypeLists),
        "many arg functions" => Some(SmellType::ManyArgFunctions),
        "many imports" => Some(SmellType::ManyImports),
        "many explicit imports" => Some(SmellType::ManyExplicitImports),
        _ => None,
    }
}

pub fn parse_config_yaml(is_builtin: bool, v: &Value) -> CResult<Vec<ConfigItem>> {
    if *v == Value::Null {
        return Ok(Vec::new());
    }
    let root_step = PathStep::Root(v);
    let root = Val { v, path: &root_step };
    let mut out = Vec::new();
    root.for_each_array(&mut |o| {
        let (s, inner) = o.object1_entry()?;
        let step = PathStep::Key(o.path, s, inner);
        let v = Val { v: inner, path: &step };
        let item = match s {
            "package" => ConfigItem::Package(parse_package(&v)?),
            "group" => ConfigItem::Group(parse_group(is_builtin, &v)?),
            "arguments" => ConfigItem::Settings(v.array_string()?.into_iter().map(Setting::Argument).collect()),
            "fixity" => ConfigItem::Settings(parse_fixity(&v)?),
            "smell" => ConfigItem::Settings(parse_smell(&v)?),
            _ if get_severity(s).is_some() => {
                ConfigItem::Group(Group { name: String::new(), enabled: true, imports: vec![], rules: parse_rule(is_builtin, &o)? })
            }
            _ if get_restrict_type(s).is_some() => {
                let rt = get_restrict_type(s).unwrap();
                let mut rs = Vec::new();
                v.for_each_array(&mut |x| {
                    rs.push(Setting::Restrict(parse_restrict(rt, &x)?));
                    Ok(())
                })?;
                ConfigItem::Settings(rs)
            }
            _ => return v.fail("Expecting an object with a 'package' or 'group' key, a hint or a restriction"),
        };
        out.push(item);
        Ok(())
    })?;
    Ok(out)
}

fn parse_package(v: &Val) -> CResult<Package> {
    let name = v.with_field("name", |f| f.string())?;
    let mut modules = Vec::new();
    v.with_field("modules", |ms| {
        ms.for_each_array(&mut |m| {
            modules.push(parse_ghc_import(&m)?);
            Ok(())
        })
    })?;
    v.allow_fields(&["name", "modules"])?;
    Ok(Package { name, modules })
}

fn fixity_from_sig(f: &FixitySig) -> Vec<FixityInfo> {
    f.names
        .iter()
        .map(|n| {
            let a = match f.dir {
                FixityDir::InfixL => Assoc::Left,
                FixityDir::InfixR => Assoc::Right,
                FixityDir::InfixN => Assoc::None,
            };
            (n.node.occ.to_string(), a, f.prec)
        })
        .collect()
}

fn parse_fixity(v: &Val) -> CResult<Vec<Setting>> {
    let mut out = Vec::new();
    v.for_each_array(&mut |x| {
        let d = parse_ghc_decl(&x)?;
        match &d.node {
            Decl::Sig(Sig::FixSig(f)) => {
                out.extend(fixity_from_sig(f).into_iter().map(Setting::Infix));
                Ok(())
            }
            _ => v.fail("Expected fixity declaration"),
        }
    })?;
    Ok(out)
}

fn parse_smell(v: &Val) -> CResult<Vec<Setting>> {
    let name = v.with_field("type", |f| f.string())?;
    let t = match get_smell_type(&name) {
        Some(t) => t,
        None => return v.fail("Expected SmellType"),
    };
    let limit = v.with_field("limit", |f| f.int())?;
    Ok(vec![Setting::Smell(t, limit)])
}

fn parse_group(is_builtin: bool, v: &Val) -> CResult<Group> {
    let name = v.with_field("name", |f| f.string())?;
    let enabled = v.with_field_opt("enabled", |e| e.bool())?.unwrap_or(true);
    let mut imports = Vec::new();
    v.with_field_opt("imports", |is| {
        is.for_each_array(&mut |i| {
            let s = i.str_ref()?;
            let (w, rest) = word1(s);
            if w == "package" {
                imports.push(GroupImport::Package(rest.to_string()));
            } else {
                imports.push(GroupImport::Import(parse_ghc_import(&i)?));
            }
            Ok(())
        })
    })?;
    let mut rules = Vec::new();
    v.with_field_opt("rules", |rs| {
        rs.for_each_array(&mut |r| {
            rules.extend(parse_rule(is_builtin, &r)?);
            Ok(())
        })
    })?;
    v.allow_fields(&["name", "enabled", "imports", "rules"])?;
    Ok(Group { name, enabled, imports, rules })
}

/// `word1`: split off the first word.
pub fn word1(s: &str) -> (&str, &str) {
    let s = s.trim_start();
    match s.find(char::is_whitespace) {
        Some(i) => (&s[..i], s[i..].trim_start()),
        None => (s, ""),
    }
}

fn as_note(s: &str) -> Note {
    if s == "IncreasesLaziness" {
        return Note::IncreasesLaziness;
    }
    if s == "DecreasesLaziness" {
        return Note::DecreasesLaziness;
    }
    let (w, rest) = word1(s);
    match w {
        "RemovesError" => Note::RemovesError(rest.to_string()),
        "ValidInstance" => {
            let (a, b) = word1(rest);
            Note::ValidInstance(a.to_string(), b.to_string())
        }
        "RequiresExtension" => Note::RequiresExtension(rest.to_string()),
        _ => Note::Note(s.to_string()),
    }
}

fn parse_rule(is_builtin: bool, v: &Val) -> CResult<Vec<GroupRule>> {
    let (sev_s, inner) = v.object1_entry()?;
    let step = PathStep::Key(v.path, sev_s, inner);
    let v = Val { v: inner, path: &step };
    let severity = match get_severity(sev_s) {
        Some(s) => s,
        None => return v.fail(&format!("Key should be a severity (e.g. warn/error/suggest) but got {}", sev_s)),
    };
    let is_rule = v.has_field("lhs")?;
    if is_rule {
        let notes = v.with_field_opt("note", |n| {
            let mut out = Vec::new();
            n.for_each_array(&mut |s| {
                out.push(as_note(s.str_ref()?));
                Ok(())
            })?;
            Ok(out)
        })?.unwrap_or_default();
        let lhs = v.with_field("lhs", |f| parse_ghc_expr(&f))?;
        let rhs = v.with_field("rhs", |f| parse_ghc_expr(&f))?;
        let side = v.with_field_opt("side", |s| parse_ghc_expr(&s))?;
        let name = match v.with_field_opt("name", |n| n.string())? {
            Some(n) => n,
            None => guess_name(&lhs, &rhs),
        };
        v.allow_fields(&["lhs", "rhs", "note", "name", "side"])?;
        let mut out = vec![GroupRule::Rule(HintRule { severity, name: name.clone(), notes, scope: Scope::default(), lhs, rhs, side })];
        if !is_builtin {
            out.push(GroupRule::Classify(Classify { severity, hint: name, module: String::new(), decl: String::new() }));
        }
        Ok(out)
    } else {
        let names = v.with_field_opt("name", |n| n.array_string())?.unwrap_or_default();
        let within = match v.with_field_opt("within", |w| {
            let mut out = Vec::new();
            w.for_each_array(&mut |x| {
                parse_within_into(&x, &mut out)?;
                Ok(())
            })?;
            Ok(out)
        })? {
            Some(w) => w,
            None => vec![(String::new(), String::new())],
        };
        let mut out = Vec::with_capacity(within.len() * names.len().max(1));
        for (a, b) in within {
            if names.is_empty() {
                out.push(GroupRule::Classify(Classify { severity, hint: String::new(), module: a.clone(), decl: b.clone() }));
            }
            for n in &names {
                out.push(GroupRule::Classify(Classify { severity, hint: n.clone(), module: a.clone(), decl: b.clone() }));
            }
        }
        Ok(out)
    }
}

#[inline]
fn is_ident_cont_ascii(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'\''
}

#[inline]
fn is_reserved_id(s: &str) -> bool {
    matches!(
        s,
        "_" | "case"
            | "class"
            | "data"
            | "default"
            | "deriving"
            | "do"
            | "else"
            | "foreign"
            | "if"
            | "import"
            | "in"
            | "infix"
            | "infixl"
            | "infixr"
            | "instance"
            | "let"
            | "module"
            | "newtype"
            | "of"
            | "then"
            | "type"
            | "where"
            | "forall"
            | "mdo"
            | "proc"
            | "rec"
            | "pattern"
    )
}

/// Fast-path parsing of standard ASCII Haskell qualified/unqualified names
/// (e.g. `Mercury.Foo.Bar` or `Mercury.Foo.baz`) without invoking the full
/// Haskell lexer/parser. Returns `None` for any non-simple syntax so the
/// caller falls back to `parse_ghc_expr`.
fn fast_within_name(s: &str) -> Option<(&str, &str)> {
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    let last_dot = memchr::memrchr(b'.', b);
    let (qual, occ) = match last_dot {
        Some(pos) => {
            if pos == 0 || pos + 1 >= b.len() {
                return None;
            }
            // Validate every module segment in `qual` is `[A-Z][A-Za-z0-9_']*`.
            for seg in s[..pos].split('.') {
                let sb = seg.as_bytes();
                if sb.is_empty() || !sb[0].is_ascii_uppercase() || !sb[1..].iter().all(|&c| is_ident_cont_ascii(c)) {
                    return None;
                }
            }
            (&s[..pos], &s[pos + 1..])
        }
        None => ("", s),
    };
    let ob = occ.as_bytes();
    if ob.is_empty() || !ob[1..].iter().all(|&c| is_ident_cont_ascii(c)) {
        return None;
    }
    if ob[0].is_ascii_uppercase() {
        return Some((qual, occ));
    }
    if (ob[0].is_ascii_lowercase() || ob[0] == b'_') && !is_reserved_id(occ) {
        return Some((qual, occ));
    }
    None
}

fn push_within_pair(m: &str, name: &str, out: &mut Vec<(String, String)>) {
    if name.chars().next().is_some_and(|c| c.is_uppercase()) {
        out.push((m.to_string(), name.to_string()));
        if m.is_empty() {
            out.push((name.to_string(), String::new()));
        } else {
            let mut full = String::with_capacity(m.len() + 1 + name.len());
            full.push_str(m);
            full.push('.');
            full.push_str(name);
            out.push((full, String::new()));
        }
    } else {
        out.push((m.to_string(), name.to_string()));
    }
}

fn parse_within_into(v: &Val, out: &mut Vec<(String, String)>) -> CResult<()> {
    let s = v.str_ref()?;
    if s.as_bytes().contains(&b'*') {
        out.push((s.to_string(), String::new()));
        return Ok(());
    }
    if let Some((m, name)) = fast_within_name(s) {
        push_within_pair(m, name, out);
        return Ok(());
    }
    let e = parse_ghc_expr(v)?;
    match &e.node {
        Expr::Var(n) if !n.node.exact => {
            push_within_pair(n.node.qual.as_deref().unwrap_or(""), &n.node.occ, out);
            Ok(())
        }
        _ => v.fail("Bad classification rule"),
    }
}

fn parse_restrict(rtype: RestrictType, v: &Val) -> CResult<Restrict> {
    if let Some(b) = v.with_field_opt("default", |def| def.bool())? {
        v.allow_fields(&["default"])?;
        return Ok(Restrict {
            rtype,
            default: b,
            name: vec![],
            as_: vec![],
            as_required: None,
            import_style: None,
            qualified_style: None,
            type_app: None,
            within: vec![],
            idents: RestrictIdents::NoRestrict,
            message: None,
        });
    }
    let name = v.with_field_opt("name", |n| n.array_string())?.unwrap_or_default();
    let within = match v.with_field_opt("within", |w| {
        let mut out = Vec::new();
        w.for_each_array(&mut |x| {
            parse_within_into(&x, &mut out)?;
            Ok(())
        })?;
        Ok(out)
    })? {
        Some(w) => w,
        None => vec![(String::new(), String::new())],
    };
    let as_ = v.with_field_opt("as", |a| a.array_string())?.unwrap_or_default();
    let as_required = v.with_field_opt("asRequired", |a| a.bool())?;
    let import_style = v.with_field_opt("importStyle", |x| match x.v {
        Value::String(s) if s == "qualified" => Ok(ImportStyle::Qualified),
        Value::String(s) if s == "unqualified" => Ok(ImportStyle::Unqualified),
        Value::String(s) if s == "explicit" => Ok(ImportStyle::Explicit),
        Value::String(s) if s == "explicitOrQualified" => Ok(ImportStyle::ExplicitOrQualified),
        Value::String(s) if s == "unrestricted" => Ok(ImportStyle::Unrestricted),
        _ => x.fail("expected 'qualified', 'unqualified', 'explicit', 'explicitOrQualified', 'unrestricted'"),
    })?;
    let qualified_style = v.with_field_opt("qualifiedStyle", |x| match x.v {
        Value::String(s) if s == "pre" => Ok(QualifiedStyle::Pre),
        Value::String(s) if s == "post" => Ok(QualifiedStyle::Post),
        Value::String(s) if s == "unrestricted" => Ok(QualifiedStyle::Unrestricted),
        _ => x.fail("expected 'pre', 'post', 'unrestricted'"),
    })?;
    let type_app = v.with_field_opt("typeApplications", |x| {
        let bad = "typeApplications must be 'required', 'forbidden', or an integer >= 1";
        match x.v {
            Value::Number(_) => match x.int() {
                Ok(n) if n >= 1 => Ok(RestrictTypeApp::Required(n)),
                _ => x.fail(bad),
            },
            Value::String(s) if s == "required" => Ok(RestrictTypeApp::Required(1)),
            Value::String(s) if s == "forbidden" => Ok(RestrictTypeApp::Forbidden),
            _ => x.fail(bad),
        }
    })?;
    let bad = v.with_field_opt("badidents", |b| b.array_string())?;
    let only = v.with_field_opt("only", |o| o.array_string())?;
    let idents = match (bad, only) {
        (Some(b), None) => RestrictIdents::Forbid(b),
        (None, Some(o)) => RestrictIdents::Only(o),
        (None, None) => RestrictIdents::NoRestrict,
        _ => return v.fail("The following options are mutually exclusive: badidents, only"),
    };
    let message = v.with_field_opt("message", |m| m.string())?;
    let allow: &[&str] = match rtype {
        RestrictType::Module => &["name", "within", "message", "as", "asRequired", "importStyle", "qualifiedStyle", "badidents", "only"],
        RestrictType::Function => &["name", "within", "message", "typeApplications"],
        _ => &["name", "within", "message"],
    };
    v.allow_fields(allow)?;
    Ok(Restrict { rtype, default: true, name, as_, as_required, import_style, qualified_style, type_app, within, idents, message })
}

/// `guessName`
fn guess_name(lhs: &LExpr, rhs: &LExpr) -> String {
    let f = |e: &LExpr| -> Vec<String> {
        crate::hs::universe_expr(e)
            .into_iter()
            .filter_map(|x| match &x.node {
                Expr::Var(n) if !is_unify_var(&n.node.occ) && n.node.occ != "." => Some(n.node.occ.to_string()),
                _ => None,
            })
            .collect()
    };
    let ls = f(lhs);
    let rs = f(rhs);
    let diff = |a: &[String], b: &[String]| -> Vec<String> {
        // Haskell's `\\`: remove the first occurrence of each element of b
        let mut a = a.to_vec();
        for x in b {
            if let Some(p) = a.iter().position(|y| y == x) {
                a.remove(p);
            }
        }
        a
    };
    if let Some(n) = diff(&rs, &ls).first() {
        return format!("Use {}", n);
    }
    if let Some(n) = diff(&ls, &rs).first() {
        return format!("Redundant {}", n);
    }
    DEFAULT_HINT_NAME.to_string()
}

/// `settingsFromConfigYaml`
pub fn settings_from_config(configs: Vec<ConfigItem>) -> Vec<Setting> {
    let mut packages: Vec<Package> = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    let mut settings: Vec<Setting> = Vec::new();
    for c in configs {
        match c {
            ConfigItem::Package(p) => packages.push(p),
            ConfigItem::Group(g) => groups.push(g),
            ConfigItem::Settings(s) => settings.extend(s),
        }
    }
    // Map.fromListWith (++): later packages first
    let mut package_map: FxHashMap<String, Vec<ImportDecl>> = FxHashMap::default();
    for p in &packages {
        let entry = package_map.entry(p.name.clone()).or_default();
        let mut new = p.modules.clone();
        new.extend(entry.drain(..));
        *entry = new;
    }
    let mut group_map: FxHashMap<String, bool> = FxHashMap::default();
    for g in &groups {
        group_map.insert(g.name.clone(), g.enabled);
    }
    for g in groups {
        if group_map.get(&g.name) == Some(&false) {
            continue;
        }
        let mut imports: Vec<LImportDecl> = Vec::new();
        for i in &g.imports {
            match i {
                GroupImport::Import(d) => imports.push(crate::hs::noloc(d.clone())),
                GroupImport::Package(p) => match package_map.get(p) {
                    Some(ms) => imports.extend(ms.iter().map(|m| crate::hs::noloc(m.clone()))),
                    None => panic!("asScope' failed to do lookup, {}", p),
                },
            }
        }
        let scope = Scope::create(&imports);
        for r in g.rules {
            match r {
                GroupRule::Rule(mut h) => {
                    h.scope = scope.clone();
                    settings.push(Setting::MatchExp(h));
                }
                GroupRule::Classify(c) => settings.push(Setting::Classify(c)),
            }
        }
    }
    settings
}

pub const HLINT_YAML: &str = include_str!("../data/hlint.yaml");

/// Read a configuration file from text.
pub fn read_config(file: &str, text: &str) -> Result<Vec<ConfigItem>, String> {
    let base = std::path::Path::new(file).parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let v = parse_yaml_value(text, &base).map_err(|e| format!("Failed to read YAML configuration file {}\n  {}", file, e))?;
    let is_builtin = file == "data/hlint.yaml";
    parse_config_yaml(is_builtin, &v).map_err(|e| format!("Failed to read YAML configuration file {}\n  {}", file, e.0))
}
