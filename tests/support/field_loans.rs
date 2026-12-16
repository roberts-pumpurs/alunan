const PAIR: &str =
    "use alloc::*; use std::io::*; struct Pair<A> { left: Buffer<A>, right: Buffer<A> }\n";

// The four runs pass zero through three arguments. They exercise every
// assignment of (first, other) in that order.
const FIRST: [bool; 4] = [false, false, true, true];
const OTHER: [bool; 4] = [false, true, false, true];

struct Choice {
    expression: String,
    fields: [usize; 4],
}

fn choices(test: &str, values: [bool; 4], access: &str) -> Vec<Choice> {
    let mut choices = Vec::new();
    for no in 0..2 {
        for yes in 0..2 {
            let fields = values.map(|value| if value { yes } else { no });
            let [a, b] = [no, yes].map(|i| format!("{access}row.{}", ["left", "right"][i]));
            for expression in [
                format!("if {test} {{ {b} }} else {{ {a} }}"),
                format!("match {test} {{ false => {a}, true => {b} }}"),
            ] {
                choices.push(Choice { expression, fields });
            }
        }
    }
    choices
}

pub struct Suite {
    pub program: String,
    pub output: [String; 4],
}

pub fn suite(mut reject: impl FnMut(&str)) -> Suite {
    let mut program = PAIR.to_owned();
    let mut output = FIRST.map(|_| String::new());
    let mut calls = String::new();
    let mut writers = choices("first", FIRST, "&mut ");
    writers.extend(choices("other", OTHER, "&mut "));
    let readers = ["&", "&mut "]
        .into_iter()
        .flat_map(|access| choices("first", FIRST, access));
    let mut id = 0;
    for read in readers {
        for write in &writers {
            for read_first in [false, true] {
                let print = "discard Stdout.line(part);";
                let clear = format!("let q = {}; q.*.clear();", write.expression);
                let actions = if read_first {
                    format!("{print} {clear}")
                } else {
                    format!("{clear} {print}")
                };
                let function = format!("fn test{id}(row: Pair only {{ &mut left, &mut right }}, first: Bool, other: Bool) -> Unit needs Stdout {{
    row.left.clear();
    row.right.clear();
    discard appendWithinCapacity(&mut row.left, b\"L\");
    discard appendWithinCapacity(&mut row.right, b\"R\");
    let p = {};
    let line = p.*.bytes();
    let part = &line[0..line.len()];
    {actions}
    discard Stdout.line(row.left.bytes());
    discard Stdout.line(row.right.bytes());
}}\n", read.expression);
                // One conflicting assignment rules out the entire function.
                if !read_first && (0..4).any(|i| read.fields[i] == write.fields[i]) {
                    reject(&format!("{PAIR}{function}"));
                    continue;
                }
                program.push_str(&function);
                calls.push_str(&format!("    test{id}(&mut row, first, other);\n"));
                id += 1;
                for (i, out) in output.iter_mut().enumerate() {
                    let mut bytes = ["L", "R"];
                    let saved = bytes[read.fields[i]];
                    bytes[write.fields[i]] = "";
                    out.push_str(&format!("{saved}\n{}\n{}\n", bytes[0], bytes[1]));
                }
            }
        }
    }
    // Batch the valid functions so each engine compiles them only once.
    program.push_str(&format!("fn main<A>(argv: &[Bytes], alloc: &mut Allocator<A>) -> Int needs Alloc<A>, Free<A>, Stdout {{
    let first = argv.len() > 2;
    let other = argv.len() == 2 || argv.len() == 4;
    let a: Buffer<A> = Buffer.empty();
    let b: Buffer<A> = Buffer.empty();
    let mut row = Pair {{ left: move a, right: move b }};
    discard appendGrowing(&mut row.left, b\"L\", alloc);
    discard appendGrowing(&mut row.right, b\"R\", alloc);
{calls}    let {{ left, right }} = move row;
    Buffer.free(move right, alloc);
    Buffer.free(move left, alloc);
    0
}}"));
    Suite { program, output }
}

impl Suite {
    pub fn check_output(&self, run: usize, actual: &[u8]) {
        let expected = &self.output[run];
        let actual = std::str::from_utf8(actual).unwrap();
        for (i, (want, got)) in expected
            .split_inclusive('\n')
            .zip(actual.split_inclusive('\n'))
            .enumerate()
        {
            assert_eq!(
                want,
                got,
                "test{}, first={}, other={}, line {}",
                i / 3,
                FIRST[run],
                OTHER[run],
                i % 3 + 1
            );
        }
        assert_eq!(actual.len(), expected.len(), "run {run} output length");
    }
}

// Each trip creates a new owner. The first and second trips must
// select opposite fields, even when both pass through the same call.
pub fn result_loops() -> Vec<(String, [&'static str; 3])> {
    let source = include_str!("../programs/selected-storage-loop.alu");
    let mut cases = vec![];
    for program in [
        source.replace("match &mut result", "match &result"),
        source.to_owned(),
        source
            .replace("&left, &right", "&mut left, &mut right")
            .replace("&self.", "&mut self."),
    ] {
        cases.push((
            program.replace("i == 1", "i != 1"),
            ["", "right\n", "right\nleft\n"],
        ));
        cases.push((program, ["", "left\n", "left\nright\n"]));
    }
    cases
}
