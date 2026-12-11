# hslint

A fast Rust drop-in replacement for [HLint](https://github.com/ndmitchell/hlint), the Haskell linter.

[![CI](https://github.com/rgoomar/hslint/actions/workflows/ci.yml/badge.svg)](https://github.com/rgoomar/hslint/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/rgoomar/hslint)](https://github.com/rgoomar/hslint/releases)
[![License: BSD-3-Clause](https://img.shields.io/badge/license-BSD--3--Clause-blue.svg)](LICENSE)

`hslint` implements HLint 3.11 in Rust. It reads the same `.hlint.yaml` files, accepts the same command-line flags, works with `apply-refact` (`--refactor`), and produces byte-for-byte identical hints across every output format.

- **160x to 360x faster than HLint 3.11** with **~10x lower peak memory**: lints GHC's `compiler/` in **0.18 s** (vs 29.2 s) and a 46,000-file codebase in **1.2 s** (vs nearly 10 minutes).
- **Drop-in compatible**: same `.hlint.yaml` rules, CLI flags, exit codes, and output formats (`--json`, `--sarif`, `--cc`, `--report`, `--refactor`, `--cpp-file`, and more), verified byte-for-byte against upstream Hackage HLint 3.11 on every release.
- **Standalone binary, no GHC required**: ships with its own Rust port of GHC's parser, so a single binary works across every Haskell project without matching your GHC version.
- **GHC 9.10, 9.12, and 9.14 support**: defaults to GHC 9.12 (matching HLint 3.11), with GHC 9.14 syntax supported today via `--ghc-version=9.14`.

## Quick start

Install the latest release (macOS and Linux):

```sh
curl -fsSL https://raw.githubusercontent.com/rgoomar/hslint/main/install.sh | sh
```

Then lint your project:

```sh
hslint src
```

Or try it immediately with Nix, without installing:

```sh
nix run github:rgoomar/hslint -- src
```

To install `hslint` as a drop-in `hlint` replacement (`~/.local/bin/hlint` symlink), pass `--as-hlint`:

```sh
curl -fsSL https://raw.githubusercontent.com/rgoomar/hslint/main/install.sh | sh -s -- --as-hlint
```

## Benchmarks

Wall-clock times on an Apple M5 Max (18 cores) comparing three linters: the upstream HLint 3.11 release from Hackage, the [rgoomar fork](https://github.com/rgoomar/hlint) (an optimized Haskell fork of HLint 3.11), and `hslint` (standard release build and Profile-Guided Optimization build). Most times are the median of three runs; runs taking over 40 seconds were run once.

| Codebase | Files | HLint 3.11 | rgoomar fork | hslint | hslint (PGO) | vs HLint 3.11 | vs fork |
|---|---:|---:|---:|---:|---:|---:|---:|
| GHC `compiler/`, `-j1` | 863 | 169 s | 18.5 s | 0.92 s | 0.85 s | 199x | 22x |
| GHC `compiler/`, `-j10` | 863 | 29.2 s | 3.5 s | 0.20 s | 0.18 s | 162x | 19x |
| GHC `testsuite/`, `-j10` | 11,851 | 168 s (1) | 77 s | 0.69 s | 0.59 s | 285x | 131x |
| Production codebase, `-j10` | 46,321 | 584 s | 48 s | 1.66 s | 1.59 s | 367x | 30x |
| Production codebase, default threads (2) | 46,321 | | 64 s | 1.28 s | 1.18 s | | 54x |

(1) Excludes 25 files that stop upstream HLint 3.11 with an exception (19 non-UTF-8 files and 6 files reaching an `#error` directive). Both the fork and `hslint` report these as parse errors instead of crashing.

(2) The fork and `hslint` default to one thread per processor. Upstream HLint 3.11 defaults to one thread (`-j1`).

Peak memory usage at `-j10`:

| Codebase | HLint 3.11 | rgoomar fork | hslint |
|---|---:|---:|---:|
| GHC `compiler/`, `-j10` | 2,528 MB | 1,004 MB | 226 MB |
| GHC `testsuite/`, `-j10` | 3,830 MB | 1,463 MB | 472 MB |
| Production codebase, `-j10` | 2,444 MB | 1,359 MB | 197 MB |

*Methodology: HLint 3.11 was built from Hackage with GHC 9.10.1 (`ghc-lib-parser` 9.12.3.20251228). The rgoomar fork was the Nix build (GHC 9.10.1, `ghc-lib-parser` 9.12.1.20250105) run without its wrapper script. `hslint` was measured with `cargo build --release` and with `scripts/build-pgo.sh`; speedups are for the PGO build. The production codebase was linted with its own `.hlint.yaml` and 40 extra hint files.*

## Installation

### Prebuilt binaries (macOS and Linux)

Prebuilt tarballs are published on [GitHub Releases](https://github.com/rgoomar/hslint/releases) for macOS (`arm64`, `x86_64`) and Linux (`x86_64`, `aarch64`).

Install the latest release to `~/.local/bin/hslint` (with SHA-256 checksum verification):

```sh
curl -fsSL https://raw.githubusercontent.com/rgoomar/hslint/main/install.sh | sh
```

Pass `--as-hlint` to also create a `~/.local/bin/hlint` symlink:

```sh
curl -fsSL https://raw.githubusercontent.com/rgoomar/hslint/main/install.sh | sh -s -- --as-hlint
```

You can customize the install location or pin a release with `HSLINT_INSTALL_DIR` and `HSLINT_VERSION` (for example `v0.2.0`), or download the tarballs directly from the [Releases](https://github.com/rgoomar/hslint/releases) page.

### Nix

Run directly with flakes:

```sh
nix run github:rgoomar/hslint -- src
```

Install into your profile:

```sh
nix profile install github:rgoomar/hslint
```

Install as both `hslint` and `hlint`:

```sh
nix profile install github:rgoomar/hslint#hlint
```

### Cargo / Building from source

Requires Rust 1.100.1 or newer:

```sh
cargo install --git https://github.com/rgoomar/hslint
```

Or clone and build locally:

```sh
git clone https://github.com/rgoomar/hslint.git
cd hslint
cargo build --release
```

The compiled binary is at `target/release/hslint`. To build with Profile-Guided Optimization (roughly 10 to 15% faster; requires the `llvm-tools` rustup component):

```sh
scripts/build-pgo.sh path/to/your/haskell/src
```

## Usage

`hslint` uses the same command-line interface as HLint:

```sh
hslint src                                     # lint every .hs and .lhs file in src
hslint --git                                   # lint files tracked by git
hslint src --json                              # machine-readable JSON output
hslint src --sarif                             # SARIF output (e.g. GitHub Code Scanning)
hslint src --report                            # generate an HTML report (report.html)
hslint src --refactor --refactor-options="-i"  # apply hints in place via apply-refact
hslint --default > .hlint.yaml                 # generate a starting configuration file
hslint src --ghc-version=9.14                  # parse using GHC 9.14 syntax
```

For build systems (such as Buck2 or Bazel) or pre-commit hooks that invoke the linter across many small runs with a large `.hlint.yaml` configuration, you can pre-compile your hints once and reuse the binary cache:

```sh
hslint --compile-hints=hints.bin --hint=.hlint.yaml
hslint --compiled-hints=hints.bin src/Foo.hs
```

**Configuration and defaults:**

- Configuration is read from `.hlint.yaml` in the current directory, parent directories, or your home directory, plus any files passed via `--hint`. See [HLint's documentation](https://github.com/ndmitchell/hlint#customizing-the-hints) for the YAML format, and run `hslint --help` for the full flag list.
- Exit code is `1` when hints are reported (unless `--no-exit-code` is passed) or on a CLI/config error, and `0` otherwise.
- Colored output is enabled automatically when stdout is a terminal, `TERM` is not `dumb`, and `NO_COLOR` is unset. Override with `--color=always` or `--color=never` (HLint's `--colour` spelling is also accepted).
- Profiling helpers: set `HSLINT_FILE_TIMING=1` to print per-file timings to stderr, or `HSLINT_HINT_TIMING=1` to print per-hint timings.

## Using hslint as a drop-in replacement for HLint

Because `hslint` matches HLint's CLI flags, configuration files, exit codes, and output formats (including `--numeric-version` reporting `3.11`), you can swap it in for `hlint` locally and in CI with minimal changes.

### Local `PATH` shim

Create a `hlint` symlink earlier on your `PATH` than any Haskell `hlint` binary (or run `install.sh` with `--as-hlint`):

```sh
ln -sf ~/.local/bin/hslint ~/.local/bin/hlint
```

Verify that it is active:

```sh
which hlint
hlint --version          # hslint v0.2.0, implementing HLint v3.11
hlint --numeric-version  # 3.11
```

Any Makefile, editor command, pre-commit hook, or shell script that invokes `hlint` will now use `hslint`.

### GitHub Actions

```yaml
- name: Install hslint
  run: |
    curl -fsSL https://raw.githubusercontent.com/rgoomar/hslint/main/install.sh | sh -s -- --as-hlint
    echo "$HOME/.local/bin" >> "$GITHUB_PATH"
- name: Run HLint
  run: hlint src
```

### Nix flakes and devShells

Use the `hlint` overlay in your `flake.nix` to replace `pkgs.hlint` across your devShell or checks:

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

Or reference the shim package directly without an overlay:

```nix
packages = [ hslint.packages.${system}.hlint ];
```

### Refactoring with `apply-refact`

`hslint` supports `--refactor`, `--refactor-options`, `--with-refactor`, and `--serialise`, including multi-file in-place refactoring and stdin piping used by editor integrations:

```sh
hlint src --refactor --refactor-options="-i"
hlint - --refactor < Foo.hs
```

`apply-refact`'s `refactor` executable must be on your `PATH` (or passed with `--with-refactor`).

### Cabal / Stack CPP macros and GHC 9.14

Pass Cabal's generated macros header with `--cpp-file`:

```sh
hlint src --cpp-file=dist-newstyle/build/.../cabal_macros.h
```

For GHC 9.14 projects, add `--ghc-version=9.14` to `.hlint.yaml` so every invocation uses the 9.14 parser:

```yaml
- arguments: [--ghc-version=9.14]
```

### Note on Haskell Language Server (HLS)

`haskell-language-server` links HLint as a Haskell library directly rather than invoking the `hlint` executable. Replacing the `hlint` binary speeds up CLI, CI, pre-commit, Makefile, and editor-CLI workflows, while HLS continues to use its compiled-in HLint library.

## GHC versions

Like HLint, `hslint` does not invoke your GHC compiler. It parses source files with its own port of GHC's parser, so the GHC version only matters for the syntax your code uses. By default, `hslint` uses GHC 9.12.1's parser (the same parser used by HLint 3.11). Passing `--ghc-version=9.14` selects GHC 9.14.1's parser for code using syntax introduced in GHC 9.14, such as `import splice M`. See [GHC_COMPATIBILITY.md](GHC_COMPATIBILITY.md) for the full breakdown.

| GHC | hslint | HLint 3.11 |
|---|---|---|
| 9.10 | Supported | Supported |
| 9.12 | Supported | Supported |
| 9.14 | Supported with `--ghc-version=9.14` | Not supported (GHC 9.14 syntax is a parse error, and HLint 3.11 cannot be built with GHC 9.14) |

Because `hslint` has no dependency on a GHC installation, a single binary works across every GHC version. CPP sees `__GLASGOW_HASKELL__` as `910` by default (matching HLint builds compiled with GHC 9.10), or `914` with `--ghc-version=9.14`. Both can be overridden with `--cpp-define`.

## Compatibility with HLint

Every release is gated by automated differential parity testing (`.github/workflows/parity.yml`) that runs both upstream Hackage HLint 3.11 and `hslint` across a synthetic custom-YAML rule suite and 8 real-world Haskell repositories (`hlint`, `aeson`, `text`, `containers`, `bytestring`, `conduit`, `pandoc-types`, and `cabal`), asserting identical exit codes and byte-identical JSON output (including with `--compiled-hints`).

In addition, `hslint` has been differential-tested against HLint 3.11 across:

- **GHC's source tree**: `compiler/`, `libraries/`, `utils/`, `hadrian/`, `nofib/`, and `testsuite/` (~17,500 files, including thousands of intentional parse-error tests).
- **A 46,321-file production Haskell codebase** with its own `.hlint.yaml` and 40 extra hint files: byte-identical to upstream HLint 3.11 across all 6,007 ideas.
- **Open-source libraries**: `hs-opentelemetry`, `hs-temporal-sdk`, and smaller projects.
- **HLint's own test suites**: all 202 input/output tests (`tests/*.test`) and every test case embedded in HLint's hint sources (`src/Hint/*.hs`) and data files.
- **Differential fuzzing**: ~80,000 mutated files for GHC 9.12 and ~70,000 more for GHC 9.14, verifying parse error messages, positions, layout, error precedence, and hints.

With `--ghc-version=9.14`, the same corpus is verified byte-for-byte against HLint built with GHC 9.14's parser (see [GHC_COMPATIBILITY.md](GHC_COMPATIBILITY.md#ghc-914)).

All output formats and modes match HLint identically: plain and colored text, `--json`, `--serialise`, `--cc`, `--sarif`, `--report`, `--show`, `--find`, `--default`, `--cross`, `--refactor`, `--cpp-file`, `--generate-summary`, `--generate-summary-json`, and `--generate-config`. Parse errors use GHC's diagnostic codes, spans, and message formatting.

### Known differences

- `--test` (HLint's internal test runner) is not supported.
- `--datadir` is accepted and ignored, since the built-in hint data files are compiled into the binary.
- `--version` identifies `hslint`; `--numeric-version` prints `3.11` so version checks in existing tools keep working.
- **Unsound hint guards**: in modules with `{-# LANGUAGE Strict #-}`, `hslint` skips unsound `Eta reduce`, `Avoid lambda`, and ``Avoid lambda using `infix` `` suggestions (4 suggestions on GHC's `compiler/`). Under `RebindableSyntax`, it skips `Use guards`.
- **Crash and hang fixes**:
  - Two `ghc-lib-parser` 9.12.1 lexer crashes ([GHC #25609](https://gitlab.haskell.org/ghc/ghc/-/issues/25609) on `"""{-"""` multiline strings and [GHC #25937](https://gitlab.haskell.org/ghc/ghc/-/issues/25937) on `"\^\ "` escapes) are handled using GHC 9.12.3's lexer rules instead of aborting the run (see [GHC_COMPATIBILITY.md](GHC_COMPATIBILITY.md#ghc-912)).
  - Self-referential CPP macros (`#define A A`) stop expanding instead of hanging forever.
  - Division by zero in CPP conditionals (`#if 1/0`) evaluates to false instead of crashing.
  - Non-UTF-8 files and `#error` directives are reported as parse errors rather than aborting the whole run.
- **Deeply nested parse errors**: GHC shortens very deeply nested expressions in some parse error messages to `...`, while `hslint` prints them in full (seen in roughly 1 in 10,000 fuzzed files).

## How it works

`hslint` is a faithful port of HLint and the parts of GHC's front end that HLint depends on. Matching HLint byte-for-byte requires reproducing GHC's parse trees, source spans, and pretty-printer, so each module tracks its Haskell counterpart closely:

| Module | Port of |
|---|---|
| `lexer.rs`, `parser/` | GHC's `Lexer.x`, `Parser.y`, and `PostProcess.hs`, including layout and parse errors |
| `cpp.rs`, `unlit.rs` | `cpphs`, used by HLint for CPP preprocessing and literate Haskell |
| `header.rs`, `exts.rs`, `ghcflags.rs` | GHC's header pragma parsing, extension flags, and `OPTIONS_GHC` checking |
| `fixity.rs` | Operator fixity re-association |
| `pretty/` | GHC's `Outputable` pretty-printer (continuation-based HughesPJ) |
| `unify.rs`, `freevars.rs`, `scope.rs` | HLint's `GHC.Util` modules |
| `config.rs`, `cache.rs` | HLint's YAML configuration reader and `--compile-hints` binary cache |
| `hint/` | HLint's 21 built-in hints, rule matching, and classification |
| `idea.rs`, `output.rs`, `report.rs`, `hscolour.rs` | Output formats, including a port of HsColour |
| `cli.rs` | HLint's command-line interface |
| `ghc.rs` | GHC version selection (`9.12` or `9.14`) |

Performance comes from a hand-written parser with SIMD-accelerated lexing, a continuation-stack HughesPJ pretty-printer, pre-indexed classification and restriction tables, a flat name-pool rule matcher, `mimalloc`, and parallel directory traversal and linting.

## Contributing and testing

Found a file where `hslint` and HLint 3.11 disagree, or hit an unexpected parse error? Please [open an issue](https://github.com/rgoomar/hslint/issues) with a minimal `.hs` snippet (and `.hlint.yaml`, if relevant).

Run the self-contained test suite with:

```sh
cargo test --release
```

This runs six integration test suites that require no external tools:

- `tests/hlint_io.rs`: HLint's input/output tests (`tests/hlint/`, copied from HLint).
- `tests/hints.rs`: test cases from HLint's hint sources (`tests/hints/inputs/`) checked against HLint's JSON output.
- `tests/parse_errors.rs`: parse error precedence, positions, and message layout (`tests/parse_errors/inputs/`, generated by `scripts/mk_parse_error_cases.py`).
- `tests/lexer_crashes.rs`: files triggering GHC 9.12.1 lexer crashes (`tests/lexer_crashes/inputs/`), verified against GHC 9.12.3 behavior.
- `tests/ghc_versions.rs`: GHC 9.14 syntax and 9.12-vs-9.14 differences (`tests/ghc_versions/inputs/`), tested in both modes.
- `tests/ecosystem.rs`: `--cpp-file`, `--version`, `--numeric-version`, `--json`, `--cc`, `--sarif`, `--serialise`, `--report`, `--compiled-hints`, and `--refactor` (single file, clean file, stdin `-`, GHC 9.14 mode, and multi-file `-i` when `refactor` is installed).

### Differential parity scripts

The `scripts/` directory contains tools for comparing `hslint` directly against an upstream `hlint` binary:

- `scripts/parity-check.py --hlint /path/to/hlint --hslint target/release/hslint` runs the same live differential check as `.github/workflows/parity.yml` across synthetic custom-YAML rules and 8 real-world Haskell repositories.
- `scripts/cmpdir.sh DIR NAME [ARGS]` compares `--json` output on a directory and summarizes any differences with `scripts/compare.py`.
- `scripts/iotests.py HLINT_SOURCE_DIR` runs HLint's `tests/*.test` cases through both linters.

For `cmpdir.sh` and `iotests.py`, set `REF=/path/to/hlint` to pick a specific reference binary (defaults to `hlint` on `PATH`), `NEWARGS` to pass extra flags to `hslint` only, and `TAG` to separate cached reference outputs:

```sh
REF=/path/to/hlint-for-ghc-9.14 NEWARGS=--ghc-version=9.14 TAG=914 scripts/cmpdir.sh src src
```

## License

`hslint` is a derivative of [HLint](https://github.com/ndmitchell/hlint) (copyright Neil Mitchell) and is distributed under the same BSD-3-Clause license. See [LICENSE](LICENSE) and [LICENSE.hlint](LICENSE.hlint). The hint data files in `data/` are from HLint.
