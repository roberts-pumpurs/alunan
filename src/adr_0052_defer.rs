pub use crate::adr_0051_error_cleanup::Timing;
use crate::{
    data::{LocalId, Op, Span},
    diagnostic::{Error, Result},
};

#[derive(Clone)]
pub struct Release {
    pub timing: Timing,
    pub owner: LocalId,
    pub function: Option<usize>,
    pub allocator: LocalId,
    pub span: Span,
}

impl Release {
    pub fn operation(&self, owner: LocalId) -> Op {
        if let Some(function) = self.function {
            return Op::Call(
                crate::data::Target::Function(crate::effects::Call {
                    function,
                    providers: vec![],
                }),
                vec![owner, self.allocator],
                None,
            );
        }
        Op::Free {
            buffer: owner,
            allocator: self.allocator,
        }
    }

    pub fn check(&self, pending: &[Self]) -> Result<()> {
        if let Some(first) = pending.iter().find(|r| r.owner == self.owner) {
            return Err(
                Error::new(self.span.clone(), "owner already reserved by defer")
                    .related(first.span.clone(), "scheduled release"),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    const SOURCE: &str = include_str!("../tests/programs/deferred-owner.alu");

    #[test]
    fn deferred_owner_reserves_the_final_transfer_on_every_exit() {
        let early = include_str!("../tests/programs/deferred-owner-moved.alu");
        let err = compile(early).err().unwrap();
        assert_eq!(err.span.start, early.rfind("move message").unwrap());
        assert!(err.message.contains("reserved by defer"));
        let reservation = "    defer Message.release(move message, alloc);";
        for competing in [
            "Message.release(move message, alloc);",
            "let { data, label } = move message;",
            "defer Message.release(move message, alloc);",
        ] {
            let err = compile(&SOURCE.replace(reservation, &format!("{reservation} {competing}")))
                .err()
                .unwrap();
            assert!(err.message.contains("reserved by defer"), "{err:?}");
            assert!(
                err.labels()
                    .iter()
                    .any(|(_, s)| s.contains("scheduled release"))
            );
        }
        let src = SOURCE
            .replace(
                "errdefer Message.release(move message, alloc);",
                "errdefer Message.release(move message, alloc); let mut other = move message;",
            )
            .replace("&mut message.data, b\"data\"", "&mut other.data, b\"data\"")
            .replace("message.label.appendGrowing", "other.label.appendGrowing")
            .replace("Ok(move message)", "Ok(move other)");
        assert!(
            compile(&src)
                .err()
                .unwrap()
                .message
                .contains("moved struct")
        );
    }

    #[test]
    fn deferred_owner_checks_the_release_signature_and_identity_at_the_declaration() {
        for effect in ["Panic", "Abort", "Raise<WriteError>", "Suspend"] {
            let src = SOURCE.replace(
                "-> Unit needs Free<A>",
                &format!("-> Unit needs Free<A>, {effect}"),
            );
            let err = compile(&src).err().unwrap();
            assert!(err.message.contains("infallible release"), "{err:?}");
        }
        let fallible = SOURCE
            .replace(
                "-> Unit needs Free<A>",
                "-> Result<Unit, WriteError> needs Free<A>",
            )
            .replace(
                "Buffer.free(move data, alloc);",
                "Buffer.free(move data, alloc); Ok(())",
            );
        assert!(
            compile(&fallible)
                .err()
                .unwrap()
                .message
                .contains("infallible release")
        );
        for (parameters, reason) in [
            (
                "<X>(x: Message<X>, y: &mut Allocator<X>) -> Unit",
                "Message.release requires Free<X>",
            ),
            (
                "<X,Y>(x: Message<X>, y: &mut Allocator<Y>) -> Unit needs Free<Y>",
                "expected X, found Y",
            ),
        ] {
            let src =
                format!("{SOURCE} fn other{parameters} {{ defer Message.release(move x, y); }}");
            let err = compile(&src).err().unwrap();
            assert!(err.message.contains(reason), "{err:?}");
        }
    }

    #[test]
    fn deferred_owner_rejects_a_view_after_the_declaring_block_exits() {
        let src = format!(
            "{SOURCE}
            fn useView<X>(x: Message<X>, alloc: &mut Allocator<X>) -> Unit needs Free<X>, Stdout {{
                let view = -> Bytes {{ defer Message.release(move x, alloc); x.data.bytes() }};
                discard Stdout.line(view);
            }}"
        );
        assert!(
            compile(&src)
                .err()
                .unwrap()
                .message
                .contains("invalidate borrowed bytes")
        );
        compile(&src.replace(
            "let view = -> Bytes { defer Message.release(move x, alloc); x.data.bytes() };",
            "let view = x.data.bytes(); defer Message.release(move x, alloc);",
        ))
        .unwrap();
    }
}
