# hslint

A fast Rust port of [HLint](https://github.com/ndmitchell/hlint), the
Haskell linter. hslint implements HLint 3.11 and is a drop-in replacement
for it: it reads the same `.hlint.yaml` files, takes the same command-line
flags, works with `apply-refact` (`--refactor`), and prints the same hints,
byte for byte, in every output format.

The exact behaviour hslint matches is the
[rgoomar fork](https://github.com/rgoomar/hlint), which is built on the
same commit as HLint 3.11 (`1cc19085`) with performance work, crash fixes,
and four upstream PRs. On the 46,321-file production code base below,
hslint's output is byte-identical to upstream HLint 3.11 (all 6,007
ideas). On GHC's `compiler/`, upstream HLint 3.11 reports 9,216 ideas and
hslint reports 9,332, of which 9,212 are identical: the fork skips 4
unsound "Eta reduce" suggestions in modules using `Strict` and adds 120
"Use underscore" suggestions when `NumericUnderscores` is enabled.

## Speed

Wall-clock times on an Apple M5 Max (18 cores) for three linters: the
HLint 3.11 release from Hackage, the rgoomar fork, and hslint (both a
standard release build and a PGO build). The fork and hslint produce
identical output; upstream HLint 3.11 produces byte-identical output on
the production code base and matches on 9,212 of 9,216 ideas on GHC's
`compiler/`. Most times are the median of three runs. Runs that take more
than 40 seconds were run once.

| Code base | Files | HLint 3.11 release | rgoomar fork | hslint | hslint (PGO) | Speed-up on the release | Speed-up on the fork |
|---|---:|---:|---:|---:|---:|---:|---:|
| GHC `compiler/`, one thread (`-j1`) | 863 | 169 s | 18.5 s | 0.92 s | 0.85 s | 199x | 22x |
| GHC `compiler/`, `-j10` | 863 | 29.2 s | 3.5 s | 0.20 s | 0.18 s | 162x | 19x |
| GHC `testsuite/`, `-j10` | 11,851 | 168 s (1) | 77 s | 0.69 s | 0.59 s | 285x | 131x |
| A production code base, `-j10` | 46,321 | 584 s | 48 s | 1.66 s | 1.59 s | 367x | 30x |
| A production code base, default threads (2) | 46,321 | | 64 s | 1.28 s | 1.18 s | | 54x |

(1) Without the 25 files that stop the release with an exception: 19 files
that are not UTF-8 and 6 files that reach an `#error` directive. The fork
and hslint report these files as parse errors.

(2) The fork and hslint use one thread for each processor by default.
The release uses one thread by default, as in the first row.

Peak memory (at `-j10`):

| Code base | HLint 3.11 release | rgoomar fork | hslint |
|---|---:|---:|---:|
| GHC `compiler/`, `-j10` | 2,528 MB | 1,004 MB | 226 MB |
| GHC `testsuite/`, `-j10` | 3,830 MB | 1,463 MB | 472 MB |
| A production code base, `-j10` | 2,444 MB | 1,359 MB | 197 MB |

HLint 3.11 was built from Hackage with GHC 9.10.1 (`ghc-lib-parser`
9.12.3.20251228); the fork was the Nix build (GHC 9.10.1, `ghc-lib-parser`
9.12.1.20250105) run without its wrapper script. hslint was measured with
`cargo build --release` and with `scripts/build-pgo.sh` (Profile-Guided
Optimization). Speed-ups are for the PGO build. The production code base
was linted with its own `.hlint.yaml` and 40 extra hint files.

## Installation

### Prebuilt binaries (macOS and Linux)

Install the latest GitHub Release (macOS arm64/x86_64 and Linux
x86_64/aarch64):

```sh
curl -fsSL https://raw.githubusercontent.com/rgoomar/hslint/main/install.sh | sh
```

This installs `hslint` to `~/.local/bin/hslint` and verifies its SHA-256
checksum. Pass `--as-hlint` to also create a `~/.local/bin/hlint` symlink:

```sh
curl -fsSL https://raw.githubusercontent.com/rgoomar/hslint/main/install.sh | sh -s -- --as-hlint
```

You can also download tarballs directly from the
[GitHub Releases](https://github.com/rgoomar/hslint/releases) page, or
set `HSLINT_INSTALL_DIR` and `HSLINT_VERSION` (for example `v0.2.0`).

### Nix

Run directly with flakes:

```sh
nix run github:rgoomar/hslint -- src
```

Or install into your profile:

```sh
nix profile install github:rgoomar/hslint
```

To install it as both `hslint` and `hlint`, use the `#hlint` package:

```sh
nix profile install github:rgoomar/hslint#hlint
```

### Building from source

The toolchain is managed with [mise](https://mise.jdx.dev) (or any Rust
1.85+ toolchain):

```sh
mise install
mise exec -- cargo build --release
```

The binary is `target/release/hslint`. To build with Profile-Guided
Optimization (about 10 to 15% faster; requires the `llvm-tools` rustup
component), run:

```sh
scripts/build-pgo.sh path/to/your/haskell/src
```

## Using hslint as a drop-in replacement for HLint

Because `hslint` accepts HLint's CLI flags, configuration files, and
output formats (including `--numeric-version` reporting `3.11`), you can
replace `hlint` in local development and CI with minimal changes.

### Local `PATH` shim

Create a symlink named `hlint` earlier on your `PATH` than any Haskell
`hlint` binary (or run `install.sh` with `--as-hlint`):

```sh
ln -sf ~/.local/bin/hslint ~/.local/bin/hlint
```

Check that it is active:

```sh
which hlint
hlint --version          # hslint v0.2.0, implementing HLint v3.11
hlint --numeric-version  # 3.11
```

Any Makefile, editor command, pre-commit hook, or shell script that
invokes `hlint` will now use `hslint`.

### Nix flakes and devShells

In a project `flake.nix`, use the `hlint` overlay to replace `pkgs.hlint`
everywhere in your devShell or checks:

```nix
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    hslint.url = "github:rgoomar/hslint";
  };

  outputs = { self, nixpkgs, hslint }:
    let
      pkgs = import nixpkgs {
        system = "aarch64-darwin";
        overlays = [ hslint.overlays.hlint ];
      };
    in {
      devShells.aarch64-darwin.default = pkgs.mkShell {
        packages = [ pkgs.hlint ]; # symlink to hslint
      };
    };
}
```

Or pull the shim package directly without an overlay:

```nix
packages = [ hslint.packages.${system}.hlint ];
```

### Refactoring with `apply-refact`

`hslint` supports `--refactor`, `--refactor-options`, `--with-refactor`,
and `--serialise`, including multi-file inplace refactoring and stdin
piping (used by editor integrations):

```sh
hlint src --refactor --refactor-options="-i"
hlint - --refactor < Foo.hs
```

`apply-refact`'s `refactor` binary must be on your `PATH` (or passed via
`--with-refactor`).

### Cabal / Stack CPP macros and GHC 9.14

Pass Cabal's generated macros header with `--cpp-file`:

```sh
hlint src --cpp-file=dist-newstyle/build/.../cabal_macros.h
```

For GHC 9.14 projects, add `--ghc-version=9.14` to `.hlint.yaml` so every
invocation uses the 9.14 parser:

```yaml
- arguments: [--ghc-version=9.14]
```

### Note on Haskell Language Server (HLS)

`haskell-language-server` links HLint as a Haskell library directly rather
than calling the `hlint` executable, so replacing the `hlint` binary
speeds up CLI, CI, pre-commit, Makefile, and editor-CLI workflows while
HLS continues to use its compiled-in HLint library.

## GHC versions

Like HLint, hslint does not use your GHC. It parses with its own port of
GHC's parser, so the GHC version only matters for the syntax that your
code uses. By default the parser is GHC 9.12.1's, the one in HLint 3.10
and 3.11. `--ghc-version=9.14` selects GHC 9.14.1's parser, for code that
uses syntax new in GHC 9.14, such as `import splice M`.
[GHC_COMPATIBILITY.md](GHC_COMPATIBILITY.md) explains this in detail.

| GHC | hslint | HLint 3.11 |
|---|---|---|
| 9.10 | Supported | Supported |
| 9.12 | Supported | Supported |
| 9.14 | Supported with `--ghc-version=9.14` | Not supported: GHC 9.14 syntax is a parse error, and HLint 3.11 cannot be built with GHC 9.14 |

hslint has no dependency on a GHC installation, so one binary works with
every GHC version. CPP sees `__GLASGOW_HASKELL__` as `910`, as in the
HLint builds, or `914` with `--ghc-version=9.14`.

## Compatibility with HLint

The output is checked against the rgoomar fork (HLint 3.11's hint set) on
these inputs. Each one is byte-identical, including the exit code:

- All of GHC's source tree: `compiler/`, `libraries/`, `utils/`,
  `hadrian/`, `nofib/` and `testsuite/` (about 17,500 files, including
  thousands of files that GHC's own tests expect not to parse). The
  testsuite comparison skips two files on which GHC 9.12.1's lexer
  crashes.
- A 46,000-file production code base with its own `.hlint.yaml` and 40
  extra hint files (also byte-identical to upstream HLint 3.11).
- hs-opentelemetry, hs-temporal-sdk and several smaller projects.
- HLint's input/output test suite (`tests/*.test`, 202 cases), run with
  `scripts/iotests.py`.
- Every test case embedded in HLint's hint sources (`src/Hint/*.hs`) and
  data files.
- About 80,000 mutated copies of files from GHC and the production code
  base, with random edits that mostly break them. These check that hslint
  reports the same parse error as HLint: the same message, position and
  layout, and the same choice of error when a file has several. Some of
  the edits keep the code valid but add brackets, `$` and lambdas, which
  check the hints.

With `--ghc-version=9.14`, the output is checked on the same inputs, and
on about 70,000 more mutated files that use GHC 9.14 syntax, against
HLint built for GHC 9.14: the rgoomar fork with HLint's port to GHC 9.14
merged in. Each one is byte-identical too.
[GHC_COMPATIBILITY.md](GHC_COMPATIBILITY.md#ghc-914) describes that build.

These output modes are all identical: text (plain and coloured), `--json`,
`--serialise`, `--cc`, `--sarif`, `--report`, `--show`, `--find`,
`--default`, `--cross`, `--refactor`, `--cpp-file`, and
`--generate-summary`, `--generate-summary-json` and `--generate-config`.
Parse errors are reported with GHC's messages, spans and diagnostic codes.

Known differences:

- `--test` (HLint's own test suite) is not supported.
- `--datadir` is accepted and ignored, because the data files are built
  in.
- `--version` names hslint. `--numeric-version` prints the HLint version
  that is implemented, `3.11`, so that tools that check it keep working.
- HLint builds using `ghc-lib-parser` 9.12.1 stop the whole run with an
  exception on two kinds of string that GHC 9.12.1's lexer cannot handle.
  GHC 9.12.3 fixed both, and hslint lints these files as GHC 9.12.3 would.
  Other files are not affected. GHC's testsuite has one file of each kind:
  - `parser/should_run/T25609.hs` has multiline strings in which `{-`
    comes right after a quote, as in `"""{-"""`. GHC 9.12.1 fails with
    `alex rule requiring context was invoked by alexScan`
    ([GHC #25609](https://gitlab.haskell.org/ghc/ghc/-/issues/25609)).
  - `parser/should_run/T25937.hs` has the escape `\^\` followed by a
    space, as in `"\^\ "`. GHC 9.12.1 panics with `gap unexpectedly ended`
    ([GHC #25937](https://gitlab.haskell.org/ghc/ghc/-/issues/25937)).

  [GHC_COMPATIBILITY.md](GHC_COMPATIBILITY.md#ghc-912) gives the causes.
- Where HLint never finishes, because a CPP macro expands to itself
  (`#define A A`), hslint stops expanding the macro and goes on.
- Where HLint stops with a divide-by-zero exception in a CPP condition
  (`#if 1/0`), hslint takes the condition as false and goes on.
- GHC shortens very deeply nested expressions in some parse error
  messages to `...`, and hslint prints them in full. This happens in
  about 1 in 10,000 of the mutated files.

## Usage

The command line is HLint's:

```sh
hslint src                         # lint every .hs and .lhs file in src
hslint src --json                  # machine-readable output
hslint src --report                # write report.html
hslint --git                       # lint the files git tracks
hslint src --refactor --refactor-options="-i"   # apply hints with apply-refact
hslint --default > .hlint.yaml     # a starting configuration file
hslint src --ghc-version=9.14      # parse as GHC 9.14
hslint --compile-hints=hints.bin --hint=.hlint.yaml   # pre-compile hints once
hslint --compiled-hints=hints.bin src/Foo.hs          # reuse compiled hints
```

Configuration is read from `.hlint.yaml` in the current directory, its
ancestors or the home directory, and from files given with `--hint`. See
HLint's documentation for the file format. `hslint --help` lists every
flag.

The exit code is 1 when there are hints (unless `--no-exit-code` is given)
or when a command-line or configuration error occurs, and 0 otherwise.

Text output is coloured when standard output is a terminal, `TERM` is not
`dumb` and `NO_COLOR` is unset. `--colour=always` and `--colour=never`
override this.

Two environment variables help with profiling:

- `HSLINT_FILE_TIMING=1` prints the time taken by each file to standard
  error.
- `HSLINT_HINT_TIMING=1` prints the time taken by each hint.

## Inline ignores and migration

Module- and declaration-level pragmas accept both `HLINT` and `HSLINT`
(`{-# HLINT ignore ... #-}`, `{-# HSLINT ignore ... #-}`,
`{- HLINT ignore ... -}`, `{- HSLINT ignore ... -}`, and
`{-# ANN ... "HLint: ignore ..." #-}` / `"HSLint: ignore ..."`).

In addition, hslint supports line-level and block-level ignore comments
using the explicit `hslint` prefix. Files that do not use these directives
remain byte-identical to HLint.

### Line ignores

Use `-- hslint: ignore` or hyphenated oxlint/eslint-style `-- hslint-ignore-next-line`
(case-insensitive):

```haskell
-- Trailing comment ignores hints starting on the same line:
foo xs = length xs == 0 -- hslint: ignore "Use null"
bar xs = (length xs == 0) -- hslint: ignore "Use null", "Redundant bracket" -- optional reason
baz xs = (length xs == 0) -- hslint-ignore-line

-- Standalone comment ignores hints starting on the next line (stackable):
-- hslint-ignore-next-line "Use null"
-- hslint-ignore-next-line "Redundant bracket"
qux xs = (length xs == 0)
```

Both `-- hslint: <directive>` and `-- hslint-<directive>` (with an optional
trailing `:`) support `ignore`, `ignore-line`, `ignore-next-line`,
`disable-line`, and `disable-next-line`, as well as block comment forms
(`{- hslint: ... -}`, `{- hslint-ignore-next-line ... -}`,
`{- HSLINT ignore-next-line ... -}`, `{-# HSLINT ignore-line ... #-}`).
Single hint names may be unquoted (`-- hslint-ignore-next-line Use null`).

### Ignore blocks

Disable hints across a range of lines with `disable` and re-enable them with
`enable` (an unclosed `disable` lasts until the end of the file):

```haskell
-- hslint-disable "Use null"
foo xs = length xs == 0
bar xs = length xs == 0
-- hslint-enable "Use null"

-- hslint: disable
baz x = f x
-- hslint: enable
```

Block comment forms (`{- HSLINT disable ... -}` / `{- HSLINT enable ... -}`,
`{-# HSLINT disable ... #-}` / `{-# HSLINT enable ... #-}`, `{- hslint: ... -}`,
and `{- hslint-disable ... -}`) work the same way.

### Migrating module-level ignores

`--migrate-ignores` converts module- and declaration-level `HLINT`/`HSLINT`
and `ANN` ignore pragmas into inline `hslint` comments:

- Emits `-- hslint-ignore-next-line "..."` above individual offending lines.
- Preserves leading Haddock doc comments (`-- |` and `{- | ... -}`) by using a
  trailing `-- hslint-ignore-line "..."` (or `{- hslint-ignore-line "..." -}`
  when the line already has a trailing `--` comment).
- Groups dense runs of 3 or more nearby occurrences of the same hint at the
  same layout level (with no active un-ignored occurrence in between) into
  `-- hslint-disable "..."` / `-- hslint-enable "..."` blocks.

```sh
hslint --migrate-ignores src            # rewrite files in place
hslint --migrate-ignores=dry-run src    # report changes without modifying files (exit 1 if any)
hslint --migrate-ignores=stdout Foo.hs  # print migrated source to stdout
hslint --migrate-ignores - < Foo.hs     # migrate stdin to stdout
```

Non-ignore pragmas (`warn`, `suggest`, `error`) and pragmas suppressing hints
without a placeable line span in the file are preserved.

## How it works

hslint is a port of HLint and of the parts of GHC that HLint depends on.
Matching HLint exactly means reproducing GHC's parse trees, spans and
pretty-printing, so each module follows its Haskell original closely:

| Module | Port of |
|---|---|
| `lexer.rs`, `parser/` | GHC's `Lexer.x`, `Parser.y` and `PostProcess.hs`, including the layout algorithm and parse errors |
| `cpp.rs`, `unlit.rs` | cpphs, which HLint uses for CPP and literate Haskell |
| `header.rs`, `exts.rs`, `ghcflags.rs` | GHC's header pragma parsing, extension flags and `OPTIONS_GHC` flag checking |
| `fixity.rs` | Re-association of operators with fixities |
| `pretty/` | GHC's `Outputable` pretty-printer (continuation-based HughesPJ) |
| `unify.rs`, `freevars.rs`, `scope.rs` | HLint's `GHC.Util` modules |
| `config.rs` | HLint's YAML configuration reader |
| `hint/` | HLint's 21 built-in hints, rule matching and classification |
| `idea.rs`, `output.rs`, `report.rs`, `hscolour.rs` | Output formats, including a port of HsColour |
| `inline_ignore.rs`, `migrate.rs` | Line/block ignore directives and module-to-line ignore migration |
| `cli.rs` | HLint's command line |
| `ghc.rs` | The GHC version (9.12 or 9.14) that the parser follows |

The speed comes from a hand-written parser with SIMD-accelerated scanning,
a continuation-stack HughesPJ pretty-printer, pre-indexed classification
and restriction tables, a flat name-pool rule matcher, `mimalloc`, and
parallel directory walking and linting.

## Testing

```sh
mise exec -- cargo test --release
```

runs seven test suites that need nothing but this repository:

- `tests/hlint_io.rs` runs HLint's input/output tests (`tests/hlint/`,
  copied from HLint) and checks the output against HLint's expectations.
- `tests/hints.rs` lints the test cases from HLint's hint sources
  (`tests/hints/inputs/`) and compares the JSON output with HLint's.
- `tests/parse_errors.rs` lints small files that GHC's parser rejects
  (`tests/parse_errors/inputs/`, written by
  `scripts/mk_parse_error_cases.py`) and compares the JSON output with
  HLint's. It covers which error GHC reports first, the error positions
  and the message layout.
- `scripts/parity-check.py` (run automatically by `.github/workflows/parity.yml`
  before every release) compares `hslint` against upstream Hackage HLint 3.11
  across a synthetic custom-YAML rule suite and 8 real-world Haskell
  repositories (`hlint`, `aeson`, `text`, `containers`, `bytestring`,
  `conduit`, `pandoc-types`, `cabal`), asserting byte-identical JSON output
  and exit codes.
- `tests/lexer_crashes.rs` lints the two kinds of file on which GHC 9.12.1
  crashes (`tests/lexer_crashes/inputs/`). HLint built with 9.12.1 has no
  output for these, so the expected output was checked by hand.
- `tests/ghc_versions.rs` lints files that use syntax new in GHC 9.14, and
  files where GHC 9.12 and 9.14 differ (`tests/ghc_versions/inputs/`), in
  both modes. It compares the JSON output with HLint's 9.12 and 9.14
  builds.
- `tests/ecosystem.rs` tests `--cpp-file`, `--numeric-version`,
  `--version`, `--json`, `--cc`, `--sarif`, `--serialise`, `--report`, and
  `--refactor` (single file, clean file, stdin `-`, GHC 9.14 mode, and
  multi-file `-i` when `refactor` is available).
- `tests/inline_ignores.rs` tests line ignores, block `disable`/`enable`
  directives, error reporting on malformed directives, `--show` and `--json`
  interaction, and `--migrate-ignores` (`write`, `dry-run`, `stdout`, stdin,
  and `.lhs`).

The `scripts/` directory has the comparison tools used during
development. They expect a reference HLint binary (the path is set at the
top of each script):

- `cmpdir.sh DIR NAME [ARGS]` runs both linters on a directory with
  `--json` and summarises any differences with `compare.py`.
- `iotests.py HLINT_SOURCE_DIR` runs HLint's `tests/*.test` cases with
  both linters.

The environment variable `REF` selects another reference binary, and
`NEWARGS` gives arguments to hslint only. For example, to compare the GHC
9.14 mode:

```sh
REF=path/to/hlint-for-ghc-9.14 NEWARGS=--ghc-version=9.14 TAG=914 scripts/cmpdir.sh src src
```

`TAG` keeps the cached reference output of each binary apart.

## Licence

hslint is a derivative of HLint and is distributed under the same
BSD-3-Clause licence; see `LICENSE.hlint`. The files in `data/` are
HLint's.
