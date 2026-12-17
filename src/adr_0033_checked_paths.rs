//! Keep declaration identity in proofs. Compare executable rules only to
//! decide which explicit calls the two execution paths can omit.
use crate::{
    adr_0030_generic_scopes::Policy,
    adr_0035_library_policies::{Record, constants::Constants},
    aliases::Aliases,
    data::*,
};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

struct Rule<'a>(&'a Body);

impl Hash for Rule<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for block in self.0.blocks.values() {
            for inst in &block.instructions {
                inst.op.hash(state);
            }
            block.exit.hash(state);
        }
    }
}

impl PartialEq for Rule<'_> {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (self.0, other.0);
        a.entry == b.entry
            && a.locals
                .values()
                .map(|l| l.0)
                .eq(b.locals.values().map(|l| l.0))
            && a.blocks.len() == b.blocks.len()
            && a.blocks.values().zip(b.blocks.values()).all(|(x, y)| {
                x.exit == y.exit
                    && x.instructions
                        .iter()
                        .map(|i| (i.dest, &i.op))
                        .eq(y.instructions.iter().map(|i| (i.dest, &i.op)))
            })
    }
}

impl Eq for Rule<'_> {}

impl Signature {
    pub fn path_input(&self) -> Option<usize> {
        self.policy.as_ref()?;
        self.params.iter().position(
            |(_, ty)| matches!(ty, Ty::AppendDir(scope) if self.binds_path_policy(scope.policy)),
        )
    }

    pub fn binds_path_policy(&self, policy: Policy) -> bool {
        matches!(policy, Policy::Parameter(i) if self.policy.as_ref().is_some_and(|p|
            p.contract == "PathPolicy" && self.file_parameters[i].name == p.name))
    }
}

struct PathRule {
    policy: Option<Record>,
    component: bool,
}

// Only a direct invocation of the byte matcher with the policy's own
// pattern and the original parameter can replace an open's spelling check.
fn path_rule(sig: &Signature, body: &Body, constants: &Constants) -> Option<PathRule> {
    let policy = sig.policy.as_ref()?;
    if policy.contract != "PathPolicy"
        || !sig.captures.is_empty()
        || !sig.needs.is_empty()
        || !sig.callbacks.is_empty()
        || !matches!(sig.params.as_slice(), [(_, Ty::Bytes)])
        || sig.result != Ty::Bool
        || body.blocks.len() != 1
    {
        return None;
    }
    let block = &body.blocks[body.entry];
    let [pattern, test] = block.instructions.as_slice() else {
        return None;
    };
    let Op::MatchesPath(rule, raw) = test.op else {
        return None;
    };
    if rule != pattern.dest
        || Some(raw) != body.locals.iter().next().map(|(id, _)| id)
        || block.exit != Exit::Return(Some(test.dest))
    {
        return None;
    }
    let component = match (policy.record, &pattern.op) {
        (Some(r), Op::Bytes(bytes)) => {
            if !matches!(constants.get(r, "pattern", &body.sites[pattern.site]), Ok(Some(p)) if p == *bytes)
            {
                return None;
            }
            bytes.as_ref() == b"*"
        }
        (None, Op::Call(Target::Abstract(field), args, None))
            if field == "PathPolicy.pattern" && args.is_empty() =>
        {
            false
        }
        _ => return None,
    };
    Some(PathRule {
        policy: policy.record,
        component,
    })
}

pub struct Rules {
    classes: Vec<Option<usize>>,
    paths: HashMap<usize, PathRule>,
}

impl Rules {
    pub fn classify(
        aliases: &Aliases,
        signatures: &[Signature],
        bodies: &[Body],
        constants: &Constants,
    ) -> Self {
        let paths: HashMap<_, _> = signatures
            .iter()
            .zip(bodies)
            .enumerate()
            .filter_map(|(i, (sig, body))| path_rule(sig, body, constants).map(|rule| (i, rule)))
            .collect();
        let mut classes = vec![None; bodies.len()];
        let mut rules = HashMap::new();
        for index in aliases.predicates().chain(paths.keys().copied()) {
            let body = &bodies[index];
            // Neither the handler environment nor the borrowed buffer map
            // is part of the instruction stream compared above.
            let class =
                if body.installations.is_empty() && body.borrowed_buffers.iter().next().is_none() {
                    *rules.entry(Rule(body)).or_insert(index)
                } else {
                    index
                };
            classes[index] = Some(class);
        }
        Self { classes, paths }
    }

    pub fn proves_component(&self, predicate: usize) -> bool {
        self.paths
            .get(&predicate)
            .is_some_and(|rule| rule.component)
    }

    pub fn proves_path(&self, predicate: usize, policy: Option<Record>) -> bool {
        self.paths
            .get(&predicate)
            .is_some_and(|rule| rule.policy == policy)
    }

    pub fn contains(&self, function: usize) -> bool {
        self.classes[function].is_some()
    }

    pub fn same(&self, first: usize, second: usize) -> bool {
        self.classes[first].is_some() && self.classes[first] == self.classes[second]
    }
}

#[cfg(test)]
mod tests {
    use crate::{allocation::System, compiler::compile};
    use std::io;

    const RULES: &str = include_str!("../tests/programs/shared-rule.alu");

    #[test]
    fn checked_paths_reuse_only_established_facts_for_the_same_bytes() {
        let prefix = RULES.split("fn main").next().unwrap();
        for (body, calls, status) in [
            (
                "if !logName(raw) { return 1; } let saved = raw; if !auditName(saved) { return 2; } 0",
                1,
                0,
            ),
            (
                "if !logName(raw) { return 1; } let same = auditName(raw); if same { return 0; } 2",
                1,
                0,
            ),
            (
                "if !logName(raw) { return 1; } if !auditName(&raw[1..3]) { return 2; } 0",
                2,
                2,
            ),
            (
                "if raw.len() == 0 { return 1; } if !logName(raw) { return 1; } if !auditName(b\"bar\") { return 2; } 0",
                2,
                2,
            ),
            (
                "if argv.len() == 2 { discard true; } else { if !logName(raw) { return 1; } } if !auditName(raw) { return 2; } 0",
                2,
                0,
            ),
            (
                "let mut buf = [b'a'; 1]; if !logName(&buf[0..1]) { return 1; } buf[0] = b'b'; if !auditName(&buf[0..1]) { return 2; } 0",
                2,
                2,
            ),
        ] {
            let src = format!(
                "{prefix}fn main(argv: &[Bytes]) -> Int {{
                if argv.len() != 2 {{ return 3; }}
                let raw = argv[1];
                if raw.len() != 3 {{ return 3; }}
                {body} }}"
            );
            let program = compile(&src).unwrap();
            let entry = &program.bodies[program.command.unwrap()];
            assert_eq!(entry.callees().count(), calls, "{body}");
            assert_eq!(
                program.command(
                    &[b"test", b"ark"],
                    &mut io::empty(),
                    &mut vec![],
                    &mut vec![],
                    &mut System
                ),
                Some(status),
                "{body}"
            );
        }
    }

    #[test]
    fn checked_paths_do_not_merge_effectful_tests_or_different_handlers() {
        let source = r#"
            effect Rule { fn accept(p: Bytes) -> Bool; }
            handler Yes implements Rule { fn accept(p: Bytes) -> Bool { true } }
            handler No implements Rule { fn accept(p: Bytes) -> Bool { false } }
            type A = { x: Bytes | first(x) };
            type B = { x: Bytes | second(x) };
            fn first(x: Bytes) -> Bool { handle Rule.accept(x) with Yes }
            fn second(x: Bytes) -> Bool { handle Rule.accept(x) with No }
            fn tell(x: Bytes) -> Bool needs Stdout { discard Stdout.line(x); true }
            fn main(argv: &[Bytes]) -> Int needs Stdout {
                let x = b"abc";
                if !tell(x) || !tell(x) { return 2; }
                if !first(x) || !second(x) { return 1; }
                0
            }
        "#;
        let mut out = vec![];
        let p = compile(source).unwrap();
        assert_eq!(
            p.command(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut System
            ),
            Some(1)
        );
        assert_eq!(out, b"abc\nabc\n");
    }
}

#[cfg(test)]
mod unix;
