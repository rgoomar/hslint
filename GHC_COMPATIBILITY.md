# GHC compatibility

This document explains which GHC versions hslint-rs works with, how to
select GHC 9.14, and what changes when you do.

## Summary

| GHC | hslint-rs | HLint 3.10 |
|---|---|---|
| 9.10 | Supported. Code written for GHC 9.10 parses with the default parser. | Supported. It also builds with GHC 9.10. |
| 9.12 | Supported. The default parser is a port of GHC 9.12.1's. | Supported. It parses with GHC 9.12.1's parser. |
| 9.14 | Supported with `--ghc-version=9.14`, which selects a port of GHC 9.14.1's parser. | Not supported. Syntax new in GHC 9.14 is a parse error, and HLint 3.10 cannot be built with GHC 9.14 ([hlint#1672](https://github.com/ndmitchell/hlint/issues/1672)). |

To lint a GHC 9.14 code base, add the option to the command line:

```sh
hslint-rs src --ghc-version=9.14
```

or to `.hlint.yaml`, so that every run uses it:

```yaml
- arguments: [--ghc-version=9.14]
```

A `--ghc-version` on the command line overrides the one in `.hlint.yaml`.
The default stays 9.12, because then the output is the same as HLint 3.10's,
byte for byte.

## How it works

### The parser decides, not your compiler

HLint does not use the GHC that compiles your project. It parses with
[`ghc-lib-parser`](https://hackage.haskell.org/package/ghc-lib-parser), a
copy of GHC's front end that is published as a library. HLint 3.10 (the
release and the [rgoomar fork](https://github.com/rgoomar/hlint)) uses
`ghc-lib-parser` 9.12.1.20250105, so it accepts the syntax of GHC 9.12.1,
whichever GHC builds your code.

hslint-rs is a port of that parser to Rust: the lexer, the layout rule,
the grammar, the checks that GHC makes after parsing, and the error
messages. It also has the changes that GHC 9.14.1 makes to each of these,
and `--ghc-version` selects which version it follows. Neither tool
type-checks or renames code, so only syntax matters. A type error, an
unknown name or a missing import never affects the result.

### Two questions for each GHC version

Whether a GHC version works depends on two separate things:

1. **Can the tool run next to that GHC?** HLint is a Haskell program, and
   `ghc-lib-parser` 9.12 only builds with GHC 9.8, 9.10 and 9.12. So
   `cabal install hlint` fails with GHC 9.14. hslint-rs is a Rust binary.
   It does not depend on any GHC installation.
2. **Can the parser read that version's code?** GHC rarely removes
   syntax, so the 9.12 parser reads code written for GHC 9.10, and the 9.14
   parser reads code written for 9.12 and 9.10. Syntax that GHC 9.14 added
   needs the 9.14 parser.

### Extensions

The 9.12 parser knows the 133 extensions of GHC 9.12.1, and the 9.14
parser also knows `ExplicitLevelImports` and `ImplicitStagePersistence`. A
`LANGUAGE` pragma that names any other extension is a parse error
(`Unsupported extension`).

HLint parses with most extensions on, so that a file parses whatever its
pragmas say. It leaves off the extensions that change the meaning of
ordinary code: `Arrows`, `UnboxedTuples`, `UnboxedSums`, `QuasiQuotes`,
`RecursiveDo`, `LexicalNegation`, `OverloadedRecordDot`,
`OverloadedRecordUpdate`, `TransformListComp`, `StaticPointers`,
`AlternativeLayoutRule`, `NegativeLiterals` and `MonadComprehensions`.
(`StarIsType` is also on this list, but it is part of the default
language, GHC2021, so it stays on.) A file's own `LANGUAGE` pragmas, `-X`
options in `.hlint.yaml` and `-X` flags on the command line change this
set. hslint-rs uses the same set. With `--ghc-version=9.14`, the set
includes the two new extensions, so `splice` and `quote` are keywords in
imports.

### CPP

When a file uses CPP, both tools run [cpphs](https://hackage.haskell.org/package/cpphs),
not GHC's C preprocessor, with these macros:

- `__GLASGOW_HASKELL__`. HLint defines it as the version of the GHC that
  compiled HLint, not the version of its parser or of your compiler. It is
  `910` by default, because the HLint 3.10 builds that hslint-rs is checked
  against were compiled with GHC 9.10.1, and `914` with
  `--ghc-version=9.14`, as in HLint built with GHC 9.14.
- `__HLINT__` is `1`.
- `MIN_VERSION_GLASGOW_HASKELL` and the `MIN_VERSION_<package>` macros
  are not defined, so a condition such as `#if MIN_VERSION_base(4,20,0)`
  is false.

`--cpp-define` changes these, as in HLint:

```sh
hslint-rs src --cpp-define=__GLASGOW_HASKELL__=912
hslint-rs src '--cpp-define=MIN_VERSION_base(a,b,c)=1'
```

## GHC 9.10

GHC 9.12.1's parser reads code written for GHC 9.10, and the GHC 9.12
release notes list new syntax but no removed syntax. The 46,321-file
production code base that hslint-rs is tested on is built with GHC 9.10.1,
and none of its files fails to parse because of the GHC version. (Its one
parse error comes from its configuration, which turns off
`ForeignFunctionInterface`.)

GHC 9.12 added three extensions, which HLint turns on by default:
`MultilineStrings`, `OrPatterns` and `NamedDefaults`. With them on, `"""`
starts a multiline string, and `;` separates the alternatives of an
or-pattern in parentheses, as in `(Left 0; Right 0)`. Code written for
GHC 9.10 does not normally contain these forms.

## GHC 9.12

This is the default, and the version that HLint 3.10 implements. hslint-rs
gives the same result as HLint 3.10 on GHC 9.12 code, including the parse
errors, their positions and their messages, which are GHC 9.12.1's.

GHC 9.12.3 fixed three lexer bugs. HLint 3.10 still uses the lexer of GHC
9.12.1:

| Bug | GHC 9.12.1 and HLint 3.10 | hslint-rs |
|---|---|---|
| A multiline string where `{-`, or `-- ` and one of `\| ^ * $`, comes right after the opening quotes or right after a `"` inside the string ([GHC #25609](https://gitlab.haskell.org/ghc/ghc/-/issues/25609)) | The whole run stops with `alex rule requiring context was invoked by alexScan` | Reads the file's multiline strings as GHC 9.12.3 does |
| The escape `\^\` followed by a space, as in `"\^\ "` ([GHC #25937](https://gitlab.haskell.org/ghc/ghc/-/issues/25937)) | The whole run stops with `panic! ... gap unexpectedly ended` | Reads `\^\` as an escape, as GHC 9.12.3 does |
| A tab in a string gap ([GHC #26415](https://gitlab.haskell.org/ghc/ghc/-/issues/26415)) | Lexical error | Lexical error, as in HLint 3.10 (but see below) |

The two crashes come from the way GHC 9.12.1 lexes strings:

- GHC 9.12.1 reads the inside of a multiline string with its main lexer,
  in a lexer state of its own. The rules that apply in every state, such
  as the rules for comments, also apply there. The rules for `{-` and for
  Haddock comments (`-- |`, `-- ^`, `-- *`, `-- $`) have conditions that
  read the enabled extensions, and this code path calls the lexer
  (`alexScan`) without them. When the lexer tests such a condition, it
  fails with the `alexScan` error, and the exception ends HLint. GHC 9.12.3
  moved multiline strings to a separate lexer that has only the string
  rules.
- GHC 9.12.1 removes string gaps (a backslash, white space, and another
  backslash) before it reads escapes. It takes the `\` at the end of
  `\^\` as the start of a gap, finds no closing backslash, and panics.
  GHC 9.12.3 skips `\^\` when it looks for gaps.

hslint-rs reads escapes as it goes, so `\^\` is never taken for a gap.
For multiline strings, hslint-rs follows GHC 9.12.1, because GHC 9.12.1's
rules give different results from GHC 9.12.3's on some strings that do not
crash: a line comment can run over the closing quotes. When a file
reaches a point where GHC 9.12.1 crashes, hslint-rs reads that file again
with GHC 9.12.3's rules, which include the fix for tabs in string gaps.
Files that HLint 3.10 can lint give the same result as before. GHC's tests
`parser/should_run/T25609.hs` and `parser/should_run/T25937.hs` show both
crashes, and `tests/lexer_crashes/` checks the behaviour.

## GHC 9.14

`--ghc-version=9.14` makes hslint-rs follow GHC 9.14.1's parser
(`ghc-lib-parser` 9.14.1.20251220) and HLint's port to GHC 9.14.

### What it accepts

| GHC 9.14 change | Example |
|---|---|
| Level imports (`ExplicitLevelImports`) | `import splice Data.List`, `import Data.List quote` |
| The `data` namespace in import and export lists | `import Data.List (data foldl)`, `module M (data x) where` |
| Multiplicities on record fields | `data R = R { x %'Many :: Int, y %1 :: Char }` |
| Expressions in `SPECIALISE` pragmas | `{-# SPECIALISE f @Int False :: Int -> Char #-}`, `{-# SPECIALISE forall a. g (x :: [a]) #-}` |
| A multiline string as a foreign import's entity | `foreign import ccall """f""" f :: Int` |
| Type arguments after value arguments in patterns | `f (C x @t) = x` |
| Tabs as white space in string gaps and after `{-#` | `"a\<tab>\b"` |
| Multiline strings lexed by GHC 9.12.3's separate lexer | `"""-- not a comment"""` |
| Two new extensions: `ExplicitLevelImports`, `ImplicitStagePersistence` | `{-# LANGUAGE ExplicitLevelImports #-}` |
| New implications: `MonadComprehensions` implies `ParallelListComp`, and `ExplicitLevelImports` turns off `ImplicitStagePersistence` | "Unused LANGUAGE pragma" on `{-# LANGUAGE MonadComprehensions, ParallelListComp #-}` |
| New `OPTIONS_GHC` flags | `-ddump-stg-from-js-sinker`, `-mssse3` |

The errors are GHC 9.14's too: for example `Multiple occurrences of a
splice or quote keyword` (26105), `SPECIALISE expression doesn't support
multiple type ascriptions` (62037), and `Illegal keyword` naming the
`type` or `data` keyword at the keyword.

### How the hints change

The hints are HLint's, with the changes that come from GHC 9.14 and from
HLint's port to it:

- **Rules that use braces match code that uses layout.** The port ignores
  the annotations of alternatives and statements in unification, so a rule
  such as "Use if" (`case a of {True -> t; False -> f}`) also matches a
  `case` written with layout. On GHC's `compiler/`, this adds 45 "Use if"
  and 5 "Replace case with fromMaybe" or "Replace case with maybe" ideas.
- **`SPECIALISE` pragmas are linted.** GHC 9.14 keeps the expression of a
  pragma such as `{-# SPECIALISE (f :: Int -> Int) #-}`, so hints such as
  "Redundant bracket" see it.
- **Quasi-quoters can be restricted functions.** GHC 9.14 gives a
  quasi-quoter's name a location, so a quasi-quoter listed in a
  `functions` restriction gives "Avoid restricted function".
- **`\cases` counts as using `LambdaCase`.**
- **GADT constructors with nested `forall`s.** GHC 9.14 splits off the
  `forall`s after the first (`K :: forall k. forall a. Maybe a -> T a`), so
  the argument types are separate, as for other constructors. "Redundant
  bracket" no longer fires on `(Maybe a)` in that example.
- **Strict unboxed tuples.** GHC 9.14 keeps a field's `!` apart from its
  type, so `data T = T !(# Int #)` is no longer suggested as a newtype.
- **Record fields are printed by GHC 9.14.** An operator field name is
  printed in prefix form, as `(+++) :: Int`, and a multiplicity is shown.
- **Imports are printed without their level.** GHC 9.14 does not print
  `splice` or `quote`, and HLint's import hints ignore the level, as in
  HLint's port.

Hints otherwise behave as in 9.12 mode. Where the port changes behaviour
only by accident (for example, it inverts the "decreases laziness" note
of "Use newtype instead of data"), hslint-rs keeps HLint 3.10's behaviour.

### How it is checked

No HLint release supports GHC 9.14 yet. HLint's port is in open pull
requests ([hlint#1673](https://github.com/ndmitchell/hlint/pull/1673) and
[hlint#1713](https://github.com/ndmitchell/hlint/pull/1713)). hslint-rs's
9.14 mode is checked against a reference built for this purpose:

- the rgoomar fork of HLint 3.10, with hlint#1713 merged in;
- the conflicts resolved to keep the fork's hint behaviour, and two
  accidental changes in the pull request undone (the inverted "decreases
  laziness" note, and type arguments counted as constructor arguments in
  "Use record patterns");
- built with GHC 9.14.1 against `ghc-lib-parser` 9.14.1.20251220 and
  `ghc-lib-parser-ex` 9.14.2.0. It passes all 1,176 of HLint's own tests.

On these inputs, hslint-rs `--ghc-version=9.14` gives byte-identical
output to that reference:

- All of GHC's source tree: `compiler/`, `libraries/`, `utils/`,
  `hadrian/`, `nofib/` and `testsuite/`. The checkout is newer than GHC
  9.14, so its testsuite has many files that use GHC 9.14 syntax.
- The 46,321-file production code base with its own configuration.
- HLint's 202 input/output tests.
- The roughly 80,000 fuzzed files used for GHC 9.12, and about 70,000
  more that mutate files using GHC 9.14 syntax. The only difference is the
  known `pprDeeper` case listed in the README.
- `tests/ghc_versions/`, which `cargo test` runs in both modes.
