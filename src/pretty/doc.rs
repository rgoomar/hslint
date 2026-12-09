//! A port of GHC's `GHC.Utils.Ppr` (the HughesPJ pretty printer). The
//! Haskell version relies on laziness: the alternatives of a union are only
//! evaluated as far as the renderer needs. Here every derived document is a
//! thunk, forced on demand, to keep the same complexity.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

pub type Doc = Rc<Lazy>;

pub struct Lazy {
    cell: OnceCell<Node>,
    init: RefCell<Option<Box<dyn FnOnce() -> Node>>>,
}

#[derive(Clone)]
pub enum Txt {
    Str(Rc<str>),
    Spaces(usize),
}

#[derive(Clone)]
pub enum Node {
    Empty,
    NilAbove(Doc),
    TextBeside(Txt, isize, Doc),
    Nest(isize, Doc),
    Union(Doc, Doc),
    NoDoc,
    Beside(Doc, bool, Doc),
    Above(Doc, bool, Doc),
}

impl Lazy {
    #[inline]
    pub fn force(&self) -> &Node {
        if let Some(n) = self.cell.get() {
            return n;
        }
        let f = self.init.borrow_mut().take().expect("Doc thunk forced recursively");
        let n = f();
        let _ = self.cell.set(n);
        self.cell.get().unwrap()
    }
}

#[inline]
fn mk(n: Node) -> Doc {
    let cell = OnceCell::new();
    let _ = cell.set(n);
    Rc::new(Lazy { cell, init: RefCell::new(None) })
}

#[inline]
fn delay(f: impl FnOnce() -> Doc + 'static) -> Doc {
    Rc::new(Lazy { cell: OnceCell::new(), init: RefCell::new(Some(Box::new(move || f().force().clone()))) })
}

thread_local! {
    static EMPTY: Doc = mk(Node::Empty);
    static NODOC: Doc = mk(Node::NoDoc);
}

pub fn empty() -> Doc {
    EMPTY.with(|e| e.clone())
}

fn nodoc() -> Doc {
    NODOC.with(|e| e.clone())
}

#[inline]
pub fn is_empty(d: &Doc) -> bool {
    matches!(d.force(), Node::Empty)
}

pub fn text(s: &str) -> Doc {
    let len = s.chars().count() as isize;
    mk(Node::TextBeside(Txt::Str(Rc::from(s)), len, empty()))
}

/// Text with a given width.
pub fn sized_text(len: isize, s: &str) -> Doc {
    mk(Node::TextBeside(Txt::Str(Rc::from(s)), len, empty()))
}

pub fn char(c: char) -> Doc {
    let mut b = [0u8; 4];
    text(c.encode_utf8(&mut b))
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
    mk(Node::Beside(p, g, q))
}

fn above_(p: Doc, g: bool, q: Doc) -> Doc {
    if is_empty(&q) {
        return p;
    }
    if is_empty(&p) {
        return q;
    }
    mk(Node::Above(p, g, q))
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

fn reduce_ab(d: Doc) -> Doc {
    match d.force() {
        Node::Above(p, _, q) if is_empty(p) => q.clone(),
        Node::Beside(p, _, q) if is_empty(p) => q.clone(),
        _ => d,
    }
}

fn fold_beside(g: bool, ps: Vec<Doc>) -> Doc {
    let mut acc = empty();
    for p in ps.into_iter().rev() {
        acc = if is_empty(&acc) { p } else { mk(Node::Beside(p, g, acc)) };
    }
    reduce_ab(acc)
}

pub fn hcat(ps: Vec<Doc>) -> Doc {
    fold_beside(false, ps)
}

pub fn hsep(ps: Vec<Doc>) -> Doc {
    fold_beside(true, ps)
}

pub fn vcat(ps: Vec<Doc>) -> Doc {
    let mut acc = empty();
    for p in ps.into_iter().rev() {
        acc = if is_empty(&acc) { p } else { mk(Node::Above(p, false, acc)) };
    }
    reduce_ab(acc)
}

pub fn nest(k: isize, p: Doc) -> Doc {
    mk_nest(k, reduce_doc(&p))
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

fn mk_nest(k: isize, p: Doc) -> Doc {
    match p.force() {
        Node::Nest(k1, p1) => mk_nest(k + k1, p1.clone()),
        Node::NoDoc => nodoc(),
        Node::Empty => empty(),
        _ if k == 0 => p,
        _ => mk(Node::Nest(k, p)),
    }
}

fn mk_union(p: Doc, q: Doc) -> Doc {
    if is_empty(&p) {
        return empty();
    }
    mk(Node::Union(p, q))
}

// ---------------------------------------------------------------------
// Reduction

pub fn reduce_doc(p: &Doc) -> Doc {
    match p.force() {
        Node::Beside(p1, g, q) => beside_r(p1.clone(), *g, reduce_doc(q)),
        Node::Above(p1, g, q) => above_r(p1.clone(), *g, reduce_doc(q)),
        _ => p.clone(),
    }
}

fn above_r(p: Doc, g: bool, q: Doc) -> Doc {
    match p.force() {
        Node::Above(p1, g1, q1) => {
            let inner = above_r(q1.clone(), g, q);
            above_r(p1.clone(), *g1, inner)
        }
        Node::Beside(..) => above_nest(reduce_doc(&p), g, 0, reduce_doc(&q)),
        _ => above_nest(p, g, 0, reduce_doc(&q)),
    }
}

fn above_nest(p: Doc, g: bool, k: isize, q: Doc) -> Doc {
    match p.force() {
        Node::NoDoc => nodoc(),
        Node::Union(p1, p2) => {
            let (p1, p2, q1, q2) = (p1.clone(), p2.clone(), q.clone(), q);
            mk(Node::Union(delay(move || above_nest(p1, g, k, q1)), delay(move || above_nest(p2, g, k, q2))))
        }
        Node::Empty => mk_nest(k, q),
        Node::Nest(k1, p1) => {
            let (k1, p1) = (*k1, p1.clone());
            mk(Node::Nest(k1, delay(move || above_nest(p1, g, k - k1, q))))
        }
        Node::NilAbove(p1) => {
            let p1 = p1.clone();
            mk(Node::NilAbove(delay(move || above_nest(p1, g, k, q))))
        }
        Node::TextBeside(s, sl, p1) => {
            let (sl, p1) = (*sl, p1.clone());
            let k1 = k - sl;
            let rest = delay(move || if is_empty(&p1) { nil_above_nest(g, k1, q) } else { above_nest(p1, g, k1, q) });
            mk(Node::TextBeside(s.clone(), sl, rest))
        }
        Node::Above(..) | Node::Beside(..) => panic!("aboveNest Above/Beside"),
    }
}

fn nil_above_nest(g: bool, k: isize, q: Doc) -> Doc {
    match q.force() {
        Node::Empty => empty(),
        Node::Nest(k1, q1) => nil_above_nest(g, k + k1, q1.clone()),
        _ => {
            if !g && k > 0 {
                mk(Node::TextBeside(Txt::Spaces(k as usize), k, q))
            } else {
                mk(Node::NilAbove(mk_nest(k, q)))
            }
        }
    }
}

fn beside_r(p: Doc, g: bool, q: Doc) -> Doc {
    match p.force() {
        Node::NoDoc => nodoc(),
        Node::Union(p1, p2) => {
            let (p1, p2, q1, q2) = (p1.clone(), p2.clone(), q.clone(), q);
            mk(Node::Union(delay(move || beside_r(p1, g, q1)), delay(move || beside_r(p2, g, q2))))
        }
        Node::Empty => q,
        Node::Nest(k, p1) => {
            let (k, p1) = (*k, p1.clone());
            mk(Node::Nest(k, beside_r(p1, g, q)))
        }
        Node::Beside(p1, g1, q1) => {
            if *g1 == g {
                let inner = beside_r(q1.clone(), g, q);
                beside_r(p1.clone(), *g1, inner)
            } else {
                beside_r(reduce_doc(&p), g, q)
            }
        }
        Node::Above(..) => {
            let d = reduce_doc(&p);
            beside_r(d, g, q)
        }
        Node::NilAbove(p1) => {
            let p1 = p1.clone();
            mk(Node::NilAbove(delay(move || beside_r(p1, g, q))))
        }
        Node::TextBeside(s, sl, p1) => {
            let p1 = p1.clone();
            let rest = delay(move || if is_empty(&p1) { nil_beside(g, q) } else { beside_r(p1, g, q) });
            mk(Node::TextBeside(s.clone(), *sl, rest))
        }
    }
}

fn nil_beside(g: bool, p: Doc) -> Doc {
    match p.force() {
        Node::Empty => empty(),
        Node::Nest(_, p1) => nil_beside(g, p1.clone()),
        _ => {
            if g {
                mk(Node::TextBeside(Txt::Str(Rc::from(" ")), 1, p))
            } else {
                p
            }
        }
    }
}

// ---------------------------------------------------------------------
// sep and fill

pub fn sep(ps: Vec<Doc>) -> Doc {
    sep_x(true, Rc::new(ps), 0)
}

pub fn cat(ps: Vec<Doc>) -> Doc {
    sep_x(false, Rc::new(ps), 0)
}

/// `sepX g (drop i ps)`
fn sep_x(g: bool, ps: Rc<Vec<Doc>>, i: usize) -> Doc {
    if i >= ps.len() {
        return empty();
    }
    let p = reduce_doc(&ps[i]);
    sep1(g, p, 0, ps, i + 1)
}

fn vcat_from(ps: &Rc<Vec<Doc>>, i: usize) -> Doc {
    vcat(ps[i.min(ps.len())..].to_vec())
}

fn sep1(g: bool, p: Doc, k: isize, ys: Rc<Vec<Doc>>, i: usize) -> Doc {
    match p.force() {
        Node::NoDoc => nodoc(),
        Node::Union(p1, q) => {
            let (p1, q) = (p1.clone(), q.clone());
            let ys2 = ys.clone();
            mk(Node::Union(
                delay(move || sep1(g, p1, k, ys, i)),
                delay(move || above_nest(q, false, k, reduce_doc(&vcat_from(&ys2, i)))),
            ))
        }
        Node::Empty => mk_nest(k, sep_x(g, ys, i)),
        Node::Nest(n, p1) => {
            let (n, p1) = (*n, p1.clone());
            mk(Node::Nest(n, delay(move || sep1(g, p1, k - n, ys, i))))
        }
        Node::NilAbove(p1) => {
            let p1 = p1.clone();
            mk(Node::NilAbove(delay(move || above_nest(p1, false, k, reduce_doc(&vcat_from(&ys, i))))))
        }
        Node::TextBeside(s, sl, p1) => {
            let (sl, p1) = (*sl, p1.clone());
            mk(Node::TextBeside(s.clone(), sl, delay(move || sep_nb(g, p1, k - sl, ys, i))))
        }
        Node::Above(..) | Node::Beside(..) => panic!("sep1 Above/Beside"),
    }
}

fn sep_nb(g: bool, p: Doc, k: isize, ys: Rc<Vec<Doc>>, i: usize) -> Doc {
    match p.force() {
        Node::Nest(_, p1) => sep_nb(g, p1.clone(), k, ys, i),
        Node::Empty => {
            let rest_docs = ys[i.min(ys.len())..].to_vec();
            let rest = if g { hsep(rest_docs) } else { hcat(rest_docs) };
            let left = one_liner(nil_beside(g, reduce_doc(&rest)));
            mk_union(left, delay(move || nil_above_nest(false, k, reduce_doc(&vcat_from(&ys, i)))))
        }
        _ => sep1(g, p, k, ys, i),
    }
}

pub fn fsep(ps: Vec<Doc>) -> Doc {
    fill(true, Rc::new(ps), 0)
}

pub fn fcat(ps: Vec<Doc>) -> Doc {
    fill(false, Rc::new(ps), 0)
}

fn fill(g: bool, ps: Rc<Vec<Doc>>, i: usize) -> Doc {
    if i >= ps.len() {
        return empty();
    }
    let p = reduce_doc(&ps[i]);
    fill1(g, p, 0, ps, i + 1)
}

fn fill1(g: bool, p: Doc, k: isize, ys: Rc<Vec<Doc>>, i: usize) -> Doc {
    match p.force() {
        Node::NoDoc => nodoc(),
        Node::Union(p1, q) => {
            let (p1, q) = (p1.clone(), q.clone());
            let ys2 = ys.clone();
            mk(Node::Union(delay(move || fill1(g, p1, k, ys, i)), delay(move || above_nest(q, false, k, fill(g, ys2, i)))))
        }
        Node::Empty => mk_nest(k, fill(g, ys, i)),
        Node::Nest(n, p1) => {
            let (n, p1) = (*n, p1.clone());
            mk(Node::Nest(n, delay(move || fill1(g, p1, k - n, ys, i))))
        }
        Node::NilAbove(p1) => {
            let p1 = p1.clone();
            mk(Node::NilAbove(delay(move || above_nest(p1, false, k, fill(g, ys, i)))))
        }
        Node::TextBeside(s, sl, p1) => {
            let (sl, p1) = (*sl, p1.clone());
            mk(Node::TextBeside(s.clone(), sl, delay(move || fill_nb(g, p1, k - sl, ys, i))))
        }
        Node::Above(..) | Node::Beside(..) => panic!("fill1 Above/Beside"),
    }
}

fn fill_nb(g: bool, p: Doc, k: isize, ys: Rc<Vec<Doc>>, i: usize) -> Doc {
    match p.force() {
        Node::Nest(_, p1) => fill_nb(g, p1.clone(), k, ys, i),
        Node::Empty => {
            let mut j = i;
            while j < ys.len() && is_empty(&ys[j]) {
                j += 1;
            }
            if j >= ys.len() {
                return empty();
            }
            let y = ys[j].clone();
            fill_nbe(g, k, y, ys, j)
        }
        _ => fill1(g, p, k, ys, i),
    }
}

/// `fillNBE g k y ys` where y = ys[j] and the rest starts at j+1.
fn fill_nbe(g: bool, k: isize, y: Doc, ys: Rc<Vec<Doc>>, j: usize) -> Doc {
    let k2 = if g { k - 1 } else { k };
    let first = elide_nest(one_liner(reduce_doc(&y)));
    let ys2 = ys.clone();
    let left = nil_beside(g, fill1(g, first, k2, ys, j + 1));
    mk_union(left, delay(move || nil_above_nest(false, k, fill(g, ys2, j))))
}

fn elide_nest(d: Doc) -> Doc {
    match d.force() {
        Node::Nest(_, d1) => d1.clone(),
        _ => d,
    }
}

fn one_liner(p: Doc) -> Doc {
    match p.force() {
        Node::NoDoc => nodoc(),
        Node::Empty => empty(),
        Node::NilAbove(_) => nodoc(),
        Node::TextBeside(s, sl, p1) => {
            let p1 = p1.clone();
            mk(Node::TextBeside(s.clone(), *sl, delay(move || one_liner(p1))))
        }
        Node::Nest(k, p1) => {
            let p1 = p1.clone();
            mk(Node::Nest(*k, delay(move || one_liner(p1))))
        }
        Node::Union(p1, _) => one_liner(p1.clone()),
        Node::Above(..) | Node::Beside(..) => panic!("oneLiner Above/Beside"),
    }
}

// ---------------------------------------------------------------------
// Rendering

fn best_get(w: isize, r: isize, p: Doc) -> Doc {
    match p.force() {
        Node::Empty => empty(),
        Node::NoDoc => nodoc(),
        Node::NilAbove(p1) => {
            let p1 = p1.clone();
            mk(Node::NilAbove(delay(move || best_get(w, r, p1))))
        }
        Node::TextBeside(s, sl, p1) => {
            let (sl, p1) = (*sl, p1.clone());
            mk(Node::TextBeside(s.clone(), sl, delay(move || best_get1(w, r, sl, p1))))
        }
        Node::Nest(k, p1) => {
            let (k, p1) = (*k, p1.clone());
            mk(Node::Nest(k, delay(move || best_get(w - k, r, p1))))
        }
        Node::Union(p1, q) => {
            let a = best_get(w, r, p1.clone());
            let q = q.clone();
            nicest1(w, r, 0, a, move || best_get(w, r, q))
        }
        Node::Above(..) | Node::Beside(..) => panic!("best get Above/Beside"),
    }
}

fn best_get1(w: isize, r: isize, sl: isize, p: Doc) -> Doc {
    match p.force() {
        Node::Empty => empty(),
        Node::NoDoc => nodoc(),
        Node::NilAbove(p1) => {
            let p1 = p1.clone();
            mk(Node::NilAbove(delay(move || best_get(w - sl, r, p1))))
        }
        Node::TextBeside(t, tl, p1) => {
            let (tl, p1) = (*tl, p1.clone());
            mk(Node::TextBeside(t.clone(), tl, delay(move || best_get1(w, r, sl + tl, p1))))
        }
        Node::Nest(_, p1) => best_get1(w, r, sl, p1.clone()),
        Node::Union(p1, q) => {
            let a = best_get1(w, r, sl, p1.clone());
            let q = q.clone();
            nicest1(w, r, sl, a, move || best_get1(w, r, sl, q))
        }
        Node::Above(..) | Node::Beside(..) => panic!("best get1 Above/Beside"),
    }
}

fn nicest1(w: isize, r: isize, sl: isize, p: Doc, q: impl FnOnce() -> Doc) -> Doc {
    if fits(w.min(r) - sl, &p) { p } else { q() }
}

fn fits(n: isize, p: &Doc) -> bool {
    if n < 0 {
        return false;
    }
    match p.force() {
        Node::NoDoc => false,
        Node::Empty => true,
        Node::NilAbove(_) => true,
        Node::TextBeside(_, sl, p1) => fits(n - sl, p1),
        _ => panic!("fits: unexpected document"),
    }
}

fn push_txt(out: &mut String, t: &Txt) {
    match t {
        Txt::Str(s) => out.push_str(s),
        Txt::Spaces(n) => {
            for _ in 0..*n {
                out.push(' ')
            }
        }
    }
}

fn display(doc: Doc, out: &mut String) {
    // lay k doc
    enum Mode {
        Lay(isize),
        Lay2(isize),
    }
    let mut cur = doc;
    let mut mode = Mode::Lay(0);
    loop {
        let node = cur.force().clone();
        match mode {
            Mode::Lay(k) => match node {
                Node::Nest(k1, p) => {
                    mode = Mode::Lay(k + k1);
                    cur = p;
                }
                Node::Empty => return,
                Node::NilAbove(p) => {
                    out.push('\n');
                    cur = p;
                }
                Node::TextBeside(s, sl, p) => {
                    for _ in 0..k.max(0) {
                        out.push(' ');
                    }
                    push_txt(out, &s);
                    mode = Mode::Lay2(k + sl);
                    cur = p;
                }
                _ => panic!("display lay: unexpected document"),
            },
            Mode::Lay2(k) => match node {
                Node::NilAbove(p) => {
                    out.push('\n');
                    mode = Mode::Lay(k);
                    cur = p;
                }
                Node::TextBeside(s, sl, p) => {
                    push_txt(out, &s);
                    mode = Mode::Lay2(k + sl);
                    cur = p;
                }
                Node::Nest(_, p) => cur = p,
                Node::Empty => return,
                _ => panic!("display lay2: unexpected document"),
            },
        }
    }
}

/// Render with GHC's `renderWithContext defaultSDocContext`: page mode,
/// line length 100, 1.5 ribbons per line.
pub fn render(doc: &Doc) -> String {
    render_with(doc, 100, 1.5)
}

pub fn render_with(doc: &Doc, line_len: isize, ribbons: f64) -> String {
    let ribbon_len = (line_len as f64 / ribbons).round() as isize;
    let reduced = reduce_doc(doc);
    let best = best_get(line_len, ribbon_len, reduced);
    let mut out = String::new();
    display(best, &mut out);
    out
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
