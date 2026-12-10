//! Pre-compiled hints cache (`--compile-hints` / `--compiled-hints`).
//!
//! Serializes parsed YAML settings and the compiled `Hints` index into a single
//! binary file so build systems such as Buck2 can compile hint configs once and
//! reuse them across thousands of single-file actions.

use crate::fixity::FixityInfo;
use crate::ghc::GhcVersion;
use crate::hint::Hints;
use serde::{Deserialize, Serialize};
use std::path::Path;

const MAGIC: &[u8; 8] = b"HSLINT\x00\x01";
const FORMAT_VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
struct Header {
    format_version: u32,
    pkg_version: String,
    hlint_version: String,
}

#[derive(Serialize, Deserialize)]
pub struct CompiledHints {
    /// Arguments from `- arguments: [...]` in the compiled YAML files.
    pub arguments: Vec<String>,
    /// GHC parser version used when parsing the rules in this cache.
    pub ghc_version: GhcVersion,
    /// Custom fixities (`- fixity: ...`) for `parse_flags`.
    pub infix: Vec<FixityInfo>,
    /// Pre-compiled matchers, classifiers, restrictions, fixities, and smells.
    pub hints: Hints,
}

impl CompiledHints {
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let header = Header {
            format_version: FORMAT_VERSION,
            pkg_version: env!("CARGO_PKG_VERSION").to_string(),
            hlint_version: crate::output::HLINT_VERSION.to_string(),
        };
        let mut buf = Vec::with_capacity(256 * 1024);
        buf.extend_from_slice(MAGIC);
        let hbytes = postcard::to_allocvec(&header).map_err(|e| format!("Failed to serialize hints header: {}", e))?;
        buf.extend_from_slice(&(hbytes.len() as u32).to_le_bytes());
        buf.extend_from_slice(&hbytes);
        let pbytes = postcard::to_allocvec(self).map_err(|e| format!("Failed to serialize compiled hints: {}", e))?;
        buf.extend_from_slice(&pbytes);
        std::fs::write(path, buf).map_err(|e| format!("{}: {}", path.display(), e))
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {}", path.display(), e))?;
        if bytes.len() < MAGIC.len() + 4 || &bytes[..MAGIC.len()] != MAGIC {
            return Err(format!(
                "hslint: '{}' is not a valid compiled hints file; regenerate it with --compile-hints",
                path.display()
            ));
        }
        let hlen = u32::from_le_bytes(bytes[MAGIC.len()..MAGIC.len() + 4].try_into().unwrap()) as usize;
        let hstart = MAGIC.len() + 4;
        let hend = hstart.saturating_add(hlen);
        if hend > bytes.len() {
            return Err(format!(
                "hslint: truncated compiled hints file '{}'; regenerate it with --compile-hints",
                path.display()
            ));
        }
        let header: Header = postcard::from_bytes(&bytes[hstart..hend]).map_err(|e| {
            format!(
                "hslint: failed to read header of compiled hints file '{}': {} (regenerate it with --compile-hints)",
                path.display(),
                e
            )
        })?;
        if header.format_version != FORMAT_VERSION
            || header.pkg_version != env!("CARGO_PKG_VERSION")
            || header.hlint_version != crate::output::HLINT_VERSION
        {
            return Err(format!(
                "hslint: compiled hints file '{}' was created by hslint {} (format {}, HLint {}) and is incompatible with hslint {} (format {}, HLint {}); regenerate it with --compile-hints",
                path.display(),
                header.pkg_version,
                header.format_version,
                header.hlint_version,
                env!("CARGO_PKG_VERSION"),
                FORMAT_VERSION,
                crate::output::HLINT_VERSION,
            ));
        }
        postcard::from_bytes(&bytes[hend..]).map_err(|e| {
            format!(
                "hslint: failed to load compiled hints file '{}': {} (regenerate it with --compile-hints)",
                path.display(),
                e
            )
        })
    }
}
