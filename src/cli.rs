//! Command line handling: a port of HLint's `CmdLine` and `HLint` modules.

use crate::config::{read_config, settings_from_config, Classify, ConfigItem, Setting, Severity, HLINT_YAML};
use crate::cpp::CppOptions;
use crate::exts::{default_extensions, read_extension, Ext, Language};
use crate::fixity::{default_fixities, fixity_info_to_fixity};
use crate::header::BaseFlags;
use crate::hint::{apply_hints, classify, Hints};
use crate::idea::{show_ideas_json, show_refactorings, Idea};
use crate::module::{decode_source, parse_module_ex, CppMode, ParseFailure, ParseFlags};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Cmd {
    pub files: Vec<String>,
    pub hints: Vec<String>,
    pub with_groups: Vec<String>,
    pub threads: usize,
    pub ignore: Vec<String>,
    pub show_all: bool,
    pub ignore_suggestions: bool,
    pub extension: Vec<String>,
    pub language: Vec<String>,
    pub path: Vec<String>,
    pub cpp_define: Vec<String>,
    pub cpp_include: Vec<String>,
    pub cpp_file: Vec<String>,
    pub cpp_simple: bool,
    pub cpp_ansi: bool,
    pub json: bool,
    pub cc: bool,
    pub sarif: bool,
    pub serialise: bool,
    pub no_summary: bool,
    pub only: Vec<String>,
    pub no_exit_code: bool,
    pub timing: bool,
    pub ignore_glob: Vec<String>,
    pub color: Option<String>,
    pub help: bool,
    pub version: bool,
}

const HELP: &str = "hslint-rs: a fast HLint-compatible Haskell linter

Usage: hslint-rs [OPTIONS] FILE/DIR...

  -h --hint=FILE            Hint/ignore file to use
     --with-group=GROUP     Extra hint groups to use
  -j --threads[=INT]        Number of threads to use (default: one for each processor)
  -i --ignore=HINT          Ignore a particular hint
  -s --show                 Show all ignored ideas
     --ignore-suggestions   Ignore suggestions, only show warnings and errors
  -e --extension=EXT        File extensions to search (default hs/lhs)
  -X --language=EXTENSION   Language extensions (Arrows, NoCPP)
  -p --path=ITEM            Directory in which to search for files
     --cpp-define=NAME[=VALUE]  CPP #define
     --cpp-include=DIR      CPP include path
     --cpp-file=FILE        CPP pre-include file
     --cpp-simple           Use a simple CPP (strip # lines)
     --cpp-ansi             Use CPP in ANSI compatibility mode
     --json                 Display hint data as JSON
     --cc                   Display hint data as Code Climate Issues
     --sarif                Display hint data as SARIF
     --serialise            Serialise hint data for consumption by apply-refact
     --no-summary           Do not show summary information
  -o --only=HINT            Specify which hints explicitly
     --no-exit-code         Do not give a negative exit if hints
     --timing               Display timing information
     --ignore-glob=GLOB     Ignore paths matching glob pattern
  -c --colour[=always/never/auto]  Color output
  -? --help                 Display help message
  -V --version              Print version information
";

/// Flags that take a value, with their short names.
const VALUE_FLAGS: &[(&str, Option<char>)] = &[
    ("hint", Some('h')),
    ("with-group", None),
    ("ignore", Some('i')),
    ("extension", Some('e')),
    ("language", Some('X')),
    ("path", Some('p')),
    ("cpp-define", None),
    ("cpp-include", None),
    ("cpp-file", None),
    ("only", Some('o')),
    ("ignore-glob", None),
    ("report", Some('r')),
    ("find", Some('f')),
    ("datadir", None),
    ("refactor-options", None),
    ("with-refactor", None),
];

/// Flags that take an optional value.
const OPT_FLAGS: &[(&str, Option<char>)] = &[("threads", Some('j')), ("colour", Some('c')), ("color", None)];

/// Flags without a value.
const BOOL_FLAGS: &[(&str, Option<char>)] = &[
    ("show", Some('s')),
    ("ignore-suggestions", None),
    ("cpp-simple", None),
    ("cpp-ansi", None),
    ("json", None),
    ("cc", None),
    ("sarif", None),
    ("serialise", None),
    ("no-summary", None),
    ("no-exit-code", None),
    ("timing", None),
    ("cross", None),
    ("default", Some('d')),
    ("git", Some('g')),
    ("refactor", None),
    ("help", Some('?')),
    ("version", Some('V')),
    ("dump-cpp", None),
    ("quiet", Some('q')),
    ("verbose", Some('v')),
];

fn set_value(cmd: &mut Cmd, name: &str, v: String) -> Result<(), String> {
    match name {
        "hint" => cmd.hints.push(v),
        "with-group" => cmd.with_groups.push(v),
        "ignore" => cmd.ignore.push(v),
        "extension" => cmd.extension.push(v),
        "language" => cmd.language.push(v),
        "path" => cmd.path.push(v),
        "cpp-define" => cmd.cpp_define.push(v),
        "cpp-include" => cmd.cpp_include.push(v),
        "cpp-file" => cmd.cpp_file.push(v),
        "only" => cmd.only.push(v),
        "ignore-glob" => cmd.ignore_glob.push(v),
        "threads" => {
            cmd.threads = if v.is_empty() { 0 } else { v.parse().map_err(|_| format!("Could not read as type Int: {:?}", v))? }
        }
        "colour" | "color" => cmd.color = Some(if v.is_empty() { "always".to_string() } else { v }),
        _ => {}
    }
    Ok(())
}

fn set_bool(cmd: &mut Cmd, name: &str) {
    match name {
        "show" => cmd.show_all = true,
        "ignore-suggestions" => cmd.ignore_suggestions = true,
        "cpp-simple" => cmd.cpp_simple = true,
        "cpp-ansi" => cmd.cpp_ansi = true,
        "json" => cmd.json = true,
        "cc" => cmd.cc = true,
        "sarif" => cmd.sarif = true,
        "serialise" => cmd.serialise = true,
        "no-summary" => cmd.no_summary = true,
        "no-exit-code" => cmd.no_exit_code = true,
        "timing" => cmd.timing = true,
        "help" => cmd.help = true,
        "version" => cmd.version = true,
        _ => {}
    }
}

/// Parse command line arguments, as cmdargs does for HLint.
pub fn parse_args(args: &[String]) -> Result<Cmd, String> {
    let mut cmd = Cmd::default();
    let mut i = 0;
    let mut only_files = false;
    while i < args.len() {
        let a = &args[i];
        i += 1;
        if only_files || a == "-" || !a.starts_with('-') {
            cmd.files.push(a.clone());
            continue;
        }
        if a == "--" {
            only_files = true;
            continue;
        }
        if let Some(long) = a.strip_prefix("--") {
            let (name, val) = match long.find('=') {
                Some(k) => (&long[..k], Some(long[k + 1..].to_string())),
                None => (long, None),
            };
            let matches = |flags: &[(&str, Option<char>)]| -> Vec<String> {
                if let Some((n, _)) = flags.iter().find(|(n, _)| *n == name) {
                    return vec![n.to_string()];
                }
                flags.iter().filter(|(n, _)| n.starts_with(name)).map(|(n, _)| n.to_string()).collect()
            };
            let vf = matches(VALUE_FLAGS);
            let of = matches(OPT_FLAGS);
            let bf = matches(BOOL_FLAGS);
            let total = vf.len() + of.len() + bf.len();
            if total == 0 {
                return Err(format!("Unknown flag: --{}", name));
            }
            if total > 1 && !(vf.len() + of.len() + bf.len() == 1) {
                let exact = vf.iter().chain(of.iter()).chain(bf.iter()).any(|n| n == name);
                if !exact {
                    return Err(format!("Ambiguous flag: --{}", name));
                }
            }
            if let Some(n) = vf.first() {
                let v = match val {
                    Some(v) => v,
                    None => {
                        if i >= args.len() {
                            return Err(format!("Flag --{} requires an argument", n));
                        }
                        i += 1;
                        args[i - 1].clone()
                    }
                };
                set_value(&mut cmd, n, v)?;
            } else if let Some(n) = of.first() {
                set_value(&mut cmd, n, val.unwrap_or_default())?;
            } else if let Some(n) = bf.first() {
                if val.is_some() {
                    return Err(format!("Flag --{} does not take an argument", n));
                }
                set_bool(&mut cmd, n);
            }
            continue;
        }
        // short flags
        let rest: Vec<char> = a[1..].chars().collect();
        let mut k = 0;
        while k < rest.len() {
            let c = rest[k];
            k += 1;
            if let Some((n, _)) = VALUE_FLAGS.iter().find(|(_, s)| *s == Some(c)) {
                let mut v: String = rest[k..].iter().collect();
                if let Some(x) = v.strip_prefix('=') {
                    v = x.to_string();
                }
                if v.is_empty() {
                    if i >= args.len() {
                        return Err(format!("Flag -{} requires an argument", c));
                    }
                    v = args[i].clone();
                    i += 1;
                }
                set_value(&mut cmd, n, v)?;
                break;
            } else if let Some((n, _)) = OPT_FLAGS.iter().find(|(_, s)| *s == Some(c)) {
                let mut v: String = rest[k..].iter().collect();
                if let Some(x) = v.strip_prefix('=') {
                    v = x.to_string();
                }
                set_value(&mut cmd, n, v)?;
                break;
            } else if let Some((n, _)) = BOOL_FLAGS.iter().find(|(_, s)| *s == Some(c)) {
                set_bool(&mut cmd, n);
            } else {
                return Err(format!("Unknown flag: -{}", c));
            }
        }
    }
    Ok(cmd)
}

/// `getExtensions`
pub fn get_extensions(args: &[String]) -> Result<(Option<Language>, Vec<Ext>, Vec<Ext>), String> {
    let langs: Vec<Language> = args.iter().filter_map(|a| Language::read(a)).collect();
    let lang = langs.last().copied();
    let mut enabled = match lang {
        None => default_extensions(),
        Some(_) => crate::exts::language_extensions(lang),
    };
    let mut disabled: Vec<Ext> = Vec::new();
    for x in args.iter().filter(|a| Language::read(a).is_none()) {
        if let Some(n) = x.strip_prefix("No").and_then(read_extension) {
            let xs = if n == Ext::TemplateHaskell { vec![Ext::TemplateHaskell, Ext::TemplateHaskellQuotes] } else { vec![n] };
            // `deletes`: remove the first occurrence of each
            let deletes = |ys: &mut Vec<Ext>| {
                for d in &xs {
                    if let Some(p) = ys.iter().position(|e| e == d) {
                        ys.remove(p);
                    }
                }
            };
            deletes(&mut enabled);
            let mut rest = disabled.clone();
            deletes(&mut rest);
            disabled = xs.clone();
            disabled.extend(rest);
        } else if let Some(e) = read_extension(x) {
            if let Some(p) = enabled.iter().position(|y| *y == e) {
                enabled.remove(p);
            }
            enabled.insert(0, e);
            if let Some(p) = disabled.iter().position(|y| *y == e) {
                disabled.remove(p);
            }
        } else if matches!(x.as_str(), "Safe" | "Trustworthy" | "Unsafe") {
        } else {
            return Err(format!("Unknown extension: '{}'", x));
        }
    }
    Ok((lang, enabled, disabled))
}

/// The parse flags for a command (`cmdParseFlags`).
pub fn parse_flags(cmd: &Cmd, settings: &[Setting]) -> Result<ParseFlags, String> {
    let (language, enabled, disabled) = get_extensions(&cmd.language)?;
    let cpp = if cmd.cpp_simple {
        CppMode::Simple
    } else {
        let mut defines = vec![("__HLINT__".to_string(), "1".to_string())];
        for d in &cmd.cpp_define {
            match d.find('=') {
                Some(k) => defines.push((d[..k].to_string(), d[k + 1..].to_string())),
                None => defines.push((d.clone(), String::new())),
            }
        }
        defines.push(("__GLASGOW_HASKELL__".to_string(), "908".to_string()));
        CppMode::Cpphs(CppOptions { defines, includes: cmd.cpp_include.clone(), ansi: cmd.cpp_ansi })
    };
    let mut fixities: Vec<_> = settings
        .iter()
        .filter_map(|s| match s {
            Setting::Infix(f) => Some(fixity_info_to_fixity(f)),
            _ => None,
        })
        .collect();
    fixities.extend(default_fixities());
    Ok(ParseFlags { cpp, base: BaseFlags { language, enabled, disabled }, fixities })
}

/// `cmdHintFiles`: the built-in configuration, then the implicit or
/// explicit ones.
fn hint_files(cmd: &Cmd) -> Result<Vec<(String, Option<String>)>, String> {
    let bad: Vec<&String> = cmd.hints.iter().filter(|h| !Path::new(h).is_file()).collect();
    if !bad.is_empty() {
        let mut msg = "Failed to find requested hint files:".to_string();
        for b in bad {
            msg.push_str(&format!("\n  {}", b));
        }
        return Err(msg);
    }
    let mut out = vec![("data/hlint.yaml".to_string(), Some(HLINT_YAML.to_string()))];
    if cmd.hints.is_empty() {
        let cur = std::env::current_dir().map_err(|e| e.to_string())?;
        let mut candidates: Vec<PathBuf> = cur.ancestors().map(|p| p.join(".hlint.yaml")).collect();
        if let Some(h) = std::env::var_os("HOME") {
            candidates.push(PathBuf::from(h).join(".hlint.yaml"));
        }
        if let Some(f) = candidates.into_iter().find(|p| p.is_file()) {
            out.push((f.to_string_lossy().to_string(), None));
        }
    }
    for h in &cmd.hints {
        out.push((h.clone(), None));
    }
    Ok(out)
}

fn read_settings(files: &[(String, Option<String>)]) -> Result<Vec<Setting>, String> {
    let mut items: Vec<ConfigItem> = Vec::new();
    for (f, src) in files {
        let lower = f.to_lowercase();
        if !(lower.ends_with(".yml") || lower.ends_with(".yaml")) {
            return Err(format!("HLint 2.3 and beyond cannot use Haskell configuration files.\nTried to use: {:?}", f));
        }
        let text = match src {
            Some(s) => s.clone(),
            None => std::fs::read_to_string(f).map_err(|e| format!("{}: {}", f, e))?,
        };
        items.extend(read_config(f, &text)?);
    }
    Ok(settings_from_config(items))
}

/// `readAllSettings`
pub fn read_all_settings(args: &[String], cmd: Cmd) -> Result<(Cmd, Vec<Setting>), String> {
    let mut files = hint_files(&cmd)?;
    for g in &cmd.with_groups {
        files.push(("CommandLine.yaml".to_string(), Some(format!("- group:\n    name: {}\n    enabled: true\n", g))));
    }
    let settings1 = read_settings(&files)?;
    let args2: Vec<String> = settings1
        .iter()
        .filter_map(|s| match s {
            Setting::Argument(a) => Some(a.clone()),
            _ => None,
        })
        .collect();
    let cmd = if args2.is_empty() {
        cmd
    } else {
        let mut all = args2;
        all.extend(args.iter().cloned());
        parse_args(&all)?
    };
    let mut settings = settings1;
    for x in &cmd.ignore {
        settings.push(Setting::Classify(Classify { severity: Severity::Ignore, hint: x.clone(), module: String::new(), decl: String::new() }));
    }
    Ok((cmd, settings))
}

// ---------------------------------------------------------------------
// Files

fn glob_match(p: &str, s: &str) -> bool {
    // FilePattern semantics: `**` matches any number of directories, `*`
    // anything within a directory.
    let ps: Vec<&str> = p.split('/').collect();
    let ss: Vec<&str> = s.split('/').collect();
    fn go(ps: &[&str], ss: &[&str]) -> bool {
        match ps.first() {
            None => ss.is_empty(),
            Some(&"**") => (0..=ss.len()).any(|k| go(&ps[1..], &ss[k..])),
            Some(p) => !ss.is_empty() && star(p.as_bytes(), ss[0].as_bytes()) && go(&ps[1..], &ss[1..]),
        }
    }
    fn star(p: &[u8], s: &[u8]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some(b'*') => (0..=s.len()).any(|k| star(&p[1..], &s[k..])),
            Some(c) => !s.is_empty() && s[0] == *c && star(&p[1..], &s[1..]),
        }
    }
    go(&ps, &ss)
}

fn cleanup(x: &str) -> String {
    x.strip_prefix("./").unwrap_or(x).to_string()
}

fn join(p: &str, f: &str) -> String {
    if p == "." {
        f.to_string()
    } else {
        Path::new(p).join(f).to_string_lossy().to_string()
    }
}

fn list_files_acyclic(enter: &dyn Fn(&str) -> bool, dir: &str, ancestors: &mut Vec<PathBuf>) -> Vec<String> {
    let trimmed = dir.trim_end_matches('/');
    if !enter(if trimmed.is_empty() { dir } else { trimmed }) {
        return vec![];
    }
    let canonical = match std::fs::canonicalize(dir) {
        Ok(c) => c,
        Err(_) => return vec![],
    };
    if ancestors.contains(&canonical) {
        return vec![];
    }
    let mut entries: Vec<String> = match std::fs::read_dir(dir) {
        Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|x| !x.chars().all(|c| c == '.')).collect(),
        Err(_) => vec![],
    };
    entries.sort();
    let paths: Vec<String> = entries.iter().map(|x| Path::new(dir).join(x).to_string_lossy().to_string()).collect();
    let (dirs, files): (Vec<String>, Vec<String>) = paths.into_iter().partition(|p| Path::new(p).is_dir());
    ancestors.push(canonical);
    let mut out = files;
    for d in dirs {
        out.extend(list_files_acyclic(enter, &d, ancestors));
    }
    ancestors.pop();
    out
}

fn resolve_file(cmd: &Cmd, file: &str) -> Result<Vec<String>, String> {
    let ignore = |x: &str| -> bool { !cmd.ignore_glob.is_empty() && cmd.ignore_glob.iter().any(|g| glob_match(g, &cleanup(x))) };
    let exts: Vec<String> = if cmd.extension.is_empty() { vec!["hs".into(), "lhs".into()] } else { cmd.extension.clone() };
    if file == "-" {
        return Ok(vec!["-".to_string()]);
    }
    let paths: Vec<String> = if cmd.path.is_empty() { vec![".".to_string()] } else { cmd.path.clone() };
    for p in &paths {
        let full = join(p, file);
        let pp = Path::new(&full);
        if pp.is_dir() {
            let avoid_dir = |x: &str| -> bool {
                let y = Path::new(x).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                y.starts_with('_') || (y.starts_with('.') && !y.chars().all(|c| c == '.')) || y == "dist" || y == "dist-newstyle" || ignore(x)
            };
            let avoid_file = |x: &str| -> bool {
                let y = Path::new(x).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                y.starts_with('.') || ignore(x)
            };
            let xs = list_files_acyclic(&|x| !avoid_dir(x), &full, &mut Vec::new());
            return Ok(xs
                .into_iter()
                .filter(|x| {
                    let e = Path::new(x).extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    exts.contains(&e) && !avoid_file(x)
                })
                .collect());
        }
        if pp.is_file() {
            return Ok(if ignore(&full) { vec![] } else { vec![full] });
        }
        // a module name
        let is_mod = |x: &str| {
            let mut cs = x.chars();
            matches!(cs.next(), Some(c) if c.is_uppercase()) && cs.all(|c| c.is_alphanumeric() || c == '_')
        };
        let parts: Vec<&str> = file.split('.').filter(|s| !s.is_empty()).collect();
        if !file.chars().any(|c| c.is_whitespace()) && !parts.is_empty() && parts.iter().all(|x| is_mod(x)) {
            let pre = join(p, &parts.join("/"));
            for e in &exts {
                let s = format!("{}.{}", pre, e);
                if Path::new(&s).is_file() {
                    return Ok(vec![s]);
                }
            }
        }
    }
    Err(format!("Couldn't find file: {}", file))
}

// ---------------------------------------------------------------------
// Running

/// `adjustMessage`
/// `cmdUseColour`: `auto` (the default) colours when stdout is a terminal
/// that is not `dumb` and `NO_COLOR` is unset.
fn use_colour(mode: Option<&str>) -> bool {
    use std::io::IsTerminal;
    let no_color = std::env::var_os("NO_COLOR").is_some();
    match mode.map(|m| m.to_ascii_lowercase()) {
        Some(m) if m == "always" => true,
        Some(m) if m == "never" => false,
        _ => {
            let dumb = std::env::var("TERM").is_ok_and(|t| t == "dumb");
            std::io::stdout().is_terminal() && !dumb && !no_color
        }
    }
}

fn adjust_message(x: &str) -> String {
    let body = match x.find("parse error ") {
        Some(k) => &x[k + "parse error ".len()..],
        None => x,
    };
    let body = match body.strip_prefix('(').and_then(|b| b.strip_suffix(')')) {
        Some(b) => b,
        None => body,
    };
    format!("Parse error: {}", body)
}

fn parse_failure_idea(e: ParseFailure, cls: &[Classify]) -> Idea {
    let mut i = Idea {
        module: vec![],
        decl: vec![],
        severity: Severity::Error,
        hint: adjust_message(&e.msg),
        span: crate::idea::ISpan {
            file: std::sync::Arc::from(e.file.as_str()),
            sl: e.loc.line as i64,
            sc: e.loc.col as i64,
            el: e.end.line as i64,
            ec: e.end.col as i64,
        },
        from: e.context,
        to: None,
        notes: vec![],
        refactorings: vec![],
    };
    classify(cls, &mut i);
    i
}

/// Lint one file.
pub fn lint_file(flags: &ParseFlags, settings: &[Setting], hints: &Hints, file: &str) -> Vec<Idea> {
    let bytes = if file == "-" {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut v);
        v
    } else {
        match std::fs::read(file) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{}: {}", file, e);
                std::process::exit(1)
            }
        }
    };
    let src = match decode_source(file, &bytes) {
        Ok(s) => s,
        Err(e) => return vec![parse_failure_idea(e, &hints.classifiers)],
    };
    match parse_module_ex(flags, file, &src) {
        Ok(m) => apply_hints(hints, settings, &m),
        Err(e) => vec![parse_failure_idea(e, &hints.classifiers)],
    }
}

pub fn run(args: Vec<String>) -> i32 {
    let start = std::time::Instant::now();
    let cmd = match parse_args(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if let Some(f) = args.iter().position(|a| a == "--dump-cpp").and_then(|k| args.get(k + 1)) {
        let src = std::fs::read_to_string(f).unwrap_or_default();
        let opts = CppOptions {
            defines: vec![("__HLINT__".into(), "1".into()), ("__GLASGOW_HASKELL__".into(), "908".into())],
            includes: vec![],
            ansi: false,
        };
        match crate::cpp::run_cpp(&opts, f, &src) {
            Ok(r) => print!("{}", r.text),
            Err(e) => eprintln!("{:?}", e.msg),
        }
        return 0;
    }
    if cmd.help {
        print!("{}", HELP);
        return 0;
    }
    if cmd.version {
        println!("hslint-rs v{}, compatible with HLint v3.10", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    if cmd.files.is_empty() {
        print!("{}", HELP);
        return 0;
    }
    let (cmd, settings) = match read_all_settings(&args, cmd) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let flags = match parse_flags(&cmd, &settings) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let mut files = Vec::new();
    for f in &cmd.files {
        match resolve_file(&cmd, f) {
            Ok(xs) => files.extend(xs),
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    }
    if files.is_empty() {
        eprintln!("No files found");
        return 1;
    }
    let mut hints = Hints::new(&settings);
    hints.filter = crate::hint::Filter { show_all: cmd.show_all, ignore_suggestions: cmd.ignore_suggestions, only: cmd.only.clone() };
    let threads = if cmd.threads == 0 { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) } else { cmd.threads };
    let threads = threads.min(files.len()).max(1);
    let filtered: Vec<Severity> = if cmd.show_all {
        vec![]
    } else if cmd.ignore_suggestions {
        vec![Severity::Ignore, Severity::Suggestion]
    } else {
        vec![Severity::Ignore]
    };
    let keep = |i: &Idea| !filtered.contains(&i.severity) && (cmd.only.is_empty() || cmd.only.contains(&i.hint));
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).stack_size(1024 * 1024 * 1024).build().expect("thread pool");
    let results: Vec<Vec<Idea>> = pool.install(|| {
        use rayon::prelude::*;
        let timing = std::env::var_os("HSLINT_FILE_TIMING").is_some();
        files
            .par_iter()
            .map(|f| {
                let t = std::time::Instant::now();
                let r: Vec<Idea> = lint_file(&flags, &settings, &hints, f).into_iter().filter(|i| keep(i)).collect();
                if timing {
                    eprintln!("TIMING {:.3} {}", t.elapsed().as_secs_f64(), f);
                }
                r
            })
            .collect()
    });
    let ideas: Vec<Idea> = results.into_iter().flatten().collect();
    if cmd.json {
        println!("{}", show_ideas_json(&ideas));
    } else if cmd.cc {
        print!("{}", crate::output::show_cc(&ideas));
    } else if cmd.sarif {
        print!("{}", crate::output::show_sarif(&ideas));
    } else if cmd.serialise {
        let parts: Vec<String> = ideas
            .iter()
            .map(|i| format!("({},{})", crate::pretty::ppr::show_string(&i.show_text()), show_refactorings(&i.refactorings)))
            .collect();
        println!("[{}]", parts.join(","));
    } else {
        let colour = use_colour(cmd.color.as_deref());
        let mut out = String::new();
        for i in &ideas {
            out.push_str(&if colour { i.show_ansi() } else { i.show_text() });
            out.push('\n');
        }
        if !cmd.no_summary {
            let errors = ideas.iter().filter(|i| i.severity == Severity::Error).count();
            let hints_n = ideas.len() - errors;
            let fmt = |n: usize, name: &str| if n == 0 { format!("No {}s", name) } else { format!("{} {}{}", n, name, if n == 1 { "" } else { "s" }) };
            if errors > 0 {
                out.push_str(&fmt(errors, "error"));
                out.push('\n');
            }
            if !(errors > 0 && hints_n == 0) {
                out.push_str(&fmt(hints_n, "hint"));
                out.push('\n');
            }
        }
        print!("{}", out);
    }
    if crate::hint::hint_timing() {
        crate::hint::print_hint_times();
    }
    if cmd.timing {
        println!("Took {:.2}s", start.elapsed().as_secs_f64());
    }
    if !cmd.no_exit_code && !ideas.is_empty() {
        1
    } else {
        0
    }
}
