# hslint-rs

A fast Rust port of [HLint](https://github.com/ndmitchell/hlint), the
Haskell linter. hslint-rs implements HLint 3.10 and is a drop-in
replacement for it: it reads the same `.hlint.yaml` files, takes the same
command-line flags, and prints the same hints, byte for byte, in every
output format.

The HLint that hslint-rs matches is the
[rgoomar fork](https://github.com/rgoomar/hlint) of HLint 3.10. The fork
is HLint's `master` branch at commit `1cc19085` (28 commits after the 3.10
release) with performance work, crash fixes and some hint fixes. Compared
with the 3.10 release on Hackage, the fork and hslint-rs have the newer
"Redundant module qualifier" hint and the changes to "Avoid lambda",
"Use unless", "Eta reduce" and "Functor law". On GHC's `compiler/`, the
3.10 release reports 9,074 ideas and hslint-rs 9,332, of which 9,064 are
the same.

## Speed

Wall-clock times on an Apple M5 Max (18 cores) for three linters: the HLint
3.10 release from Hackage, the rgoomar fork, and hslint-rs. The fork and
hslint-rs produce identical output. The release lints the same files but
reports slightly different ideas, as described above. Most times are the
median of three runs. Runs that take more than 40 seconds were run once.

| Code base | Files | HLint 3.10 release | rgoomar fork | hslint-rs | hslint-rs (PGO) | Speed-up on the release | Speed-up on the fork |
|---|---:|---:|---:|---:|---:|---:|---:|
| GHC `compiler/`, one thread (`-j1`) | 863 | 147 s | 18.5 s | 0.92 s | 0.85 s | 173x | 22x |
| GHC `compiler/`, `-j10` | 863 | 25.8 s | 3.5 s | 0.20 s | 0.18 s | 143x | 19x |
| GHC `testsuite/`, `-j10` | 11,851 | 159 s (1) | 77 s | 0.69 s | 0.59 s | 269x | 131x |
| A production code base, `-j10` | 46,321 | 460 s | 48 s | 1.66 s | 1.59 s | 289x | 30x |
| A production code base, default threads (2) | 46,321 | | 64 s | 1.28 s | 1.18 s | | 54x |

(1) Without the 25 files that stop the release with an exception: 19 files
that are not UTF-8 and 6 files that reach an `#error` directive. The fork
and hslint-rs report these files as parse errors.

(2) The fork and hslint-rs use one thread for each processor by default.
The release uses one thread by default, as in the first row.

Peak memory:

| Code base | HLint 3.10 release | rgoomar fork | hslint-rs |
|---|---:|---:|---:|
| GHC `compiler/`, `-j10` | 1,698 MB | 1,004 MB | 226 MB |
| GHC `testsuite/`, `-j10` | 2,781 MB | 1,463 MB | 472 MB |
| A production code base, `-j10` | 2,340 MB | 1,359 MB | 197 MB |

The binaries were the Nix builds of HLint 3.10 (GHC 9.10.1,
`ghc-lib-parser` 9.12.1.20250105), run without the wrapper script,
hslint-rs built with `cargo build --release`, and hslint-rs built with
`scripts/build-pgo.sh` (Profile-Guided Optimization). Speed-ups are for
the PGO build. The production code base was linted with its own
`.hlint.yaml` and 40 extra hint files.

## GHC versions

Like HLint, hslint-rs does not use your GHC. It parses with its own port
of GHC's parser, so the GHC version only matters for the syntax that your
code uses. By default the parser is GHC 9.12.1's, the one in HLint 3.10.
`--ghc-version=9.14` selects GHC 9.14.1's parser, for code that uses
syntax new in GHC 9.14, such as `import splice M`.
[GHC_COMPATIBILITY.md](GHC_COMPATIBILITY.md) explains this in detail.

| GHC | hslint-rs | HLint 3.10 |
|---|---|---|
| 9.10 | Supported | Supported |
| 9.12 | Supported | Supported |
| 9.14 | Supported with `--ghc-version=9.14` | Not supported: GHC 9.14 syntax is a parse error, and HLint 3.10 cannot be built with GHC 9.14 |

To use GHC 9.14 for every run, put the option in `.hlint.yaml`:

```yaml
- arguments: [--ghc-version=9.14]
```

hslint-rs has no dependency on a GHC installation, so one binary works
with every GHC version. CPP sees `__GLASGOW_HASKELL__` as `910`, as in the
HLint 3.10 builds, or `914` with `--ghc-version=9.14`.

## Compatibility with HLint

The output is checked against the rgoomar fork of HLint 3.10 on these
inputs. Each one is byte-identical, including the exit code:

- All of GHC's source tree: `compiler/`, `libraries/`, `utils/`,
  `hadrian/`, `nofib/` and `testsuite/` (about 17,500 files, including
  thousands of files that GHC's own tests expect not to parse). The
  testsuite comparison skips two files on which HLint itself crashes.
- A 46,000-file production code base with its own `.hlint.yaml` and 40
  extra hint files.
- hs-opentelemetry, hs-temporal-sdk and several smaller projects.
- HLint's input/output test suite (`tests/*.test`, 202 cases), run with
  `scripts/iotests.py`.
- Every test case embedded in HLint's hint sources (`src/Hint/*.hs`) and
  data files.
- About 80,000 mutated copies of files from GHC and the production code
  base, with random edits that mostly break them. These check that
  hslint-rs reports the same parse error as HLint: the same message,
  position and layout, and the same choice of error when a file has
  several. Some of the edits keep the code valid but add brackets, `$`
  and lambdas, which check the hints.

With `--ghc-version=9.14`, the output is checked on the same inputs, and
on about 70,000 more mutated files that use GHC 9.14 syntax, against
HLint built for GHC 9.14: the rgoomar fork with HLint's port to GHC 9.14
merged in. Each one is byte-identical too.
[GHC_COMPATIBILITY.md](GHC_COMPATIBILITY.md#ghc-914) describes that build.

These output modes are all identical: text (plain and coloured), `--json`,
`--serialise`, `--cc`, `--sarif`, `--report`, `--show`, `--find`,
`--default`, `--cross`, and `--generate-summary`, `--generate-summary-json`
and `--generate-config`. Parse errors are reported with GHC's messages,
spans and diagnostic codes.

Known differences:

- `--test` (HLint's own test suite) is not supported.
- `--datadir` is accepted and ignored, because the data files are built
  in.
- `--version` names hslint-rs. `--numeric-version` prints the HLint
  version that is implemented, `3.10`, so that tools that check it keep
  working.
- HLint 3.10 stops the whole run with an exception on two kinds of string
  that GHC 9.12.1's lexer cannot handle. GHC 9.12.3 fixed both, and
  hslint-rs lints these files as GHC 9.12.3 would. Other files are not
  affected. GHC's testsuite has one file of each kind:
  - `parser/should_run/T25609.hs` has multiline strings in which `{-`
    comes right after a quote, as in `"""{-"""`. HLint fails with
    `alex rule requiring context was invoked by alexScan`
    ([GHC #25609](https://gitlab.haskell.org/ghc/ghc/-/issues/25609)).
  - `parser/should_run/T25937.hs` has the escape `\^\` followed by a
    space, as in `"\^\ "`. HLint panics with `gap unexpectedly ended`
    ([GHC #25937](https://gitlab.haskell.org/ghc/ghc/-/issues/25937)).

  [GHC_COMPATIBILITY.md](GHC_COMPATIBILITY.md#ghc-912) gives the causes.
- Where HLint never finishes, because a CPP macro expands to itself
  (`#define A A`), hslint-rs stops expanding the macro and goes on.
- Where HLint stops with a divide-by-zero exception in a CPP condition
  (`#if 1/0`), hslint-rs takes the condition as false and goes on.
- GHC shortens very deeply nested expressions in some parse error
  messages to `...`, and hslint-rs prints them in full. This happens in
  about 1 in 10,000 of the mutated files.

## Building

The toolchain is managed with [mise](https://mise.jdx.dev):

```sh
mise install
mise exec -- cargo build --release
```

The binary is `target/release/hslint-rs`. To build with Profile-Guided
Optimization (about 10 to 15% faster; requires the `llvm-tools` rustup
component), run:

```sh
scripts/build-pgo.sh path/to/your/haskell/src
```

To use it in place of HLint, put `target/release/hslint-rs` on your `PATH`
as `hlint`, for example with a symbolic link.

## Usage

The command line is HLint's:

```sh
hslint-rs src                         # lint every .hs and .lhs file in src
hslint-rs src --json                  # machine-readable output
hslint-rs src --report                # write report.html
hslint-rs --git                       # lint the files git tracks
hslint-rs src --refactor --refactor-options="-i"   # apply hints with apply-refact
hslint-rs --default > .hlint.yaml     # a starting configuration file
hslint-rs src --ghc-version=9.14      # parse as GHC 9.14
```

Configuration is read from `.hlint.yaml` in the current directory, its
ancestors or the home directory, and from files given with `--hint`. See
HLint's documentation for the file format. `hslint-rs --help` lists every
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

## How it works

hslint-rs is a port of HLint and of the parts of GHC that HLint depends
on. Matching HLint exactly means reproducing GHC's parse trees, spans and
pretty-printing, so each module follows its Haskell original closely:

| Module | Port of |
|---|---|
| `lexer.rs`, `parser/` | GHC's `Lexer.x`, `Parser.y` and `PostProcess.hs`, including the layout algorithm and parse errors |
| `cpp.rs`, `unlit.rs` | cpphs, which HLint uses for CPP and literate Haskell |
| `header.rs`, `exts.rs`, `ghcflags.rs` | GHC's header pragma parsing, extension flags and `OPTIONS_GHC` flag checking |
| `fixity.rs` | Re-association of operators with fixities |
| `pretty/` | GHC's `Outputable` pretty-printer |
| `unify.rs`, `freevars.rs`, `scope.rs` | HLint's `GHC.Util` modules |
| `config.rs` | HLint's YAML configuration reader |
| `hint/` | HLint's 21 built-in hints, rule matching and classification |
| `idea.rs`, `output.rs`, `report.rs`, `hscolour.rs` | Output formats, including a port of HsColour |
| `cli.rs` | HLint's command line |
| `ghc.rs` | The GHC version (9.12 or 9.14) that the parser follows |

The speed comes from a hand-written parser, a pre-built index of the
configured rules, building only the ideas that will be reported, and
linting files in parallel.

## Testing

```sh
mise exec -- cargo test --release
```

runs five test suites that need nothing but this repository:

- `tests/hlint_io.rs` runs HLint's input/output tests (`tests/hlint/`,
  copied from HLint) and checks the output against HLint's expectations.
- `tests/hints.rs` lints the test cases from HLint's hint sources
  (`tests/hints/inputs/`) and compares the JSON output with HLint's.
- `tests/parse_errors.rs` lints small files that GHC's parser rejects
  (`tests/parse_errors/inputs/`, written by
  `scripts/mk_parse_error_cases.py`) and compares the JSON output with
  HLint's. It covers which error GHC reports first, the error positions
  and the message layout.
- `tests/lexer_crashes.rs` lints the two kinds of file on which HLint 3.10
  crashes (`tests/lexer_crashes/inputs/`). HLint has no output for these,
  so the expected output was checked by hand.
- `tests/ghc_versions.rs` lints files that use syntax new in GHC 9.14, and
  files where GHC 9.12 and 9.14 differ (`tests/ghc_versions/inputs/`), in
  both modes. It compares the JSON output with HLint 3.10's and with that
  of HLint built for GHC 9.14.

The `scripts/` directory has the comparison tools used during
development. They expect a reference HLint 3.10 binary (the path is set
at the top of each script):

- `cmpdir.sh DIR NAME [ARGS]` runs both linters on a directory with
  `--json` and summarises any differences with `compare.py`.
- `iotests.py HLINT_SOURCE_DIR` runs HLint's `tests/*.test` cases with
  both linters.

The environment variable `REF` selects another reference binary, and
`NEWARGS` gives arguments to hslint-rs only. For example, to compare the
GHC 9.14 mode:

```sh
REF=path/to/hlint-for-ghc-9.14 NEWARGS=--ghc-version=9.14 TAG=914 scripts/cmpdir.sh src src
```

`TAG` keeps the cached reference output of each binary apart.

## Licence

hslint-rs is a derivative of HLint and is distributed under the same
BSD-3-Clause licence; see `LICENSE.hlint`. The files in `data/` are
HLint's.
