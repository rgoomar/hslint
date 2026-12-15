//! Generic traversals over the syntax tree, visiting children in the order
//! of GHC's `Data` instances (field order), so that results match
//! Uniplate's `universeBi`/`childrenBi`.

use crate::ast::*;

pub trait Visitor<'a>: Sized {
    fn visit_expr(&mut self, e: &'a LExpr) {
        walk_expr(self, e)
    }
    fn visit_pat(&mut self, p: &'a LPat) {
        walk_pat(self, p)
    }
    fn visit_type(&mut self, t: &'a LType) {
        walk_type(self, t)
    }
    fn visit_name(&mut self, _n: &'a LName) {}
    fn visit_decl(&mut self, d: &'a LDecl) {
        walk_decl(self, d)
    }
    fn visit_bind(&mut self, b: &'a LBind) {
        walk_bind(self, b)
    }
    fn visit_match(&mut self, m: &'a LMatch) {
        walk_match(self, m)
    }
    fn visit_stmt(&mut self, s: &'a LStmt) {
        walk_stmt(self, s)
    }
    fn visit_sig(&mut self, s: &'a LSig) {
        walk_sig(self, s)
    }
    fn visit_lit(&mut self, _l: &'a Lit) {}
    fn visit_overlit(&mut self, _l: &'a OverLit) {}
    fn visit_local_binds(&mut self, b: &'a LocalBinds) {
        walk_local_binds(self, b)
    }
    fn visit_con_decl_field(&mut self, f: &'a LConDeclField) {
        walk_con_decl_field(self, f)
    }
}

pub fn walk_con_decl_field<'a, V: Visitor<'a>>(v: &mut V, f: &'a LConDeclField) {
    walk_name_list(v, &f.node.names);
    if let Some(m) = &f.node.mult {
        walk_arrow(v, m);
    }
    v.visit_type(&f.node.ty);
}

pub fn walk_name_list<'a, V: Visitor<'a>>(v: &mut V, ns: &'a [LName]) {
    for n in ns {
        v.visit_name(n);
    }
}

pub fn walk_mg<'a, V: Visitor<'a>>(v: &mut V, mg: &'a MatchGroup) {
    for m in &mg.alts.node {
        v.visit_match(m);
    }
}

pub fn walk_match<'a, V: Visitor<'a>>(v: &mut V, m: &'a LMatch) {
    if let MatchContext::FunRhs { fun, .. } = &m.node.ctxt {
        v.visit_name(fun);
    }
    for p in &m.node.pats.node {
        v.visit_pat(p);
    }
    walk_grhss(v, &m.node.grhss);
}

pub fn walk_grhss<'a, V: Visitor<'a>>(v: &mut V, g: &'a GRHSs) {
    for x in &g.grhss {
        walk_grhs(v, x);
    }
    v.visit_local_binds(&g.binds);
}

pub fn walk_grhs<'a, V: Visitor<'a>>(v: &mut V, g: &'a LGRHS) {
    for s in &g.node.guards {
        v.visit_stmt(s);
    }
    v.visit_expr(&g.node.body);
}

pub fn walk_local_binds<'a, V: Visitor<'a>>(v: &mut V, b: &'a LocalBinds) {
    match b {
        LocalBinds::Empty => {}
        LocalBinds::Val(_, binds, sigs) => {
            for x in binds {
                v.visit_bind(x);
            }
            for s in sigs {
                v.visit_sig(s);
            }
        }
        LocalBinds::IP(_, binds) => {
            for x in binds {
                v.visit_expr(&x.node.expr);
            }
        }
    }
}

pub fn walk_bind<'a, V: Visitor<'a>>(v: &mut V, b: &'a LBind) {
    match &b.node {
        Bind::Fun { id, matches } => {
            v.visit_name(id);
            walk_mg(v, matches);
        }
        Bind::Pat { lhs, mult, rhs } => {
            v.visit_pat(lhs);
            if let MultAnn::Ty(t) = mult {
                v.visit_type(t);
            }
            walk_grhss(v, rhs);
        }
        Bind::PatSyn(ps) => {
            v.visit_name(&ps.id);
            match &ps.args {
                PatSynArgs::Prefix(ns) => walk_name_list(v, ns),
                PatSynArgs::Infix(a, b) => {
                    v.visit_name(a);
                    v.visit_name(b);
                }
                PatSynArgs::Record(ns) => walk_name_list(v, ns),
            }
            v.visit_pat(&ps.def);
            if let PatSynDir::ExplicitBidirectional(mg) = &ps.dir {
                walk_mg(v, mg);
            }
        }
    }
}

pub fn walk_stmt<'a, V: Visitor<'a>>(v: &mut V, s: &'a LStmt) {
    match &s.node {
        Stmt::Last(e) => v.visit_expr(e),
        Stmt::Bind(p, e) => {
            v.visit_pat(p);
            v.visit_expr(e);
        }
        Stmt::Body(e) => v.visit_expr(e),
        Stmt::Let(b) => v.visit_local_binds(b),
        Stmt::Par(blocks) => {
            for b in blocks {
                for s in b {
                    v.visit_stmt(s);
                }
            }
        }
        Stmt::Trans(ts) => {
            for s in &ts.stmts {
                v.visit_stmt(s);
            }
            v.visit_expr(&ts.using);
            if let Some(b) = &ts.by {
                v.visit_expr(b);
            }
        }
        Stmt::Rec(stmts) => {
            for s in &stmts.node {
                v.visit_stmt(s);
            }
        }
    }
}

pub fn walk_splice<'a, V: Visitor<'a>>(v: &mut V, s: &'a Splice) {
    match s {
        Splice::Expr(e) => v.visit_expr(e),
        Splice::QuasiQuote(b) => v.visit_name(&b.0),
    }
}

pub fn walk_rec_fields_expr<'a, V: Visitor<'a>>(v: &mut V, f: &'a RecFields<LExpr>) {
    for x in &f.fields {
        v.visit_name(&x.node.lhs);
        v.visit_expr(&x.node.rhs);
    }
}

pub fn walk_expr<'a, V: Visitor<'a>>(v: &mut V, e: &'a LExpr) {
    match &e.node {
        Expr::Var(n) => v.visit_name(n),
        Expr::UnboundVar(_) | Expr::OverLabel(..) | Expr::IPVar(_) => {}
        Expr::OverLit(l) => v.visit_overlit(l),
        Expr::Lit(l) => v.visit_lit(l),
        Expr::Lam(_, mg) => walk_mg(v, mg),
        Expr::App(f, x) => {
            v.visit_expr(f);
            v.visit_expr(x);
        }
        Expr::AppType(f, t) => {
            v.visit_expr(f);
            v.visit_type(t);
        }
        Expr::OpApp(l, op, r) => {
            v.visit_expr(l);
            v.visit_expr(op);
            v.visit_expr(r);
        }
        Expr::NegApp(x) | Expr::Par(x) => v.visit_expr(x),
        Expr::SectionL(x, op) => {
            v.visit_expr(x);
            v.visit_expr(op);
        }
        Expr::SectionR(op, x) => {
            v.visit_expr(op);
            v.visit_expr(x);
        }
        Expr::ExplicitTuple(args, _) => {
            for a in args {
                if let TupArg::Present(x) = &a.node {
                    v.visit_expr(x);
                }
            }
        }
        Expr::ExplicitSum(_, _, x) => v.visit_expr(x),
        Expr::Case(s, mg) => {
            v.visit_expr(s);
            walk_mg(v, mg);
        }
        Expr::If(c, t, f) => {
            v.visit_expr(c);
            v.visit_expr(t);
            v.visit_expr(f);
        }
        Expr::MultiIf(gs) => {
            for g in gs {
                walk_grhs(v, g);
            }
        }
        Expr::Let(b, body) => {
            v.visit_local_binds(b);
            v.visit_expr(body);
        }
        Expr::Do(_, stmts, _) => {
            for s in &stmts.node {
                v.visit_stmt(s);
            }
        }
        Expr::ExplicitList(es) => {
            for x in es {
                v.visit_expr(x);
            }
        }
        Expr::RecordCon(n, f) => {
            v.visit_name(n);
            walk_rec_fields_expr(v, f);
        }
        Expr::RecordUpd(x, f) => {
            v.visit_expr(x);
            match f {
                RecUpdFields::Regular(fs) => {
                    for fl in fs {
                        v.visit_name(&fl.node.lhs);
                        v.visit_expr(&fl.node.rhs);
                    }
                }
                RecUpdFields::Overloaded(fs) => {
                    for fl in fs {
                        v.visit_expr(&fl.node.rhs);
                    }
                }
            }
        }
        Expr::GetField(x, _) => v.visit_expr(x),
        Expr::Projection(_) => {}
        Expr::ExprWithTySig(x, sig) => {
            v.visit_expr(x);
            walk_sig_type(v, sig);
        }
        Expr::ArithSeq(info) => match info {
            ArithSeqInfo::From(a) => v.visit_expr(a),
            ArithSeqInfo::FromThen(a, b) | ArithSeqInfo::FromTo(a, b) => {
                v.visit_expr(a);
                v.visit_expr(b);
            }
            ArithSeqInfo::FromThenTo(a, b, c) => {
                v.visit_expr(a);
                v.visit_expr(b);
                v.visit_expr(c);
            }
        },
        Expr::TypedBracket(x) => v.visit_expr(x),
        Expr::UntypedBracket(q) => match &**q {
            Quote::ExpBr(x, _) => v.visit_expr(x),
            Quote::PatBr(p) => v.visit_pat(p),
            Quote::DecBrL(ds) => {
                for d in ds {
                    v.visit_decl(d);
                }
            }
            Quote::TypBr(t) => v.visit_type(t),
            Quote::VarBr(_, n) => v.visit_name(n),
        },
        Expr::TypedSplice(x) => v.visit_expr(x),
        Expr::UntypedSplice(s) => walk_splice(v, s),
        Expr::Proc(p, cmd) => {
            v.visit_pat(p);
            walk_cmd(v, &cmd.node);
        }
        Expr::Static(x) => v.visit_expr(x),
        Expr::PragE(_, x) => v.visit_expr(x),
        Expr::EmbTy(t) => v.visit_type(t),
        Expr::ForAll(tele, x) => {
            walk_tele(v, tele);
            v.visit_expr(x);
        }
        Expr::Qual(ctx, x) => {
            for c in &ctx.node {
                v.visit_expr(c);
            }
            v.visit_expr(x);
        }
        Expr::FunArr(m, a, b) => {
            if let Some(m) = m {
                v.visit_expr(m);
            }
            v.visit_expr(a);
            v.visit_expr(b);
        }
        Expr::PAs(n, x) => {
            v.visit_name(n);
            v.visit_expr(x);
        }
        Expr::PLazy(x) | Expr::PBang(x) => v.visit_expr(x),
        Expr::PView(a, b) => {
            v.visit_expr(a);
            v.visit_expr(b);
        }
        Expr::POr(xs) => {
            for x in xs {
                v.visit_expr(x);
            }
        }
        Expr::PTypeAbs(t) => v.visit_type(t),
        Expr::PArrApp(a, b, _, _) => {
            v.visit_expr(a);
            v.visit_expr(b);
        }
        Expr::PArrForm(a, xs) => {
            v.visit_expr(a);
            for x in xs {
                v.visit_expr(x);
            }
        }
        Expr::PBoxedSum(_, _, x) => v.visit_expr(x),
    }
}

pub fn walk_cmd<'a, V: Visitor<'a>>(v: &mut V, c: &'a LCmd) {
    match &c.node {
        Cmd::ArrApp(a, b, _, _) => {
            v.visit_expr(a);
            v.visit_expr(b);
        }
        Cmd::ArrForm(e, _, cs) => {
            v.visit_expr(e);
            for c in cs {
                walk_cmd(v, &c.node);
            }
        }
        Cmd::App(c, e) => {
            walk_cmd(v, c);
            v.visit_expr(e);
        }
        Cmd::Lam(_, mg) => {
            for m in &mg.alts.node {
                for p in &m.node.pats {
                    v.visit_pat(p);
                }
                for g in &m.node.grhss {
                    for s in &g.node.0 {
                        v.visit_stmt(s);
                    }
                    walk_cmd(v, &g.node.1);
                }
                v.visit_local_binds(&m.node.binds);
            }
        }
        Cmd::Par(c) => walk_cmd(v, c),
        Cmd::Case(e, mg) => {
            v.visit_expr(e);
            for m in &mg.alts.node {
                for p in &m.node.pats {
                    v.visit_pat(p);
                }
                for g in &m.node.grhss {
                    for s in &g.node.0 {
                        v.visit_stmt(s);
                    }
                    walk_cmd(v, &g.node.1);
                }
                v.visit_local_binds(&m.node.binds);
            }
        }
        Cmd::If(e, a, b) => {
            v.visit_expr(e);
            walk_cmd(v, a);
            walk_cmd(v, b);
        }
        Cmd::Let(b, c) => {
            v.visit_local_binds(b);
            walk_cmd(v, c);
        }
        Cmd::Do(stmts) => walk_cmd_stmts(v, &stmts.node),
    }
}

fn walk_cmd_stmts<'a, V: Visitor<'a>>(v: &mut V, stmts: &'a [LCmdStmt]) {
    for s in stmts {
        match &s.node {
            CmdStmt::Bind(p, c) => {
                v.visit_pat(p);
                walk_cmd(v, c);
            }
            CmdStmt::Body(c) => walk_cmd(v, c),
            CmdStmt::Let(b) => v.visit_local_binds(b),
            CmdStmt::Rec(ss) => walk_cmd_stmts(v, ss),
        }
    }
}

pub fn walk_pat<'a, V: Visitor<'a>>(v: &mut V, p: &'a LPat) {
    match &p.node {
        Pat::Wild => {}
        Pat::Var(n) => v.visit_name(n),
        Pat::Lazy(x) | Pat::Par(x) | Pat::Bang(x) => v.visit_pat(x),
        Pat::As(n, x) => {
            v.visit_name(n);
            v.visit_pat(x);
        }
        Pat::List(ps) | Pat::Tuple(ps, _) | Pat::Or(ps) => {
            for x in ps {
                v.visit_pat(x);
            }
        }
        Pat::Sum(x, _, _) => v.visit_pat(x),
        Pat::Con(n, d) => {
            v.visit_name(n);
            match d {
                ConPatDetails::Prefix(tys, ps) => {
                    for t in tys {
                        v.visit_type(t);
                    }
                    for x in ps {
                        v.visit_pat(x);
                    }
                }
                ConPatDetails::Infix(a, b) => {
                    v.visit_pat(a);
                    v.visit_pat(b);
                }
                ConPatDetails::Rec(f) => {
                    for x in &f.fields {
                        v.visit_name(&x.node.lhs);
                        v.visit_pat(&x.node.rhs);
                    }
                }
            }
        }
        Pat::View(e, x) => {
            v.visit_expr(e);
            v.visit_pat(x);
        }
        Pat::Splice(s) => walk_splice(v, s),
        Pat::Lit(l) => v.visit_lit(l),
        Pat::NPat(l, _) => v.visit_overlit(&l.node),
        Pat::NPlusK(n, l) => {
            v.visit_name(n);
            v.visit_overlit(&l.node);
        }
        Pat::Sig(x, t) => {
            v.visit_pat(x);
            v.visit_type(t);
        }
        Pat::EmbTy(t) | Pat::Invis(t) => v.visit_type(t),
    }
}

pub fn walk_tele<'a, V: Visitor<'a>>(v: &mut V, t: &'a ForAllTelescope) {
    match t {
        ForAllTelescope::Vis(bs) | ForAllTelescope::Invis(bs) => walk_bndrs(v, bs),
    }
}

pub fn walk_bndrs<'a, V: Visitor<'a>>(v: &mut V, bs: &'a [LTyVarBndr]) {
    for b in bs {
        if let Some(n) = &b.node.name {
            v.visit_name(n);
        }
        if let Some(k) = &b.node.kind {
            v.visit_type(k);
        }
    }
}

pub fn walk_sig_type<'a, V: Visitor<'a>>(v: &mut V, s: &'a LSigType) {
    if let Some(bs) = &s.node.bndrs {
        walk_bndrs(v, bs);
    }
    v.visit_type(&s.node.body);
}

fn walk_arrow<'a, V: Visitor<'a>>(v: &mut V, a: &'a Arrow) {
    if let Arrow::Explicit(t) = a {
        v.visit_type(t);
    }
}

pub fn walk_type<'a, V: Visitor<'a>>(v: &mut V, t: &'a LType) {
    match &t.node {
        Type::ForAll(tele, body) => {
            walk_tele(v, tele);
            v.visit_type(body);
        }
        Type::Qual(ctx, body) => {
            for c in &ctx.node {
                v.visit_type(c);
            }
            v.visit_type(body);
        }
        Type::TyVar(_, n) => v.visit_name(n),
        Type::App(a, b) | Type::AppKind(a, b) | Type::KindSig(a, b) => {
            v.visit_type(a);
            v.visit_type(b);
        }
        Type::Fun(arr, a, b) => {
            walk_arrow(v, arr);
            v.visit_type(a);
            v.visit_type(b);
        }
        Type::List(a) | Type::Par(a) | Type::Bang(_, a) => v.visit_type(a),
        Type::Tuple(_, ts) | Type::Sum(ts) | Type::ExplicitList(_, ts) | Type::ExplicitTuple(_, ts) => {
            for x in ts {
                v.visit_type(x);
            }
        }
        Type::Op(_, a, op, b) => {
            v.visit_type(a);
            v.visit_name(op);
            v.visit_type(b);
        }
        Type::IParam(_, a) => v.visit_type(a),
        Type::Star(_) | Type::Lit(_) | Type::Wildcard => {}
        Type::Splice(s) => walk_splice(v, s),
        Type::Record(fs) => {
            for f in fs {
                v.visit_con_decl_field(f);
            }
        }
    }
}

fn walk_rule_bndrs<'a, V: Visitor<'a>>(v: &mut V, ty_bndrs: &'a Option<Vec<LTyVarBndr>>, tm_bndrs: &'a [Located<RuleBndr>]) {
    if let Some(b) = ty_bndrs {
        walk_bndrs(v, b);
    }
    for b in tm_bndrs {
        match &b.node {
            RuleBndr::Plain(n) => v.visit_name(n),
            RuleBndr::Sig(n, t) => {
                v.visit_name(n);
                v.visit_type(t);
            }
        }
    }
}

pub fn walk_sig<'a, V: Visitor<'a>>(v: &mut V, s: &'a LSig) {
    match &s.node {
        Sig::TypeSig(ns, t) | Sig::PatSynSig(ns, t) | Sig::ClassOpSig(_, ns, t) => {
            walk_name_list(v, ns);
            walk_sig_type(v, t);
        }
        Sig::FixSig(f) => walk_name_list(v, &f.names),
        Sig::InlineSig(n, _) => v.visit_name(n),
        Sig::SpecSig(n, ts, _) => {
            v.visit_name(n);
            for t in ts {
                walk_sig_type(v, t);
            }
        }
        Sig::SpecSigE(bx_) => {
            walk_rule_bndrs(v, &bx_.0.ty_bndrs, &bx_.0.tm_bndrs);
            v.visit_expr(&bx_.1);
        }
        Sig::SpecInstSig(_, t) => walk_sig_type(v, t),
        Sig::MinimalSig(..) => {}
        Sig::SCCFunSig(_, n, _) => v.visit_name(n),
        Sig::CompleteMatchSig(_, ns, tc) => {
            walk_name_list(v, ns);
            if let Some(t) = tc {
                v.visit_name(t);
            }
        }
    }
}

fn walk_ctxt<'a, V: Visitor<'a>>(v: &mut V, c: &'a Option<Located<Vec<LType>>>) {
    if let Some(c) = c {
        for t in &c.node {
            v.visit_type(t);
        }
    }
}

fn walk_con_decl<'a, V: Visitor<'a>>(v: &mut V, c: &'a LConDecl) {
    match &c.node {
        ConDecl::H98 { name, ex_tvs, ctxt, args, .. } => {
            v.visit_name(name);
            walk_bndrs(v, ex_tvs);
            walk_ctxt(v, ctxt);
            match args {
                ConDetails::Prefix(ts) => {
                    for t in ts {
                        walk_arrow(v, &t.mult);
                        v.visit_type(&t.ty);
                    }
                }
                ConDetails::Infix(a, b) => {
                    walk_arrow(v, &a.mult);
                    v.visit_type(&a.ty);
                    walk_arrow(v, &b.mult);
                    v.visit_type(&b.ty);
                }
                ConDetails::Rec(fs) => {
                    for f in &fs.node {
                        v.visit_con_decl_field(f);
                    }
                }
            }
        }
        ConDecl::GADT { names, bndrs, inner, ctxt, args, res_ty } => {
            walk_name_list(v, names);
            if let Some(b) = bndrs {
                walk_bndrs(v, b);
            }
            for t in inner {
                walk_tele(v, t);
            }
            walk_ctxt(v, ctxt);
            match args {
                GADTDetails::Prefix(ts) => {
                    for t in ts {
                        walk_arrow(v, &t.mult);
                        v.visit_type(&t.ty);
                    }
                }
                GADTDetails::Rec(fs) => {
                    for f in &fs.node {
                        v.visit_con_decl_field(f);
                    }
                }
            }
            v.visit_type(res_ty);
        }
    }
}

fn walk_deriv_strategy<'a, V: Visitor<'a>>(v: &mut V, s: &'a Option<Located<DerivStrategy>>) {
    if let Some(s) = s {
        if let DerivStrategy::Via(t) = &s.node {
            walk_sig_type(v, t);
        }
    }
}

pub fn walk_data_defn<'a, V: Visitor<'a>>(v: &mut V, d: &'a DataDefn) {
    walk_ctxt(v, &d.ctxt);
    if let Some(k) = &d.kind_sig {
        v.visit_type(k);
    }
    for c in d.cons.cons() {
        walk_con_decl(v, c);
    }
    for dc in &d.derivs {
        // HsDerivingClause: strategy then types
        walk_deriv_strategy(v, &dc.node.strategy);
        match &dc.node.tys.node {
            DerivClauseTys::Single(t) => walk_sig_type(v, t),
            DerivClauseTys::Multi(ts) => {
                for t in ts {
                    walk_sig_type(v, t);
                }
            }
        }
    }
}

fn walk_type_args<'a, V: Visitor<'a>>(v: &mut V, args: &'a [TypeArg]) {
    for a in args {
        match a {
            TypeArg::Val(t) | TypeArg::Ty(_, t) => v.visit_type(t),
            TypeArg::Arg(_) => {}
        }
    }
}

pub fn walk_tyfam_eqn<'a, V: Visitor<'a>>(v: &mut V, e: &'a TyFamInstEqn) {
    v.visit_name(&e.tycon);
    if let Some(b) = &e.bndrs {
        walk_bndrs(v, b);
    }
    walk_type_args(v, &e.pats);
    v.visit_type(&e.rhs);
}

fn walk_family<'a, V: Visitor<'a>>(v: &mut V, f: &'a FamilyDecl) {
    if let FamilyInfo::Closed(Some(eqns)) = &f.info {
        for e in eqns {
            walk_tyfam_eqn(v, &e.node);
        }
    }
    v.visit_name(&f.name);
    walk_bndrs(v, &f.tyvars);
    match &f.result.node {
        FamilyResultSig::NoSig => {}
        FamilyResultSig::Kind(k) => v.visit_type(k),
        FamilyResultSig::Tyvar(b) => walk_bndrs(v, std::slice::from_ref(b)),
    }
}

pub fn walk_datafam<'a, V: Visitor<'a>>(v: &mut V, d: &'a DataFamInstDecl) {
    v.visit_name(&d.tycon);
    if let Some(b) = &d.bndrs {
        walk_bndrs(v, b);
    }
    walk_type_args(v, &d.pats);
    walk_data_defn(v, &d.defn);
}

pub fn walk_decl<'a, V: Visitor<'a>>(v: &mut V, d: &'a LDecl) {
    match &d.node {
        Decl::TyCl(t) => match t {
            TyClDecl::Family(f) => walk_family(v, f),
            TyClDecl::Syn { name, tyvars, rhs, .. } => {
                v.visit_name(name);
                walk_bndrs(v, tyvars);
                v.visit_type(rhs);
            }
            TyClDecl::Data { name, tyvars, defn, .. } => {
                v.visit_name(name);
                walk_bndrs(v, tyvars);
                walk_data_defn(v, defn);
            }
            TyClDecl::Class { ctxt, name, tyvars, fundeps, sigs, meths, ats, at_defs, .. } => {
                walk_ctxt(v, ctxt);
                v.visit_name(name);
                walk_bndrs(v, tyvars);
                for fd in fundeps {
                    walk_name_list(v, &fd.node.0);
                    walk_name_list(v, &fd.node.1);
                }
                for s in sigs {
                    v.visit_sig(s);
                }
                for b in meths {
                    v.visit_bind(b);
                }
                for f in ats {
                    walk_family(v, &f.node);
                }
                for e in at_defs {
                    walk_tyfam_eqn(v, &e.node.eqn);
                }
            }
        },
        Decl::Inst(i) => match i {
            InstDecl::ClsInst(c) => {
                walk_sig_type(v, &c.poly_ty);
                for b in &c.binds {
                    v.visit_bind(b);
                }
                for s in &c.sigs {
                    v.visit_sig(s);
                }
                for t in &c.tyfam_insts {
                    walk_tyfam_eqn(v, &t.node.eqn);
                }
                for t in &c.datafam_insts {
                    walk_datafam(v, &t.node);
                }
            }
            InstDecl::DataFamInst(dfi) => walk_datafam(v, dfi),
            InstDecl::TyFamInst(t) => walk_tyfam_eqn(v, &t.eqn),
        },
        Decl::Deriv(dd) => {
            walk_sig_type(v, &dd.ty);
            walk_deriv_strategy(v, &dd.strategy);
        }
        Decl::Val(b) => {
            // ValD wraps the binding at the declaration's location
            match b {
                Bind::Fun { id, matches } => {
                    v.visit_name(id);
                    walk_mg(v, matches);
                }
                Bind::Pat { lhs, mult, rhs } => {
                    v.visit_pat(lhs);
                    if let MultAnn::Ty(t) = mult {
                        v.visit_type(t);
                    }
                    walk_grhss(v, rhs);
                }
                Bind::PatSyn(ps) => {
                    v.visit_name(&ps.id);
                    v.visit_pat(&ps.def);
                    if let PatSynDir::ExplicitBidirectional(mg) = &ps.dir {
                        walk_mg(v, mg);
                    }
                }
            }
        }
        Decl::Sig(s) => walk_sig_inner(v, s),
        Decl::KindSig(k) => {
            v.visit_name(&k.name);
            walk_sig_type(v, &k.kind);
        }
        Decl::Default(dd) => {
            if let Some(c) = &dd.class {
                v.visit_name(c);
            }
            for t in &dd.tys {
                v.visit_type(t);
            }
        }
        Decl::Foreign(f) => match f {
            ForeignDecl::Import { name, ty, .. } | ForeignDecl::Export { name, ty, .. } => {
                v.visit_name(name);
                walk_sig_type(v, ty);
            }
        },
        Decl::Warning(w) => {
            for x in &w.decls {
                walk_name_list(v, &x.node.names);
            }
        }
        Decl::Ann(a) => {
            match &a.provenance {
                AnnProvenance::Value(n) | AnnProvenance::Type(n) => v.visit_name(n),
                AnnProvenance::Module => {}
            }
            v.visit_expr(&a.expr);
        }
        Decl::Rule(r) => {
            for x in &r.rules {
                walk_rule_bndrs(v, &x.node.ty_bndrs, &x.node.tm_bndrs);
                v.visit_expr(&x.node.lhs);
                v.visit_expr(&x.node.rhs);
            }
        }
        Decl::Splice(s) => walk_splice(v, &s.splice),
        Decl::RoleAnnot(r) => v.visit_name(&r.name),
    }
}

/// Walk a signature that is not wrapped in its own location.
pub fn walk_sig_inner<'a, V: Visitor<'a>>(v: &mut V, s: &'a Sig) {
    match s {
        Sig::TypeSig(ns, t) | Sig::PatSynSig(ns, t) | Sig::ClassOpSig(_, ns, t) => {
            walk_name_list(v, ns);
            walk_sig_type(v, t);
        }
        Sig::FixSig(f) => walk_name_list(v, &f.names),
        Sig::InlineSig(n, _) => v.visit_name(n),
        Sig::SpecSig(n, ts, _) => {
            v.visit_name(n);
            for t in ts {
                walk_sig_type(v, t);
            }
        }
        Sig::SpecSigE(bx_) => {
            walk_rule_bndrs(v, &bx_.0.ty_bndrs, &bx_.0.tm_bndrs);
            v.visit_expr(&bx_.1);
        }
        Sig::SpecInstSig(_, t) => walk_sig_type(v, t),
        Sig::MinimalSig(..) => {}
        Sig::SCCFunSig(_, n, _) => v.visit_name(n),
        Sig::CompleteMatchSig(_, ns, tc) => {
            walk_name_list(v, ns);
            if let Some(t) = tc {
                v.visit_name(t);
            }
        }
    }
}

// ---------------------------------------------------------------------
// Mutable visitor: only the nodes that transformations need.

pub trait MutVisitor: Sized {
    fn visit_expr(&mut self, e: &mut LExpr) {
        walk_expr_mut(self, e)
    }
    fn visit_pat(&mut self, p: &mut LPat) {
        walk_pat_mut(self, p)
    }
    fn visit_type(&mut self, t: &mut LType) {
        walk_type_mut(self, t)
    }
    fn visit_decl(&mut self, d: &mut LDecl) {
        walk_decl_mut(self, d)
    }
}

fn mg_mut<V: MutVisitor>(v: &mut V, mg: &mut MatchGroup) {
    for m in mg.alts.node.iter_mut() {
        for p in m.node.pats.node.iter_mut() {
            v.visit_pat(p);
        }
        grhss_mut(v, &mut m.node.grhss);
    }
}

fn grhss_mut<V: MutVisitor>(v: &mut V, g: &mut GRHSs) {
    for x in g.grhss.iter_mut() {
        grhs_mut(v, x);
    }
    local_binds_mut(v, &mut g.binds);
}

fn grhs_mut<V: MutVisitor>(v: &mut V, g: &mut LGRHS) {
    for s in g.node.guards.iter_mut() {
        stmt_mut(v, s);
    }
    v.visit_expr(&mut g.node.body);
}

pub fn local_binds_mut<V: MutVisitor>(v: &mut V, b: &mut LocalBinds) {
    match b {
        LocalBinds::Empty => {}
        LocalBinds::Val(_, binds, sigs) => {
            for x in binds.iter_mut() {
                bind_mut(v, &mut x.node);
            }
            for s in sigs.iter_mut() {
                sig_mut(v, &mut s.node);
            }
        }
        LocalBinds::IP(_, binds) => {
            for x in binds.iter_mut() {
                v.visit_expr(&mut x.node.expr);
            }
        }
    }
}

pub fn bind_mut<V: MutVisitor>(v: &mut V, b: &mut Bind) {
    match b {
        Bind::Fun { matches, .. } => mg_mut(v, matches),
        Bind::Pat { lhs, mult, rhs } => {
            v.visit_pat(lhs);
            if let MultAnn::Ty(t) = mult {
                v.visit_type(t);
            }
            grhss_mut(v, rhs);
        }
        Bind::PatSyn(ps) => {
            v.visit_pat(&mut ps.def);
            if let PatSynDir::ExplicitBidirectional(mg) = &mut ps.dir {
                mg_mut(v, mg);
            }
        }
    }
}

fn tyfam_eqn_mut<V: MutVisitor>(v: &mut V, e: &mut TyFamInstEqn) {
    if let Some(b) = &mut e.bndrs {
        bndrs_mut(v, b);
    }
    for a in e.pats.iter_mut() {
        match a {
            TypeArg::Val(t) | TypeArg::Ty(_, t) => v.visit_type(t),
            TypeArg::Arg(_) => {}
        }
    }
    v.visit_type(&mut e.rhs);
}

fn sig_type_mut<V: MutVisitor>(v: &mut V, s: &mut LSigType) {
    if let Some(bs) = &mut s.node.bndrs {
        bndrs_mut(v, bs);
    }
    v.visit_type(&mut s.node.body);
}

fn bndrs_mut<V: MutVisitor>(v: &mut V, bs: &mut [LTyVarBndr]) {
    for b in bs.iter_mut() {
        if let Some(k) = &mut b.node.kind {
            v.visit_type(k);
        }
    }
}

fn sig_mut<V: MutVisitor>(v: &mut V, s: &mut Sig) {
    match s {
        Sig::TypeSig(_, t) | Sig::PatSynSig(_, t) | Sig::ClassOpSig(_, _, t) => sig_type_mut(v, t),
        Sig::SpecSig(_, ts, _) => {
            for t in ts.iter_mut() {
                sig_type_mut(v, t);
            }
        }
        Sig::SpecInstSig(_, t) => sig_type_mut(v, t),
        Sig::SpecSigE(bx_) => v.visit_expr(&mut bx_.1),
        _ => {}
    }
}

fn stmt_mut<V: MutVisitor>(v: &mut V, s: &mut LStmt) {
    match &mut s.node {
        Stmt::Last(e) | Stmt::Body(e) => v.visit_expr(e),
        Stmt::Bind(p, e) => {
            v.visit_pat(p);
            v.visit_expr(e);
        }
        Stmt::Let(b) => local_binds_mut(v, b),
        Stmt::Par(blocks) => {
            for b in blocks.iter_mut() {
                for s in b.iter_mut() {
                    stmt_mut(v, s);
                }
            }
        }
        Stmt::Trans(ts) => {
            for s in ts.stmts.iter_mut() {
                stmt_mut(v, s);
            }
            v.visit_expr(&mut ts.using);
            if let Some(b) = &mut ts.by {
                v.visit_expr(b);
            }
        }
        Stmt::Rec(stmts) => {
            for s in stmts.node.iter_mut() {
                stmt_mut(v, s);
            }
        }
    }
}

fn splice_mut<V: MutVisitor>(v: &mut V, s: &mut Splice) {
    if let Splice::Expr(e) = s {
        v.visit_expr(e);
    }
}

fn cmd_mut<V: MutVisitor>(v: &mut V, c: &mut LCmd) {
    match &mut c.node {
        Cmd::ArrApp(a, b, _, _) => {
            v.visit_expr(a);
            v.visit_expr(b);
        }
        Cmd::ArrForm(e, _, cs) => {
            v.visit_expr(e);
            for c in cs.iter_mut() {
                cmd_mut(v, &mut c.node);
            }
        }
        Cmd::App(c, e) => {
            cmd_mut(v, c);
            v.visit_expr(e);
        }
        Cmd::Par(c) => cmd_mut(v, c),
        Cmd::If(e, a, b) => {
            v.visit_expr(e);
            cmd_mut(v, a);
            cmd_mut(v, b);
        }
        Cmd::Let(b, c) => {
            local_binds_mut(v, b);
            cmd_mut(v, c);
        }
        Cmd::Lam(_, mg) | Cmd::Case(_, mg) => {
            for m in mg.alts.node.iter_mut() {
                for p in m.node.pats.iter_mut() {
                    v.visit_pat(p);
                }
                for g in m.node.grhss.iter_mut() {
                    for s in g.node.0.iter_mut() {
                        stmt_mut(v, s);
                    }
                    cmd_mut(v, &mut g.node.1);
                }
            }
        }
        Cmd::Do(stmts) => {
            for s in stmts.node.iter_mut() {
                match &mut s.node {
                    CmdStmt::Bind(p, c) => {
                        v.visit_pat(p);
                        cmd_mut(v, c);
                    }
                    CmdStmt::Body(c) => cmd_mut(v, c),
                    CmdStmt::Let(b) => local_binds_mut(v, b),
                    CmdStmt::Rec(_) => {}
                }
            }
        }
    }
}

pub fn walk_expr_mut<V: MutVisitor>(v: &mut V, e: &mut LExpr) {
    match &mut e.node {
        Expr::Var(_) | Expr::UnboundVar(_) | Expr::OverLabel(..) | Expr::IPVar(_) | Expr::OverLit(_) | Expr::Lit(_) => {}
        Expr::Lam(_, mg) => mg_mut(v, mg),
        Expr::App(f, x) => {
            v.visit_expr(f);
            v.visit_expr(x);
        }
        Expr::AppType(f, t) => {
            v.visit_expr(f);
            v.visit_type(t);
        }
        Expr::OpApp(l, op, r) => {
            v.visit_expr(l);
            v.visit_expr(op);
            v.visit_expr(r);
        }
        Expr::NegApp(x) | Expr::Par(x) | Expr::ExplicitSum(_, _, x) | Expr::GetField(x, _) => v.visit_expr(x),
        Expr::SectionL(x, op) => {
            v.visit_expr(x);
            v.visit_expr(op);
        }
        Expr::SectionR(op, x) => {
            v.visit_expr(op);
            v.visit_expr(x);
        }
        Expr::ExplicitTuple(args, _) => {
            for a in args.iter_mut() {
                if let TupArg::Present(x) = &mut a.node {
                    v.visit_expr(x);
                }
            }
        }
        Expr::Case(s, mg) => {
            v.visit_expr(s);
            mg_mut(v, mg);
        }
        Expr::If(c, t, f) => {
            v.visit_expr(c);
            v.visit_expr(t);
            v.visit_expr(f);
        }
        Expr::MultiIf(gs) => {
            for g in gs.iter_mut() {
                grhs_mut(v, g);
            }
        }
        Expr::Let(b, body) => {
            local_binds_mut(v, b);
            v.visit_expr(body);
        }
        Expr::Do(_, stmts, _) => {
            for s in stmts.node.iter_mut() {
                stmt_mut(v, s);
            }
        }
        Expr::ExplicitList(es) => {
            for x in es.iter_mut() {
                v.visit_expr(x);
            }
        }
        Expr::RecordCon(_, f) => {
            for x in f.fields.iter_mut() {
                v.visit_expr(&mut x.node.rhs);
            }
        }
        Expr::RecordUpd(x, f) => {
            v.visit_expr(x);
            match f {
                RecUpdFields::Regular(fs) => {
                    for fl in fs.iter_mut() {
                        v.visit_expr(&mut fl.node.rhs);
                    }
                }
                RecUpdFields::Overloaded(fs) => {
                    for fl in fs.iter_mut() {
                        v.visit_expr(&mut fl.node.rhs);
                    }
                }
            }
        }
        Expr::Projection(_) => {}
        Expr::ExprWithTySig(x, sig) => {
            v.visit_expr(x);
            sig_type_mut(v, sig);
        }
        Expr::ArithSeq(info) => match info {
            ArithSeqInfo::From(a) => v.visit_expr(a),
            ArithSeqInfo::FromThen(a, b) | ArithSeqInfo::FromTo(a, b) => {
                v.visit_expr(a);
                v.visit_expr(b);
            }
            ArithSeqInfo::FromThenTo(a, b, c) => {
                v.visit_expr(a);
                v.visit_expr(b);
                v.visit_expr(c);
            }
        },
        Expr::TypedBracket(x) | Expr::TypedSplice(x) | Expr::Static(x) | Expr::PragE(_, x) => v.visit_expr(x),
        Expr::UntypedBracket(q) => match &mut **q {
            Quote::ExpBr(x, _) => v.visit_expr(x),
            Quote::PatBr(p) => v.visit_pat(p),
            Quote::DecBrL(ds) => {
                for d in ds.iter_mut() {
                    v.visit_decl(d);
                }
            }
            Quote::TypBr(t) => v.visit_type(t),
            Quote::VarBr(..) => {}
        },
        Expr::UntypedSplice(s) => splice_mut(v, s),
        Expr::Proc(p, c) => {
            v.visit_pat(p);
            cmd_mut(v, &mut c.node);
        }
        Expr::EmbTy(t) | Expr::PTypeAbs(t) => v.visit_type(t),
        Expr::ForAll(_, x) => v.visit_expr(x),
        Expr::Qual(ctx, x) => {
            for c in ctx.node.iter_mut() {
                v.visit_expr(c);
            }
            v.visit_expr(x);
        }
        Expr::FunArr(m, a, b) => {
            if let Some(m) = m {
                v.visit_expr(m);
            }
            v.visit_expr(a);
            v.visit_expr(b);
        }
        Expr::PView(a, b) => {
            v.visit_expr(a);
            v.visit_expr(b);
        }
        Expr::PAs(_, x) | Expr::PLazy(x) | Expr::PBang(x) => v.visit_expr(x),
        Expr::POr(xs) => {
            for x in xs.iter_mut() {
                v.visit_expr(x);
            }
        }
        Expr::PArrApp(a, b, _, _) => {
            v.visit_expr(a);
            v.visit_expr(b);
        }
        Expr::PArrForm(a, xs) => {
            v.visit_expr(a);
            for x in xs.iter_mut() {
                v.visit_expr(x);
            }
        }
        Expr::PBoxedSum(_, _, x) => v.visit_expr(x),
    }
}

pub fn walk_pat_mut<V: MutVisitor>(v: &mut V, p: &mut LPat) {
    match &mut p.node {
        Pat::Wild | Pat::Var(_) | Pat::Lit(_) | Pat::NPat(..) | Pat::NPlusK(..) => {}
        Pat::Lazy(x) | Pat::Par(x) | Pat::Bang(x) | Pat::As(_, x) | Pat::Sum(x, _, _) => v.visit_pat(x),
        Pat::List(ps) | Pat::Tuple(ps, _) | Pat::Or(ps) => {
            for x in ps.iter_mut() {
                v.visit_pat(x);
            }
        }
        Pat::Con(_, d) => match d {
            ConPatDetails::Prefix(tys, ps) => {
                for t in tys.iter_mut() {
                    v.visit_type(t);
                }
                for x in ps.iter_mut() {
                    v.visit_pat(x);
                }
            }
            ConPatDetails::Infix(a, b) => {
                v.visit_pat(a);
                v.visit_pat(b);
            }
            ConPatDetails::Rec(f) => {
                for x in f.fields.iter_mut() {
                    v.visit_pat(&mut x.node.rhs);
                }
            }
        },
        Pat::View(e, x) => {
            v.visit_expr(e);
            v.visit_pat(x);
        }
        Pat::Splice(s) => splice_mut(v, s),
        Pat::Sig(x, t) => {
            v.visit_pat(x);
            v.visit_type(t);
        }
        Pat::EmbTy(t) | Pat::Invis(t) => v.visit_type(t),
    }
}

pub fn walk_type_mut<V: MutVisitor>(v: &mut V, t: &mut LType) {
    match &mut t.node {
        Type::ForAll(tele, body) => {
            match &mut **tele {
                ForAllTelescope::Vis(bs) | ForAllTelescope::Invis(bs) => bndrs_mut(v, bs),
            }
            v.visit_type(body)
        }
        Type::Qual(ctx, body) => {
            for c in ctx.node.iter_mut() {
                v.visit_type(c);
            }
            v.visit_type(body);
        }
        Type::Fun(arr, a, b) => {
            if let Arrow::Explicit(m) = arr {
                v.visit_type(m);
            }
            v.visit_type(a);
            v.visit_type(b);
        }
        Type::App(a, b) | Type::AppKind(a, b) | Type::KindSig(a, b) | Type::Op(_, a, _, b) => {
            v.visit_type(a);
            v.visit_type(b);
        }
        Type::List(a) | Type::Par(a) | Type::Bang(_, a) | Type::IParam(_, a) => v.visit_type(a),
        Type::Tuple(_, ts) | Type::Sum(ts) | Type::ExplicitList(_, ts) | Type::ExplicitTuple(_, ts) => {
            for x in ts.iter_mut() {
                v.visit_type(x);
            }
        }
        Type::Splice(s) => splice_mut(v, s),
        Type::Record(fs) => {
            for f in fs.iter_mut() {
                v.visit_type(&mut f.node.ty);
            }
        }
        Type::TyVar(..) | Type::Star(_) | Type::Lit(_) | Type::Wildcard => {}
    }
}

fn data_defn_mut<V: MutVisitor>(v: &mut V, d: &mut DataDefn) {
    let cons: Vec<&mut LConDecl> = match &mut d.cons {
        DataDefnCons::NewTypeCon(c) => vec![c],
        DataDefnCons::DataTypeCons(_, cs) => cs.iter_mut().collect(),
    };
    for c in cons {
        match &mut c.node {
            ConDecl::H98 { args, .. } => match args {
                ConDetails::Prefix(ts) => {
                    for t in ts.iter_mut() {
                        v.visit_type(&mut t.ty);
                    }
                }
                ConDetails::Infix(a, b) => {
                    v.visit_type(&mut a.ty);
                    v.visit_type(&mut b.ty);
                }
                ConDetails::Rec(fs) => {
                    for f in fs.node.iter_mut() {
                        v.visit_type(&mut f.node.ty);
                    }
                }
            },
            ConDecl::GADT { args, res_ty, .. } => {
                match args {
                    GADTDetails::Prefix(ts) => {
                        for t in ts.iter_mut() {
                            v.visit_type(&mut t.ty);
                        }
                    }
                    GADTDetails::Rec(fs) => {
                        for f in fs.node.iter_mut() {
                            v.visit_type(&mut f.node.ty);
                        }
                    }
                }
                v.visit_type(res_ty);
            }
        }
    }
}

pub fn walk_decl_mut<V: MutVisitor>(v: &mut V, d: &mut LDecl) {
    match &mut d.node {
        Decl::Val(b) => bind_mut(v, b),
        Decl::Sig(s) => sig_mut(v, s),
        Decl::Inst(InstDecl::ClsInst(c)) => {
            sig_type_mut(v, &mut c.poly_ty);
            for b in c.binds.iter_mut() {
                bind_mut(v, &mut b.node);
            }
            for s in c.sigs.iter_mut() {
                sig_mut(v, &mut s.node);
            }
            for t in c.tyfam_insts.iter_mut() {
                tyfam_eqn_mut(v, &mut t.node.eqn);
            }
            for t in c.datafam_insts.iter_mut() {
                data_defn_mut(v, &mut t.node.defn);
            }
        }
        Decl::Inst(InstDecl::DataFamInst(dfi)) => data_defn_mut(v, &mut dfi.defn),
        Decl::Inst(InstDecl::TyFamInst(t)) => tyfam_eqn_mut(v, &mut t.eqn),
        Decl::Deriv(dd) => sig_type_mut(v, &mut dd.ty),
        Decl::KindSig(k) => sig_type_mut(v, &mut k.kind),
        Decl::Default(dd) => {
            for t in dd.tys.iter_mut() {
                v.visit_type(t);
            }
        }
        Decl::Foreign(ForeignDecl::Import { ty, .. } | ForeignDecl::Export { ty, .. }) => sig_type_mut(v, ty),
        Decl::TyCl(TyClDecl::Class { sigs, meths, .. }) => {
            for s in sigs.iter_mut() {
                sig_mut(v, &mut s.node);
            }
            for b in meths.iter_mut() {
                bind_mut(v, &mut b.node);
            }
        }
        Decl::TyCl(TyClDecl::Data { defn, .. }) => data_defn_mut(v, defn),
        Decl::TyCl(TyClDecl::Syn { rhs, .. }) => v.visit_type(rhs),
        Decl::Ann(a) => v.visit_expr(&mut a.expr),
        Decl::Rule(r) => {
            for x in r.rules.iter_mut() {
                v.visit_expr(&mut x.node.lhs);
                v.visit_expr(&mut x.node.rhs);
            }
        }
        Decl::Splice(s) => splice_mut(v, &mut s.splice),
        _ => {}
    }
}
