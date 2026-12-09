# hslint-rs

A fast Rust port of [HLint](https://github.com/ndmitchell/hlint), the
Haskell linter. hslint-rs implements HLint 3.10 and is a drop-in
replacement for it: it reads the same `.hlint.yaml` files, takes the same
command-line flags, and prints the same hints, byte for byte, in every
output format.

## Speed

Wall-clock times on an Apple M5 Max (18 cores). Each pair of runs produces
identical output.

| Code base | Files | HLint 3.10 | hslint-rs | Speed-up |
|---|---:|---:|---:|---:|
| GHC `compiler/`, one thread (`-j1`) | 863 | 18.2 s | 2.3 s | 8x |
| GHC `compiler/`, `-j10` | 863 | 3.3 s | 0.5 s | 6x |
| GHC `testsuite/`, `-j10` | 11,851 | 80 s | 1.6 s | 50x |
| A 46,000-file production code base, default threads | 46,321 | 63 s | 4.6 s | 14x |

Peak memory on GHC `compiler/` with `-j10` is 212 MB, against 958 MB for
HLint.

## Compatibility

The output is checked against HLint 3.10 (the
[rgoomar fork](https://github.com/rgoomar/hlint)) on these inputs. Each one
is byte-identical, including the exit code:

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
- Where HLint crashes (for example on two files in GHC's testsuite, which
  break GHC's lexer), hslint-rs reports the hints for the file.
- Where HLint never finishes, because a CPP macro expands to itself
  (`#define A A`), hslint-rs stops expanding the macro and goes on.

## Building

The toolchain is managed with [mise](https://mise.jdx.dev):

```sh
mise install
mise exec -- cargo build --release
```

The binary is `target/release/hslint-rs`. To use it in place of HLint, put
it on your `PATH` as `hlint`, for example with a symbolic link.

## Usage

The command line is HLint's:

```sh
hslint-rs src                         # lint every .hs and .lhs file in src
hslint-rs src --json                  # machine-readable output
hslint-rs src --report                # write report.html
hslint-rs --git                       # lint the files git tracks
hslint-rs src --refactor --refactor-options="-i"   # apply hints with apply-refact
hslint-rs --default > .hlint.yaml     # a starting configuration file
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

The speed comes from a hand-written parser, a pre-built index of the
configured rules, building only the ideas that will be reported, and
linting files in parallel.

## Testing

```sh
mise exec -- cargo test --release
```

runs three test suites that need nothing but this repository:

- `tests/hlint_io.rs` runs HLint's input/output tests (`tests/hlint/`,
  copied from HLint) and checks the output against HLint's expectations.
- `tests/hints.rs` lints the test cases from HLint's hint sources
  (`tests/hints/inputs/`) and compares the JSON output with HLint's.
- `tests/parse_errors.rs` lints small files that GHC's parser rejects
  (`tests/parse_errors/inputs/`, written by
  `scripts/mk_parse_error_cases.py`) and compares the JSON output with
  HLint's. It covers which error GHC reports first, the error positions
  and the message layout.

The `scripts/` directory has the comparison tools used during
development. They expect a reference HLint 3.10 binary (the path is set
at the top of each script):

- `cmpdir.sh DIR NAME [ARGS]` runs both linters on a directory with
  `--json` and summarises any differences with `compare.py`.
- `iotests.py HLINT_SOURCE_DIR` runs HLint's `tests/*.test` cases with
  both linters.

## Licence

hslint-rs is a derivative of HLint and is distributed under the same
BSD-3-Clause licence; see `LICENSE.hlint`. The files in `data/` are
HLint's.
