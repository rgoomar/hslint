//! `Hint.NewType`: single-field data types that could be newtypes.

use super::{want, Ctx};
use crate::ast::*;
use crate::config::{Note, Severity};
use crate::hs::universe_type;
use crate::idea::Idea;
use crate::pretty::ppr::{show_decl, show_type};

fn is_unboxed_tuple(t: &LType) -> bool {
    matches!(t.node, Type::Tuple(TupleSort::Unboxed, _))
}

fn is_hashy(t: &LType) -> bool {
    universe_type(t).into_iter().any(|v| matches!(v.node, Type::TyVar(..)) && show_type(v).ends_with('#'))
}

fn empty_or_no_context(c: &Option<Located<Vec<LType>>>) -> bool {
    match c {
        None => true,
        Some(c) => c.node.is_empty(),
    }
}

/// `simpleCons`: the type under a simple single-field constructor.
fn simple_cons(c: &ConDecl) -> Option<&LType> {
    match c {
        ConDecl::H98 { ex_tvs, ctxt, args, .. } if ex_tvs.is_empty() && empty_or_no_context(ctxt) => {
            let t = match args {
                ConDetails::Prefix(ts) if ts.len() == 1 => &ts[0].ty,
                ConDetails::Rec(fs) if fs.node.len() == 1 && fs.node[0].node.names.len() == 1 => &fs.node[0].node.ty,
                _ => return None,
            };
            // GHC 9.14 keeps a field's strictness and unpackedness apart from
            // its type, so the checks see the type under them
            let inner = match &t.node {
                Type::Bang(_, inner) if crate::ghc::is_914() => inner,
                _ => t,
            };
            if is_unboxed_tuple(inner) || is_hashy(inner) {
                return None;
            }
            Some(t)
        }
        _ => None,
    }
}

fn get_bang_type(t: &LType) -> LType {
    match &t.node {
        Type::Bang(_, inner) => (**inner).clone(),
        _ => t.clone(),
    }
}

fn drop_cons_bang(c: &LConDecl) -> LConDecl {
    let mut c = c.clone();
    if let ConDecl::H98 { args, .. } = &mut c.node {
        match args {
            ConDetails::Prefix(ts) => {
                for t in ts.iter_mut() {
                    t.ty = get_bang_type(&t.ty);
                }
            }
            ConDetails::Rec(fs) => {
                for f in fs.node.iter_mut() {
                    f.node.ty = get_bang_type(&f.node.ty);
                }
            }
            _ => {}
        }
    }
    c
}

fn newtype_defn(defn: &DataDefn) -> Option<(DataDefn, LType)> {
    let DataDefnCons::DataTypeCons(type_data, cons) = &defn.cons else { return None };
    if cons.len() != 1 {
        return None;
    }
    let inside = simple_cons(&cons[0].node)?.clone();
    if *type_data {
        return None;
    }
    let mut d2 = defn.clone();
    d2.cons = DataDefnCons::NewTypeCon(Box::new(drop_cons_bang(&cons[0])));
    Some((d2, inside))
}

fn should_suggest_strategies(defn: &DataDefn) -> bool {
    defn.cons.is_newtype() && !defn.derivs.iter().all(|c| c.node.strategy.is_some())
}

pub fn newtype_hint(ctx: &Ctx, strict_fields: bool, d: &LDecl) -> Vec<Idea> {
    let want_nt = ctx.want(want::USE_NEWTYPE);
    let want_ds = ctx.want(want::USE_DERIVING_STRAT);
    if !want_nt && !want_ds {
        return Vec::new();
    }
    let mut out = Vec::new();
    if want_nt {
        let res = match &d.node {
            Decl::TyCl(TyClDecl::Data { name, tyvars, infix, defn }) => newtype_defn(defn).map(|(d2, inside)| {
                (Located::new(d.span, Decl::TyCl(TyClDecl::Data { name: name.clone(), tyvars: tyvars.clone(), infix: *infix, defn: Box::new(d2) })), inside)
            }),
            Decl::Inst(InstDecl::DataFamInst(f)) => newtype_defn(&f.defn).map(|(d2, inside)| {
                let mut f2 = (**f).clone();
                f2.defn = d2;
                (Located::new(d.span, Decl::Inst(InstDecl::DataFamInst(Box::new(f2)))), inside)
            }),
            _ => None,
        };
        if let Some((new_decl, inside)) = res {
            let lazy = if strict_fields {
                matches!(&inside.node, Type::Bang(SrcBang { strict: Some(false), .. }, _))
            } else {
                !matches!(&inside.node, Type::Bang(SrcBang { strict: Some(true), .. }, _))
            };
            let notes = if lazy { vec![Note::DecreasesLaziness] } else { vec![] };
            out.push(ctx.raw_idea(Severity::Suggestion, "Use newtype instead of data", d.span, show_decl(d), Some(show_decl(&new_decl)), notes, vec![]));
        }
    }
    if want_ds {
        let strategies = match &d.node {
            Decl::TyCl(TyClDecl::Data { defn, .. }) => should_suggest_strategies(defn),
            Decl::Inst(InstDecl::DataFamInst(f)) => should_suggest_strategies(&f.defn),
            _ => false,
        };
        if strategies {
            out.push(ctx.raw_idea(Severity::Ignore, "Use DerivingStrategies", d.span, show_decl(d), None, vec![], vec![]));
        }
    }
    out
}
