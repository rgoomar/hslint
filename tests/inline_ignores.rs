//! Tests for inline line/block ignore directives (`hslint`) and `--migrate-ignores`.

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("hslint-inline-test-{}-{}-{}", std::process::id(), name, n));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn run_hslint(args: &[&str], stdin: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hslint"));
    cmd.args(args);
    if stdin.is_some() {
        cmd.stdin(Stdio::piped());
    }
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn hslint");
    if let Some(input) = stdin {
        use std::io::Write;
        child.stdin.take().expect("stdin pipe").write_all(input.as_bytes()).expect("write stdin");
    }
    child.wait_with_output().expect("wait hslint")
}

fn lint_src(name: &str, src: &str, extra_args: &[&str]) -> (i32, String, String) {
    let dir = temp_dir(name);
    let file = dir.join("Test.hs");
    std::fs::write(&file, src).expect("write Test.hs");
    let file_str = file.to_string_lossy().to_string();
    let mut args = vec![file_str.as_str()];
    args.extend_from_slice(extra_args);
    let out = run_hslint(&args, None);
    let _ = std::fs::remove_dir_all(&dir);
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

// ---------------------------------------------------------------------
// Module/declaration-level pragmas (both HLINT and HSLINT supported)

#[test]
fn module_and_decl_level_pragmas_accept_both_hlint_and_hslint() {
    let src = "\
{-# HSLINT ignore \"Use null\" #-}
{- HSLINT ignore bar \"Eta reduce\" -}
module Test where

{-# ANN baz \"HSLint: ignore Redundant bracket\" #-}
foo xs = length xs == 0
bar x = f x
baz y = (y)
";
    let (code, stdout, stderr) = lint_src("module_hslint_pragmas", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "module/decl HSLINT and ANN HSLint pragmas should work; stdout:\n{stdout}");
    assert!(stdout.contains("No hints"), "stdout:\n{stdout}");
}

// ---------------------------------------------------------------------
// Line ignores (explicitly `hslint`)

#[test]
fn hlint_prefix_is_not_treated_as_inline_ignore() {
    let src = "\
module Test where
foo xs = length xs == 0 -- hlint: ignore \"Use null\"
-- hlint-ignore-next-line \"Use null\"
bar ys = length ys == 0
";
    let (code, stdout, stderr) = lint_src("hlint_not_inline", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1, "-- hlint: / -- hlint- should NOT suppress hints; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:2:") && stdout.contains("Test.hs:4:"), "stdout:\n{stdout}");
}

#[test]
fn hyphenated_oxlint_style_directives() {
    let src = "\
module Test where
-- hslint-ignore-next-line \"Use null\"
a xs = length xs == 0
b xs = length xs == 0 -- hslint-ignore-line \"Use null\"
c xs = length xs == 0 -- hslint-ignore \"Use null\"
-- hslint-ignore-next-line: \"Use null\", \"Redundant bracket\" -- optional colon and reason
d xs = (length xs == 0)
-- hslint-disable-next-line Use null
e xs = length xs == 0
f xs = length xs == 0 -- hslint-disable-line \"Use null\"
-- hslint-disable \"Use null\"
g xs = length xs == 0
h xs = length xs == 0
-- hslint-enable \"Use null\"
{- hslint-ignore-next-line \"Use null\" -}
i xs = length xs == 0
j xs = length xs == 0
";
    let (code, stdout, stderr) = lint_src("hyphenated_directives", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1, "only j (line 17) should report a hint; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:17:") && stdout.contains("Use null"), "j should still report; stdout:\n{stdout}");
    assert!(stdout.ends_with("\n1 hint\n"), "expected exactly 1 hint; stdout:\n{stdout}");
}

#[test]
fn trailing_line_ignore_specific_hint() {
    let src = "\
module Test where
foo xs = length xs == 0 -- hslint: ignore \"Use null\"
bar ys = length ys == 0
";
    let (code, stdout, stderr) = lint_src("trailing_specific", src, &[]);
    assert_eq!(stderr, "", "unexpected stderr");
    assert_eq!(code, 1, "bar should still trigger a hint; stdout:\n{stdout}");
    assert!(!stdout.contains("Test.hs:2:"), "line 2 should be ignored; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:3:") && stdout.contains("Use null"), "line 3 should still report Use null; stdout:\n{stdout}");
    assert!(stdout.ends_with("\n1 hint\n"), "expected exactly 1 hint; stdout:\n{stdout}");
}

#[test]
fn trailing_line_ignore_all_hints() {
    let src = "\
module Test where
foo xs = (length xs == 0) -- hslint: ignore
bar ys = (length ys == 0)
";
    let (code, stdout, stderr) = lint_src("trailing_all", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1);
    assert!(!stdout.contains("Test.hs:2:"), "all hints on line 2 should be ignored; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:3:"), "line 3 should still report hints; stdout:\n{stdout}");
    assert!(stdout.ends_with("\n2 hints\n"), "line 3 should report both Redundant bracket and Use null; stdout:\n{stdout}");
}

#[test]
fn standalone_line_ignore_targets_next_line() {
    let src = "\
module Test where
-- hslint: ignore \"Use null\"
foo xs = length xs == 0
bar ys = length ys == 0
";
    let (code, stdout, stderr) = lint_src("next_line", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1);
    assert!(!stdout.contains("Test.hs:3:"), "line 3 should be ignored; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:4:") && stdout.contains("Use null"), "line 4 should still report; stdout:\n{stdout}");
    assert!(stdout.ends_with("\n1 hint\n"), "expected 1 hint; stdout:\n{stdout}");
}

#[test]
fn explicit_ignore_line_and_ignore_next_line() {
    let src = "\
module Test where
foo xs = length xs == 0 -- hslint: ignore-line \"Use null\"
-- hslint: ignore-next-line \"Use null\"
bar ys = length ys == 0
";
    let (code, stdout, stderr) = lint_src("explicit_line_forms", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "both lines should be ignored; stdout:\n{stdout}");
    assert!(stdout.contains("No hints"), "stdout:\n{stdout}");
}

#[test]
fn stacked_standalone_ignores_target_same_code_line() {
    let src = "\
module Test where
-- hslint: ignore \"Use null\"
-- hslint: ignore \"Redundant bracket\"
foo xs = (length xs == 0)
";
    let (code, stdout, stderr) = lint_src("stacked", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "stacked ignores should both apply to line 4; stdout:\n{stdout}");
    assert!(stdout.contains("No hints"), "stdout:\n{stdout}");
}

#[test]
fn multiple_comma_separated_hints_and_hint_with_comma() {
    let src = "\
module Test where
foo xs = (length xs == 0) -- hslint: ignore \"Use null\", \"Redundant bracket\"
bar x = mempty <> x -- hslint: ignore \"Monoid law, left identity\"
";
    let (code, stdout, stderr) = lint_src("multi_and_comma", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "all hints should be ignored; stdout:\n{stdout}");
}

#[test]
fn unquoted_hint_and_reason_comments() {
    let src = "\
module Test where
foo xs = length xs == 0 -- hslint: ignore Use null
bar xs = length xs == 0 -- hslint: ignore \"Use null\" -- strictness matters
baz xs = (length xs == 0) -- hslint: ignore -- intentional
";
    let (code, stdout, stderr) = lint_src("unquoted_and_reason", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "all hints should be ignored; stdout:\n{stdout}");
}

#[test]
fn hslint_prefix_case_insensitivity() {
    let src = "\
module Test where
a xs = length xs == 0 -- hslint: ignore \"Use null\"
b xs = length xs == 0 -- HSLINT: IGNORE \"Use null\"
c xs = length xs == 0 -- HsLint: Ignore \"Use null\"
";
    let (code, stdout, stderr) = lint_src("prefixes_ci", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "all case variants of hslint should work; stdout:\n{stdout}");
}

#[test]
fn block_comment_inline_ignores() {
    let src = "\
module Test where
a xs = length xs == 0 {- hslint: ignore \"Use null\" -}
{- hslint: ignore \"Use null\" -}
b xs = length xs == 0
{- HSLINT ignore-next-line \"Use null\" -}
c xs = length xs == 0
d xs = length xs == 0 {-# HSLINT ignore-line \"Use null\" #-}
";
    let (code, stdout, stderr) = lint_src("block_comment_inline", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "block comment inline ignores should work; stdout:\n{stdout}");
}

#[test]
fn blank_line_breaks_next_line_ignore() {
    let src = "\
module Test where
-- hslint: ignore \"Use null\"

foo xs = length xs == 0
";
    let (code, stdout, stderr) = lint_src("blank_line_break", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1, "blank line should prevent ignore from reaching line 4; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:4:") && stdout.contains("Use null"), "stdout:\n{stdout}");
}

#[test]
fn language_pragma_line_ignore() {
    let src = "\
{-# LANGUAGE RecordWildCards #-} -- hslint: ignore \"Unused LANGUAGE pragma\"
-- hslint: ignore \"Unused LANGUAGE pragma\"
{-# LANGUAGE TupleSections #-}
module Test where
x = 1
";
    let (code, stdout, stderr) = lint_src("language_pragma", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "both unused LANGUAGE pragmas should be ignored; stdout:\n{stdout}");
}

#[test]
fn inline_ignore_inside_case_does_not_suppress_outer_hint() {
    let src = "\
module Test where
foo x = case x of
  Nothing -> a
  -- hslint: ignore \"Use null\"
  Just y -> f y
";
    let (code, stdout, stderr) = lint_src("case_outer_hint", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1, "outer case hint should still fire; stdout:\n{stdout}");
    assert!(stdout.contains("Replace case with maybe"), "outer case hint should still fire; stdout:\n{stdout}");

    // Regular (non-directive) comments inside `case` keep HLint parity and still suppress the outer rule.
    let src_regular = "\
module Test where
foo x = case x of
  Nothing -> a
  -- ordinary comment
  Just y -> f y
";
    let (code_r, stdout_r, stderr_r) = lint_src("case_regular_comment", src_regular, &[]);
    assert_eq!(stderr_r, "");
    assert_eq!(code_r, 0, "regular comment inside case should keep HLint parity; stdout:\n{stdout_r}");
}

#[test]
fn show_flag_displays_inline_ignored_ideas() {
    let src = "\
module Test where
foo xs = length xs == 0 -- hslint: ignore \"Use null\"
";
    let (code, stdout, stderr) = lint_src("show_flag", src, &["--show"]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1, "--show should report the ignored idea; stdout:\n{stdout}");
    assert!(stdout.contains("Ignore: Use null"), "expected Ignore: Use null; stdout:\n{stdout}");
}

#[test]
fn prose_comments_mentioning_hlint_or_hslint_are_not_errors() {
    let src = "\
module Test where
-- HLint does not catch this
-- hlint: see issue #42 for more context
-- hslint: see issue #42 for more context
foo = 1
";
    let (code, stdout, stderr) = lint_src("prose_comments", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "prose comments should not fail; stdout:\n{stdout}");
    assert!(stdout.contains("No hints"), "stdout:\n{stdout}");
}

#[test]
fn malformed_inline_ignore_reports_error() {
    let src = "\
module Test where
foo xs = length xs == 0 -- hslint: ignore \"unterminated
";
    let (code, stdout, _stderr) = lint_src("malformed", src, &[]);
    assert_eq!(code, 1, "malformed directive should exit 1; stdout:\n{stdout}");
    assert!(stdout.contains("Error:") && stdout.contains("Test.hs:2:"), "expected Error diagnostic on line 2; stdout:\n{stdout}");
}

// ---------------------------------------------------------------------
// Block ignores

#[test]
fn block_disable_enable_specific_hint() {
    let src = "\
module Test where
a xs = length xs == 0
-- hslint: disable \"Use null\"
b xs = length xs == 0
c xs = (length xs == 0)
-- hslint: enable \"Use null\"
d xs = length xs == 0
";
    let (code, stdout, stderr) = lint_src("block_specific", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1);
    assert!(stdout.contains("Test.hs:2:") && stdout.contains("Use null"), "a should report Use null; stdout:\n{stdout}");
    assert!(!stdout.contains("Test.hs:4:"), "b should be ignored; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:5:") && stdout.contains("Redundant bracket"), "c should still report Redundant bracket; stdout:\n{stdout}");
    assert!(!stdout.contains("Test.hs:5:10") && stdout.matches("Use null").count() == 2, "only a and d should report Use null; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:7:") && stdout.contains("Use null"), "d should report Use null; stdout:\n{stdout}");
    assert!(stdout.ends_with("\n3 hints\n"), "stdout:\n{stdout}");
}

#[test]
fn block_disable_enable_all_hints() {
    let src = "\
module Test where
-- hslint: disable
a xs = (length xs == 0)
b x = f x
-- hslint: enable
c x = f x
";
    let (code, stdout, stderr) = lint_src("block_all", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1);
    assert!(!stdout.contains("Test.hs:3:"), "a should be disabled; stdout:\n{stdout}");
    assert!(!stdout.contains("Test.hs:4:"), "b should be disabled; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:6:") && stdout.contains("Eta reduce"), "c should report Eta reduce; stdout:\n{stdout}");
    assert!(stdout.ends_with("\n1 hint\n"), "stdout:\n{stdout}");
}

#[test]
fn overlapping_and_selective_block_enable() {
    let src = "\
module Test where
-- hslint: disable \"Use null\"
-- hslint: disable \"Eta reduce\"
a xs = length xs == 0
b x = f x
-- hslint: enable \"Use null\"
c xs = length xs == 0
d x = f x
-- hslint: enable
e x = f x
";
    let (code, stdout, stderr) = lint_src("block_overlap", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1);
    assert!(!stdout.contains("Test.hs:4:"), "a ignored; stdout:\n{stdout}");
    assert!(!stdout.contains("Test.hs:5:"), "b ignored; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:7:") && stdout.contains("Use null"), "c re-enabled; stdout:\n{stdout}");
    assert!(!stdout.contains("Test.hs:8:"), "d still disabled; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:10:") && stdout.contains("Eta reduce"), "e re-enabled; stdout:\n{stdout}");
    assert!(stdout.ends_with("\n2 hints\n"), "stdout:\n{stdout}");
}

#[test]
fn selective_enable_inside_disable_all() {
    let src = "\
module Test where
-- hslint: disable
a xs = length xs == 0
-- hslint: enable \"Use null\"
b xs = length xs == 0
c x = f x
-- hslint: enable
";
    let (code, stdout, stderr) = lint_src("block_selective_enable", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1);
    assert!(!stdout.contains("Test.hs:3:"), "a disabled; stdout:\n{stdout}");
    assert!(stdout.contains("Test.hs:5:") && stdout.contains("Use null"), "b re-enabled; stdout:\n{stdout}");
    assert!(!stdout.contains("Test.hs:6:"), "c still disabled; stdout:\n{stdout}");
    assert!(stdout.ends_with("\n1 hint\n"), "stdout:\n{stdout}");
}

#[test]
fn unclosed_disable_block_lasts_until_eof() {
    let src = "\
module Test where
a xs = length xs == 0
-- hslint: disable \"Use null\"
b xs = length xs == 0
c xs = length xs == 0
";
    let (code, stdout, stderr) = lint_src("block_unclosed", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1);
    assert!(stdout.contains("Test.hs:2:"), "a should fire; stdout:\n{stdout}");
    assert!(!stdout.contains("Test.hs:4:") && !stdout.contains("Test.hs:5:"), "b and c should be disabled; stdout:\n{stdout}");
    assert!(stdout.ends_with("\n1 hint\n"), "stdout:\n{stdout}");
}

#[test]
fn block_comment_disable_enable_forms() {
    let src = "\
module Test where
{- HSLINT disable \"Use null\" -}
a xs = length xs == 0
{- HSLINT enable \"Use null\" -}
{-# HSLINT disable #-}
b x = f x
{-# HSLINT enable #-}
{- hslint: disable \"Eta reduce\" -}
c x = f x
{- hslint: enable \"Eta reduce\" -}
";
    let (code, stdout, stderr) = lint_src("block_comment_disable", src, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "all hints inside block comment disable ranges should be suppressed; stdout:\n{stdout}");
}

// ---------------------------------------------------------------------
// Migration (--migrate-ignores)

#[test]
fn migrate_module_level_hlint_ignore_to_lines() {
    let src = "\
{-# HLINT ignore \"Use null\" #-}
module Test where

foo xs = length xs == 0

bar ys = do
  if length ys == 0
    then print 1
    else print ys
";
    let dir = temp_dir("migrate_module");
    let file = dir.join("Test.hs");
    std::fs::write(&file, src).expect("write");
    let f = file.to_string_lossy().to_string();

    let out = run_hslint(&["--migrate-ignores=stdout", &f], None);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!migrated.contains("{-# HLINT ignore"), "module pragma should be removed:\n{migrated}");
    assert!(migrated.contains("-- hslint-ignore-next-line \"Use null\"\nfoo xs = length xs == 0"), "foo should have inline ignore:\n{migrated}");
    assert!(migrated.contains("  -- hslint-ignore-next-line \"Use null\"\n  if length ys == 0"), "indented line should have matching indent:\n{migrated}");

    // Original file on disk must be untouched in stdout mode
    assert_eq!(std::fs::read_to_string(&file).expect("read"), src);

    // Re-linting the migrated file must produce 0 hints
    let (code, stdout, stderr) = lint_src("migrate_module_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "re-linting migrated code must have 0 hints; stdout:\n{stdout}\nmigrated:\n{migrated}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_decl_level_ignore_only_ignores_target_decl() {
    let src = "\
{-# HLINT ignore foo \"Use null\" #-}
module Test where

foo xs = length xs == 0
bar ys = length ys == 0
";
    let dir = temp_dir("migrate_decl");
    let file = dir.join("Test.hs");
    std::fs::write(&file, src).expect("write");
    let f = file.to_string_lossy().to_string();

    let out = run_hslint(&["--migrate-ignores=stdout", &f], None);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!migrated.contains("{-# HLINT ignore"), "decl pragma should be removed:\n{migrated}");
    assert!(migrated.contains("-- hslint-ignore-next-line \"Use null\"\nfoo xs = length xs == 0"), "foo should be ignored:\n{migrated}");
    assert!(!migrated.contains("-- hslint-ignore-next-line \"Use null\"\nbar ys"), "bar must NOT get an inline ignore:\n{migrated}");

    // Re-linting must still report bar and NOT foo
    let (code, stdout, stderr) = lint_src("migrate_decl_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1);
    assert!(stdout.ends_with("\n1 hint\n") && stdout.contains("length ys == 0"), "stdout:\n{stdout}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_blanket_module_ignore_narrows_to_exact_hints() {
    let src = "\
{-# HLINT ignore #-}
module Test where

foo xs = (length xs == 0)
bar x = f x
";
    let dir = temp_dir("migrate_blanket");
    let file = dir.join("Test.hs");
    std::fs::write(&file, src).expect("write");
    let f = file.to_string_lossy().to_string();

    let out = run_hslint(&["--migrate-ignores=stdout", &f], None);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!migrated.contains("{-# HLINT ignore"), "blanket pragma removed:\n{migrated}");
    assert!(migrated.contains("\"Redundant bracket\""), "expected Redundant bracket:\n{migrated}");
    assert!(migrated.contains("\"Use null\""), "expected Use null:\n{migrated}");
    assert!(migrated.contains("\"Eta reduce\""), "expected Eta reduce:\n{migrated}");

    let (code, stdout, stderr) = lint_src("migrate_blanket_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "migrated file should lint cleanly; stdout:\n{stdout}\nmigrated:\n{migrated}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_ann_and_plain_block_comment_ignores_for_both_hlint_and_hslint() {
    let src = "\
{- HLINT ignore \"Use null\" -}
{-# HSLINT ignore baz \"Redundant bracket\" #-}
module Test where

{-# ANN bar \"HLint: ignore Eta reduce\" #-}
foo xs = length xs == 0
bar x = f x
baz y = (y)
";
    let dir = temp_dir("migrate_ann");
    let file = dir.join("Test.hs");
    std::fs::write(&file, src).expect("write");
    let f = file.to_string_lossy().to_string();

    let out = run_hslint(&["--migrate-ignores=stdout", &f], None);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!migrated.contains("{- HLINT ignore"), "HLINT block comment ignore removed:\n{migrated}");
    assert!(!migrated.contains("{-# HSLINT ignore"), "HSLINT pragma removed:\n{migrated}");
    assert!(!migrated.contains("{-# ANN bar"), "ANN ignore removed:\n{migrated}");

    let (code, stdout, stderr) = lint_src("migrate_ann_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "migrated file should lint cleanly; stdout:\n{stdout}\nmigrated:\n{migrated}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_removes_stale_ignore_and_keeps_warn_pragma() {
    let src = "\
{-# HLINT ignore \"Use null\" #-}
{-# HLINT warn \"Use String\" #-}
module Test where

foo :: [Char]
foo = []
";
    let dir = temp_dir("migrate_stale_and_warn");
    let file = dir.join("Test.hs");
    std::fs::write(&file, src).expect("write");
    let f = file.to_string_lossy().to_string();

    let out = run_hslint(&["--migrate-ignores=stdout", &f], None);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!migrated.contains("{-# HLINT ignore"), "stale ignore should be removed:\n{migrated}");
    assert!(migrated.contains("{-# HLINT warn \"Use String\" #-}"), "warn pragma must be preserved:\n{migrated}");
    assert!(!migrated.contains("-- hslint-ignore"), "no inline ignores needed for stale pragma:\n{migrated}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_in_place_is_idempotent_and_dry_run_checks() {
    let src = "\
{-# HLINT ignore \"Use null\" #-}
module Test where
foo xs = length xs == 0
";
    let dir = temp_dir("migrate_modes");
    let file = dir.join("Test.hs");
    std::fs::write(&file, src).expect("write");
    let f = file.to_string_lossy().to_string();

    // dry-run reports changes and exits 1 without modifying file
    let dry1 = run_hslint(&["--migrate-ignores=dry-run", &f], None);
    assert_eq!(dry1.status.code(), Some(1), "dry-run should exit 1 when migratable ignores exist; stdout: {}", String::from_utf8_lossy(&dry1.stdout));
    assert_eq!(std::fs::read_to_string(&file).expect("read"), src, "dry-run must not modify file");

    // in-place write modifies file and exits 0
    let wr = run_hslint(&["--migrate-ignores", &f], None);
    assert_eq!(wr.status.code(), Some(0), "in-place write failed; stderr: {}", String::from_utf8_lossy(&wr.stderr));
    let after = std::fs::read_to_string(&file).expect("read after");
    assert!(!after.contains("{-# HLINT ignore"), "after:\n{after}");
    assert!(after.contains("-- hslint-ignore-next-line \"Use null\""), "after:\n{after}");

    // dry-run now exits 0 (already migrated)
    let dry2 = run_hslint(&["--migrate-ignores=dry-run", &f], None);
    assert_eq!(dry2.status.code(), Some(0), "dry-run after migration should exit 0; stdout: {}", String::from_utf8_lossy(&dry2.stdout));

    // second in-place write is a no-op
    let wr2 = run_hslint(&["--migrate-ignores", &f], None);
    assert_eq!(wr2.status.code(), Some(0));
    assert_eq!(std::fs::read_to_string(&file).expect("read after 2"), after);

    // linting the migrated file on disk gives 0 hints
    let lint_out = run_hslint(&[&f], None);
    assert_eq!(lint_out.status.code(), Some(0), "linting migrated file should pass; stdout: {}", String::from_utf8_lossy(&lint_out.stdout));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_language_pragma_and_lhs() {
    let src_hs = "\
{-# LANGUAGE RecordWildCards #-}
{-# HLINT ignore \"Unused LANGUAGE pragma\" #-}
module Test where
x = 1
";
    let dir = temp_dir("migrate_lang_lhs");
    let hs = dir.join("Lang.hs");
    std::fs::write(&hs, src_hs).expect("write hs");
    let out = run_hslint(&["--migrate-ignores=stdout", &hs.to_string_lossy()], None);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated_hs = String::from_utf8_lossy(&out.stdout).into_owned();
    let (code, stdout, stderr) = lint_src("migrate_lang_relint", &migrated_hs, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "migrated LANGUAGE ignore should lint cleanly; stdout:\n{stdout}\nmigrated:\n{migrated_hs}");

    let src_lhs = "\
> {-# HLINT ignore \"Use null\" #-}
> module Test where
> foo xs = length xs == 0
";
    let lhs = dir.join("Lit.lhs");
    std::fs::write(&lhs, src_lhs).expect("write lhs");
    let out_lhs = run_hslint(&["--migrate-ignores=stdout", &lhs.to_string_lossy()], None);
    assert_eq!(out_lhs.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out_lhs.stderr));
    let migrated_lhs = String::from_utf8_lossy(&out_lhs.stdout).into_owned();
    assert!(migrated_lhs.contains("> -- hslint-ignore-next-line \"Use null\""), "lhs should keep bird track:\n{migrated_lhs}");
    let lhs2 = dir.join("Lit2.lhs");
    std::fs::write(&lhs2, &migrated_lhs).expect("write lhs2");
    let lint_lhs = run_hslint(&[&lhs2.to_string_lossy()], None);
    assert_eq!(lint_lhs.status.code(), Some(0), "migrated lhs should lint cleanly; stdout: {}", String::from_utf8_lossy(&lint_lhs.stdout));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_stdin_prints_to_stdout() {
    let src = "\
{-# HLINT ignore \"Use null\" #-}
module Test where
foo xs = length xs == 0
";
    let out = run_hslint(&["--migrate-ignores", "-"], Some(src));
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!migrated.contains("{-# HLINT ignore"), "migrated:\n{migrated}");
    assert!(migrated.contains("-- hslint-ignore-next-line \"Use null\""), "migrated:\n{migrated}");
}

#[test]
fn migrate_does_not_duplicate_existing_inline_ignores() {
    let src = "\
{-# HLINT ignore \"Use null\" #-}
module Test where
foo xs = length xs == 0 -- hslint: ignore \"Use null\"
bar ys = length ys == 0
";
    let dir = temp_dir("migrate_no_dup");
    let file = dir.join("Test.hs");
    std::fs::write(&file, src).expect("write");
    let out = run_hslint(&["--migrate-ignores=stdout", &file.to_string_lossy()], None);
    assert_eq!(out.status.code(), Some(0));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(migrated.matches("\"Use null\"").count(), 2, "expected 2 inline ignores (1 existing + 1 inserted):\n{migrated}");
    let (code, stdout, stderr) = lint_src("migrate_no_dup_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "stdout:\n{stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_directory_only_modifies_files_with_pragmas() {
    let dir = temp_dir("migrate_dir");
    let a = dir.join("A.hs");
    let b = dir.join("B.hs");
    let a_src = "{-# HLINT ignore \"Use null\" #-}\nmodule A where\nf xs = length xs == 0\n";
    let b_src = "module B where\ng = 1\n";
    std::fs::write(&a, a_src).expect("write A");
    std::fs::write(&b, b_src).expect("write B");

    let out = run_hslint(&["--migrate-ignores", &dir.to_string_lossy()], None);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Migrated 1 file"), "stdout:\n{stdout}");
    assert!(!std::fs::read_to_string(&a).expect("read A").contains("{-# HLINT ignore"));
    assert_eq!(std::fs::read_to_string(&b).expect("read B"), b_src);

    let lint_out = run_hslint(&[&dir.to_string_lossy()], None);
    assert_eq!(lint_out.status.code(), Some(0), "stdout:\n{}", String::from_utf8_lossy(&lint_out.stdout));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_semicolon_inline_pragma_and_warn_override() {
    let src_semi = "{-# HLINT ignore foo #-};foo = map f (map g x)\n";
    let out = run_hslint(&["--migrate-ignores", "-"], Some(src_semi));
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(migrated, "-- hslint-ignore-next-line \"Use map once\"\nfoo = map f (map g x)\n");
    let (code, stdout, stderr) = lint_src("migrate_semi_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "stdout:\n{stdout}");

    let src_override = "\
{-# HLINT ignore \"Use null\" #-}
{-# HLINT warn foo \"Use null\" #-}
module Test where
foo xs = length xs == 0
bar ys = length ys == 0
";
    let out2 = run_hslint(&["--migrate-ignores", "-"], Some(src_override));
    assert_eq!(out2.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out2.stderr));
    let migrated2 = String::from_utf8_lossy(&out2.stdout).into_owned();
    assert!(migrated2.contains("{-# HLINT warn foo \"Use null\" #-}"), "warn pragma must stay:\n{migrated2}");
    assert!(!migrated2.contains("{-# HLINT ignore"), "ignore pragma removed:\n{migrated2}");
    // foo should still warn, bar should stay ignored
    let (code2, stdout2, stderr2) = lint_src("migrate_override_relint", &migrated2, &[]);
    assert_eq!(stderr2, "");
    assert_eq!(code2, 1);
    assert!(stdout2.ends_with("\n1 hint\n") && stdout2.contains("Warning: Use null") && stdout2.contains("length xs == 0"), "stdout:\n{stdout2}");
}

#[test]
fn migrate_preserves_crlf_line_endings() {
    let src = "{-# HLINT ignore \"Use null\" #-}\r\nmodule Test where\r\nfoo xs = length xs == 0\r\n";
    let out = run_hslint(&["--migrate-ignores", "-"], Some(src));
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(migrated, "module Test where\r\n-- hslint-ignore-next-line \"Use null\"\r\nfoo xs = length xs == 0\r\n");
}

#[test]
fn migrate_preserves_haddock_comments_with_trailing_ignore() {
    let src = "\
{-# HLINT ignore #-}
module Test where

-- | Single-line Haddock doc
foo xs = length xs == 0

-- | Multi-line Haddock doc
-- second line of doc
bar x = f x

{- | Block Haddock doc -}
baz y = (y)

-- | Haddock doc with existing trailing comment on target line
qux f g x = map f (map g x) -- combine maps
";
    let out = run_hslint(&["--migrate-ignores", "-"], Some(src));
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();

    // Haddock comments must remain immediately attached to their declarations
    assert!(
        migrated.contains("-- | Single-line Haddock doc\nfoo xs = length xs == 0 -- hslint-ignore-line \"Use null\""),
        "single-line Haddock broken:\n{migrated}"
    );
    assert!(
        migrated.contains("-- second line of doc\nbar x = f x -- hslint-ignore-line \"Eta reduce\""),
        "multi-line Haddock broken:\n{migrated}"
    );
    assert!(
        migrated.contains("{- | Block Haddock doc -}\nbaz y = (y) -- hslint-ignore-line \"Redundant bracket\""),
        "block Haddock broken:\n{migrated}"
    );
    assert!(
        migrated.contains("-- | Haddock doc with existing trailing comment on target line\nqux f g x = map f (map g x) {- hslint-ignore-line \"Use map once\" -} -- combine maps"),
        "Haddock with trailing comment broken:\n{migrated}"
    );

    let (code, stdout, stderr) = lint_src("migrate_haddock_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "migrated Haddock file should lint cleanly; stdout:\n{stdout}\nmigrated:\n{migrated}");
}

#[test]
fn migrate_groups_dense_runs_into_disable_enable_blocks() {
    let src = "\
{-# HLINT ignore \"Use camelCase\" #-}
module Test where

foo_bar x =
  x + 1
baz_qux x =
  x + 2
corge_grault x =
  x + 3

ok = 1
";
    let out = run_hslint(&["--migrate-ignores", "-"], Some(src));
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!migrated.contains("{-# HLINT ignore"), "pragma removed:\n{migrated}");
    assert!(
        migrated.contains(
            "-- hslint-disable \"Use camelCase\"\nfoo_bar x =\n  x + 1\nbaz_qux x =\n  x + 2\ncorge_grault x =\n  x + 3\n-- hslint-enable \"Use camelCase\""
        ),
        "expected clean disable/enable block around multi-line decls:\n{migrated}"
    );
    assert!(!migrated.contains("ignore-next-line"), "should use block instead of per-line comments:\n{migrated}");

    let (code, stdout, stderr) = lint_src("migrate_block_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "migrated block file should lint cleanly; stdout:\n{stdout}\nmigrated:\n{migrated}");
}

#[test]
fn migrate_groups_indented_do_statements_into_block() {
    let src = "\
{-# HLINT ignore \"Use null\" #-}
module Test where

foo x y z = do
  a <- f (length x == 0)
  b <- f (length y == 0)
  c <- f (length z == 0)
  pure (a, b, c)
";
    let out = run_hslint(&["--migrate-ignores", "-"], Some(src));
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        migrated.contains(
            "  -- hslint-disable \"Use null\"\n  a <- f (length x == 0)\n  b <- f (length y == 0)\n  c <- f (length z == 0)\n  -- hslint-enable \"Use null\""
        ),
        "expected indented block inside do:\n{migrated}"
    );

    let (code, stdout, stderr) = lint_src("migrate_do_block_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "stdout:\n{stdout}\nmigrated:\n{migrated}");
}

#[test]
fn migrate_block_never_swallows_active_hint_or_distant_lines() {
    // Active un-ignored hint `other` sits between ignored decls `a`, `b`, `c`: must NOT merge across `other`.
    let src_active = "\
{-# HLINT ignore a b c \"Use null\" #-}
module Test where
a xs = length xs == 0
other xs = length xs == 0
b xs = length xs == 0
c xs = length xs == 0
";
    let out = run_hslint(&["--migrate-ignores", "-"], Some(src_active));
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!migrated.contains("hslint-disable"), "must not wrap across active hint `other`:\n{migrated}");
    let (code, stdout, stderr) = lint_src("migrate_no_swallow_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 1);
    assert!(stdout.ends_with("\n1 hint\n") && stdout.contains("length xs == 0"), "only `other` should report; stdout:\n{stdout}");

    // Distant lines (> max gap apart) should stay as individual ignore-next-line comments, not one huge block.
    let src_distant = "\
{-# HLINT ignore \"Use null\" #-}
module Test where
a xs = length xs == 0
x1 = 1
x2 = 2
x3 = 3
x4 = 4
x5 = 5
x6 = 6
b xs = length xs == 0
y1 = 1
y2 = 2
y3 = 3
y4 = 4
y5 = 5
y6 = 6
c xs = length xs == 0
";
    let out2 = run_hslint(&["--migrate-ignores", "-"], Some(src_distant));
    assert_eq!(out2.status.code(), Some(0));
    let migrated2 = String::from_utf8_lossy(&out2.stdout).into_owned();
    assert!(!migrated2.contains("hslint-disable"), "distant lines should stay per-line:\n{migrated2}");
    assert_eq!(migrated2.matches("-- hslint-ignore-next-line \"Use null\"").count(), 3, "migrated:\n{migrated2}");
    let (code2, stdout2, stderr2) = lint_src("migrate_distant_relint", &migrated2, &[]);
    assert_eq!(stderr2, "");
    assert_eq!(code2, 0, "stdout:\n{stdout2}");
}

#[test]
fn migrate_block_places_disable_above_leading_haddock() {
    let src = "\
{-# HLINT ignore \"Use camelCase\" #-}
module Test where

-- | Documented first decl
foo_bar = 1
baz_qux = 2
corge_grault = 3
";
    let out = run_hslint(&["--migrate-ignores", "-"], Some(src));
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        migrated.contains("-- hslint-disable \"Use camelCase\"\n-- | Documented first decl\nfoo_bar = 1\nbaz_qux = 2\ncorge_grault = 3\n-- hslint-enable \"Use camelCase\""),
        "disable should be placed above leading Haddock:\n{migrated}"
    );
    let (code, stdout, stderr) = lint_src("migrate_block_haddock_relint", &migrated, &[]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0, "stdout:\n{stdout}");
}

#[test]
fn json_output_respects_inline_ignores() {
    let src = "\
module Test where
foo xs = length xs == 0 -- hslint: ignore \"Use null\"
";
    let (code, stdout, stderr) = lint_src("json_normal", src, &["--json"]);
    assert_eq!(stderr, "");
    assert_eq!(code, 0);
    assert_eq!(stdout.trim(), "[]");

    let (code_s, stdout_s, stderr_s) = lint_src("json_show", src, &["--json", "--show"]);
    assert_eq!(stderr_s, "");
    assert_eq!(code_s, 1);
    assert!(stdout_s.contains("\"severity\":\"Ignore\"") && stdout_s.contains("\"hint\":\"Use null\""), "stdout:\n{stdout_s}");
}

#[test]
fn migrate_cli_error_cases_and_compiled_hints() {
    let dir = temp_dir("migrate_cli_edges");
    let bad = dir.join("Bad.hs");
    let bad_src = "module Bad where\nfoo = (\n";
    std::fs::write(&bad, bad_src).expect("write bad");

    // Invalid mode argument rejected
    let bad_mode = run_hslint(&["--migrate-ignores=bogus", &bad.to_string_lossy()], None);
    assert_eq!(bad_mode.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad_mode.stderr).contains("expected one of: write dry-run check stdout"));

    // Parse error returns exit 1 and leaves file unmodified
    let parse_err = run_hslint(&["--migrate-ignores", &bad.to_string_lossy()], None);
    assert_eq!(parse_err.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(&bad).expect("read bad"), bad_src);

    // --migrate-ignores works with --compiled-hints
    let cache = dir.join("hints.bin");
    let comp = run_hslint(&["--compile-hints", &cache.to_string_lossy()], None);
    assert_eq!(comp.status.code(), Some(0), "compile-hints stderr: {}", String::from_utf8_lossy(&comp.stderr));

    let good = dir.join("Good.hs");
    std::fs::write(&good, "{-# HLINT ignore \"Use null\" #-}\nmodule Good where\nf xs = length xs == 0\n").expect("write good");
    let mig = run_hslint(&["--compiled-hints", &cache.to_string_lossy(), "--migrate-ignores=stdout", &good.to_string_lossy()], None);
    assert_eq!(mig.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&mig.stderr));
    let out = String::from_utf8_lossy(&mig.stdout);
    assert!(out.contains("-- hslint-ignore-next-line \"Use null\""), "stdout:\n{out}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_keeps_pragma_covering_cpp_included_file_hint() {
    let dir = temp_dir("migrate_cpp_include");
    let inc = dir.join("Included.inc");
    std::fs::write(&inc, "incFn xs = length xs == 0\n").expect("write inc");

    let main_hs = dir.join("Main.hs");
    let src = "\
{-# LANGUAGE CPP #-}
{-# HLINT ignore \"Use null\" #-}
{-# HLINT ignore \"Eta reduce\" #-}
module Main where
#include \"Included.inc\"
localFn x = f x
";
    std::fs::write(&main_hs, src).expect("write main");

    let out = run_hslint(&["--cpp-include", &dir.to_string_lossy(), "--migrate-ignores=stdout", &main_hs.to_string_lossy()], None);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let migrated = String::from_utf8_lossy(&out.stdout).into_owned();

    // Pragma for "Use null" (triggered inside Included.inc) must be kept;
    // pragma for "Eta reduce" (localFn in Main.hs) must be migrated.
    assert!(migrated.contains("{-# HLINT ignore \"Use null\" #-}"), "pragma covering included file must be kept:\n{migrated}");
    assert!(!migrated.contains("{-# HLINT ignore \"Eta reduce\" #-}"), "local pragma should be migrated:\n{migrated}");
    assert!(migrated.contains("-- hslint-ignore-next-line \"Eta reduce\"\nlocalFn x = f x"), "migrated:\n{migrated}");

    // Re-linting migrated Main.hs with the same include dir must produce 0 hints
    let main_hs2 = dir.join("Main2.hs");
    std::fs::write(&main_hs2, &migrated).expect("write main2");
    let lint = run_hslint(&["--cpp-include", &dir.to_string_lossy(), &main_hs2.to_string_lossy()], None);
    assert_eq!(lint.status.code(), Some(0), "stdout: {}\nstderr: {}", String::from_utf8_lossy(&lint.stdout), String::from_utf8_lossy(&lint.stderr));

    let _ = std::fs::remove_dir_all(&dir);
}
