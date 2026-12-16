//! Keep declaration identity in proofs. Compare executable rules only to
//! decide which explicit calls the two execution paths can omit.
use crate::{aliases::Aliases, data::*};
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

pub struct Rules(Vec<Option<usize>>);

impl Rules {
    pub fn classify(aliases: &Aliases, bodies: &[Body]) -> Self {
        let mut classes = vec![None; bodies.len()];
        let mut rules = HashMap::new();
        for index in aliases.predicates() {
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
        Self(classes)
    }

    pub fn contains(&self, function: usize) -> bool {
        self.0[function].is_some()
    }

    pub fn same(&self, first: usize, second: usize) -> bool {
        self.0[first].is_some() && self.0[first] == self.0[second]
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
