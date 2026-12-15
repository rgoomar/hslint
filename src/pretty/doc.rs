//! A port of GHC's `GHC.Utils.Ppr` (the HughesPJ pretty printer).
//!
//! `Doc` is a compact immutable AST and `render_with` reduces it on demand
//! with an explicit continuation stack. Lookahead (`fits`) borrows the outer
//! continuation stack and only copies frames if the 100-column lookahead
//! actually pops past the current `Sep`/`Fill`, avoiding both O(depth^2)
//! thunks and O(depth) stack cloning on `Union`. Output is byte-identical
//! to `GHC.Utils.Ppr`.

use compact_str::CompactString;
use std::rc::Rc;

#[derive(Clone)]
pub enum Doc {
    Empty,
    NoDoc,
    Text(CompactString, isize),
    Nest(isize, Rc<Doc>),
    Beside(Rc<Doc>, bool, Rc<Doc>),
    Above(Rc<Doc>, bool, Rc<Doc>),
    Hcat(bool, Rc<[Doc]>, usize),
    Vcat(Rc<[Doc]>, usize),
    Sep(bool, Rc<[Doc]>, usize),
    Fill(bool, Rc<[Doc]>, usize),
}

pub fn empty() -> Doc {
    Doc::Empty
}

#[inline]
pub fn is_empty(d: &Doc) -> bool {
    matches!(d, Doc::Empty)
}

pub fn text(s: &str) -> Doc {
    let len = if s.is_ascii() { s.len() as isize } else { s.chars().count() as isize };
    Doc::Text(CompactString::new(s), len)
}

/// Text with a given width.
pub fn sized_text(len: isize, s: &str) -> Doc {
    Doc::Text(CompactString::new(s), len)
}

pub fn char(c: char) -> Doc {
    let mut b = [0u8; 4];
    Doc::Text(CompactString::new(c.encode_utf8(&mut b)), 1)
}

// ---------------------------------------------------------------------
// Combinators

fn beside_(p: Doc, g: bool, q: Doc) -> Doc {
    if is_empty(&q) {
        return p;
    }
    if is_empty(&p) {
        return q;
    }
    Doc::Beside(Rc::new(p), g, Rc::new(q))
}

fn above_(p: Doc, g: bool, q: Doc) -> Doc {
    if is_empty(&q) {
        return p;
    }
    if is_empty(&p) {
        return q;
    }
    Doc::Above(Rc::new(p), g, Rc::new(q))
}

/// `<>`
pub fn beside(p: Doc, q: Doc) -> Doc {
    beside_(p, false, q)
}

/// `<+>`
pub fn beside_sp(p: Doc, q: Doc) -> Doc {
    beside_(p, true, q)
}

/// `$$`
pub fn above(p: Doc, q: Doc) -> Doc {
    above_(p, false, q)
}

/// `$+$`
pub fn above_nooverlap(p: Doc, q: Doc) -> Doc {
    above_(p, true, q)
}

pub fn hcat(mut ps: Vec<Doc>) -> Doc {
    ps.retain(|d| !is_empty(d));
    match ps.len() {
        0 => Doc::Empty,
        1 => ps.pop().unwrap(),
        2 => {
            let b = ps.pop().unwrap();
            let a = ps.pop().unwrap();
            Doc::Beside(Rc::new(a), false, Rc::new(b))
        }
        _ => Doc::Hcat(false, Rc::from(ps), 0),
    }
}

pub fn hsep(mut ps: Vec<Doc>) -> Doc {
    ps.retain(|d| !is_empty(d));
    match ps.len() {
        0 => Doc::Empty,
        1 => ps.pop().unwrap(),
        2 => {
            let b = ps.pop().unwrap();
            let a = ps.pop().unwrap();
            Doc::Beside(Rc::new(a), true, Rc::new(b))
        }
        _ => Doc::Hcat(true, Rc::from(ps), 0),
    }
}

pub fn vcat(mut ps: Vec<Doc>) -> Doc {
    ps.retain(|d| !is_empty(d));
    match ps.len() {
        0 => Doc::Empty,
        1 => ps.pop().unwrap(),
        2 => {
            let b = ps.pop().unwrap();
            let a = ps.pop().unwrap();
            Doc::Above(Rc::new(a), false, Rc::new(b))
        }
        _ => Doc::Vcat(Rc::from(ps), 0),
    }
}

pub fn nest(k: isize, p: Doc) -> Doc {
    match p {
        Doc::Empty => Doc::Empty,
        Doc::NoDoc => Doc::NoDoc,
        Doc::Nest(k1, p1) => {
            let k2 = k + k1;
            if k2 == 0 { (*p1).clone() } else { Doc::Nest(k2, p1) }
        }
        _ if k == 0 => p,
        _ => Doc::Nest(k, Rc::new(p)),
    }
}

pub fn hang(d1: Doc, n: isize, d2: Doc) -> Doc {
    sep(vec![d1, nest(n, d2)])
}

pub fn hang_not_empty(d1: Doc, n: isize, d2: Doc) -> Doc {
    if is_empty(&d1) { d2 } else { hang(d1, n, d2) }
}

pub fn punctuate(p: Doc, xs: Vec<Doc>) -> Vec<Doc> {
    let n = xs.len();
    xs.into_iter().enumerate().map(|(i, x)| if i + 1 < n { beside(x, p.clone()) } else { x }).collect()
}

fn mk_sep(g: bool, mut ps: Vec<Doc>) -> Doc {
    ps.retain(|d| !is_empty(d));
    match ps.len() {
        0 => Doc::Empty,
        1 => ps.pop().unwrap(),
        _ => Doc::Sep(g, Rc::from(ps), 0),
    }
}

fn mk_fill(g: bool, mut ps: Vec<Doc>) -> Doc {
    ps.retain(|d| !is_empty(d));
    match ps.len() {
        0 => Doc::Empty,
        1 => ps.pop().unwrap(),
        _ => Doc::Fill(g, Rc::from(ps), 0),
    }
}

pub fn sep(ps: Vec<Doc>) -> Doc {
    mk_sep(true, ps)
}

pub fn cat(ps: Vec<Doc>) -> Doc {
    mk_sep(false, ps)
}

pub fn fsep(ps: Vec<Doc>) -> Doc {
    mk_fill(true, ps)
}

pub fn fcat(ps: Vec<Doc>) -> Doc {
    mk_fill(false, ps)
}

// ---------------------------------------------------------------------
// Continuation-based HughesPJ evaluator (zero-clone borrowed `Doc` references)

#[derive(Clone, Copy)]
enum Txt<'d> {
    Str(&'d str),
    Spaces(usize),
    Space,
}

#[derive(Clone, Copy)]
enum Cur<'d> {
    Empty,
    Ref(&'d Doc),
    Hcat(bool, &'d [Doc], usize),
    Vcat(&'d [Doc], usize),
    Sep(bool, &'d [Doc], usize),
    Fill(bool, &'d [Doc], usize),
}

#[inline]
fn cur_hcat<'d>(g: bool, ys: &'d [Doc], i: usize) -> Cur<'d> {
    match ys.len().saturating_sub(i) {
        0 => Cur::Empty,
        1 => Cur::Ref(&ys[i]),
        _ => Cur::Hcat(g, ys, i),
    }
}

#[inline]
fn cur_vcat<'d>(ys: &'d [Doc], i: usize) -> Cur<'d> {
    match ys.len().saturating_sub(i) {
        0 => Cur::Empty,
        1 => Cur::Ref(&ys[i]),
        _ => Cur::Vcat(ys, i),
    }
}

#[inline]
fn cur_fill<'d>(g: bool, ys: &'d [Doc], i: usize) -> Cur<'d> {
    match ys.len().saturating_sub(i) {
        0 => Cur::Empty,
        1 => Cur::Ref(&ys[i]),
        _ => Cur::Fill(g, ys, i),
    }
}

#[inline]
fn cur_sep<'d>(g: bool, ys: &'d [Doc], i: usize) -> Cur<'d> {
    match ys.len().saturating_sub(i) {
        0 => Cur::Empty,
        1 => Cur::Ref(&ys[i]),
        _ => Cur::Sep(g, ys, i),
    }
}

#[derive(Clone, Copy)]
enum Frame<'d> {
    Beside { g: bool, q: Cur<'d>, pushed_at: u64 },
    Above { g: bool, target_col: isize, q: Cur<'d>, pushed_at: u64 },
    Sep { g: bool, target_col: isize, ys: &'d [Doc], i: usize, pushed_at: u64 },
    Fill { g: bool, target_col: isize, ys: &'d [Doc], i: usize, pushed_at: u64 },
    OneLiner,
}

#[derive(Clone, Copy)]
enum HeadOp {
    NilBeside { g: bool, cont_depth: usize },
    NilAboveNest { g: bool, k_orig: isize, absorbed: isize, cont_depth: usize },
    ElideNest { cont_depth: usize },
}

#[derive(Clone, Copy)]
enum Pending<'d> {
    Text(Txt<'d>, isize, usize),
    Nest(isize, usize),
    NilAbove { then_nest: isize, cont_depth: usize },
}

/// A union choice awaiting `fits` decision, mutating the `State` in place once
/// decided so we don't clone `cont` on the main path.
#[derive(Clone, Copy)]
enum UnionChoice<'d> {
    Sep { g: bool, k: isize, ys: &'d [Doc], i: usize },
    Fill { g: bool, target_col: isize, k: isize, ys: &'d [Doc], j: usize },
}

/// Evaluation state borrowing `&'d Doc` with zero `Rc::clone` or `CompactString::clone`.
struct State<'d, 'p> {
    cur: Cur<'d>,
    parent: &'p [Frame<'d>],
    parent_len: usize,
    parent_converted_upto: usize,
    cont: Vec<Frame<'d>>,
    head_ops: Vec<HeadOp>,
    pending: Vec<Pending<'d>>,
    col: isize,
    text_epoch: u64,
    last_was_text: bool,
    local_one_liner: usize,
    parent_one_liner: usize,
    sep_fill_count: usize,
}

enum Event<'d> {
    Empty,
    NoDoc,
    NilAbove,
    Nest(isize),
    TextBeside(Txt<'d>, isize),
    Union(UnionChoice<'d>),
}

impl<'d, 'p> State<'d, 'p> {
    fn new(doc: &'d Doc) -> Self {
        Self {
            cur: Cur::Ref(doc),
            parent: &[],
            parent_len: 0,
            parent_converted_upto: 0,
            cont: Vec::with_capacity(32),
            head_ops: Vec::with_capacity(4),
            pending: Vec::with_capacity(4),
            col: 0,
            text_epoch: 0,
            last_was_text: false,
            local_one_liner: 0,
            parent_one_liner: 0,
            sep_fill_count: 0,
        }
    }

    #[inline]
    fn total_depth(&self) -> usize {
        self.parent_len + self.cont.len()
    }

    #[inline]
    fn one_liner_active(&self) -> bool {
        self.local_one_liner > 0 || self.parent_one_liner > 0
    }

    fn shift_targets(&mut self, from_depth: usize, delta: isize) {
        if delta == 0 {
            return;
        }
        debug_assert!(from_depth >= self.parent_len);
        let local_start = from_depth - self.parent_len;
        if local_start >= self.cont.len() {
            return;
        }
        for f in &mut self.cont[local_start..] {
            match f {
                Frame::Above { target_col, .. } | Frame::Sep { target_col, .. } | Frame::Fill { target_col, .. } => {
                    *target_col += delta;
                }
                _ => {}
            }
        }
    }

    fn bump_pushed_at(&mut self, from_depth: usize) {
        debug_assert!(from_depth >= self.parent_len);
        let local_start = from_depth - self.parent_len;
        if local_start >= self.cont.len() {
            return;
        }
        let ep = self.text_epoch;
        for f in &mut self.cont[local_start..] {
            match f {
                Frame::Beside { pushed_at, .. }
                | Frame::Above { pushed_at, .. }
                | Frame::Sep { pushed_at, .. }
                | Frame::Fill { pushed_at, .. } => *pushed_at = ep,
                Frame::OneLiner => {}
            }
        }
    }

    fn convert_seps_to_above(&mut self, upto: usize) {
        if upto == 0 {
            return;
        }
        if self.parent_len > 0 {
            let p_end = upto.min(self.parent_len);
            if p_end > self.parent_converted_upto {
                self.parent_converted_upto = p_end;
            }
        }
        if self.sep_fill_count == 0 || upto <= self.parent_len {
            return;
        }
        let local_end = (upto - self.parent_len).min(self.cont.len());
        for f in self.cont[..local_end].iter_mut() {
            match *f {
                Frame::Sep { target_col, ys, i, pushed_at, .. } => {
                    let q = cur_vcat(ys, i);
                    *f = Frame::Above { g: false, target_col, q, pushed_at };
                    self.sep_fill_count -= 1;
                }
                Frame::Fill { g, target_col, ys, i, pushed_at } => {
                    let q = cur_fill(g, ys, i);
                    *f = Frame::Above { g: false, target_col, q, pushed_at };
                    self.sep_fill_count -= 1;
                }
                _ => {}
            }
        }
    }

    fn has_one_liner_below(&self, upto: usize) -> bool {
        if !self.one_liner_active() || upto == 0 {
            return false;
        }
        if self.parent_one_liner > 0 {
            let p_end = upto.min(self.parent_len);
            if self.parent[..p_end].iter().any(|f| matches!(f, Frame::OneLiner)) {
                return true;
            }
        }
        if self.local_one_liner > 0 && upto > self.parent_len {
            let local_end = (upto - self.parent_len).min(self.cont.len());
            if self.cont[..local_end].iter().any(|f| matches!(f, Frame::OneLiner)) {
                return true;
            }
        }
        false
    }

    #[inline]
    fn top_frame(&self) -> Option<&Frame<'d>> {
        if let Some(f) = self.cont.last() {
            Some(f)
        } else if self.parent_len > 0 {
            Some(&self.parent[self.parent_len - 1])
        } else {
            None
        }
    }

    #[inline]
    fn pop_frame(&mut self) -> Option<Frame<'d>> {
        if let Some(f) = self.cont.pop() {
            match f {
                Frame::OneLiner => self.local_one_liner -= 1,
                Frame::Sep { .. } | Frame::Fill { .. } => self.sep_fill_count -= 1,
                _ => {}
            }
            return Some(f);
        }
        if self.parent_len > 0 {
            self.parent_len -= 1;
            let idx = self.parent_len;
            let converted = idx < self.parent_converted_upto;
            let f = match self.parent[idx] {
                Frame::OneLiner => {
                    self.parent_one_liner -= 1;
                    Frame::OneLiner
                }
                Frame::Sep { target_col, ys, i, pushed_at, .. } if converted => Frame::Above {
                    g: false,
                    target_col,
                    q: cur_vcat(ys, i),
                    pushed_at,
                },
                Frame::Fill { g, target_col, ys, i, pushed_at } if converted => Frame::Above {
                    g: false,
                    target_col,
                    q: cur_fill(g, ys, i),
                    pushed_at,
                },
                other => other,
            };
            return Some(f);
        }
        None
    }

    fn handle_nest(&mut self, k: isize) -> Option<Event<'d>> {
        if let Some(op) = self.head_ops.last_mut() {
            match op {
                HeadOp::ElideNest { cont_depth } => {
                    let d = *cont_depth;
                    self.head_ops.pop();
                    self.shift_targets(d, -k);
                    return None;
                }
                HeadOp::NilBeside { cont_depth, .. } => {
                    let d = *cont_depth;
                    self.shift_targets(d, -k);
                    return None;
                }
                HeadOp::NilAboveNest { absorbed, cont_depth, .. } => {
                    let d = *cont_depth;
                    *absorbed += k;
                    self.shift_targets(d, -k);
                    return None;
                }
            }
        }
        let is_sep_nb = match self.top_frame() {
            Some(Frame::Sep { pushed_at, .. } | Frame::Fill { pushed_at, .. }) => {
                let not_converted = !self.cont.is_empty() || self.parent_len > self.parent_converted_upto;
                not_converted && self.last_was_text && self.text_epoch > *pushed_at
            }
            _ => false,
        };
        if is_sep_nb {
            return None;
        }
        if k == 0 {
            return None;
        }
        self.col += k;
        Some(Event::Nest(k))
    }

    fn flush_head_ops(&mut self) -> bool {
        if self.head_ops.is_empty() {
            return false;
        }
        while let Some(op) = self.head_ops.pop() {
            match op {
                HeadOp::ElideNest { .. } => {}
                HeadOp::NilBeside { g, cont_depth } => {
                    if g {
                        self.pending.push(Pending::Text(Txt::Space, 1, cont_depth));
                    }
                }
                HeadOp::NilAboveNest { g, k_orig, absorbed, cont_depth } => {
                    let k = k_orig + absorbed;
                    if !g && k > 0 {
                        self.pending.push(Pending::Text(Txt::Spaces(k as usize), k, cont_depth));
                    } else {
                        self.pending.push(Pending::NilAbove { then_nest: k, cont_depth });
                    }
                }
            }
        }
        !self.pending.is_empty()
    }

    #[inline]
    fn emit_pending(&mut self) -> Option<Event<'d>> {
        while let Some(p) = self.pending.pop() {
            match p {
                Pending::Text(txt, len, cont_depth) => {
                    self.col += len;
                    self.shift_targets(cont_depth, len);
                    self.text_epoch += 1;
                    self.bump_pushed_at(cont_depth);
                    self.last_was_text = true;
                    return Some(Event::TextBeside(txt, len));
                }
                Pending::Nest(k, cont_depth) => {
                    if k != 0 {
                        self.col += k;
                        self.shift_targets(cont_depth, k);
                        return Some(Event::Nest(k));
                    }
                }
                Pending::NilAbove { then_nest, cont_depth } => {
                    if self.has_one_liner_below(cont_depth) {
                        return Some(Event::NoDoc);
                    }
                    if then_nest != 0 {
                        self.pending.push(Pending::Nest(then_nest, cont_depth));
                    }
                    self.last_was_text = false;
                    self.convert_seps_to_above(cont_depth);
                    return Some(Event::NilAbove);
                }
            }
        }
        None
    }

    /// Apply the chosen branch of a `UnionChoice` to `self` in place.
    fn apply_left(&mut self, choice: UnionChoice<'d>) {
        match choice {
            UnionChoice::Sep { g, ys, i, .. } => {
                self.cont.push(Frame::OneLiner);
                self.local_one_liner += 1;
                self.head_ops.push(HeadOp::NilBeside { g, cont_depth: self.total_depth() });
                self.cur = cur_hcat(g, ys, i);
            }
            UnionChoice::Fill { g, target_col, ys, j, .. } => {
                if j + 1 < ys.len() {
                    self.cont.push(Frame::Fill {
                        g,
                        target_col,
                        ys,
                        i: j + 1,
                        pushed_at: self.text_epoch,
                    });
                    self.sep_fill_count += 1;
                }
                let d_after_fill = self.total_depth();
                self.head_ops.push(HeadOp::NilBeside { g, cont_depth: d_after_fill });
                self.head_ops.push(HeadOp::ElideNest { cont_depth: d_after_fill });
                self.cont.push(Frame::OneLiner);
                self.local_one_liner += 1;
                self.cur = Cur::Ref(&ys[j]);
            }
        }
    }

    fn apply_right(&mut self, choice: UnionChoice<'d>) {
        let d = self.total_depth();
        self.convert_seps_to_above(d);
        match choice {
            UnionChoice::Sep { k, ys, i, .. } => {
                self.head_ops.push(HeadOp::NilAboveNest { g: false, k_orig: k, absorbed: 0, cont_depth: d });
                self.cur = cur_vcat(ys, i);
            }
            UnionChoice::Fill { g, k, ys, j, .. } => {
                self.head_ops.push(HeadOp::NilAboveNest { g: false, k_orig: k, absorbed: 0, cont_depth: d });
                self.cur = cur_fill(g, ys, j);
            }
        }
    }

    /// Create a cheap lookahead `State` for the left branch of `choice`,
    /// borrowing `self.cont` (when `self.parent_len == 0`) instead of cloning it.
    fn probe_left(&self, choice: UnionChoice<'d>) -> State<'d, '_> {
        let mut s = if self.parent_len == 0 {
            State {
                cur: Cur::Empty,
                parent: &self.cont,
                parent_len: self.cont.len(),
                parent_converted_upto: 0,
                cont: Vec::with_capacity(8),
                head_ops: self.head_ops.clone(),
                pending: self.pending.clone(),
                col: self.col,
                text_epoch: self.text_epoch,
                last_was_text: self.last_was_text,
                local_one_liner: 0,
                parent_one_liner: self.local_one_liner,
                sep_fill_count: 0,
            }
        } else {
            State {
                cur: Cur::Empty,
                parent: self.parent,
                parent_len: self.parent_len,
                parent_converted_upto: self.parent_converted_upto,
                cont: self.cont.clone(),
                head_ops: self.head_ops.clone(),
                pending: self.pending.clone(),
                col: self.col,
                text_epoch: self.text_epoch,
                last_was_text: self.last_was_text,
                local_one_liner: self.local_one_liner,
                parent_one_liner: self.parent_one_liner,
                sep_fill_count: self.sep_fill_count,
            }
        };
        s.apply_left(choice);
        s
    }

    fn next_event(&mut self) -> Event<'d> {
        loop {
            if let Some(ev) = self.emit_pending() {
                return ev;
            }
            let cur = self.cur;
            self.cur = Cur::Empty;
            match cur {
                Cur::Hcat(g, ys, i) => {
                    let rest = cur_hcat(g, ys, i + 1);
                    if !matches!(rest, Cur::Empty) {
                        self.cont.push(Frame::Beside { g, q: rest, pushed_at: self.text_epoch });
                    }
                    self.cur = Cur::Ref(&ys[i]);
                }
                Cur::Vcat(ys, i) => {
                    let rest = cur_vcat(ys, i + 1);
                    if !matches!(rest, Cur::Empty) {
                        self.cont.push(Frame::Above { g: false, target_col: self.col, q: rest, pushed_at: self.text_epoch });
                    }
                    self.cur = Cur::Ref(&ys[i]);
                }
                Cur::Sep(g, ys, i) => {
                    if i + 1 < ys.len() {
                        self.cont.push(Frame::Sep { g, target_col: self.col, ys, i: i + 1, pushed_at: self.text_epoch });
                        self.sep_fill_count += 1;
                    }
                    self.cur = Cur::Ref(&ys[i]);
                }
                Cur::Fill(g, ys, i) => {
                    if i + 1 < ys.len() {
                        self.cont.push(Frame::Fill { g, target_col: self.col, ys, i: i + 1, pushed_at: self.text_epoch });
                        self.sep_fill_count += 1;
                    }
                    self.cur = Cur::Ref(&ys[i]);
                }
                Cur::Ref(doc) => match doc {
                    Doc::NoDoc => {
                        if self.flush_head_ops() {
                            self.cur = Cur::Ref(doc);
                            continue;
                        }
                        return Event::NoDoc;
                    }
                    Doc::Nest(k, p) => {
                        self.cur = Cur::Ref(p);
                        if let Some(ev) = self.handle_nest(*k) {
                            return ev;
                        }
                    }
                    Doc::Beside(p, g, q) => {
                        self.cont.push(Frame::Beside { g: *g, q: Cur::Ref(q), pushed_at: self.text_epoch });
                        self.cur = Cur::Ref(p);
                    }
                    Doc::Above(p, g, q) => {
                        self.cont.push(Frame::Above { g: *g, target_col: self.col, q: Cur::Ref(q), pushed_at: self.text_epoch });
                        self.cur = Cur::Ref(p);
                    }
                    Doc::Hcat(g, ys, i) => {
                        let rest = cur_hcat(*g, ys, *i + 1);
                        if !matches!(rest, Cur::Empty) {
                            self.cont.push(Frame::Beside { g: *g, q: rest, pushed_at: self.text_epoch });
                        }
                        self.cur = Cur::Ref(&ys[*i]);
                    }
                    Doc::Vcat(ys, i) => {
                        let rest = cur_vcat(ys, *i + 1);
                        if !matches!(rest, Cur::Empty) {
                            self.cont.push(Frame::Above { g: false, target_col: self.col, q: rest, pushed_at: self.text_epoch });
                        }
                        self.cur = Cur::Ref(&ys[*i]);
                    }
                    Doc::Sep(g, ys, i) => {
                        if *i + 1 < ys.len() {
                            self.cont.push(Frame::Sep { g: *g, target_col: self.col, ys, i: *i + 1, pushed_at: self.text_epoch });
                            self.sep_fill_count += 1;
                        }
                        self.cur = Cur::Ref(&ys[*i]);
                    }
                    Doc::Fill(g, ys, i) => {
                        if *i + 1 < ys.len() {
                            self.cont.push(Frame::Fill { g: *g, target_col: self.col, ys, i: *i + 1, pushed_at: self.text_epoch });
                            self.sep_fill_count += 1;
                        }
                        self.cur = Cur::Ref(&ys[*i]);
                    }
                    Doc::Text(s, len) => {
                        if self.flush_head_ops() {
                            self.cur = Cur::Ref(doc);
                            continue;
                        }
                        let len = *len;
                        self.col += len;
                        self.text_epoch += 1;
                        self.last_was_text = true;
                        return Event::TextBeside(Txt::Str(s.as_str()), len);
                    }
                    Doc::Empty => {
                        if let Some(ev) = self.pop_after_empty() {
                            return ev;
                        }
                    }
                },
                Cur::Empty => {
                    if let Some(ev) = self.pop_after_empty() {
                        return ev;
                    }
                }
            }
        }
    }

    #[inline]
    fn pop_after_empty(&mut self) -> Option<Event<'d>> {
        let depth = self.total_depth();
        while self.head_ops.last().is_some_and(|op| {
            let d = match op {
                HeadOp::NilBeside { cont_depth, .. }
                | HeadOp::NilAboveNest { cont_depth, .. }
                | HeadOp::ElideNest { cont_depth } => *cont_depth,
            };
            d == depth
        }) {
            self.head_ops.pop();
        }
        let Some(frame) = self.pop_frame() else {
            return Some(Event::Empty);
        };
        match frame {
            Frame::OneLiner => {}
            Frame::Beside { g, q, pushed_at } => {
                let after_text = self.last_was_text && self.text_epoch > pushed_at;
                if after_text {
                    self.head_ops.push(HeadOp::NilBeside { g, cont_depth: self.total_depth() });
                }
                self.cur = q;
            }
            Frame::Above { g, target_col, q, pushed_at } => {
                let after_text = self.last_was_text && self.text_epoch > pushed_at;
                let k = target_col - self.col;
                if after_text {
                    self.head_ops.push(HeadOp::NilAboveNest { g, k_orig: k, absorbed: 0, cont_depth: self.total_depth() });
                    self.cur = q;
                } else {
                    self.cur = q;
                    if k != 0 {
                        if let Some(ev) = self.handle_nest(k) {
                            return Some(ev);
                        }
                    }
                }
            }
            Frame::Sep { g, target_col, ys, i, pushed_at } => {
                let after_text = self.last_was_text && self.text_epoch > pushed_at;
                let k = target_col - self.col;
                if !after_text {
                    self.cur = cur_sep(g, ys, i);
                    if k != 0 {
                        if let Some(ev) = self.handle_nest(k) {
                            return Some(ev);
                        }
                    }
                } else {
                    if i >= ys.len() {
                        return None;
                    }
                    if self.one_liner_active() {
                        self.cont.push(Frame::OneLiner);
                        self.local_one_liner += 1;
                        self.head_ops.push(HeadOp::NilBeside { g, cont_depth: self.total_depth() });
                        self.cur = cur_hcat(g, ys, i);
                        return None;
                    }
                    if self.flush_head_ops() {
                        self.cont.push(Frame::Sep { g, target_col, ys, i, pushed_at });
                        self.sep_fill_count += 1;
                        return None;
                    }
                    return Some(Event::Union(UnionChoice::Sep { g, k, ys, i }));
                }
            }
            Frame::Fill { g, target_col, ys, i, pushed_at } => {
                let after_text = self.last_was_text && self.text_epoch > pushed_at;
                let k = target_col - self.col;
                if !after_text {
                    self.cur = cur_fill(g, ys, i);
                    if k != 0 {
                        if let Some(ev) = self.handle_nest(k) {
                            return Some(ev);
                        }
                    }
                } else {
                    let mut j = i;
                    while j < ys.len() && is_empty(&ys[j]) {
                        j += 1;
                    }
                    if j >= ys.len() {
                        return None;
                    }
                    if self.one_liner_active() {
                        if j + 1 < ys.len() {
                            self.cont.push(Frame::Fill {
                                g,
                                target_col,
                                ys,
                                i: j + 1,
                                pushed_at: self.text_epoch,
                            });
                            self.sep_fill_count += 1;
                        }
                        let d = self.total_depth();
                        self.head_ops.push(HeadOp::NilBeside { g, cont_depth: d });
                        self.head_ops.push(HeadOp::ElideNest { cont_depth: d });
                        self.cont.push(Frame::OneLiner);
                        self.local_one_liner += 1;
                        self.cur = Cur::Ref(&ys[j]);
                        return None;
                    }
                    if self.flush_head_ops() {
                        self.cont.push(Frame::Fill { g, target_col, ys, i, pushed_at });
                        self.sep_fill_count += 1;
                        return None;
                    }
                    return Some(Event::Union(UnionChoice::Fill { g, target_col, k, ys, j }));
                }
            }
        }
        None
    }
}

/// Does `d` definitely emit `Doc::Text` before any `Nest`, `Empty`, or `NoDoc`?
/// When true and `k <= 0` with no active `OneLiner`, `apply_right` is guaranteed
/// to flush `NilAboveNest` as `Event::NilAbove`, which immediately satisfies `fits`.
#[inline]
fn starts_with_text(mut d: &Doc) -> bool {
    loop {
        match d {
            Doc::Text(..) => return true,
            Doc::Beside(p, _, _) | Doc::Above(p, _, _) => d = p,
            Doc::Hcat(_, ys, i) | Doc::Vcat(ys, i) | Doc::Sep(_, ys, i) | Doc::Fill(_, ys, i) => {
                if *i < ys.len() {
                    d = &ys[*i];
                } else {
                    return false;
                }
            }
            Doc::Empty | Doc::NoDoc | Doc::Nest(..) => return false,
        }
    }
}

/// Does `state` fit in `rem` characters on the current line?
fn fits(mut w: isize, r: isize, mut sl: isize, mut at_line_start: bool, mut rem: isize, state: &mut State<'_, '_>) -> bool {
    loop {
        if rem < 0 {
            return false;
        }
        match state.next_event() {
            Event::NoDoc => return false,
            Event::Empty | Event::NilAbove => return true,
            Event::Nest(k) => {
                if at_line_start {
                    w -= k;
                }
            }
            Event::TextBeside(_, len) => {
                rem -= len;
                if at_line_start {
                    at_line_start = false;
                    sl = len;
                } else {
                    sl += len;
                }
            }
            Event::Union(choice) => {
                let inner_rem = if at_line_start { w.min(r) } else { w.min(r) - sl };
                if inner_rem <= rem && !state.one_liner_active() {
                    let (k, first_doc) = match choice {
                        UnionChoice::Sep { k, ys, i, .. } => (k, ys.get(i)),
                        UnionChoice::Fill { k, ys, j, .. } => (k, ys.get(j)),
                    };
                    if k <= 0 && first_doc.is_some_and(starts_with_text) {
                        return true;
                    }
                }
                let ok = {
                    let mut probe = state.probe_left(choice);
                    fits(w, r, sl, at_line_start, inner_rem, &mut probe)
                };
                if ok {
                    if inner_rem <= rem {
                        return true;
                    }
                    state.apply_left(choice);
                } else {
                    state.apply_right(choice);
                }
            }
        }
    }
}

#[inline]
fn push_txt(out: &mut String, t: Txt<'_>) {
    match t {
        Txt::Str(s) => out.push_str(s),
        Txt::Space => out.push(' '),
        Txt::Spaces(n) => push_spaces(out, n),
    }
}

#[inline]
fn push_spaces(out: &mut String, mut n: usize) {
    const SPACES: &str = "                                                                ";
    while n >= SPACES.len() {
        out.push_str(SPACES);
        n -= SPACES.len();
    }
    if n > 0 {
        out.push_str(&SPACES[..n]);
    }
}

/// Render with GHC's `renderWithContext defaultSDocContext`: page mode,
/// line length 100, 1.5 ribbons per line.
pub fn render(doc: &Doc) -> String {
    render_with(doc, 100, 1.5)
}

pub fn render_with(doc: &Doc, line_len: isize, ribbons: f64) -> String {
    let r = (line_len as f64 / ribbons).round() as isize;
    let mut w = line_len;
    let mut state = State::new(doc);
    let mut out = String::new();
    let mut lay_k: isize = 0;
    let mut at_line_start = true;
    let mut sl: isize = 0;

    loop {
        match state.next_event() {
            Event::Empty => return out,
            Event::NoDoc => panic!("display: unexpected NoDoc"),
            Event::Nest(k1) => {
                if at_line_start {
                    lay_k += k1;
                    w -= k1;
                }
            }
            Event::NilAbove => {
                out.push('\n');
                if !at_line_start {
                    w -= sl;
                    at_line_start = true;
                    sl = 0;
                }
            }
            Event::TextBeside(txt, len) => {
                if at_line_start {
                    if lay_k > 0 {
                        push_spaces(&mut out, lay_k as usize);
                    }
                    push_txt(&mut out, txt);
                    lay_k += len;
                    at_line_start = false;
                    sl = len;
                } else {
                    push_txt(&mut out, txt);
                    lay_k += len;
                    sl += len;
                }
            }
            Event::Union(choice) => {
                let rem = if at_line_start { w.min(r) } else { w.min(r) - sl };
                let ok = {
                    let mut probe = state.probe_left(choice);
                    fits(w, r, sl, at_line_start, rem, &mut probe)
                };
                if ok {
                    state.apply_left(choice);
                } else {
                    state.apply_right(choice);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------
// Convenience

pub fn parens(d: Doc) -> Doc {
    beside(beside(char('('), d), char(')'))
}
pub fn brackets(d: Doc) -> Doc {
    beside(beside(char('['), d), char(']'))
}
pub fn braces(d: Doc) -> Doc {
    beside(beside(char('{'), d), char('}'))
}
pub fn double_quotes(d: Doc) -> Doc {
    beside(beside(char('"'), d), char('"'))
}
