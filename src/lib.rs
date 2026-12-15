//! A fast Rust drop-in replacement for [HLint](https://github.com/ndmitchell/hlint),
//! the Haskell linter.
//!
//! `hslint` is primarily distributed as a command-line binary (`cargo install hslint`).
//! The library modules exported here are internal implementation details and are not
//! covered by semantic versioning guarantees.

pub mod annotate;
pub mod ast;
pub mod cache;
pub mod cli;
pub mod compute;
pub mod config;
pub mod cpp;
pub mod exts;
pub mod fixity;
pub mod freevars;
pub mod ghc;
pub mod ghcflags;
pub mod header;
pub mod hint;
pub mod hs;
pub mod hscolour;
pub mod hschar;
pub mod idea;
pub mod lexer;
pub mod module;
pub mod output;
pub mod parser;
pub mod pragmas;
pub mod pretty;
pub mod report;
pub mod scope;
pub mod span;
pub mod summary;
pub mod timing;
pub mod unify;
pub mod unlit;
pub mod visit;
