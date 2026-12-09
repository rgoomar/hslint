//! Guessing hints from the definitions in a file (`--find`): a port of
//! HLint's `Config.Compute`.

use crate::ast::*;
use crate::config::{HintRule, Setting, Severity, DEFAULT_HINT_NAME};
use crate::fixity::Assoc;
use crate::hs::{from_paren, noloc};
use crate::idea::show_src_span;
use crate::module::{decode_source, parse_module_ex, ParseFlags};
use crate::pretty::ppr::{ppr_lexpr, show, show_string};
use crate::visit::{walk_expr_mut, MutVisitor};

/// `computeSettings`: the text of the hints found in a file, and the
/// settings for them.
pub fn compute_settings(flags: &ParseFlags, file: &str) -> (String, Vec<Setting>) {
    let parsed = std::fs::read(file)
        .map_err(|e| format!("{}: {}", file, e))
        .and_then(|bytes| decode_source(file, &bytes).map_err(|e| format_failure(&e)))
        .and_then(|src| parse_module_ex(flags, file, &src).map_err(|e| format_failure(&e)));
    match parsed {
        Err(msg) => (msg, Vec::new()),
        Ok(m) => {
            let xs: Vec<Setting> = m.module.decls.iter().flat_map(find_setting).collect();
            let mut s = format!("# hints found in {}\n", file);
            for x in &xs {
                for l in render_setting(x) {
                    s.push_str(&l);
                    s.push('\n');
                }
            }
            if xs.is_empty() {
                s.push_str("# no hints found\n");
            }
            (s, xs)
        }
    }
}

fn format_failure(e: &crate::module::ParseFailure) -> String {
    let span = crate::idea::ISpan {
        file: std::sync::Arc::from(e.file.as_str()),
        sl: e.loc.line as i64,
        sc: e.loc.col as i64,
        el: e.end.line as i64,
        ec: e.end.col as i64,
    };
    format!("# Parse error {}: {}", show_src_span(&span), e.msg)
}

fn render_setting(s: &Setting) -> Vec<String> {
    match s {
        Setting::MatchExp(h) => {
            let lhs = show(&ppr_lexpr(&h.lhs));
            let rhs = show(&ppr_lexpr(&h.rhs));
            vec![format!("- warn: {{lhs: {}, rhs: {}}}", show_string(&lhs), show_string(&rhs))]
        }
        Setting::Infix((name, assoc, prec)) => {
            let dir = match assoc {
                Assoc::Left => FixityDir::InfixL,
                Assoc::Right => FixityDir::InfixR,
                Assoc::None => FixityDir::InfixN,
            };
            let sig = FixitySig { namespace: None, names: vec![noloc(RdrName::var(name))], prec: *prec, dir };
            let shown = crate::pretty::ppr::show_decl(&noloc(Decl::Sig(Sig::FixSig(sig))));
            vec![format!("- fixity: {}", show_string(&shown))]
        }
        _ => vec![],
    }
}

fn find_setting(d: &LDecl) -> Vec<Setting> {
    match &d.node {
        Decl::Val(b) => find_bind(b),
        Decl::Inst(InstDecl::ClsInst(c)) => c.binds.iter().flat_map(|b| find_bind(&b.node)).collect(),
        Decl::Sig(Sig::FixSig(f)) => {
            let assoc = match f.dir {
                FixityDir::InfixL => Assoc::Left,
                FixityDir::InfixR => Assoc::Right,
                FixityDir::InfixN => Assoc::None,
            };
            f.names.iter().map(|n| Setting::Infix((n.node.occ.to_string(), assoc, f.prec))).collect()
        }
        _ => vec![],
    }
}

fn find_bind(b: &Bind) -> Vec<Setting> {
    match b {
        Bind::Fun { id, matches } => {
            let lam = noloc(Expr::Lam(LamVariant::Single, matches.clone()));
            find_exp(&id.node, Vec::new(), &lam)
        }
        _ => vec![],
    }
}

fn is_var_op(e: &LExpr, op: &str) -> bool {
    matches!(&e.node, Expr::Var(n) if n.node.qual.is_none() && &*n.node.occ == op)
}

fn var(s: &str) -> LExpr {
    noloc(Expr::Var(noloc(RdrName::var(s))))
}

fn app(f: LExpr, x: LExpr) -> LExpr {
    noloc(Expr::App(Box::new(f), Box::new(x)))
}

fn find_exp(name: &RdrName, vs: Vec<String>, e: &LExpr) -> Vec<Setting> {
    match &e.node {
        Expr::Lam(LamVariant::Single, mg) if mg.alts.node.len() == 1 => {
            let m = &mg.alts.node[0].node;
            let simple = m.grhss.grhss.len() == 1 && m.grhss.grhss[0].node.guards.is_empty() && matches!(m.grhss.binds, LocalBinds::Empty);
            if !simple {
                return vec![];
            }
            let ps: Vec<String> = m
                .pats
                .node
                .iter()
                .filter_map(|p| match &p.node {
                    Pat::Var(v) => Some(v.node.occ.to_string()),
                    _ => None,
                })
                .collect();
            if ps.len() != m.pats.node.len() {
                return vec![];
            }
            let mut vs = vs;
            vs.extend(ps);
            find_exp(name, vs, &m.grhss.grhss[0].node.body)
        }
        Expr::Lam(..) | Expr::Var(_) => vec![],
        Expr::OpApp(x, dot, y) if is_var_op(dot, ".") => {
            let mut vs = vs;
            vs.push("_hlint".to_string());
            let inner = app((**y).clone(), var("_hlint"));
            let body = app((**x).clone(), noloc(Expr::Par(Box::new(inner))));
            find_exp(name, vs, &body)
        }
        _ => {
            let rep: Vec<(String, String)> = vs.iter().enumerate().map(|(i, v)| (v.clone(), ((b'a' + i as u8) as char).to_string())).collect();
            struct T<'a>(&'a [(String, String)]);
            impl MutVisitor for T<'_> {
                fn visit_expr(&mut self, e: &mut LExpr) {
                    walk_expr_mut(self, e);
                    let replacement = match &e.node {
                        Expr::Var(n) => self.0.iter().find(|(v, _)| *v == *n.node.occ).map(|(_, y)| var(y).node),
                        Expr::OpApp(x, dol, y) if is_var_op(dol, "$") => {
                            Some(Expr::App(x.clone(), Box::new(noloc(Expr::Par(y.clone())))))
                        }
                        _ => None,
                    };
                    if let Some(r) = replacement {
                        e.node = r;
                    }
                }
            }
            let mut lhs = e.clone();
            T(&rep).visit_expr(&mut lhs);
            let lhs = from_paren(&lhs).clone();
            let mut rhs = noloc(Expr::Var(noloc(name.clone())));
            for (_, y) in &rep {
                rhs = app(rhs, var(y));
            }
            let rhs = from_paren(&rhs).clone();
            vec![Setting::MatchExp(HintRule {
                severity: Severity::Warning,
                name: DEFAULT_HINT_NAME.to_string(),
                notes: vec![],
                scope: Default::default(),
                lhs,
                rhs,
                side: None,
            })]
        }
    }
}
