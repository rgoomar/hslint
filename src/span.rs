//! Source locations, following GHC's `SrcSpan` conventions: lines and
//! columns are 1-based, the end column is exclusive, and a tab advances the
//! column to the next multiple of 8 plus one.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cmp::Ordering;

pub type Str = compact_str::CompactString;

#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub struct Loc {
    pub line: u32,
    pub col: u32,
}

impl Loc {
    pub fn new(line: u32, col: u32) -> Loc {
        Loc { line, col }
    }
}

impl PartialOrd for Loc {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Loc {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.line, self.col).cmp(&(other.line, other.col))
    }
}

/// A span. `file` indexes the module's file table; a span whose start line
/// is 0 is an "unhelpful" span (GHC's `noSrcSpan`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Span {
    pub sl: u32,
    pub sc: u32,
    pub el: u32,
    pub ec: u32,
    pub file: u32,
}

impl Serialize for Span {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let opt = if *self == NO_SPAN { None } else { Some((self.sl, self.sc, self.el, self.ec, self.file)) };
        opt.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Span {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let opt = Option::<(u32, u32, u32, u32, u32)>::deserialize(deserializer)?;
        Ok(match opt {
            None => NO_SPAN,
            Some((sl, sc, el, ec, file)) => Span { sl, sc, el, ec, file },
        })
    }
}

pub const NO_SPAN: Span = Span { sl: 0, sc: 0, el: 0, ec: 0, file: 0 };

impl Span {
    pub fn new(file: u32, start: Loc, end: Loc) -> Span {
        Span { sl: start.line, sc: start.col, el: end.line, ec: end.col, file }
    }
    #[inline]
    pub fn is_real(&self) -> bool {
        self.sl != 0
    }
    #[inline]
    pub fn start(&self) -> Loc {
        Loc::new(self.sl, self.sc)
    }
    #[inline]
    pub fn end(&self) -> Loc {
        Loc::new(self.el, self.ec)
    }
    /// GHC's `combineSrcSpans`: the smallest span covering both. Unhelpful
    /// spans are ignored.
    pub fn combine(self, other: Span) -> Span {
        if !self.is_real() {
            return other;
        }
        if !other.is_real() {
            return self;
        }
        if self.file != other.file {
            return self;
        }
        let s = std::cmp::min(self.start(), other.start());
        let e = std::cmp::max(self.end(), other.end());
        Span::new(self.file, s, e)
    }
    pub fn is_subspan_of(&self, other: &Span) -> bool {
        self.file == other.file && other.start() <= self.start() && self.end() <= other.end()
    }
    pub fn point(file: u32, l: Loc) -> Span {
        Span::new(file, l, l)
    }
}

/// Compare spans the way HLint's `SrcSpanD` does: by file name, then
/// positions. Unhelpful spans compare equal to everything.
pub fn compare_spans(a: &Span, b: &Span, files: &dyn Fn(u32) -> String) -> Ordering {
    if !a.is_real() || !b.is_real() {
        return Ordering::Equal;
    }
    if a.file != b.file {
        let c = files(a.file).cmp(&files(b.file));
        if c != Ordering::Equal {
            return c;
        }
    }
    (a.sl, a.sc, a.el, a.ec).cmp(&(b.sl, b.sc, b.el, b.ec))
}

/// Advance a column over a character, as GHC's `advanceSrcLoc` does.
#[inline]
pub fn advance_col(col: u32, c: char) -> u32 {
    if c == '\t' { ((((col - 1) >> 3) + 1) << 3) + 1 } else { col + 1 }
}
