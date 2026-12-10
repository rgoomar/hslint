//! The GHC version whose parser hslint-rs follows.
//!
//! HLint 3.10 parses with GHC 9.12.1's parser (`ghc-lib-parser`
//! 9.12.1.20250105), and that is the default. `--ghc-version=9.14` selects
//! GHC 9.14.1's parser instead, as in HLint built with `ghc-lib-parser`
//! 9.14.1.20251220. A run lints every file with one version, so the version
//! is a process-wide setting, chosen before any file is parsed.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum GhcVersion {
    /// GHC 9.12.1, the parser of HLint 3.10.
    V912,
    /// GHC 9.14.1.
    V914,
}

impl GhcVersion {
    /// Read a version as given to `--ghc-version`.
    pub fn read(s: &str) -> Option<GhcVersion> {
        match s {
            "9.12" => Some(GhcVersion::V912),
            "9.14" => Some(GhcVersion::V914),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            GhcVersion::V912 => "9.12",
            GhcVersion::V914 => "9.14",
        }
    }

    /// The value of `__GLASGOW_HASKELL__` for CPP. HLint defines it as the
    /// version of the GHC that compiled HLint: GHC 9.10 for the HLint 3.10
    /// builds, and GHC 9.14 for HLint built for GHC 9.14.
    pub fn glasgow_haskell(self) -> &'static str {
        match self {
            GhcVersion::V912 => "910",
            GhcVersion::V914 => "914",
        }
    }
}

static VERSION: AtomicU8 = AtomicU8::new(GhcVersion::V912 as u8);

/// Select the GHC version for the rest of the run.
pub fn set_version(v: GhcVersion) {
    VERSION.store(v as u8, Ordering::Relaxed);
}

/// The GHC version of the run.
pub fn version() -> GhcVersion {
    if VERSION.load(Ordering::Relaxed) == GhcVersion::V914 as u8 {
        GhcVersion::V914
    } else {
        GhcVersion::V912
    }
}

/// Whether the run follows GHC 9.14.
pub fn is_914() -> bool {
    version() == GhcVersion::V914
}
