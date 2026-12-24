# Changelog

All notable changes to `hslint` are documented in this file.

## v0.3.2 (2026-12-24)

### Performance

- Upgraded `mimalloc` from `0.1.52` (`libmimalloc-sys` `0.1.49`, mimalloc C v3.3.2) to the official Microsoft `mimalloc` `3.7.3` (`libmimalloc-sys` `3.7.3`, mimalloc C v3.7.3), enabling sized and small-allocation `GlobalAlloc` fast paths and upstream compiler flags (#9).
  - On Apple M5 Max (`cargo build --release`), peak memory dropped by **8% to 19%** across multi-file workloads (GHC `compiler/` `-j1`: `63.6 -> 51.7 MiB` (-18.8%); `-j10`: `155.4 -> 130.0 MiB` (-16.3%); default threads: `195.3 -> 166.5 MiB` (-14.7%); GHC `testsuite/` `-j10`: `268.5 -> 247.1 MiB` (-8.0%); production codebase `--git -j10`: `151.0 -> 134.1 MiB` (-11.2%)) alongside a **1.6% to 3.1%** wall-time speedup on CPU-bound runs (GHC `compiler/` `-j10`: `92.2 -> 89.4 ms`; default threads: `78.1 -> 75.7 ms`; `-j1`: `538.5 -> 530.1 ms`; single file `Setup.hs`: `8.7 -> 8.5 ms`).
- Added `[profile.dev.package.libmimalloc-sys] opt-level = 3` in `Cargo.toml` so dev and test builds compile the C allocator with full optimizations (#9).

### Changes

- Automated crates.io publishing via Trusted Publishing (OIDC) in `.github/workflows/release.yml` when pushing `v*` release tags (#8).

**Full Changelog**: https://github.com/rgoomar/hslint/compare/v0.3.1...v0.3.2

## v0.3.1 (2026-12-15)

### Highlights

- **Published `hslint` to crates.io**: install directly with `cargo install hslint` (requires Rust 1.88 or newer).

### Changes

- Trimmed the crates.io package archive via `include` in `Cargo.toml` so only source files, built-in data files, licenses, and documentation are shipped (omitting test fixtures and helper scripts).
- Lowered `rust-version` (MSRV) from `1.100.1` to `1.88` and added an MSRV check to CI.
- Added crate-level documentation to `src/lib.rs`.
- Removed PGO benchmarks and build instructions from `README.md` so benchmarks reflect the standard release binary (#6), and updated Cargo install instructions and badges for crates.io.

**Full Changelog**: https://github.com/rgoomar/hslint/compare/v0.3.0...v0.3.1

## v0.3.0 (2026-12-15)

### Highlights

- **Major performance and memory optimization pass** across YAML config loading, unification, rule matching, AST representation, pretty-printing, CPP preprocessing, built-in hints, and directory traversal, while keeping output byte-for-byte identical to upstream Hackage HLint 3.11 (#4).
- **Release tarballs now include the top-level BSD-3-Clause `LICENSE` file**, along with updated README documentation, `Cargo.toml` package metadata, and GitHub issue templates (#2, #3).

### Benchmarks (Apple M5 Max, 18 cores)

Compared to `v0.2.0` (standard release build / PGO build):

| Benchmark | Files | v0.2.0 | v0.3.0 | v0.3.0 (PGO) | vs HLint 3.11 (PGO) | Peak Memory (`-j10`) |
|---|---:|---:|---:|---:|---:|---|
| GHC `compiler/`, `-j1` | 863 | 0.92 s | 0.56 s | 0.52 s | 326x | |
| GHC `compiler/`, `-j10` | 863 | 0.20 s | 0.10 s | 0.09 s | 311x | 226 -> 153 MB |
| GHC `testsuite/`, `-j10` | 11,851 | 0.69 s | 0.17 s | 0.15 s | 1,091x | 472 -> 297 MB |
| Production codebase, `-j10` | 46,321 | 1.66 s | 0.94 s | 0.90 s | 651x | 197 -> 152 MB |
| Production codebase, default threads | 46,321 | 1.28 s | 0.81 s | 0.75 s | | |

Single-file startup also improved substantially (`22.4 ms -> 11.8 ms` with 43 YAML hint files; `12.0 ms -> 8.5 ms` with the built-in `data/hlint.yaml`), and `--compile-hints` dropped from `22.8 ms` to `12.8 ms`.

### Performance

- **YAML loading and startup**: Eliminated per-scalar `String` allocations and path cloning during YAML parsing, added ASCII fast paths for `within:` module names, simple imports, and single-identifier expressions, and parallelized multi-file YAML parsing (#4).
- **Unification, scope, and rule matching**: Replaced token-buffer flattening in `unify_def` with direct structural traversal, shrank `unify::E` to 16 bytes, moved `Scope` to a compact flat name pool with lazy indices, rewrote `freevars` with borrowed `&str` tracking, and added specialized matcher root tables, spine arity rejection, reusable scratch buffers, and precomputed rule/built-in bitmasks (#4).
- **Pretty-printing and built-in hints**: Added an O(1) `fits` lookahead shortcut and borrowed state in `pretty::doc`, cached per-element `ExplicitList` docs in the `Bracket` hint (4.6x faster on large list files), fused 6 expression-level built-in hints into a single AST pass, and added fast hash and Bloom-filter checks for restricted functions (#4).
- **AST layout, lexing, parsing, CPP, and I/O**: Boxed rare large AST variants (`LExpr`, `LStmt`, `LDecl`), removed hot token clones in the parser, added a straight-line ASCII `varid` lexer path, switched `cpp::tokenise` to borrowed slices, reused thread-local file read buffers, and fused directory walking with parallel linting (#4).

### Documentation, Packaging, and Fixes

- Polished `README.md` with quick start instructions, GitHub Actions and `cargo install` examples, and upstream HLint 3.11 benchmarks (#2, #3).
- Added a top-level BSD-3-Clause `LICENSE` file (bundled in release tarballs), `Cargo.toml` crate metadata (`rust-version = "1.100.1"`), and bug report / parity mismatch GitHub issue templates (#2).
- Fixed `install.sh --help` when piped through `curl | sh`, enforced `--locked` in CI tests, and removed machine-specific paths from helper scripts (#2).
- Added `CHANGELOG.md` and updated the release workflow to publish curated release notes from it.

### Upgrade Notes

- **Precompiled hints cache (`--compiled-hints`)**: The binary cache format version changed (`FORMAT_VERSION` 2 to 9) alongside the `v0.3.0` bump. Regenerate any existing cache files with `hslint --compile-hints`.

**Full Changelog**: https://github.com/rgoomar/hslint/compare/v0.2.0...v0.3.0

## v0.2.0 (2026-12-10)

- Added pre-compiled hints cache (`--compile-hints` / `--compiled-hints`) and deterministic cache serialization.
- Added live multi-codebase differential parity checks against upstream Hackage HLint 3.11 to the release pipeline.
- Aligned `hslint` output with upstream Hackage HLint 3.11.

**Full Changelog**: https://github.com/rgoomar/hslint/compare/v0.1.0...v0.2.0

## v0.1.0 (2026-12-10)

- Initial public release of `hslint`, a fast Rust drop-in replacement for HLint 3.11.
- Prebuilt binaries for macOS (`arm64`, `x86_64`) and Linux (`x86_64`, `aarch64`), `install.sh`, and Nix flake support.
