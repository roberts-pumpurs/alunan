//! Compiler-local addresses for the checked pilot graph. Hash a body's
//! local structure once. Resolve its references in occurrence order so
//! declaration numbers, binding names and source sites never enter the key.
use crate::{
    adr_0038_cache_lifetime::Digest,
    adr_0042_reusable_indices::{Conditions, Limit},
    compiler::Program,
    data::*,
    effects::Effect,
};
use petgraph::{algo::kosaraju_scc, graph::DiGraph};
use std::hash::Hash;

pub struct Addresses {
    pub values: Vec<Option<blake3::Hash>>,
}

impl Addresses {
    pub fn trace(&self, program: &Program) {
        for (sig, value) in program.signatures.iter().zip(&self.values) {
            if let Some(address) = value {
                eprintln!("definition {} v1:{address}", sig.name);
            }
        }
    }
}

#[derive(Default)]
struct Definition {
    hash: Digest,
    references: Vec<usize>,
}

fn builtin(errors: Errors) -> bool {
    errors
        .iter()
        .all(|member| member.tag() as usize <= Errors::MEMBERS.len())
}

// Nominal declaration numbers are local to a checkout. Leave these
// definitions unaddressed until their declarations have identities too.
fn supported(ty: Ty) -> bool {
    match ty {
        Ty::Result(shape, errors) => {
            builtin(errors)
                && match shape {
                    ResultShape::Nested(_, inner) => builtin(inner),
                    ResultShape::Buffer(_)
                    | ResultShape::Text
                    | ResultShape::Scalar(_)
                    | ResultShape::Union(_) => true,
                    _ => false,
                }
        }
        Ty::ResultPair(pair) => pair.types().into_iter().all(supported),
        Ty::Error(e) | Ty::BorrowedError(e) => builtin(e),
        Ty::Enum(_)
        | Ty::RecordSlice(_)
        | Ty::Receiver(..)
        | Ty::SelfRef(..)
        | Ty::Fields(..)
        | Ty::Record(_)
        | Ty::RecoveryPair(..)
        | Ty::AppendFile(_)
        | Ty::OwnedFile(_)
        | Ty::Capability(..)
        | Ty::AppendDir(_)
        | Ty::Parameter(_)
        | Ty::Variable => false,
        _ => true,
    }
}

impl Definition {
    fn limit(&mut self, value: &Limit<usize>) {
        if let Limit::Call(index, args) = value {
            std::mem::discriminant(value).hash(&mut self.hash);
            self.references.push(*index);
            args.len().hash(&mut self.hash);
            for arg in args {
                self.limit(arg);
            }
        } else {
            value.hash(&mut self.hash);
        }
    }

    fn conditions(&mut self, bound: &Conditions<usize>) {
        bound.clauses.len().hash(&mut self.hash);
        for clause in &bound.clauses {
            clause.len().hash(&mut self.hash);
            for (op, limit) in clause {
                op.hash(&mut self.hash);
                self.limit(limit);
            }
        }
    }

    fn service(&mut self, program: &Program, index: usize) -> Option<()> {
        let service = &program.interfaces[index];
        if service.callback {
            return None;
        }
        (&service.name, service.operations.len()).hash(&mut self.hash);
        for op in &service.operations {
            op.name.hash(&mut self.hash);
            if op.needs.iter().any(|e| matches!(e, Effect::User(_))) {
                return None;
            }
            self.signature(program, op)?;
        }
        Some(())
    }

    fn signature(&mut self, program: &Program, sig: &Signature) -> Option<()> {
        if !sig.callbacks.is_empty()
            || sig.policy.is_some()
            || !sig.file_parameters.is_empty()
            || !supported(sig.result)
        {
            return None;
        }
        for bindings in [&sig.captures, &sig.params] {
            bindings.len().hash(&mut self.hash);
            for &(_, ty) in bindings {
                if !supported(ty) {
                    return None;
                }
                ty.hash(&mut self.hash);
            }
        }
        (
            sig.receiver_access,
            &sig.receiver_effects.bindings,
            &sig.receiver_effects.required,
            &sig.forbids,
            sig.brands.len(),
            &sig.owners,
            sig.result,
            &sig.from,
            sig.needs.len(),
        )
            .hash(&mut self.hash);
        for effect in &sig.needs {
            std::mem::discriminant(effect).hash(&mut self.hash);
            match effect {
                Effect::User(i) => self.service(program, *i)?,
                Effect::Free(i) | Effect::Alloc(i) => i.hash(&mut self.hash),
                Effect::Raise(e) if builtin(*e) => e.hash(&mut self.hash),
                Effect::RustAlloc
                | Effect::RustFree
                | Effect::Foreign(_)
                | Effect::File(..)
                | Effect::Raise(_) => return None,
                Effect::Reset
                | Effect::Stdout
                | Effect::Stderr
                | Effect::Stdin
                | Effect::Stall
                | Effect::Suspend
                | Effect::Abort
                | Effect::Panic => {}
            }
        }
        sig.predicates.len().hash(&mut self.hash);
        for (param, pred) in &sig.predicates {
            param.hash(&mut self.hash);
            self.references.push(pred.index(&program.aliases));
        }
        sig.result_predicate.is_some().hash(&mut self.hash);
        if let Some(pred) = sig.result_predicate {
            self.references.push(pred.index(&program.aliases));
        }
        sig.limits.len().hash(&mut self.hash);
        for limit in &sig.limits {
            limit.index.hash(&mut self.hash);
            self.conditions(&limit.bound);
        }
        for bound in [sig.result_bound.as_ref().map(|b| &b.0)]
            .into_iter()
            .chain(sig.slices.iter().flat_map(|s| s.bounds()))
        {
            bound.is_some().hash(&mut self.hash);
            if let Some(b) = bound {
                self.conditions(b);
            }
        }
        Some(())
    }

    fn encode(&mut self, program: &Program, index: usize) -> Option<()> {
        (
            "alunan definition v1",
            env!("ALUNAN_CHECKER"),
            crate::adr_0069_compilation_targets::current().name,
        )
            .hash(&mut self.hash);
        self.signature(program, &program.signatures[index])?;
        let body = &program.bodies[index];
        (body.entry, body.locals.len()).hash(&mut self.hash);
        for local in body.locals.values() {
            if !supported(local.0) {
                return None;
            }
            local.0.hash(&mut self.hash);
        }
        body.installations.len().hash(&mut self.hash);
        for handler in &body.installations {
            self.service(program, handler.service)?;
            (&handler.captures, handler.methods.len()).hash(&mut self.hash);
            for method in &handler.methods {
                self.references.push(method.function);
                method.providers.hash(&mut self.hash);
            }
        }
        body.blocks.len().hash(&mut self.hash);
        for block in body.blocks.values() {
            block.instructions.len().hash(&mut self.hash);
            for inst in &block.instructions {
                inst.dest.hash(&mut self.hash);
                if matches!(inst.op, Op::Rust(..)) {
                    return None;
                }
                if let Op::Comptime(target, args) = &inst.op {
                    self.references.push(*target);
                    (std::mem::discriminant(&inst.op), args).hash(&mut self.hash);
                } else if let Op::Call(target, args, _) = &inst.op {
                    (
                        std::mem::discriminant(&inst.op),
                        std::mem::discriminant(target),
                        args,
                    )
                        .hash(&mut self.hash);
                    match target {
                        Target::Function(call) => {
                            self.references.push(call.function);
                            call.providers.hash(&mut self.hash);
                        }
                        Target::Tail(next) => self.references.push(*next),
                        Target::Operation {
                            service,
                            provider,
                            slot,
                        } => {
                            self.service(program, *service)?;
                            (provider, slot).hash(&mut self.hash);
                        }
                        Target::Abstract(_) => return None,
                    }
                } else {
                    inst.op.hash(&mut self.hash);
                }
            }
            block.exit.hash(&mut self.hash);
        }
        Some(())
    }
}

fn member_address(
    root: usize,
    members: &std::collections::BTreeSet<usize>,
    definitions: &[Option<(blake3::Hash, Vec<usize>)>],
    values: &[Option<blake3::Hash>],
) -> Option<blake3::Hash> {
    let mut hash = Digest::default();
    let mut order = vec![root];
    let mut slots = std::collections::HashMap::from([(root, 0usize)]);
    for n in 0..members.len() {
        let (local, refs) = definitions[order[n]].as_ref()?;
        (local, refs.len()).hash(&mut hash);
        for &target in refs {
            let internal = members.contains(&target);
            internal.hash(&mut hash);
            if internal {
                let slot = slots.entry(target).or_insert_with(|| {
                    order.push(target);
                    order.len() - 1
                });
                slot.hash(&mut hash);
            } else {
                values[target]?.hash(&mut hash);
            }
        }
    }
    Some(hash.0.finalize())
}

impl Program {
    pub fn definition_addresses(&self) -> Addresses {
        let mut graph = DiGraph::new();
        let nodes: Vec<_> = (0..self.bodies.len()).map(|i| graph.add_node(i)).collect();
        let definitions: Vec<_> = (0..nodes.len())
            .map(|i| {
                let mut def = Definition::default();
                def.encode(self, i)?;
                for &target in &def.references {
                    graph.add_edge(nodes[i], nodes[target], ());
                }
                Some((def.hash.0.finalize(), def.references))
            })
            .collect();
        let mut values: Vec<Option<blake3::Hash>> = vec![None; nodes.len()];
        // Kosaraju yields callees first. For a recursive group, number
        // internal references by first use starting at the requested
        // member. No ordering by source name or declaration is necessary.
        for group in kosaraju_scc(&graph) {
            let members: std::collections::BTreeSet<_> = group.iter().map(|&n| graph[n]).collect();
            for &root in &members {
                values[root] = member_address(root, &members, &definitions, &values);
            }
        }
        Addresses { values }
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::{Program, compile};

    fn address(program: &Program, name: &str) -> blake3::Hash {
        let i = program
            .signatures
            .iter()
            .position(|f| f.name == name)
            .unwrap();
        program.definition_addresses().values[i].unwrap()
    }

    #[test]
    fn definition_addresses_survive_renames_and_select_both_saved_versions() {
        let line = crate::compiler::helpers(include_str!("../examples/line.alu"));
        let first = &line[line.find("fn report(").unwrap()..];
        let first = first.replace("Output", "Stdout");
        let renamed = first
            .replace("matches", "accepts")
            .replace("pattern", "needle");
        let prefix = renamed.replace("start <=", "start == 0 && start <=");
        let old = compile(&first).unwrap();
        let other = compile(&format!(
            "// shifted\n fn extra() -> Bool {{ true }}\n{renamed}"
        ))
        .unwrap();
        assert_eq!(address(&old, "matches"), address(&other, "accepts"));
        assert_eq!(address(&old, "report"), address(&other, "report"));
        let new = compile(&prefix).unwrap();
        let before = address(&old, "report");
        let after = address(&new, "report");
        assert_ne!(before, after);
        assert_ne!(address(&old, "matches"), address(&new, "accepts"));
        let versions = std::collections::HashMap::from([
            (before, old.reporter("report")),
            (after, new.reporter("report")),
        ]);
        for (key, found, expected) in [(before, true, "bark\n"), (after, false, "")] {
            let mut out = vec![];
            assert_eq!(versions[&key].report(b"bark", b"ark", &mut out), Ok(found));
            assert_eq!(out, expected.as_bytes());
        }
        assert_eq!(address(&compile(&prefix).unwrap(), "report"), after);
    }

    #[test]
    fn definition_addresses_include_contracts_and_installed_handlers() {
        let line = crate::compiler::helpers(include_str!("../examples/line.alu"));
        let a = compile(line).unwrap();
        let b = compile(&line.replace("with Terminal", "with BrokenPipe")).unwrap();
        assert_ne!(address(&a, "visit"), address(&b, "visit"));
        assert_eq!(address(&a, "report"), address(&b, "report"));
        let f = |sig: &str| address(&compile(&format!("fn f{sig} {{ true }}")).unwrap(), "f");
        assert_ne!(f("(a: Bool) -> Bool"), f("(a: Bytes) -> Bool"));
        assert_ne!(f("() -> Bool"), f("() -> Bool needs Stdout"));
        assert_ne!(
            f("(n: { x: usize | x < 3 }) -> Bool"),
            f("(n: { x: usize | x < 4 }) -> Bool")
        );
    }

    #[test]
    fn definition_addresses_number_recursive_groups_by_first_use() {
        let source = include_str!("../tests/programs/mutual-tail.alu");
        let (ping, rest) = source.split_once("fn pong").unwrap();
        let (pong, main) = rest.split_once("fn main").unwrap();
        let reordered = format!("fn pong{pong}{ping}fn main{main}");
        let a = compile(source).unwrap();
        let b = compile(&reordered).unwrap();
        let c = compile(&source.replace("return right;", "return left;")).unwrap();
        for name in ["ping", "pong", "main"] {
            assert_eq!(address(&a, name), address(&b, name));
            assert_ne!(address(&a, name), address(&c, name));
        }
    }
}
