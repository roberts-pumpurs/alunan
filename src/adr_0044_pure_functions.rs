//! Type calls use the same function indices as executable calls. Only
//! their contracts and checked concrete answers enter the caller proof.
pub mod inputs;
use crate::{
    adr_0042_reusable_indices::{Conditions, Limit},
    data::*,
    diagnostic::{Error, Result},
    effects::Service,
};

fn contract(op: &mut Op) -> Option<&mut Conditions<LocalId>> {
    match op {
        Op::AssumeLimit(_, bound)
        | Op::CheckLimit(_, bound)
        | Op::CheckRead(_, bound)
        | Op::Call(_, _, Some(bound)) => Some(bound),
        _ => None,
    }
}

struct Eligibility<'a> {
    signatures: &'a [Signature],
    bodies: &'a [Body],
    order: Vec<usize>,
    active: Vec<bool>,
    checked: Vec<bool>,
}

impl Eligibility<'_> {
    fn argument<T>(&mut self, value: &Limit<T>, site: &Span) -> Result<()> {
        if let Limit::Call(index, args) = value {
            let sig = &self.signatures[*index];
            if sig.params.len() != args.len() {
                return Err(Error::new(
                    site.clone(),
                    format!("{} requires {} arguments", sig.name, sig.params.len()),
                )
                .related(sig.span.clone(), "numeric helper declared here"));
            }
            for arg in args {
                self.argument(arg, site)?;
            }
            self.visit(*index, site)?;
        }
        Ok(())
    }

    fn conditions<T>(&mut self, bound: &Conditions<T>, site: &Span) -> Result<()> {
        for (_, arg) in bound.clauses.iter().flatten() {
            self.argument(arg, site)?;
        }
        Ok(())
    }

    fn signature(&mut self, sig: &Signature) -> Result<()> {
        for param in &sig.limits {
            self.conditions(&param.bound, &param.site.declaration)?;
        }
        if let Some((bound, site)) = &sig.result_bound {
            self.conditions(bound, &site.declaration)?;
        }
        Ok(())
    }

    fn annotations(&mut self, index: usize) -> Result<()> {
        self.signature(&self.signatures[index])?;
        for inst in self.bodies[index]
            .blocks
            .values()
            .flat_map(|b| &b.instructions)
        {
            if let Op::CheckLimit(_, bound) | Op::AssumeLimit(_, bound) = &inst.op {
                self.conditions(bound, &self.bodies[index].sites[inst.site])?;
            }
        }
        Ok(())
    }

    fn visit(&mut self, index: usize, site: &Span) -> Result<()> {
        if self.checked[index] {
            return Ok(());
        }
        let sig = &self.signatures[index];
        let body = &self.bodies[index];
        let reject = |reason: &str| {
            Error::new(
                site.clone(),
                format!("cannot use `{}` in a numeric bound: {reason}", sig.name),
            )
            .related(sig.span.clone(), "helper declared here")
        };
        if self.active[index] {
            return Err(reject("cyclic helper dependency"));
        }
        if body
            .blocks
            .values()
            .flat_map(|b| &b.instructions)
            .any(|i| matches!(i.op, Op::Rust(..)))
        {
            return Err(reject("Rust calls are unavailable in numeric bounds"));
        }
        if !sig.needs.is_empty()
            || sig.policy.is_some()
            || !sig.callbacks.is_empty()
            || !body.installations.is_empty()
            || sig.result != Ty::Usize
            || sig.params.iter().any(|(_, ty)| *ty != Ty::Usize)
        {
            return Err(reject(
                "expected an effect-free usize function without handlers or callbacks",
            ));
        }
        if body
            .blocks
            .values()
            .any(|b| matches!(b.exit, Exit::Diverge))
            || has_cycle(body)
        {
            return Err(reject("loops are unsupported in numeric helpers"));
        }
        self.active[index] = true;
        self.annotations(index)?;
        for (next, call) in body.callees() {
            self.visit(next, call)
                .map_err(|error| error.related(site.clone(), "required by this bound"))?;
        }
        self.active[index] = false;
        self.checked[index] = true;
        self.order.push(index);
        Ok(())
    }
}

fn has_cycle(body: &Body) -> bool {
    let mut incoming = la_arena::ArenaMap::new();
    for (id, _) in body.blocks.iter() {
        incoming.insert(id, 0usize);
    }
    for block in body.blocks.values() {
        for successor in block.exit.successors() {
            incoming[successor] += 1;
        }
    }
    let mut ready = incoming
        .iter()
        .filter_map(|(id, &n)| (n == 0).then_some(id))
        .collect::<Vec<_>>();
    let mut remaining = body.blocks.len();
    while let Some(id) = ready.pop() {
        remaining -= 1;
        for successor in body.blocks[id].exit.successors() {
            incoming[successor] -= 1;
            if incoming[successor] == 0 {
                ready.push(successor);
            }
        }
    }
    remaining != 0
}

pub fn validate(
    signatures: &[Signature],
    bodies: &[Body],
    services: &[Service],
    aliases: &crate::aliases::Aliases,
) -> Result<Vec<usize>> {
    let mut check = Eligibility {
        signatures,
        bodies,
        order: Vec::new(),
        active: vec![false; bodies.len()],
        checked: vec![false; bodies.len()],
    };
    for field in aliases.records.original_fields() {
        if let Some(crate::adr_0035_library_policies::Requirement::Bound(contract)) =
            &field.requirement
        {
            check.conditions(&contract.bound, &contract.site.declaration)?;
        }
    }
    for i in 0..bodies.len() {
        check.annotations(i)?;
    }
    for service in services {
        for op in &service.operations {
            check.signature(op)?;
        }
    }
    // Check and erase every helper before a dependent type can evaluate it.
    check
        .order
        .extend((0..bodies.len()).filter(|&i| !check.checked[i]));
    Ok(check.order)
}

struct Expansion<'a> {
    signatures: &'a [Signature],
    body: &'a mut Body,
    instructions: Vec<Instruction>,
    remaining: usize,
}

impl Expansion<'_> {
    fn emit(&mut self, ty: Ty, op: Op, site: SiteId) -> LocalId {
        let dest = self.body.locals.alloc(Local(ty));
        self.instructions.push(Instruction { dest, op, site });
        dest
    }

    fn conditions(&mut self, bound: &mut Conditions<LocalId>, site: SiteId) -> Result<()> {
        for (_, limit) in bound.clauses.iter_mut().flatten() {
            if matches!(limit, Limit::Call(..)) {
                *limit = Limit::Slot(self.value(limit, site)?);
            }
        }
        Ok(())
    }

    fn value(&mut self, limit: &Limit<LocalId>, site: SiteId) -> Result<LocalId> {
        let (function, args) = match limit {
            Limit::Slot(id) => return Ok(*id),
            Limit::Literal(n) => return Ok(self.emit(Ty::Usize, Op::BoundLiteral(*n), site)),
            Limit::Call(index, args) => (*index, args),
        };
        // Acyclic contracts can still double in size at every dependency.
        self.remaining = self.remaining.checked_sub(1).ok_or_else(|| {
            Error::new(
                self.body.sites[site].clone(),
                "inconclusive safety check: numeric bound expansion budget exhausted",
            )
        })?;
        let sig = &self.signatures[function];
        let inputs = args
            .iter()
            .map(|arg| self.value(arg, site))
            .collect::<Result<Vec<_>>>()?;
        for param in &sig.limits {
            let mut required = param.bound.bind(&inputs);
            self.conditions(&mut required, site)?;
            let proof = self.emit(
                Ty::Unit,
                Op::CheckLimit(inputs[param.index], required),
                site,
            );
            self.body.limit_sites.insert(proof, param.site.clone());
        }
        let result = self.emit(
            Ty::Usize,
            Op::BoundCall(function, inputs.clone(), None),
            site,
        );
        if let Some((bound, _)) = &sig.result_bound {
            let mut promised = bound.bind(&inputs);
            self.conditions(&mut promised, site)?;
            self.emit(Ty::Unit, Op::AssumeLimit(result, promised), site);
        }
        Ok(result)
    }
}

pub fn expand(body: &mut Body, signatures: &[Signature]) -> Result<()> {
    let mut expansion = Expansion {
        signatures,
        body,
        instructions: vec![],
        remaining: 4096,
    };
    let blocks = expansion
        .body
        .blocks
        .iter()
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    for block in blocks {
        let instructions = std::mem::take(&mut expansion.body.blocks[block].instructions);
        for mut inst in instructions {
            if let Some(bound) = contract(&mut inst.op) {
                expansion.conditions(bound, inst.site)?;
            }
            expansion.instructions.push(inst);
        }
        expansion.body.blocks[block].instructions = std::mem::take(&mut expansion.instructions);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;
    const COPY: &str = include_str!("../tests/programs/pure-bounds.alu");
    const WEAK: &str = include_str!("../tests/programs/weak-bound.alu");
    const ALIAS: &str = "type AtMost(limit: usize) = { n: usize | n <= limit };";

    fn reject(src: &str, message: &str) {
        let error = compile(src)
            .err()
            .unwrap_or_else(|| panic!("accepted {src}"));
        assert!(
            error.message.contains(message),
            "{error:?} expected {message}"
        );
    }

    #[test]
    fn pure_bounds_distinguish_a_guard_on_the_result_from_two_upper_bounds() {
        compile(COPY).unwrap();
        reject(WEAK, "count bound");
        for text in [COPY, WEAK] {
            let direct = text.replace(
                "n <= src.len() && n <= dst.len()",
                "n <= min(src.len(), dst.len())",
            );
            compile(&direct).unwrap();
            if text == WEAK {
                reject(
                    &direct.replace(
                        "if n <= min(src.len(), dst.len())",
                        "if n <= min(dst.len(), src.len())",
                    ),
                    "count bound",
                );
            }
        }
        reject(&COPY.replace("m <= a && ", ""), "byte index");
        reject(&COPY.replace("m <= b && ", ""), "byte index");
        reject(
            &COPY.replace("min(src.len(), dst.len())", "min(src.len())"),
            "requires 2 arguments",
        );
        reject(
            &COPY.replace("min(src.len(), dst.len())", "low(src.len(),dst.len())"),
            "unknown numeric helper",
        );
    }

    #[test]
    fn pure_bounds_cover_both_orders_and_the_empty_slice() {
        let prefix = COPY.split("fn copyIfFits").next().unwrap();
        for (src, len, limit) in [
            ("abcdefgh", 3, 3),
            ("abc", 8, 3),
            ("", 8, 0),
            ("abcdefgh", 0, 0),
        ] {
            let call = |count| {
                format!(
                    "{prefix} fn test() -> Unit {{
                let mut dst = [0u8; 8]; copyPrefix(b\"{src}\", &mut dst[0..{len}], {count});
            }}"
                )
            };
            compile(&call(0)).unwrap();
            compile(&call(limit)).unwrap();
            reject(&call(limit + 1), "count bound");
        }
    }

    #[test]
    fn pure_bounds_only_reuse_answers_for_the_same_function_and_values() {
        let source = format!(
            "{ALIAS}
            fn left(x: usize) -> usize {{ x }}
            fn right(x: usize) -> usize {{ 0 }}
            fn take(x: usize, n: AtMost(left(x))) -> Unit {{}}
            fn test(n: usize, x: usize) -> Unit {{
                let mut i = x;
                if n <= left(i) {{ take(i,n); }}
            }}"
        );
        compile(&source).unwrap();
        compile(&source.replace("take(i,n)", "take(x,n)")).unwrap();
        reject(
            &source.replace("take(i,n)", "i = 0; take(i,n)"),
            "count bound",
        );
        reject(
            &source.replace("AtMost(left(x))", "AtMost(right(x))"),
            "count bound",
        );
        reject(
            &source.replace(
                "if n <= left(i) { take(i,n); }",
                "if n <= left(i) {} take(i,n);",
            ),
            "count bound",
        );
        compile(
            &source
                .replace("left(x)))", "left(left(x))))")
                .replace("<= left(i)", "<= left(left(i))"),
        )
        .unwrap();
    }

    #[test]
    fn pure_bounds_check_helper_preconditions_before_assuming_the_parameter() {
        let partial = include_str!("../tests/programs/partial-bound.alu");
        reject(partial, "count bound");
        compile(&partial.replace("src: Bytes", "src: { b: Bytes | b.len() > 0 }")).unwrap();
        let hidden = partial.replace("length: Positive", "length: usize");
        reject(&hidden, "subtraction stays nonnegative");
        let body = partial.split("fn read").next().unwrap();
        let local = |guard: &str| {
            format!(
                "{body} fn useLast(n: usize) -> Unit {{
            {guard} let i: AtMost(last(n)) = 0;
        }}"
            )
        };
        compile(&local("if n == 0 { abort(); }").replace("-> Unit {", "-> Unit needs Abort {"))
            .unwrap();
        reject(&local(""), "count bound");
    }

    #[test]
    fn pure_bounds_validate_the_entire_helper_dependency_graph() {
        let check = |helper: &str| {
            format!(
                "{ALIAS}
            fn useBound(x:usize,n:AtMost(f(x))) -> Unit {{}}
            {helper}"
            )
        };
        compile(&check(
            "fn f(n: usize) -> usize { g(n) } fn g(x: usize) -> usize { x }",
        ))
        .unwrap();
        for (src, reason) in [
            ("fn f(n: usize) -> usize needs Suspend { n }", "effect-free"),
            ("fn f(n: usize) -> usize needs Stall { n }", "effect-free"),
            (
                "fn f(n: usize) -> usize needs Stdout { discard Stdout.line(b\"\"); n }",
                "effect-free",
            ),
            ("fn f(n: usize) -> usize { f(n) }", "cyclic"),
            ("fn f(n: usize) -> AtMost(f(n)) { 0 }", "cyclic"),
            (
                "fn f(n: usize) -> usize { g(n) } fn g(n: usize) -> AtMost(f(n)) { 0 }",
                "cyclic",
            ),
            (
                "fn f(n: usize) -> usize { let mut i = 0; while i < n { i += 1; } i }",
                "loops",
            ),
            (
                "effect Value { fn value() -> usize; }
             handler Supply implements Value { fn value() -> usize { 9 } }
             fn g(n: usize) -> usize { handle Value.value() with Supply }
             fn f(n: usize) -> usize { g(n) }",
                "without handlers",
            ),
        ] {
            reject(&check(src), reason);
        }
    }
}

#[cfg(test)]
mod evaluation {
    use crate::compiler::compile;

    #[test]
    fn literal_bounds_distinguish_dynamic_arguments_and_preserve_known_lengths() {
        let src = include_str!("../tests/programs/literal-bound.alu");
        for arg in ["room(room(8))", "room(argv.len())", "room(0)"] {
            let bad = src.replace("AtMost(room(8))", &format!("AtMost({arg})"));
            assert!(compile(&bad).err().unwrap().message.contains("count bound"));
        }
        let fixed = src
            .replace("let count:", "let value = b\"abcd\"; let count:")
            .replace("AtMost(room(8))", "AtMost(room(value.len()))");
        compile(&fixed).unwrap();
        let fallback = "type AtMost(x: usize) = { i: usize | i <= x };
            fn selected(n: usize) -> { m: usize | m == n } { let a = [0u8; 8]; n }
            fn useIt() -> usize { let i: AtMost(selected(4)) = 4; i }";
        compile(fallback).unwrap();
    }

    #[test]
    fn literal_bounds_stop_expanding_calls_and_fall_back_to_the_contract() {
        let mut source = String::from(
            "type AtMost(x: usize) = { i: usize | i <= x };
            fn f0(n: usize) -> { r: usize | r == n } { n }",
        );
        for i in 1..=15 {
            let prev = i - 1;
            source.push_str(&format!(
                "fn f{i}(n: usize) -> {{ r: usize | r == n }} {{ f{prev}(f{prev}(n)) }}"
            ));
        }
        source.push_str("fn caller() -> usize { let saved: AtMost(f15(5)) = 5; saved }");
        compile(&source).unwrap();
        let weaker = source.replace(
            "fn f15(n: usize) -> { r: usize | r == n }",
            "fn f15(n: usize) -> usize",
        );
        let error = compile(&weaker).err().unwrap();
        assert!(error.message.contains("count bound"));
        assert!(
            error
                .render("bounds.alu", &weaker)
                .contains("inconclusive literal evaluation")
        );
    }
}
