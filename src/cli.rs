//! Command line handling: a port of HLint's `CmdLine` and `HLint` modules.

use crate::cache::CompiledHints;
use crate::config::{read_config, settings_from_config, Classify, ConfigItem, Setting, Severity, HLINT_YAML};
use crate::cpp::CppOptions;
use crate::exts::{default_extensions, read_extension, Ext, Language};
use crate::fixity::{default_fixities, fixity_info_to_fixity, FixityInfo};
use crate::header::BaseFlags;
use crate::hint::{apply_hints, classify, CompiledClassifiers, Hints};
use crate::idea::{show_ideas_json, show_refactorings, Idea};
use crate::module::{CppMode, ParseFailure, ParseFlags};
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
    pub numeric_version: bool,
    pub test: bool,
    pub reports: Vec<String>,
    pub git: bool,
    pub default: bool,
    pub refactor: bool,
    pub refactor_options: String,
    pub with_refactor: String,
    pub quiet: bool,
    pub verbose: bool,
    pub cross: bool,
    pub find: Vec<String>,
    pub generate_md: Vec<String>,
    pub generate_json: Vec<String>,
    pub generate_config: Vec<String>,
    pub ghc_version: Option<String>,
    pub compile_hints: Option<String>,
    pub compiled_hints: Option<String>,
}

const HELP: &str = "hslint: a fast, HLint-compatible Haskell linter (implements HLint v3.11)

hslint [OPTIONS] [FILE/DIR]

Common flags:
  -r --report[=FILE]                       Generate a report in HTML
  -h --hint=FILE                           Hint/ignore file to use
     --with-group=GROUP                    Extra hint groups to use
  -g --git                                 Run on files tracked by git
  -c --color[=always/never/auto] --colour  Color output (requires an ANSI
                                           terminal; 'auto' means on if the
                                           standard output channel can support
                                           ANSI; by itself, selects 'always')
  -j --threads[=INT] --cmdthreads          Number of threads to use (default:
                                           one for each processor, -j1 for one)
  -i --ignore=HINT                         Ignore a particular hint
  -s --show                                Show all ignored ideas
     --ignore-suggestions                  Ignore suggestions, only show
                                           warnings and errors
  -e --extension=EXT                       File extensions to search (default
                                           hs/lhs)
  -X --language=EXTENSION                  Language extensions (Arrows,
                                           NoCPP)
     --cross                               Work between modules
  -f --find=FILE                           Find hints in a Haskell file
     --datadir=DIR                         Override the data directory
                                           (ignored: the data is built in)
  -d --default                             Print a default file to stdout
  -p --path=ITEM                           Directory in which to search for
                                           files
     --cpp-define=NAME[=VALUE]             CPP #define
     --cpp-include=DIR                     CPP include path
     --cpp-file=FILE                       CPP pre-include file
     --cpp-simple                          Use a simple CPP (strip # lines)
     --cpp-ansi                            Use CPP in ANSI compatibility mode
     --ghc-version=VERSION                 Parse as GHC 9.12 (the default, as
                                           HLint 3.11 does) or GHC 9.14
     --compile-hints=FILE                  Compile configured hints to a binary
                                           cache file and exit
     --compiled-hints=FILE                 Load pre-compiled hints from a file
                                           created by --compile-hints
     --json                                Display hint data as JSON
     --cc                                  Display hint data as Code Climate
                                           Issues
     --sarif                               Display hint data as SARIF
     --no-summary                          Do not show summary information
  -o --only=HINT                           Specify which hints explicitly
     --no-exit-code                        Do not give a negative exit if
                                           hints
     --timing                              Display timing information
     --serialise                           Serialise hint data for
                                           consumption by apply-refact
     --refactor                            Automatically invoke `refactor` to
                                           apply hints
     --refactor-options=OPTIONS            Options to pass to the `refactor`
                                           executable
     --with-refactor=ITEM                  Give the path to refactor
     --ignore-glob=ITEM                    Ignore paths matching glob pattern
                                           (e.g. foo/bar/*.hs)
     --generate-summary[=ITEM]             Generate a summary of available
                                           hints, in Markdown format
     --generate-summary-json[=ITEM]        Generate a summary of available
                                           hints, in JSON format
     --generate-config[=LEVEL]             Generate a .hlint.yaml config file
                                           with all hints set to the specified
                                           severity level (default level: warn,
                                           alternatives: ignore, suggest,
                                           error)
  -? --help                                Display help message
  -V --version                             Print version information
     --numeric-version                     Print just the version number of
                                           HLint that is implemented
  -v --verbose                             Loud verbosity
  -q --quiet                               Quiet verbosity

hslint gives hints on how to improve Haskell code, as HLint does.

To check all Haskell files in 'src' and generate a report type:
  hslint src --report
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
    ("find", Some('f')),
    ("datadir", None),
    ("refactor-options", None),
    ("with-refactor", None),
    ("ghc-version", None),
    ("compile-hints", None),
    ("compiled-hints", None),
];

/// Flags that take an optional value.
const OPT_FLAGS: &[(&str, Option<char>)] = &[
    ("threads", Some('j')),
    ("cmdthreads", None),
    ("colour", Some('c')),
    ("color", None),
    ("report", Some('r')),
    ("generate-summary", None),
    ("generate-summary-json", None),
    ("generate-config", None),
];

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
    ("numeric-version", None),
    ("test", None),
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
        "threads" | "cmdthreads" => {
            cmd.threads = if v.is_empty() { 0 } else { v.parse().map_err(|_| format!("Could not read as type Int: {:?}", v))? }
        }
        "colour" | "color" => {
            // cmdargs reads an enumeration by a case-insensitive prefix
            let l = v.to_ascii_lowercase();
            let modes = ["never", "always", "auto"];
            let found: Vec<&str> = if l.is_empty() { vec!["always"] } else { modes.iter().copied().filter(|m| m.starts_with(&l)).collect() };
            match found.as_slice() {
                [m] => cmd.color = Some(m.to_string()),
                _ => return Err(format!("Could not read {:?}, expected one of: never always auto", v)),
            }
        }
        "report" => cmd.reports.push(if v.is_empty() { "report.html".to_string() } else { v }),
        "find" => cmd.find.push(v),
        "generate-summary" => cmd.generate_md.push(if v.is_empty() { "hints.md".to_string() } else { v }),
        "generate-summary-json" => cmd.generate_json.push(if v.is_empty() { "hints.json".to_string() } else { v }),
        "generate-config" => cmd.generate_config.push(if v.is_empty() { "warning".to_string() } else { v }),
        "refactor-options" => cmd.refactor_options = v,
        "with-refactor" => cmd.with_refactor = v,
        "ghc-version" => {
            if crate::ghc::GhcVersion::read(&v).is_none() {
                return Err(format!("Unsupported GHC version {:?}, expected one of: 9.12 9.14", v));
            }
            cmd.ghc_version = Some(v)
        }
        "compile-hints" => cmd.compile_hints = Some(v),
        "compiled-hints" => cmd.compiled_hints = Some(v),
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
        "numeric-version" => cmd.numeric_version = true,
        "test" => cmd.test = true,
        "git" => cmd.git = true,
        "default" => cmd.default = true,
        "refactor" => cmd.refactor = true,
        "quiet" => cmd.quiet = true,
        "verbose" => cmd.verbose = true,
        "cross" => cmd.cross = true,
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
            let mut vf = matches(VALUE_FLAGS);
            let mut of = matches(OPT_FLAGS);
            let mut bf = matches(BOOL_FLAGS);
            // an exact name wins over prefixes of longer names
            if vf.iter().chain(of.iter()).chain(bf.iter()).any(|n| n == name) {
                vf.retain(|n| n == name);
                of.retain(|n| n == name);
                bf.retain(|n| n == name);
            }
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
    let infix: Vec<FixityInfo> = settings
        .iter()
        .filter_map(|s| match s {
            Setting::Infix(f) => Some(f.clone()),
            _ => None,
        })
        .collect();
    parse_flags_with_infix(cmd, &infix)
}

fn parse_flags_with_infix(cmd: &Cmd, infix: &[FixityInfo]) -> Result<ParseFlags, String> {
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
        defines.push(("__GLASGOW_HASKELL__".to_string(), crate::ghc::version().glasgow_haskell().to_string()));
        CppMode::Cpphs(CppOptions { defines, includes: cmd.cpp_include.clone(), pre_include: cmd.cpp_file.clone(), ansi: cmd.cpp_ansi })
    };
    let mut fixities: Vec<_> = infix.iter().map(fixity_info_to_fixity).collect();
    fixities.extend(default_fixities());
    let fixity_table = crate::fixity::FixityTable::new(&fixities);
    Ok(ParseFlags { cpp, base: BaseFlags::new(language, enabled, disabled), fixities, fixity_table })
}

/// `cmdHintFiles`: the built-in configuration, then the implicit or
/// explicit ones.
fn hint_files(cmd: &Cmd) -> Result<Vec<(String, Option<std::borrow::Cow<'static, str>>)>, String> {
    let bad: Vec<&String> = cmd.hints.iter().filter(|h| !Path::new(h).is_file()).collect();
    if !bad.is_empty() {
        let mut msg = "Failed to find requested hint files:\n".to_string();
        for b in bad {
            msg.push_str(&format!("  {}\n", b));
        }
        return Err(user_error(&msg));
    }
    let mut out: Vec<(String, Option<std::borrow::Cow<'static, str>>)> =
        vec![("data/hlint.yaml".to_string(), Some(std::borrow::Cow::Borrowed(HLINT_YAML)))];
    // explicit hint files, or generating a summary, ignore the local ones
    let generating = !cmd.generate_md.is_empty() || !cmd.generate_json.is_empty() || !cmd.generate_config.is_empty();
    if cmd.hints.is_empty() && !generating {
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

fn read_settings(files: &[(String, Option<std::borrow::Cow<'static, str>>)]) -> Result<Vec<Setting>, String> {
    let is_yaml = |f: &str| {
        let lower = f.to_lowercase();
        lower.ends_with(".yml") || lower.ends_with(".yaml")
    };
    let haskell: Vec<String> = files
        .iter()
        .filter(|(f, _)| !is_yaml(f))
        .map(|(f, src)| match src {
            Some(s) => format!("({},Just {})", crate::pretty::ppr::show_string(f), crate::pretty::ppr::show_string(s)),
            None => format!("({},Nothing)", crate::pretty::ppr::show_string(f)),
        })
        .collect();
    if !haskell.is_empty() {
        return Err(format!(
            "hslint: HLint 2.3 and beyond cannot use Haskell configuration files.\nTried to use: [{}]\nConvert it to .yaml file format, following the example at\n  <https://github.com/ndmitchell/hlint/blob/master/data/hlint.yaml>",
            haskell.join(",")
        ));
    }
    if files.len() >= 4 && !crate::timing::on() {
        let nthreads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(files.len()).min(8);
        if nthreads > 1 {
            let next = std::sync::atomic::AtomicUsize::new(0);
            let out: Vec<std::sync::Mutex<Option<Result<Vec<ConfigItem>, String>>>> =
                (0..files.len()).map(|_| std::sync::Mutex::new(None)).collect();
            std::thread::scope(|s| {
                let next_ref = &next;
                let out_ref = &out;
                for _ in 0..nthreads {
                    s.spawn(move || loop {
                        let i = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= files.len() {
                            break;
                        }
                        let (f, src) = &files[i];
                        let r = match src {
                            Some(s) => read_config(f, s.as_ref()).map_err(|e| user_error(&e)),
                            None => match std::fs::read_to_string(f) {
                                Ok(text) => read_config(f, &text).map_err(|e| user_error(&e)),
                                Err(e) => Err(format!("{}: {}", f, e)),
                            },
                        };
                        *out_ref[i].lock().unwrap() = Some(r);
                    });
                }
            });
            let mut items: Vec<ConfigItem> = Vec::new();
            for m in out {
                items.extend(m.into_inner().unwrap().unwrap()?);
            }
            return Ok(settings_from_config(items));
        }
    }
    let mut items: Vec<ConfigItem> = Vec::new();
    for (f, src) in files {
        let owned;
        let text: &str = match src {
            Some(s) => s.as_ref(),
            None => {
                owned = std::fs::read_to_string(f).map_err(|e| format!("{}: {}", f, e))?;
                &owned
            }
        };
        items.extend(crate::timing::timed("Config", f, || read_config(f, text)).map_err(|e| user_error(&e))?);
    }
    Ok(settings_from_config(items))
}

/// Select the GHC version that `--ghc-version` gives, if any. The last
/// occurrence wins, and an argument in a settings file comes before the
/// command line.
fn select_ghc_version(cmd: &Cmd) {
    if let Some(v) = cmd.ghc_version.as_deref().and_then(crate::ghc::GhcVersion::read) {
        crate::ghc::set_version(v);
    }
}

/// `readAllSettings`
pub fn read_all_settings(args: &[String], cmd: Cmd) -> Result<(Cmd, Vec<Setting>), String> {
    let mut files = hint_files(&cmd)?;
    for g in &cmd.with_groups {
        files.push(("CommandLine.yaml".to_string(), Some(std::borrow::Cow::Owned(format!("- group:\n    name: {}\n    enabled: true\n", g)))));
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
        add_git_files(parse_args(&all)?)?
    };
    // a GHC version from the settings files: read them again, so that their
    // rules are parsed as the files to lint are
    let before = crate::ghc::version();
    select_ghc_version(&cmd);
    let mut settings = if crate::ghc::version() != before { read_settings(&files)? } else { settings1 };
    if !cmd.find.is_empty() {
        let flags = parse_flags(&cmd, &[])?;
        for f in &cmd.find {
            settings.extend(crate::compute::compute_settings(&flags, f).1);
        }
    }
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

#[cfg(unix)]
type DirId = (u64, u64);
#[cfg(not(unix))]
type DirId = PathBuf;

#[cfg(unix)]
fn dir_id(dir: &str) -> Option<DirId> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(dir).ok()?;
    Some((m.dev(), m.ino()))
}

#[cfg(not(unix))]
fn dir_id(dir: &str) -> Option<DirId> {
    std::fs::canonicalize(dir).ok()
}

fn avoid_dir_name(name: &str) -> bool {
    name.starts_with('_') || (name.starts_with('.') && !name.bytes().all(|b| b == b'.')) || name == "dist" || name == "dist-newstyle"
}

fn has_matching_ext(name: &str, exts: &[String]) -> bool {
    let Some(dot) = name.rfind('.') else { return false };
    if dot == 0 {
        return false;
    }
    let ext = &name[dot + 1..];
    exts.iter().any(|e| e == ext)
}

fn join_dir(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        let mut s = String::with_capacity(dir.len() + name.len());
        s.push_str(dir);
        s.push_str(name);
        s
    } else {
        let mut s = String::with_capacity(dir.len() + 1 + name.len());
        s.push_str(dir);
        s.push('/');
        s.push_str(name);
        s
    }
}

fn walk_dir_acyclic(
    dir: &str,
    exts: &[String],
    ignore_globs: &[String],
    ancestors: &[DirId],
    par_depth: usize,
    is_symlink_or_root: bool,
) -> Vec<String> {
    let trimmed = dir.trim_end_matches('/');
    let check_path = if trimmed.is_empty() { dir } else { trimmed };
    let base_name = Path::new(check_path).file_name().map(|s| s.to_string_lossy()).unwrap_or_default();
    if avoid_dir_name(&base_name)
        || (!ignore_globs.is_empty() && ignore_globs.iter().any(|g| glob_match(g, check_path.strip_prefix("./").unwrap_or(check_path))))
    {
        return vec![];
    }
    // Only stat for symlink cycle detection on the root or symlinked dirs;
    // regular directories (`DT_DIR` from `readdir`) cannot form cycles on Unix.
    let id = if is_symlink_or_root {
        let Some(id) = dir_id(dir) else { return vec![] };
        if ancestors.contains(&id) {
            return vec![];
        }
        Some(id)
    } else {
        None
    };
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut dirs: Vec<(String, bool)> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    for entry in rd.flatten() {
        let fname = entry.file_name();
        let Some(name) = fname.to_str() else {
            let lossy = fname.to_string_lossy();
            if lossy.bytes().all(|b| b == b'.') {
                continue;
            }
            let p = join_dir(dir, &lossy);
            if Path::new(&p).is_dir() {
                dirs.push((p, true));
            } else if !lossy.starts_with('.') && has_matching_ext(&lossy, exts) {
                if ignore_globs.is_empty() || !ignore_globs.iter().any(|g| glob_match(g, p.strip_prefix("./").unwrap_or(&p))) {
                    files.push(p);
                }
            }
            continue;
        };
        if name.bytes().all(|b| b == b'.') {
            continue;
        }
        let is_dir = match entry.file_type() {
            Ok(ft) if ft.is_dir() => true,
            Ok(ft) if ft.is_file() => false,
            _ => {
                // Symlink or unknown: only stat if it's not an ignored dir name
                let p = join_dir(dir, name);
                if Path::new(&p).is_dir() {
                    if !avoid_dir_name(name) {
                        dirs.push((p, true));
                    }
                    continue;
                }
                false
            }
        };
        if is_dir {
            if !avoid_dir_name(name) {
                dirs.push((join_dir(dir, name), false));
            }
        } else if !name.starts_with('.') && has_matching_ext(name, exts) {
            let p = join_dir(dir, name);
            if ignore_globs.is_empty() || !ignore_globs.iter().any(|g| glob_match(g, p.strip_prefix("./").unwrap_or(&p))) {
                files.push(p);
            }
        }
    }
    files.sort_unstable();
    dirs.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    if dirs.is_empty() {
        return files;
    }
    let next_anc_owned;
    let next_anc: &[DirId] = if let Some(id) = id {
        let mut v = Vec::with_capacity(ancestors.len() + 1);
        v.extend_from_slice(ancestors);
        v.push(id);
        next_anc_owned = v;
        &next_anc_owned
    } else {
        ancestors
    };
    if par_depth > 0 && dirs.len() > 1 {
        use rayon::prelude::*;
        let sub: Vec<Vec<String>> = dirs
            .par_iter()
            .map(|(d, is_sym)| walk_dir_acyclic(d, exts, ignore_globs, next_anc, par_depth - 1, *is_sym))
            .collect();
        for s in sub {
            files.extend(s);
        }
    } else {
        for (d, is_sym) in dirs {
            files.extend(walk_dir_acyclic(&d, exts, ignore_globs, next_anc, 0, is_sym));
        }
    }
    files
}

/// Walk a directory and lint its files concurrently via `rayon::join`,
/// preserving the exact `(sorted files, sorted subdirs)` output order while
/// overlapping directory traversal with file reading, parsing, and linting.
fn walk_and_lint_dir<F>(
    dir: &str,
    exts: &[String],
    ignore_globs: &[String],
    ancestors: &[DirId],
    is_symlink_or_root: bool,
    run_one: &F,
) -> (Vec<Idea>, usize)
where
    F: Fn(&String) -> (Vec<Idea>, bool) + Sync,
{
    let trimmed = dir.trim_end_matches('/');
    let check_path = if trimmed.is_empty() { dir } else { trimmed };
    let base_name = Path::new(check_path).file_name().map(|s| s.to_string_lossy()).unwrap_or_default();
    if avoid_dir_name(&base_name)
        || (!ignore_globs.is_empty() && ignore_globs.iter().any(|g| glob_match(g, check_path.strip_prefix("./").unwrap_or(check_path))))
    {
        return (Vec::new(), 0);
    }
    let id = if is_symlink_or_root {
        let Some(id) = dir_id(dir) else { return (Vec::new(), 0) };
        if ancestors.contains(&id) {
            return (Vec::new(), 0);
        }
        Some(id)
    } else {
        None
    };
    let Ok(rd) = std::fs::read_dir(dir) else { return (Vec::new(), 0) };
    let mut dirs: Vec<(String, bool)> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    for entry in rd.flatten() {
        let fname = entry.file_name();
        let Some(name) = fname.to_str() else {
            let lossy = fname.to_string_lossy();
            if lossy.bytes().all(|b| b == b'.') {
                continue;
            }
            let p = join_dir(dir, &lossy);
            if Path::new(&p).is_dir() {
                dirs.push((p, true));
            } else if !lossy.starts_with('.') && has_matching_ext(&lossy, exts) {
                if ignore_globs.is_empty() || !ignore_globs.iter().any(|g| glob_match(g, p.strip_prefix("./").unwrap_or(&p))) {
                    files.push(p);
                }
            }
            continue;
        };
        if name.bytes().all(|b| b == b'.') {
            continue;
        }
        let is_dir = match entry.file_type() {
            Ok(ft) if ft.is_dir() => true,
            Ok(ft) if ft.is_file() => false,
            _ => {
                let p = join_dir(dir, name);
                if Path::new(&p).is_dir() {
                    if !avoid_dir_name(name) {
                        dirs.push((p, true));
                    }
                    continue;
                }
                false
            }
        };
        if is_dir {
            if !avoid_dir_name(name) {
                dirs.push((join_dir(dir, name), false));
            }
        } else if !name.starts_with('.') && has_matching_ext(name, exts) {
            let p = join_dir(dir, name);
            if ignore_globs.is_empty() || !ignore_globs.iter().any(|g| glob_match(g, p.strip_prefix("./").unwrap_or(&p))) {
                files.push(p);
            }
        }
    }
    files.sort_unstable();
    dirs.sort_unstable_by(|a, b| a.0.cmp(&b.0));

    let next_anc_owned;
    let next_anc: &[DirId] = if let Some(id) = id {
        let mut v = Vec::with_capacity(ancestors.len() + 1);
        v.extend_from_slice(ancestors);
        v.push(id);
        next_anc_owned = v;
        &next_anc_owned
    } else {
        ancestors
    };

    use rayon::prelude::*;
    let file_count = files.len();
    let (file_res, dir_res) = rayon::join(
        || -> Vec<(Vec<Idea>, bool)> {
            if files.len() <= 1 {
                files.iter().map(run_one).collect()
            } else {
                files.par_iter().map(run_one).collect()
            }
        },
        || -> Vec<(Vec<Idea>, usize)> {
            if dirs.len() <= 1 {
                dirs.iter().map(|(d, is_sym)| walk_and_lint_dir(d, exts, ignore_globs, next_anc, *is_sym, run_one)).collect()
            } else {
                dirs.par_iter().map(|(d, is_sym)| walk_and_lint_dir(d, exts, ignore_globs, next_anc, *is_sym, run_one)).collect()
            }
        },
    );

    let mut ideas = Vec::new();
    let mut total_files = file_count;
    for (r, _) in file_res {
        ideas.extend(r);
    }
    for (sub_ideas, sub_count) in dir_res {
        ideas.extend(sub_ideas);
        total_files += sub_count;
    }
    (ideas, total_files)
}

fn resolve_and_lint_item<F>(cmd: &Cmd, file: &str, exts: &[String], run_one: &F) -> Result<(Vec<Idea>, usize), String>
where
    F: Fn(&String) -> (Vec<Idea>, bool) + Sync,
{
    let ignore = |x: &str| -> bool { !cmd.ignore_glob.is_empty() && cmd.ignore_glob.iter().any(|g| glob_match(g, &cleanup(x))) };
    if file == "-" {
        let s = "-".to_string();
        return Ok((run_one(&s).0, 1));
    }
    let paths: Vec<String> = if cmd.path.is_empty() { vec![".".to_string()] } else { cmd.path.clone() };
    for p in &paths {
        let full = join(p, file);
        let pp = Path::new(&full);
        if pp.is_dir() {
            return Ok(walk_and_lint_dir(&full, exts, &cmd.ignore_glob, &[], true, run_one));
        }
        if pp.is_file() {
            return Ok(if ignore(&full) { (Vec::new(), 0) } else { (run_one(&full).0, 1) });
        }
        let is_mod = |x: &str| {
            let mut cs = x.chars();
            matches!(cs.next(), Some(c) if c.is_uppercase()) && cs.all(|c| c.is_alphanumeric() || c == '_')
        };
        let parts: Vec<&str> = file.split('.').filter(|s| !s.is_empty()).collect();
        if !file.chars().any(|c| c.is_whitespace()) && !parts.is_empty() && parts.iter().all(|x| is_mod(x)) {
            let pre = join(p, &parts.join("/"));
            for e in exts {
                let s = format!("{}.{}", pre, e);
                if Path::new(&s).is_file() {
                    return Ok((run_one(&s).0, 1));
                }
            }
        }
    }
    Err(format!("Couldn't find file: {}", file))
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
        if let Ok(meta) = std::fs::metadata(&full) {
            if meta.is_dir() {
                let par_depth = if cmd.threads == 1 { 0 } else { 5 };
                return Ok(walk_dir_acyclic(&full, &exts, &cmd.ignore_glob, &[], par_depth, true));
            }
            if meta.is_file() {
                return Ok(if ignore(&full) { vec![] } else { vec![full] });
            }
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
/// An error raised with `fail` in HLint's IO code, as GHC prints it.
fn user_error(msg: &str) -> String {
    format!("hslint: user error ({})", msg)
}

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

thread_local! {
    static FILE_READ_BUF: std::cell::RefCell<Vec<u8>> = std::cell::RefCell::new(Vec::with_capacity(32 * 1024));
}

fn read_file_into(file: &str, buf: &mut Vec<u8>) -> std::io::Result<()> {
    use std::io::Read;
    buf.clear();
    if file == "-" {
        std::io::stdin().read_to_end(buf)?;
        return Ok(());
    }
    let mut f = std::fs::File::open(file)?;
    if let Ok(meta) = f.metadata() {
        if meta.is_file() {
            let len = meta.len() as usize;
            if len == 0 {
                return Ok(());
            }
            buf.resize(len, 0);
            // Single exact read avoids the trailing EOF `read()` syscall.
            match f.read_exact(buf) {
                Ok(()) => return Ok(()),
                Err(_) => {
                    // File grew/shrank concurrently: fall back to standard read_to_end.
                    buf.clear();
                    f = std::fs::File::open(file)?;
                }
            }
        }
    }
    f.read_to_end(buf)?;
    Ok(())
}

/// Lint a file: its ideas, and whether it failed to parse.
pub fn lint_file(flags: &ParseFlags, hints: &Hints, file: &str) -> (Vec<Idea>, bool) {
    FILE_READ_BUF.with(|cell| {
        let mut buf = cell.borrow_mut();
        if let Err(e) = read_file_into(file, &mut buf) {
            eprintln!("{}: {}", file, e);
            std::process::exit(1)
        }
        let src = match std::str::from_utf8(&buf) {
            Ok(s) => s,
            Err(_) => {
                let e = crate::module::invalid_utf8_failure(file, &buf);
                return (vec![parse_failure_idea(e, &hints.classifiers.all)], true);
            }
        };
        let parsed = crate::timing::timed("Parse", file, || crate::module::parse_module_ex(flags, file, src));
        // Release huge buffers (> 256 KiB) after rare giant files so worker threads stay lean.
        if buf.capacity() > 256 * 1024 {
            *buf = Vec::with_capacity(32 * 1024);
        }
        match parsed {
            Ok(m) => (crate::timing::timed("Execute hints", file, || apply_hints(hints, &m)), false),
            Err(e) if e.fatal => {
                eprintln!("hslint: {}", e.msg);
                std::process::exit(1)
            }
            Err(e) => (vec![parse_failure_idea(e, &hints.classifiers.all)], true),
        }
    })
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
    select_ghc_version(&cmd);
    if cmd.verbose {
        crate::timing::enable_loud();
    }
    if cmd.timing || cmd.verbose {
        crate::timing::enable();
        crate::timing::timed("Initialise", "global flags", || ());
    }
    if let Some(f) = args.iter().position(|a| a == "--dump-cpp").and_then(|k| args.get(k + 1)) {
        let src = std::fs::read_to_string(f).unwrap_or_default();
        let opts = CppOptions {
            defines: vec![("__HLINT__".into(), "1".into()), ("__GLASGOW_HASKELL__".into(), crate::ghc::version().glasgow_haskell().into())],
            includes: vec![],
            pre_include: vec![],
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
        println!("hslint v{}, implementing HLint v{}", env!("CARGO_PKG_VERSION"), crate::output::HLINT_VERSION);
        return 0;
    }
    if cmd.numeric_version {
        println!("{}", crate::output::HLINT_VERSION);
        return 0;
    }
    if cmd.test {
        eprintln!("hslint: --test (HLint's own test suite) is not supported");
        return 1;
    }
    let cmd = match add_git_files(cmd) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("hslint: {}", e);
            return 1;
        }
    };
    if let Some(out_path) = cmd.compile_hints.clone() {
        return compile_hints(&args, cmd, &out_path);
    }
    if cmd.default {
        return print_default(&args, cmd);
    }
    if !cmd.generate_md.is_empty() || !cmd.generate_json.is_empty() || !cmd.generate_config.is_empty() {
        return generate(&args, cmd);
    }
    if cmd.files.is_empty() && !cmd.find.is_empty() {
        return print_found_hints(&cmd);
    }
    if cmd.files.is_empty() {
        print!("{}", HELP);
        return 0;
    }
    let (cmd, ideas, stdin_tmp) = match lint(&args, &cmd) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    struct RmGuard(Option<PathBuf>);
    impl Drop for RmGuard {
        fn drop(&mut self) {
            if let Some(p) = &self.0 {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    let _stdin_guard = RmGuard(stdin_tmp);
    if cmd.json {
        println!("{}", show_ideas_json(&ideas));
    } else if cmd.cc {
        print!("{}", crate::output::show_cc(&ideas));
    } else if cmd.sarif {
        print!("{}", crate::output::show_sarif(&ideas));
    } else if cmd.serialise {
        println!("{}", serialise(&ideas));
    } else if cmd.refactor {
        if let Err(code) = refactor(&cmd, &ideas) {
            return code;
        }
    } else {
        let colour = use_colour(cmd.color.as_deref());
        let mut out = String::new();
        if !cmd.quiet {
            for i in &ideas {
                out.push_str(&if colour { i.show_ansi() } else { i.show_text() });
                out.push('\n');
            }
        }
        for r in &cmd.reports {
            if !cmd.quiet {
                out.push_str(&format!("Writing report to {} ...\n", r));
            }
            if let Err(e) = std::fs::write(r, crate::report::report(&ideas)) {
                print!("{}", out);
                eprintln!("hslint: {}: {}", r, e);
                return 1;
            }
        }
        if !cmd.no_summary && !cmd.quiet {
            out.push_str(&summary(&ideas));
        }
        print!("{}", out);
    }
    if crate::hint::hint_timing() {
        crate::hint::print_hint_times();
    }
    if cmd.timing {
        crate::hint::record_hint_times();
        print!("{}", crate::timing::report());
        println!("Took {}", crate::timing::show_duration(start.elapsed().as_secs_f64()));
    }
    if INTERNAL_ERROR.load(std::sync::atomic::Ordering::Relaxed) || (!cmd.no_exit_code && !ideas.is_empty()) {
        1
    } else {
        0
    }
}

/// The summary lines: the number of errors and hints.
fn summary(ideas: &[Idea]) -> String {
    let errors = ideas.iter().filter(|i| i.severity == Severity::Error).count();
    let hints_n = ideas.len() - errors;
    let fmt = |n: usize, name: &str| if n == 0 { format!("No {}s\n", name) } else { format!("{} {}{}\n", n, name, if n == 1 { "" } else { "s" }) };
    let mut out = String::new();
    if errors > 0 {
        out.push_str(&fmt(errors, "error"));
    }
    if !(errors > 0 && hints_n == 0) {
        out.push_str(&fmt(hints_n, "hint"));
    }
    out
}

/// The `--serialise` output: each idea shown, with its refactorings.
fn serialise(ideas: &[Idea]) -> String {
    let parts: Vec<String> =
        ideas.iter().map(|i| format!("({},{})", crate::pretty::ppr::show_string(&i.show_text()), show_refactorings(&i.refactorings))).collect();
    format!("[{}]", parts.join(","))
}

/// `--git`: add the files git tracks (or does not ignore) with the
/// extensions being searched.
fn add_git_files(mut cmd: Cmd) -> Result<Cmd, String> {
    if !cmd.git {
        return Ok(cmd);
    }
    let exts: Vec<String> = if cmd.extension.is_empty() { vec!["hs".into(), "lhs".into()] } else { cmd.extension.clone() };
    let mut args = vec!["ls-files".to_string(), "--cached".into(), "--others".into(), "--exclude-standard".into()];
    args.extend(exts.iter().map(|e| format!("*.{}", e)));
    let out = std::process::Command::new("git").args(&args).output().map_err(|_| "Could not find git".to_string())?;
    if !out.status.success() {
        return Err(format!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    cmd.files.extend(String::from_utf8_lossy(&out.stdout).lines().map(|l| l.to_string()));
    Ok(cmd)
}

/// Set when linting a file panicked.
static INTERNAL_ERROR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `--compile-hints=FILE`: parse all configured YAML hints and write a binary
/// cache file for reuse with `--compiled-hints=FILE`.
fn compile_hints(args: &[String], cmd: Cmd, out_path: &str) -> i32 {
    if cmd.compiled_hints.is_some() {
        eprintln!("hslint: --compile-hints cannot be combined with --compiled-hints");
        return 1;
    }
    let run = || -> Result<(), String> {
        let (_cmd, settings) = read_all_settings(args, cmd)?;
        let arguments: Vec<String> = settings
            .iter()
            .filter_map(|s| match s {
                Setting::Argument(a) => Some(a.clone()),
                _ => None,
            })
            .collect();
        let infix: Vec<FixityInfo> = settings
            .iter()
            .filter_map(|s| match s {
                Setting::Infix(f) => Some(f.clone()),
                _ => None,
            })
            .collect();
        let hints = Hints::new(&settings);
        let compiled = CompiledHints {
            arguments,
            ghc_version: crate::ghc::version(),
            infix,
            hints,
        };
        compiled.save(Path::new(out_path))
    };
    match run() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

/// Lint the files of a command, returning the command after the settings
/// files' arguments are applied, and the ideas to show.
fn lint(args: &[String], cmd: &Cmd) -> Result<(Cmd, Vec<Idea>, Option<PathBuf>), String> {
    let (cmd, flags, mut hints) = if let Some(cache_path) = cmd.compiled_hints.clone() {
        if !cmd.hints.is_empty() || !cmd.with_groups.is_empty() || !cmd.find.is_empty() {
            return Err("hslint: --compiled-hints cannot be combined with --hint, --with-group, or --find".to_string());
        }
        let mut compiled = crate::timing::timed("Config", &cache_path, || CompiledHints::load(Path::new(&cache_path)))?;
        let cli_ignores = cmd.ignore.clone();
        let cmd = if compiled.arguments.is_empty() {
            cmd.clone()
        } else {
            let mut all = compiled.arguments.clone();
            all.extend(args.iter().cloned());
            add_git_files(parse_args(&all)?)?
        };
        if let Some(requested) = cmd.ghc_version.as_deref().and_then(crate::ghc::GhcVersion::read) {
            if requested != compiled.ghc_version {
                return Err(format!(
                    "hslint: compiled hints file '{}' was built for GHC {} but --ghc-version={} was requested; regenerate it with --ghc-version={}",
                    cache_path,
                    compiled.ghc_version.name(),
                    requested.name(),
                    requested.name(),
                ));
            }
        }
        crate::ghc::set_version(compiled.ghc_version);
        if !cli_ignores.is_empty() {
            let mut all = compiled.hints.classifiers.all;
            for x in cli_ignores {
                all.push(Classify { severity: Severity::Ignore, hint: x, module: String::new(), decl: String::new() });
            }
            compiled.hints.classifiers = CompiledClassifiers::new(all);
        }
        let flags = parse_flags_with_infix(&cmd, &compiled.infix)?;
        (cmd, flags, compiled.hints)
    } else {
        let (cmd, settings) = read_all_settings(args, cmd.clone())?;
        let flags = parse_flags(&cmd, &settings)?;
        let hints = Hints::new(&settings);
        (cmd, flags, hints)
    };
    // `hlint lint FILE` is the old multi-mode command line, unless there is
    // a `lint` directory
    let given: &[String] = if cmd.files.first().is_some_and(|f| f == "lint") && !Path::new("lint").is_dir() { &cmd.files[1..] } else { &cmd.files };
    const WORKER_STACK_SIZE: usize = 256 * 1024 * 1024;
    let max_threads = if cmd.threads == 0 { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) } else { cmd.threads }.max(1);
    hints.filter = crate::hint::Filter { show_all: cmd.show_all, ignore_suggestions: cmd.ignore_suggestions, only: cmd.only.clone() };
    let filtered: Vec<Severity> = if cmd.show_all {
        vec![]
    } else if cmd.ignore_suggestions {
        vec![Severity::Ignore, Severity::Suggestion]
    } else {
        vec![Severity::Ignore]
    };
    let keep = |i: &Idea| !filtered.contains(&i.severity) && (cmd.only.is_empty() || cmd.only.contains(&i.hint));
    let timing = std::env::var_os("HSLINT_FILE_TIMING").is_some();
    let run_one = |f: &String| -> (Vec<Idea>, bool) {
        let t = std::time::Instant::now();
        // a bug on one file should not stop the others being linted
        let linted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lint_file(&flags, &hints, f)));
        let (r, failed) = match linted {
            Ok(x) => x,
            Err(_) => {
                eprintln!("hslint: internal error while linting {}; please report it", f);
                INTERNAL_ERROR.store(true, std::sync::atomic::Ordering::Relaxed);
                (Vec::new(), false)
            }
        };
        let r: Vec<Idea> = r.into_iter().filter(|i| keep(i)).collect();
        if timing {
            eprintln!("TIMING {:.3} {}", t.elapsed().as_secs_f64(), f);
        }
        (r, failed)
    };
    // Avoid spinning up a rayon thread pool for small explicit file lists (the
    // common case in single-file / Buck2 / pre-commit invocations), while still
    // parallelizing large `--git` / explicit file lists and directory walks.
    let has_dir = max_threads > 1 && given.len() <= 64 && given.iter().any(|f| f != "-" && Path::new(f).is_dir());
    let use_par_resolve = max_threads > 1 && (has_dir || given.len() > 64);
    // Fast fused walk-and-lint path when linting directories without `--refactor`
    // or `--cross`: overlaps directory traversal with file reading and linting
    // while preserving exact deterministic output order.
    if has_dir && !cmd.refactor && !cmd.cross {
        let _ = hints.precomp();
        let exts: Vec<String> = if cmd.extension.is_empty() { vec!["hs".into(), "lhs".into()] } else { cmd.extension.clone() };
        let pool = rayon::ThreadPoolBuilder::new().num_threads(max_threads).stack_size(WORKER_STACK_SIZE).build().expect("thread pool");
        let res: Result<Vec<(Vec<Idea>, usize)>, String> = pool.install(|| {
            use rayon::prelude::*;
            given.par_iter().map(|f| resolve_and_lint_item(&cmd, f, &exts, &run_one)).collect()
        });
        let mut ideas = Vec::new();
        let mut total_files = 0usize;
        for (xs, n) in res? {
            ideas.extend(xs);
            total_files += n;
        }
        if total_files == 0 {
            return Err("No files found".to_string());
        }
        return Ok((cmd, ideas, None));
    }
    let mut dir_pool: Option<rayon::ThreadPool> = None;
    let mut files = Vec::new();
    if use_par_resolve {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(max_threads).stack_size(WORKER_STACK_SIZE).build().expect("thread pool");
        let res: Result<Vec<Vec<String>>, String> = pool.install(|| {
            use rayon::prelude::*;
            given.par_iter().map(|f| resolve_file(&cmd, f)).collect()
        });
        for xs in res? {
            files.extend(xs);
        }
        dir_pool = Some(pool);
    } else {
        for f in given {
            files.extend(resolve_file(&cmd, f)?);
        }
    }
    if files.is_empty() {
        return Err("No files found".to_string());
    }
    // When `--refactor` is given with `-` (stdin), write stdin to a temporary
    // file so both linting and `refactor` operate on a real path, as HLint does.
    let mut stdin_tmp: Option<PathBuf> = None;
    if cmd.refactor && files.iter().any(|f| f == "-") {
        let mut buf = Vec::new();
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut buf);
        let tmp = std::env::temp_dir().join(format!("hslint-stdin-{}.hs", std::process::id()));
        std::fs::write(&tmp, &buf).map_err(|e| format!("{}: {}", tmp.display(), e))?;
        let tmp_str = tmp.to_string_lossy().to_string();
        for f in &mut files {
            if f == "-" {
                *f = tmp_str.clone();
            }
        }
        stdin_tmp = Some(tmp);
    }
    let lint_threads = max_threads.min(files.len()).max(1);
    let results: Vec<(Vec<Idea>, bool)> = if lint_threads <= 1 {
        // Run on a single worker thread with a large stack so deeply nested
        // ASTs do not overflow the OS default main-thread stack, without
        // spawning a full rayon pool.
        std::thread::scope(|s| {
            std::thread::Builder::new()
                .stack_size(WORKER_STACK_SIZE)
                .spawn_scoped(s, || files.iter().map(run_one).collect())
                .expect("worker thread")
                .join()
                .expect("worker thread panicked")
        })
    } else {
        let pool = match dir_pool {
            Some(p) if lint_threads == max_threads => p,
            _ => rayon::ThreadPoolBuilder::new().num_threads(lint_threads).stack_size(WORKER_STACK_SIZE).build().expect("thread pool"),
        };
        pool.install(|| {
            use rayon::prelude::*;
            files.par_iter().map(run_one).collect()
        })
    };
    let mut cmd = cmd;
    cmd.files = files;
    // `--cross` lints the modules together, after reporting every file
    // that failed to parse
    let ideas = if cmd.cross {
        let (failed, parsed): (Vec<_>, Vec<_>) = results.into_iter().partition(|r| r.1);
        failed.into_iter().chain(parsed).flat_map(|r| r.0).collect()
    } else {
        results.into_iter().flat_map(|r| r.0).collect()
    };
    Ok((cmd, ideas, stdin_tmp))
}

/// `--generate-summary`, `--generate-summary-json` and `--generate-config`.
fn generate(args: &[String], cmd: Cmd) -> i32 {
    let run = || -> Result<(), String> {
        let (cmd, settings) = read_all_settings(args, cmd)?;
        let flags = parse_flags(&cmd, &[])?;
        let write = |file: &str, s: String| std::fs::write(file, s).map_err(|e| format!("{}: {}", file, e));
        if !cmd.generate_md.is_empty() {
            for f in &cmd.generate_md {
                if !cmd.quiet {
                    println!("Writing Markdown summary to {} ...", f);
                }
                write(f, crate::summary::md_summary(&flags, &settings))?;
            }
        } else if !cmd.generate_json.is_empty() {
            for f in &cmd.generate_json {
                if !cmd.quiet {
                    println!("Writing JSON summary to {} ...", f);
                }
                write(f, crate::summary::json_summary(&flags, &settings))?;
            }
        } else {
            for level in &cmd.generate_config {
                let l = level.to_ascii_lowercase();
                let severity = [Severity::Ignore, Severity::Suggestion, Severity::Warning, Severity::Error]
                    .into_iter()
                    .find(|s| s.to_string().to_ascii_lowercase().starts_with(&l))
                    .ok_or_else(|| format!("Could not read {:?} as one of: ignore suggestion warning error", level))?;
                let file = format!("{}-all.yaml", severity);
                if !cmd.quiet {
                    println!("Writing {}-all list to {} ...", severity, file);
                }
                write(&file, crate::summary::exhaustive_config(&flags, &settings, severity))?;
            }
        }
        Ok(())
    };
    match run() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("hslint: {}", e);
            1
        }
    }
}

/// `--find` without files: print the hints found in each file.
fn print_found_hints(cmd: &Cmd) -> i32 {
    let flags = match parse_flags(cmd, &[]) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    for f in &cmd.find {
        let files = match resolve_file(cmd, f) {
            Ok(xs) => xs,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        for file in files {
            println!("{}", crate::compute::compute_settings(&flags, &file).0);
        }
    }
    0
}

/// The default configuration file, `data/default.yaml`.
pub const DEFAULT_YAML: &str = include_str!("../data/default.yaml");

/// `--default`: print a default configuration file, ignoring the hints
/// the given files trigger.
fn print_default(args: &[String], cmd: Cmd) -> i32 {
    let ideas = if cmd.files.is_empty() {
        Vec::new()
    } else {
        let mut quiet = cmd;
        quiet.json = false;
        quiet.serialise = false;
        quiet.refactor = false;
        match lint(args, &quiet) {
            Ok((_, ideas, _)) => ideas,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    };
    let mut names: Vec<&str> = ideas.iter().map(|i| i.hint.as_str()).collect();
    names.sort();
    if names.is_empty() {
        print!("{}", DEFAULT_YAML);
        return 0;
    }
    // `splitOn ["",""]` on the lines of the file
    let lines: Vec<&str> = DEFAULT_YAML.lines().collect();
    let mut groups: Vec<Vec<String>> = vec![Vec::new()];
    let mut i = 0;
    while i < lines.len() {
        if lines[i].is_empty() && lines.get(i + 1).is_some_and(|l| l.is_empty()) {
            groups.push(Vec::new());
            i += 2;
        } else {
            groups.last_mut().unwrap().push(lines[i].to_string());
            i += 1;
        }
    }
    let mut triggered = vec!["# Warnings currently triggered by your code".to_string()];
    let mut k = 0;
    while k < names.len() {
        let n = names[k..].iter().take_while(|x| **x == names[k]).count();
        let count = if n == 1 { "1 hint".to_string() } else { format!("{} hints", n) };
        triggered.push(format!("- ignore: {{name: {}}} # {}", crate::pretty::ppr::show_string(names[k]), count));
        k += n;
    }
    groups.insert(1, triggered);
    let mut out = String::new();
    for (gi, g) in groups.iter().enumerate() {
        if gi > 0 {
            out.push_str("\n\n");
        }
        for l in g {
            out.push_str(l);
            out.push('\n');
        }
    }
    print!("{}", out);
    0
}

/// `handleRefactoring`: run apply-refact's `refactor` on each file with its
/// ideas.
fn refactor(cmd: &Cmd, ideas: &[Idea]) -> Result<(), i32> {
    let exe = if cmd.with_refactor.is_empty() { "refactor" } else { cmd.with_refactor.as_str() };
    let version = std::process::Command::new(exe).arg("--version").output();
    let version = match version {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(_) => {
            eprintln!(
                "hslint: Could not find 'refactor' executable\nTried to find '{}' on the PATH\n'refactor' is provided by the 'apply-refact' package and has to be installed\n<https://github.com/mpickering/apply-refact>",
                exe
            );
            return Err(1);
        }
    };
    let parts: Vec<u64> = version.trim_start_matches('v').split('.').map(|x| x.parse().unwrap_or(0)).collect();
    if parts < vec![0, 9, 1, 0] {
        eprintln!("hslint: Your version of refactor is too old, please install apply-refact 0.9.1.0 or later. Apply-refact can be installed from Cabal or Stack.");
        return Err(1);
    }
    let (_, enabled, disabled) = get_extensions(&cmd.language).map_err(|e| {
        eprintln!("{}", e);
        1
    })?;
    // apply-refact < 0.16 uses ghc-lib-parser 9.12 and rejects GHC 9.14 extensions
    let refact_pre_914 = parts < vec![0, 16, 0, 0];
    let refact_supports = |e: Ext| !(refact_pre_914 && matches!(e, Ext::ExplicitLevelImports | Ext::ImplicitStagePersistence));
    for (idx, file) in cmd.files.iter().enumerate() {
        let file_ideas: Vec<Idea> = ideas.iter().filter(|i| &*i.span.file == file.as_str()).cloned().collect();
        let tmp = std::env::temp_dir().join(format!("hslint-refact-{}-{}.refact", std::process::id(), idx));
        if std::fs::write(&tmp, serialise(&file_ideas)).is_err() {
            eprintln!("hslint: could not write {}", tmp.display());
            return Err(1);
        }
        let mut args = vec![file.clone(), "-v0".to_string()];
        args.extend(cmd.refactor_options.split_whitespace().map(|s| s.to_string()));
        args.push("--refact-file".to_string());
        args.push(tmp.display().to_string());
        for &e in &enabled {
            if refact_supports(e) {
                args.push("-X".to_string());
                args.push(e.show().to_string());
            }
        }
        for &e in &disabled {
            if refact_supports(e) {
                args.push("-X".to_string());
                args.push(format!("No{}", e.show()));
            }
        }
        if cmd.verbose {
            println!("Running refactor: {} {}", exe, args.join(" "));
        }
        let status = std::process::Command::new(exe).args(&args).status();
        let _ = std::fs::remove_file(&tmp);
        match status {
            Ok(s) if s.success() => {}
            Ok(s) => return Err(s.code().unwrap_or(1)),
            Err(_) => return Err(1),
        }
    }
    Ok(())
}
