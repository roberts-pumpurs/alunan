//! An abort escapes the entire interpreter, including attempts and handlers.
//! Only the command-line boundary converts it to a process status.
#[derive(Debug)]
pub struct Aborted;

pub const STATUS: u8 = 134;

#[cfg(test)]
mod tests {
    use crate::{allocation::System, compiler::compile};
    use std::io;

    #[test]
    fn abort_remains_visible_through_helpers_callbacks_and_handlers() {
        let source = include_str!("../tests/programs/abort.alu");
        let hidden = source.replace("Free<A>, Abort, Stdout", "Free<A>, Stdout");
        for (src, reason) in [
            (hidden, "StopOnSecond.read requires Abort"),
            (source.replace(" needs Abort", ""), "abort requires Abort"),
            ("fn stop() -> Unit needs Abort { abort() } fn hidden() -> Unit { stop() }".into(), "stop requires Abort"),
            ("fn apply<E>(callback: fn() needs E) -> Unit needs E { callback()? } fn stop() -> Unit needs Abort { abort() } fn hidden() -> Unit { apply(stop); }".into(), "stop requires Abort"),
            ("handler Rescue implements Abort { fn abort() -> Unit {} }".into(), "expected a user-defined effect"),
            ("fn f() -> Never needs Abort { abort(1) }".into(), "abort expects no arguments"),
            ("type Safe = { data: Bytes | valid(data) }; fn valid(data: Bytes) -> Bool needs Abort { abort() }".into(), "effect-free predicate"),
            ("fn stop() -> Never needs Abort { abort() } fn f() -> Unit needs Abort { stop() }".into(), "requires Stall"),
        ] {
            let err = compile(&src).err().unwrap();
            assert!(err.message.contains(reason), "{err:?} expected {reason}");
        }
    }

    #[test]
    fn attempts_and_match_arms_cannot_catch_an_abort() {
        let src = "fn main(argv: &[Bytes]) -> Int needs Abort {
            let result = attempt -> Result<Bool, ReadError> {
                if argv.len() == 1 { abort(); }
                Ok(argv.len() == 2)
            };
            match move result { Ok(true) => abort(), Ok(false) => 134, Err(_: ReadError) => 2 }
        }";
        let program = compile(src).unwrap();
        for count in 1..=3 {
            let args = vec![b"arg".as_slice(); count];
            let outcome = program
                .command_outcome(
                    &args,
                    &mut io::empty(),
                    &mut vec![],
                    &mut vec![],
                    &mut System,
                )
                .unwrap();
            if count == 3 {
                assert_eq!(outcome.unwrap(), 134);
            } else {
                assert!(outcome.is_err());
            }
        }
    }
}
