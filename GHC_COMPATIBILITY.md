# GHC compatibility

This document explains which GHC versions hslint-rs works with, why, and
what is missing for GHC 9.14.

## Summary

| GHC | hslint-rs | HLint 3.10 |
|---|---|---|
| 9.10 | Supported. Code written for GHC 9.10 parses. | Supported. It also builds with GHC 9.10. |
| 9.12 | Supported. The parser is a port of GHC 9.12.1's. | Supported. It parses with GHC 9.12.1's parser. |
| 9.14 | Partly supported. Code parses unless it uses syntax that GHC 9.14 added, which is a parse error. | The same parsing. It cannot be built with GHC 9.14 ([hlint#1672](https://github.com/ndmitchell/hlint/issues/1672)). |

## How it works

### The parser decides, not your compiler

HLint does not use the GHC that compiles your project. It parses with
[`ghc-lib-parser`](https://hackage.haskell.org/package/ghc-lib-parser), a
copy of GHC's front end that is published as a library. HLint 3.10 (the
release and the [rgoomar fork](https://github.com/rgoomar/hlint)) uses
`ghc-lib-parser` 9.12.1.20250105, so it accepts the syntax of GHC 9.12.1,
whichever GHC builds your code.

hslint-rs is a port of that same parser to Rust: the lexer, the layout
rule, the grammar, the checks that GHC makes after parsing, and the error
messages. Neither tool type-checks or renames code, so only syntax
matters. A type error, an unknown name or a missing import never affects
the result.

### Two questions for each GHC version

Whether a GHC version works depends on two separate things:

1. **Can the tool run next to that GHC?** HLint is a Haskell program, and
   `ghc-lib-parser` 9.12 only builds with GHC 9.8, 9.10 and 9.12. So
   `cabal install hlint` fails with GHC 9.14, and a project on GHC 9.14
   needs an HLint binary that was built with an older GHC. hslint-rs is a
   Rust binary. It does not depend on any GHC installation.
2. **Can the parser read that version's code?** The parser accepts GHC
   9.12.1's syntax. GHC rarely removes syntax, so code for an older GHC
   parses. Code for a newer GHC parses unless it uses syntax that the
   newer GHC added.

### Extensions

The parser knows the 133 extensions of GHC 9.12.1. A `LANGUAGE` pragma
that names any other extension is a parse error (`Unsupported extension`).

HLint parses with most extensions on, so that a file parses whatever its
pragmas say. It leaves off the extensions that change the meaning of
ordinary code: `Arrows`, `UnboxedTuples`, `UnboxedSums`, `QuasiQuotes`,
`RecursiveDo`, `LexicalNegation`, `OverloadedRecordDot`,
`OverloadedRecordUpdate`, `TransformListComp`, `StaticPointers`,
`AlternativeLayoutRule`, `NegativeLiterals` and `MonadComprehensions`.
(`StarIsType` is also on this list, but it is part of the default
language, GHC2021, so it stays on.) A file's own `LANGUAGE` pragmas, `-X`
options in `.hlint.yaml` and `-X` flags on the command line change this
set. hslint-rs uses the same set.

### CPP

When a file uses CPP, both tools run [cpphs](https://hackage.haskell.org/package/cpphs),
not GHC's C preprocessor, with these macros:

- `__GLASGOW_HASKELL__` is `910`. HLint defines it as the version of the
  GHC that compiled HLint, and the HLint 3.10 builds that hslint-rs is
  checked against were compiled with GHC 9.10.1. It is not the version of
  the parser (9.12) or of your compiler. hslint-rs uses the same value.
- `__HLINT__` is `1`.
- `MIN_VERSION_GLASGOW_HASKELL` and the `MIN_VERSION_<package>` macros
  are not defined, so a condition such as `#if MIN_VERSION_base(4,20,0)`
  is false.

`--cpp-define` changes these, as in HLint:

```sh
hslint-rs src --cpp-define=__GLASGOW_HASKELL__=914
hslint-rs src '--cpp-define=MIN_VERSION_base(a,b,c)=1'
```

## GHC 9.10

GHC 9.12.1's parser reads code written for GHC 9.10. The GHC 9.12 release
notes list new syntax but no removed syntax. The 46,321-file production
code base that hslint-rs is tested on is built with GHC 9.10.1, and none
of its files fails to parse because of the GHC version. (Its one parse
error comes from its configuration, which turns off
`ForeignFunctionInterface`.)

GHC 9.12 added three extensions, which HLint turns on by default:
`MultilineStrings`, `OrPatterns` and `NamedDefaults`. With them on, `"""`
starts a multiline string, and `;` separates the alternatives of an
or-pattern in parentheses, as in `(Left 0; Right 0)`. Code written for
GHC 9.10 does not normally contain these forms.

Because `__GLASGOW_HASKELL__` is `910`, CPP takes the branches for GHC
9.10.

## GHC 9.12

This is the version that HLint 3.10 and hslint-rs implement. hslint-rs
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

hslint-rs lints a GHC 9.14 code base the way HLint 3.10 would if it could
be installed: files that do not use syntax new in GHC 9.14 give the same
hints, and files that do give a parse error. This table lists the new
syntax and the error that both tools report:

| GHC 9.14 syntax | Example | Result |
|---|---|---|
| `ExplicitLevelImports` and `ImplicitStagePersistence` | `{-# LANGUAGE ExplicitLevelImports #-}` | Parse error: `Unsupported extension` |
| Level imports | `import splice Data.List`, `import Data.List quote` | Parse error at `splice` or `quote` |
| Expressions in `SPECIALISE` pragmas | `{-# SPECIALISE f @Int False :: Int -> Char #-}` | Parse error at `@` |
| The `data` namespace in import and export lists | `import Data.List (data foldl)` | Parse error at `data` |
| Multiplicities on record fields | `data R = R { x %'Many :: Int }` | Parse error at `%` |
| A multiline string as a foreign import's entity | `foreign import ccall """f""" f :: Int` | Parse error at `"""` |
| A tab in a string gap | `"a\<tab>\b"` | Lexical error at the tab |

Other changes in GHC 9.14 do not affect parsing, so they make no
difference: visible `forall` in GADT constructors, type abstractions in
patterns needing `TypeAbstractions`, the order of `setField`'s arguments,
`-Wincomplete-record-selectors` in `-Wall`, and the deprecation of the
`pattern` namespace in import and export lists. `MonadComprehensions` now
implies `ParallelListComp`, which HLint turns on anyway.

### What full GHC 9.14 support needs

No HLint release parses GHC 9.14 syntax yet. HLint's port to
`ghc-lib-parser` 9.14 is in open pull requests
([hlint#1673](https://github.com/ndmitchell/hlint/pull/1673) and
[hlint#1713](https://github.com/ndmitchell/hlint/pull/1713)). Support in
hslint-rs needs:

1. The parser changes between `ghc-lib-parser` 9.12.1 and 9.14.1: the
   `splice` and `quote` keywords and the import declarations that use
   them, expressions in `SPECIALISE` pragmas, `data` items in import and
   export lists, field multiplicities, multiline strings in foreign
   imports, tabs in string gaps, and the two new extensions. The grammar,
   post-processing and lexer differ by about 900 lines between the two
   versions, and most of the difference is in the syntax tree rather than
   the syntax.
2. A reference to check the output against, as HLint 3.10 is now: a build
   of HLint from the pull requests above, or the first HLint release that
   uses `ghc-lib-parser` 9.14. Without one, there is no way to know which
   hints HLint gives on the new syntax, for example on an import with a
   level.
3. A choice of default. HLint 3.10 rejects the new syntax, so accepting it
   changes the output for those files. The new parser would be selected
   by an option until an HLint release makes it the default.
