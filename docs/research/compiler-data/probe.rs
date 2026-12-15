//! A local cannot index the table of blocks.
//!
//! ```compile_fail,E0277
//! use la_arena::Arena;
//! struct Block;
//! struct Local;
//! let mut blocks = Arena::new();
//! blocks.alloc(Block);
//! let local = Arena::new().alloc(Local);
//! let _ = &blocks[local];
//! ```

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use codespan_reporting::{
        diagnostic::{Diagnostic, Label},
        files::SimpleFile,
        term,
    };
    use la_arena::{Arena, ArenaMap, Idx};

    const PILOT: &str = include_str!("../../../examples/grep.alu");

    type BlockId = Idx<Block>;

    // Just the short-circuit test and the pattern read in matches.
    enum Block {
        TestBound { yes: BlockId, no: BlockId },
        ReadPattern,
        Stop,
    }

    fn can_read(blocks: &Arena<Block>, entry: BlockId) -> bool {
        let mut incoming = ArenaMap::<BlockId, bool>::new();
        let mut work = vec![(entry, false)];
        while let Some((id, guarded)) = work.pop() {
            // A bound must hold on every incoming path. Absence means unvisited.
            let known = incoming.get(id).is_none_or(|old| *old) && guarded;
            if incoming.insert(id, known) == Some(known) {
                continue;
            }
            match blocks[id] {
                Block::TestBound { yes, no } => {
                    work.push((no, false));
                    work.push((yes, true));
                }
                Block::ReadPattern if !known => return false,
                Block::ReadPattern | Block::Stop => {}
            }
        }
        true
    }

    #[test]
    fn short_circuit_protects_the_read_only_on_the_true_edge() {
        let mut blocks = Arena::new();
        let read = blocks.alloc(Block::ReadPattern);
        let done = blocks.alloc(Block::Stop);
        let guard = blocks.alloc(Block::TestBound {
            yes: read,
            no: done,
        });
        assert!(can_read(&blocks, guard));
        // Evaluate both operands even when the bound is false.
        blocks[guard] = Block::TestBound {
            yes: read,
            no: read,
        };
        assert!(!can_read(&blocks, guard));
    }

    #[test]
    fn an_index_does_not_identify_its_function() {
        let mut matches = Arena::new();
        let mut report = Arena::new();
        let a = matches.alloc(Block::ReadPattern);
        let b = report.alloc(Block::Stop);
        assert_eq!(a, b);
        assert!(matches!(report[a], Block::Stop));
    }

    #[test]
    fn cranelift_keeps_the_bound_only_if_both_edges_guarantee_it() {
        use cranelift_entity::{PrimaryMap, SecondaryMap, entity_impl};
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        struct Key(u32);
        entity_impl!(Key);

        let mut blocks = PrimaryMap::<Key, Block>::new();
        let read = blocks.push(Block::ReadPattern);
        let mut facts = SecondaryMap::<Key, Option<bool>>::new();
        assert_eq!(facts[read], None);
        for bound in [false, true] {
            facts[read] = Some(facts[read].unwrap_or(true) && bound);
        }
        assert_eq!(facts[read], Some(false));
    }

    enum Site {
        ReportSignature,
        OutputRequest,
        Propagate,
    }

    // Stand in for parser spans on this fixed fixture.
    fn report_spans(source: &str, sites: &Arena<Site>) -> ArenaMap<Idx<Site>, Range<usize>> {
        let mut spans = ArenaMap::new();
        let start = source.find("fn report(").unwrap();
        let write = start + source[start..].find("Output.line(line)?").unwrap();
        let end = write + "Output.line(line)".len();
        for (id, site) in sites.iter() {
            let span = match site {
                Site::ReportSignature => start..start + source[start..].find(" {").unwrap(),
                Site::OutputRequest => write..end,
                Site::Propagate => end..end + 1,
            };
            spans.insert(id, span);
        }
        spans
    }

    #[test]
    fn an_effect_error_follows_a_line_shift_and_excludes_question_mark() {
        let mut sites = Arena::new();
        let signature = sites.alloc(Site::ReportSignature);
        let request = sites.alloc(Site::OutputRequest);
        let propagate = sites.alloc(Site::Propagate);

        let missing = PILOT.replace("WriteError> needs Output {", "WriteError> {");
        let shifted = format!("// café\n{missing}");
        for source in [&missing, &shifted] {
            let spans = report_spans(source, &sites);
            assert_eq!(&source[spans[request].clone()], "Output.line(line)");
            assert_eq!(&source[spans[propagate].clone()], "?");
            assert!(!source[spans[signature].clone()].contains("needs Output"));
            let diagnostic = Diagnostic::error()
                .with_message("report requires Output")
                .with_label(Label::primary((), spans[request].clone()).with_message("writes here"))
                .with_label(
                    Label::secondary((), spans[signature].clone())
                        .with_message("declares no effects"),
                );
            let file = SimpleFile::new("grep.alu", source);
            let rendered =
                term::emit_into_string(&term::Config::default(), &file, &diagnostic).unwrap();
            let line = source[..spans[request].start].lines().count();
            assert!(rendered.contains(&format!("grep.alu:{line}:5")));
            println!("{rendered}");
        }
    }
}
