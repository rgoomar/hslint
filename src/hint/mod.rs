//! Running hints over a module: a port of HLint's `Apply` and `Hint.All`.

pub mod bracket;
pub mod comment;
pub mod export;
pub mod extensions;
pub mod fixities;
pub mod import;
pub mod lambda;
pub mod list;
pub mod listrec;
pub mod matching;
pub mod monad;
pub mod naming;
pub mod negation;
pub mod newtype;
pub mod numliteral;
pub mod pattern;
pub mod pragma;
pub mod restrict;
pub mod smell;
pub mod stutter;
pub mod unsafe_;

use crate::ast::*;
use crate::config::{get_severity, word1, Classify, HintRule, Note, Setting, Severity};
use crate::idea::{ISpan, Idea, RSpan, Refactoring};
use crate::module::ModuleEx;
use crate::scope::Scope;
use crate::span::Span;
use std::collections::HashMap;
use std::sync::Arc;

/// Everything about a module that the hints use.
pub struct Ctx<'a> {
    pub settings: &'a [Setting],
    pub scope: &'a Scope,
    pub m: &'a ModuleEx,
    /// The classifications that apply to this module.
    pub cls: Vec<Classify>,
    pub module_name: Vec<String>,
    /// The name of the declaration being checked.
    pub decl_name: std::cell::RefCell<Vec<String>>,
    pub filter: &'a Filter,
    /// `wanted` for the current declaration.
    pub wanted_cache: std::cell::RefCell<HashMap<(String, Severity), bool>>,
}

/// Which ideas the run reports, as HLint's `keep`.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub show_all: bool,
    pub ignore_suggestions: bool,
    pub only: Vec<String>,
}

impl Filter {
    pub fn keep(&self, sev: Severity, hint: &str) -> bool {
        let filtered = if self.show_all {
            false
        } else if self.ignore_suggestions {
            sev == Severity::Ignore || sev == Severity::Suggestion
        } else {
            sev == Severity::Ignore
        };
        !filtered && (self.only.is_empty() || self.only.iter().any(|o| o == hint))
    }
}

impl<'a> Ctx<'a> {
    /// Would an idea from the current declaration be reported? Ideas that
    /// would not are not built, as HLint never renders them.
    pub fn wanted(&self, sev: Severity, hint: &str) -> bool {
        if let Some(b) = self.wanted_cache.borrow().get(&(hint.to_string(), sev)) {
            return *b;
        }
        let decl = self.decl_name.borrow();
        let s = classify_severity(&self.cls, sev, hint, &self.module_name, &decl);
        let b = self.filter.keep(s, hint);
        self.wanted_cache.borrow_mut().insert((hint.to_string(), sev), b);
        b
    }

    /// Set the declaration being checked.
    pub fn set_decl(&self, names: Vec<String>) {
        *self.decl_name.borrow_mut() = names;
        self.wanted_cache.borrow_mut().clear();
    }

    pub fn ispan(&self, s: Span) -> ISpan {
        self.m.ispan(s)
    }

    /// `rawIdea`
    pub fn raw_idea(&self, sev: Severity, hint: &str, span: Span, from: String, to: Option<String>, notes: Vec<Note>, refact: Vec<Refactoring>) -> Idea {
        Idea { module: vec![], decl: vec![], severity: sev, hint: hint.to_string(), span: self.ispan(span), from, to, notes, refactorings: refact }
    }
}

pub fn rspan(s: Span) -> RSpan {
    RSpan::of(s)
}

/// The compiled hints, shared by every module.
pub struct Hints {
    pub matcher: matching::Matcher,
    pub rebindable_matcher: matching::Matcher,
    pub classifiers: Vec<Classify>,
    pub builtin: Vec<Builtin>,
    pub restrictions: restrict::Restrictions,
    pub filter: Filter,
    pub fixities: HashMap<String, crate::fixity::Fixity>,
    pub smells: HashMap<crate::config::SmellType, i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    List,
    ListRec,
    Monad,
    Lambda,
    Fixities,
    Negation,
    Bracket,
    Naming,
    Pattern,
    Import,
    Export,
    Pragma,
    Extensions,
    Unsafe,
    Duplicate,
    Restrict,
    Comment,
    NewType,
    Smell,
    NumLiteral,
    Stutter,
}

pub const ALL_BUILTINS: [Builtin; 21] = [
    Builtin::List,
    Builtin::ListRec,
    Builtin::Monad,
    Builtin::Lambda,
    Builtin::Fixities,
    Builtin::Negation,
    Builtin::Bracket,
    Builtin::Naming,
    Builtin::Pattern,
    Builtin::Import,
    Builtin::Export,
    Builtin::Pragma,
    Builtin::Extensions,
    Builtin::Unsafe,
    Builtin::Duplicate,
    Builtin::Restrict,
    Builtin::Comment,
    Builtin::NewType,
    Builtin::Smell,
    Builtin::NumLiteral,
    Builtin::Stutter,
];

impl Builtin {
    pub fn name(&self) -> &'static str {
        match self {
            Builtin::List => "List",
            Builtin::ListRec => "ListRec",
            Builtin::Monad => "Monad",
            Builtin::Lambda => "Lambda",
            Builtin::Fixities => "Fixities",
            Builtin::Negation => "Negation",
            Builtin::Bracket => "Bracket",
            Builtin::Naming => "Naming",
            Builtin::Pattern => "Pattern",
            Builtin::Import => "Import",
            Builtin::Export => "Export",
            Builtin::Pragma => "Pragma",
            Builtin::Extensions => "Extensions",
            Builtin::Unsafe => "Unsafe",
            Builtin::Duplicate => "Duplicate",
            Builtin::Restrict => "Restrict",
            Builtin::Comment => "Comment",
            Builtin::NewType => "NewType",
            Builtin::Smell => "Smell",
            Builtin::NumLiteral => "NumLiteral",
            Builtin::Stutter => "Stutter",
        }
    }
}

impl Hints {
    /// `allHints`, plus the classifiers from the settings.
    pub fn new(settings: &[Setting]) -> Hints {
        let rules: Vec<HintRule> = settings
            .iter()
            .filter_map(|s| match s {
                Setting::MatchExp(r) => Some(r.clone()),
                _ => None,
            })
            .collect();
        let rebindable: Vec<HintRule> = rules.iter().filter(|r| !matching::uses_rebindable_syntax(r)).cloned().collect();
        let mut builtin = Vec::new();
        for s in settings {
            if let Setting::Builtin(x) = s {
                let names: Vec<Builtin> =
                    if x == "All" { ALL_BUILTINS.to_vec() } else { ALL_BUILTINS.iter().copied().filter(|b| b.name() == x).collect() };
                for b in names {
                    if !builtin.contains(&b) {
                        builtin.push(b);
                    }
                }
            }
        }
        for b in ALL_BUILTINS {
            if !builtin.contains(&b) {
                builtin.push(b);
            }
        }
        let classifiers = settings
            .iter()
            .filter_map(|s| match s {
                Setting::Classify(c) => Some(c.clone()),
                _ => None,
            })
            .collect();
        let matcher = matching::Matcher::new(&rules);
        let rebindable_matcher = matching::Matcher::new(&rebindable);
        let restrictions = restrict::Restrictions::new(settings);
        Hints {
            matcher,
            rebindable_matcher,
            classifiers,
            builtin,
            restrictions,
            filter: Filter::default(),
            fixities: fixities::fixity_map(settings),
            smells: smell::smells(settings),
        }
    }
}

/// `modName`
pub fn mod_name(m: &Module) -> String {
    match &m.name {
        Some(n) => n.node.to_string(),
        None => "Main".to_string(),
    }
}

/// Apply all hints to one module: `applyHintsReal` for a single module.
pub fn apply_hints(hints: &Hints, settings: &[Setting], m: &ModuleEx) -> Vec<Idea> {
    let scope = Scope::create(&m.module.imports);
    let mut classifiers = hints.classifiers.clone();
    for d in &m.module.decls {
        if let Decl::Ann(a) = &d.node {
            if let Some(c) = read_pragma(a) {
                classifiers.push(c);
            }
        }
    }
    for c in &m.comments {
        classifiers.extend(read_comment(m, c));
    }
    let name = mod_name(&m.module);
    let ctx = Ctx {
        settings,
        scope: &scope,
        m,
        cls: classifiers.clone(),
        module_name: if name.is_empty() { vec![] } else { vec![name.clone()] },
        decl_name: std::cell::RefCell::new(vec![]),
        filter: &hints.filter,
        wanted_cache: std::cell::RefCell::new(HashMap::new()),
    };
    let env = ModEnv::new(&ctx);
    let modu_ideas = module_hints(hints, &ctx);
    let mut module_ideas = order(&name, &[], modu_ideas);
    let mut decl_ideas: Vec<Idea> = Vec::new();
    for d in &m.module.decls {
        let dn: Vec<String> = crate::hs::decl_name(d).into_iter().filter(|n| !n.is_empty()).collect();
        ctx.set_decl(dn.clone());
        let ideas = decl_hints(hints, &ctx, &env, d);
        decl_ideas.extend(order(&name, &dn, ideas));
    }
    module_ideas = merge_ideas(module_ideas, decl_ideas);
    let unsound = unsound_hints(m);
    // `removeRequiresExtensionNotes` looks only at the module's comments
    let exts: Vec<String> = {
        let (mc, _) = crate::pragmas::mod_and_first_decl_comments(m);
        crate::pragmas::language_pragmas(&crate::pragmas::pragmas(&mc)).into_iter().flat_map(|(_, xs)| xs).collect()
    };
    module_ideas
        .into_iter()
        .filter(|i| !unsound.contains(&i.hint.as_str()))
        .map(|mut i| {
            i.notes.retain(|n| match n {
                Note::RequiresExtension(x) => !exts.contains(x),
                _ => true,
            });
            classify(&classifiers, &mut i);
            i
        })
        .collect()
}

fn unsound_hints(m: &ModuleEx) -> Vec<&'static str> {
    let mut v = Vec::new();
    if crate::pragmas::pragma_on("Strict", m) {
        v.extend(["Eta reduce", "Avoid lambda", "Avoid lambda using `infix`"]);
    }
    if crate::pragmas::pragma_on("RebindableSyntax", m) {
        v.push("Use guards");
    }
    v
}

fn nub_nonempty(xs: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in xs {
        if !x.is_empty() && !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

/// `order`: set the module and declaration, and sort by span (stably).
fn order(module: &str, decl: &[String], mut ideas: Vec<Idea>) -> Vec<Idea> {
    for i in ideas.iter_mut() {
        let mut ms = vec![module.to_string()];
        ms.extend(std::mem::take(&mut i.module));
        i.module = nub_nonempty(ms);
        let mut ds = decl.to_vec();
        ds.extend(std::mem::take(&mut i.decl));
        i.decl = nub_nonempty(ds);
    }
    hs_sort_by(ideas, &|a: &Idea, b: &Idea| compare_ispan(&a.span, &b.span))
}

/// Haskell's `Data.List.sortBy` (a merge sort of ascending and descending
/// runs). It gives the same result as HLint when the comparison is not a
/// total order, as with unhelpful spans.
pub fn hs_sort_by<T>(xs: Vec<T>, cmp: &dyn Fn(&T, &T) -> std::cmp::Ordering) -> Vec<T> {
    use std::cmp::Ordering::Greater;
    use std::collections::VecDeque;
    if xs.len() < 2 {
        return xs;
    }
    // sequences
    let mut runs: Vec<VecDeque<T>> = Vec::new();
    let mut it = xs.into_iter().peekable();
    while let Some(a) = it.next() {
        let Some(b) = it.next() else {
            runs.push(VecDeque::from(vec![a]));
            break;
        };
        if cmp(&a, &b) == Greater {
            // descending: b < a
            let mut run = VecDeque::new();
            run.push_front(a);
            let mut cur = b;
            while let Some(n) = it.peek() {
                if cmp(&cur, n) == Greater {
                    run.push_front(cur);
                    cur = it.next().unwrap();
                } else {
                    break;
                }
            }
            run.push_front(cur);
            runs.push(run);
        } else {
            let mut run = VecDeque::new();
            run.push_back(a);
            let mut cur = b;
            while let Some(n) = it.peek() {
                if cmp(&cur, n) != Greater {
                    run.push_back(cur);
                    cur = it.next().unwrap();
                } else {
                    break;
                }
            }
            run.push_back(cur);
            runs.push(run);
        }
    }
    while runs.len() > 1 {
        let mut next = Vec::with_capacity(runs.len() / 2 + 1);
        let mut r = runs.into_iter();
        while let Some(a) = r.next() {
            match r.next() {
                Some(b) => next.push(hs_merge(a, b, cmp)),
                None => next.push(a),
            }
        }
        runs = next;
    }
    runs.pop().map(|r| r.into_iter().collect()).unwrap_or_default()
}

fn hs_merge<T>(mut a: std::collections::VecDeque<T>, mut b: std::collections::VecDeque<T>, cmp: &dyn Fn(&T, &T) -> std::cmp::Ordering) -> std::collections::VecDeque<T> {
    let mut out = std::collections::VecDeque::with_capacity(a.len() + b.len());
    loop {
        match (a.front(), b.front()) {
            (Some(x), Some(y)) => {
                if cmp(x, y) == std::cmp::Ordering::Greater {
                    out.push_back(b.pop_front().unwrap());
                } else {
                    out.push_back(a.pop_front().unwrap());
                }
            }
            (Some(_), None) => {
                out.extend(a.drain(..));
                break;
            }
            (None, _) => {
                out.extend(b.drain(..));
                break;
            }
        }
    }
    out
}

pub fn compare_ispan(a: &ISpan, b: &ISpan) -> std::cmp::Ordering {
    if !a.is_real() || !b.is_real() {
        return std::cmp::Ordering::Equal;
    }
    (&*a.file, a.sl, a.sc, a.el, a.ec).cmp(&(&*b.file, b.sl, b.sc, b.el, b.ec))
}

/// `mergeBy`: merge two lists, taking from the left on ties.
fn merge_ideas(a: Vec<Idea>, b: Vec<Idea>) -> Vec<Idea> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let mut ai = a.into_iter().peekable();
    let mut bi = b.into_iter().peekable();
    loop {
        match (ai.peek(), bi.peek()) {
            (Some(x), Some(y)) => {
                if compare_ispan(&x.span, &y.span) != std::cmp::Ordering::Greater {
                    out.push(ai.next().unwrap());
                } else {
                    out.push(bi.next().unwrap());
                }
            }
            (Some(_), None) => out.push(ai.next().unwrap()),
            (None, Some(_)) => out.push(bi.next().unwrap()),
            (None, None) => break,
        }
    }
    out
}

/// `classify`
pub fn classify(cls: &[Classify], i: &mut Idea) {
    i.severity = classify_severity(cls, i.severity, &i.hint, &i.module, &i.decl);
}

/// The severity of an idea after the classifications.
pub fn classify_severity(cls: &[Classify], sev: Severity, hint: &str, module: &[String], decl: &[String]) -> Severity {
    let mut sev = sev;
    for c in cls {
        let hint_ok = c.hint.is_empty()
            || c.hint == hint
            || (hint.len() > c.hint.len() && hint.starts_with(c.hint.as_str()) && hint.as_bytes()[c.hint.len()] == b':');
        if hint_ok
            && (c.module.is_empty() || module.iter().any(|m| wildcard_match(&c.module, m)))
            && (c.decl.is_empty() || decl.iter().any(|d| wildcard_match(&c.decl, d)))
        {
            sev = c.severity;
        }
    }
    sev
}

/// `wildcardMatch`: a file pattern match with `.` as the separator.
pub fn wildcard_match(p: &str, m: &str) -> bool {
    if !p.contains('*') {
        // without wildcards, the components must be equal
        let norm = |c: char| if c == '/' { '.' } else { c };
        return p.len() == m.len() && p.chars().map(norm).eq(m.chars().map(norm));
    }
    let ps: Vec<&str> = p.split(['.', '/']).collect();
    let ms: Vec<&str> = m.split(['.', '/']).collect();
    fn go(ps: &[&str], ms: &[&str]) -> bool {
        match ps.first() {
            None => ms.is_empty(),
            Some(&"**") => (0..=ms.len()).any(|k| go(&ps[1..], &ms[k..])),
            Some(p) => !ms.is_empty() && star_match(p.as_bytes(), ms[0].as_bytes()) && go(&ps[1..], &ms[1..]),
        }
    }
    go(&ps, &ms)
}

fn star_match(p: &[u8], s: &[u8]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(b'*') => (0..=s.len()).any(|k| star_match(&p[1..], &s[k..])),
        Some(c) => !s.is_empty() && s[0] == *c && star_match(&p[1..], &s[1..]),
    }
}

// ---------------------------------------------------------------------
// Classification from the source (Config.Haskell)

fn read_pragma(a: &AnnDecl) -> Option<Classify> {
    let name = match &a.provenance {
        AnnProvenance::Value(n) | AnnProvenance::Type(n) => n.node.occ.to_string(),
        AnnProvenance::Module => String::new(),
    };
    fn f(e: &LExpr, name: &str) -> Option<Classify> {
        match &e.node {
            Expr::Lit(Lit::String(_, s)) | Expr::OverLit(OverLit { val: OverLitVal::IsString(_, s) }) => {
                if s.to_lowercase().starts_with("hlint:") {
                    let rest = s.chars().skip(6).collect::<String>();
                    let rest = rest.trim_start();
                    let (a, b) = match rest.find(char::is_whitespace) {
                        Some(i) => (&rest[..i], &rest[i..]),
                        None => (rest, ""),
                    };
                    match get_severity(a) {
                        None => {
                            eprintln!("Error while reading hint file, bad classify pragma");
                            std::process::exit(1)
                        }
                        Some(sev) => Some(Classify { severity: sev, hint: b.trim_start().to_string(), module: String::new(), decl: name.to_string() }),
                    }
                } else {
                    None
                }
            }
            Expr::Par(x) => f(x, name),
            Expr::ExprWithTySig(x, _) => f(x, name),
            _ => None,
        }
    }
    f(&a.expr, &name)
}

/// `commentText`
pub fn comment_text(c: &crate::lexer::Comment) -> &str {
    let s = c.text.as_str();
    let s = s.strip_prefix("{-").or_else(|| s.strip_prefix("--")).unwrap_or(s);
    s.strip_suffix("-}").unwrap_or(s)
}

fn read_comment(m: &ModuleEx, c: &crate::lexer::Comment) -> Vec<Classify> {
    if c.kind != crate::lexer::CommentKind::Block {
        return vec![];
    }
    let x = comment_text(c);
    let (hash, x) = match x.strip_prefix('#') {
        Some(r) => (true, r),
        None => (false, x),
    };
    let x = x.trim();
    let (hlint, x) = word1(x);
    if hlint.to_lowercase() != "hlint" {
        return vec![];
    }
    let bad = || -> ! {
        let h = if hash { "#" } else { "" };
        eprintln!(
            "{}: Error while reading hint file, bad HLINT pragma, expected:\n    {{-{} HLINT <severity> <identifier> \"Hint name\" {}-}}\n{}",
            crate::idea::show_src_span(&m.ispan(c.span)),
            h,
            h,
            c.text
        );
        std::process::exit(1)
    };
    let x = if hash {
        match x.strip_suffix('#') {
            Some(r) => r,
            None => bad(),
        }
    } else {
        x
    };
    let (sev, mut x) = word1(x);
    let sev = match get_severity(sev) {
        Some(s) => s,
        None => bad(),
    };
    let mut things = Vec::new();
    loop {
        let (s, rest) = word1(x);
        if !s.is_empty() && !s.starts_with('"') {
            things.push(if s == "module" { String::new() } else { s.to_string() });
            x = rest;
        } else {
            break;
        }
    }
    let hint = if x.is_empty() {
        String::new()
    } else {
        match read_haskell_string(x) {
            Some(h) => h,
            None => bad(),
        }
    };
    if things.is_empty() {
        things.push(String::new());
    }
    things.into_iter().map(|t| Classify { severity: sev, hint: hint.clone(), module: String::new(), decl: t }).collect()
}

/// `readMaybe :: String -> Maybe String` for a Haskell string literal
/// surrounded by optional whitespace.
pub fn read_haskell_string(s: &str) -> Option<String> {
    let s = s.trim();
    let inner = s.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars().peekable();
    loop {
        let c = chars.next()?;
        match c {
            '"' => break,
            '\\' => {
                let e = chars.next()?;
                match e {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    'r' => out.push('\r'),
                    '&' => {}
                    c if c.is_ascii_digit() => {
                        let mut n = c.to_digit(10)?;
                        while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
                            n = n * 10 + d;
                            chars.next();
                        }
                        out.push(char::from_u32(n)?);
                    }
                    _ => return None,
                }
            }
            c => out.push(c),
        }
    }
    if chars.next().is_some() {
        return None;
    }
    Some(out)
}

// ---------------------------------------------------------------------
// Dispatch

fn module_hints(hints: &Hints, ctx: &Ctx) -> Vec<Idea> {
    let mut out = Vec::new();
    for b in &hints.builtin {
        let slot = 1 + ALL_BUILTINS.iter().position(|x| x == b).unwrap_or(0);
        timed(slot, || match b {
            Builtin::Extensions => out.extend(extensions::extensions_hint(ctx)),
            Builtin::Import => out.extend(import::import_hint(ctx)),
            Builtin::Pragma => out.extend(pragma::pragma_hint(ctx)),
            Builtin::Comment => out.extend(comment::comment_hint(ctx)),
            Builtin::Restrict => out.extend(restrict::restrict_hint(ctx, &hints.restrictions)),
            Builtin::Export => out.extend(export::export_hint(ctx)),
            Builtin::Smell if !hints.smells.is_empty() => out.extend(smell::smell_module_hint(ctx, &hints.smells)),
            _ => {}
        });
    }
    out
}

/// Work shared by every declaration of a module.
pub struct ModEnv {
    pub seen_names: std::collections::HashSet<String>,
    pub rebindable: bool,
    pub numeric_underscores: bool,
    pub overloaded_lists: bool,
    pub strict_data: bool,
    /// A `Strict` LANGUAGE pragma is present.
    pub strict: bool,
    pub noinline: Vec<String>,
}

impl ModEnv {
    fn new(ctx: &Ctx) -> ModEnv {
        let names = crate::pragmas::language_pragma_names(ctx.m);
        let module_exts: Vec<crate::exts::Ext> = names.iter().filter_map(|x| crate::exts::read_extension(x)).collect();
        let has = |e: crate::exts::Ext| ctx.m.configured.contains(&e) || module_exts.contains(&e);
        ModEnv {
            seen_names: naming::seen_names(&ctx.m.module),
            rebindable: crate::pragmas::pragma_on("RebindableSyntax", ctx.m),
            numeric_underscores: has(crate::exts::Ext::NumericUnderscores),
            overloaded_lists: names.iter().any(|x| x == "OverloadedLists"),
            strict: names.iter().any(|x| x == "Strict"),
            noinline: unsafe_::no_inline_names(&ctx.m.module),
            strict_data: names
                .iter()
                .filter(|x| ["StrictData", "NoStrictData", "Strict"].contains(&x.as_str()))
                .last()
                .map(|x| x != "NoStrictData")
                .unwrap_or(false),
        }
    }
}

/// Time spent in each hint, when `HSLINT_HINT_TIMING` is set.
pub static HINT_TIMES: [std::sync::atomic::AtomicU64; 32] = [const { std::sync::atomic::AtomicU64::new(0) }; 32];

pub fn hint_timing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HSLINT_HINT_TIMING").is_some())
}

fn timed<T>(slot: usize, f: impl FnOnce() -> T) -> T {
    if !hint_timing() && !crate::timing::on() {
        return f();
    }
    let t = std::time::Instant::now();
    let r = f();
    HINT_TIMES[slot].fetch_add(t.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
    r
}

/// Add the time spent in each hint to `--timing`'s report.
pub fn record_hint_times() {
    let names: Vec<&str> = std::iter::once("Match apply").chain(ALL_BUILTINS.iter().map(|b| b.name())).collect();
    for (i, n) in names.iter().enumerate() {
        let v = HINT_TIMES[i].load(std::sync::atomic::Ordering::Relaxed);
        if v > 0 {
            crate::timing::record("Hint", n, v as f64 / 1e9);
        }
    }
}

pub fn print_hint_times() {
    let st: Vec<u64> = matching::STATS.iter().map(|x| x.load(std::sync::atomic::Ordering::Relaxed)).collect();
    eprintln!("subjects {} candidates {} names {} subject-time {:.3}s", st[0], st[1], st[2], st[3] as f64 / 1e9);
    let names: Vec<&str> = std::iter::once("Match").chain(ALL_BUILTINS.iter().map(|b| b.name())).collect();
    for (i, n) in names.iter().enumerate() {
        let v = HINT_TIMES[i].load(std::sync::atomic::Ordering::Relaxed);
        if v > 0 {
            eprintln!("{:>12} {:.3}s", n, v as f64 / 1e9);
        }
    }
}

fn decl_hints(hints: &Hints, ctx: &Ctx, env: &ModEnv, d: &LDecl) -> Vec<Idea> {
    let mut out = Vec::new();
    let matcher = if env.rebindable { &hints.rebindable_matcher } else { &hints.matcher };
    out.extend(timed(0, || matcher.find_ideas(ctx, d)));
    for b in &hints.builtin {
        let slot = 1 + ALL_BUILTINS.iter().position(|x| x == b).unwrap_or(0);
        timed(slot, || match b {
            Builtin::Naming => out.extend(naming::naming_hint(ctx, &env.seen_names, d)),
            Builtin::Bracket => out.extend(bracket::bracket_hint(ctx, d)),
            Builtin::Lambda => out.extend(lambda::lambda_hint(ctx, d)),
            Builtin::Stutter => out.extend(stutter::stutter_hint(ctx, d)),
            Builtin::Pattern => out.extend(pattern::pattern_hint(ctx, env, d)),
            Builtin::Monad if !env.rebindable => out.extend(monad::monad_hint(ctx, d)),
            Builtin::List => out.extend(list::list_hint(ctx, env.overloaded_lists, d)),
            Builtin::ListRec => out.extend(listrec::list_rec_hint(ctx, d)),
            Builtin::NewType => out.extend(newtype::newtype_hint(ctx, env.strict_data, d)),
            Builtin::Negation => out.extend(negation::negation_hint(ctx, d)),
            Builtin::Unsafe => out.extend(unsafe_::unsafe_hint(ctx, &env.noinline, d)),
            Builtin::Fixities => out.extend(fixities::fixities_hint(ctx, &hints.fixities, d)),
            Builtin::Smell if !hints.smells.is_empty() => out.extend(smell::smell_hint(ctx, &hints.smells, d)),
            Builtin::NumLiteral if env.numeric_underscores => out.extend(numliteral::num_literal_hint(ctx, d)),
            _ => {}
        });
    }
    out
}

pub fn file_arc(s: &str) -> Arc<str> {
    Arc::from(s)
}
