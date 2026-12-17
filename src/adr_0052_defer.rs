pub use crate::adr_0051_error_cleanup::Timing;
use crate::{
    data::{LocalId, Op, Span},
    diagnostic::{Error, Result},
};

#[derive(Clone)]
pub struct Release {
    pub timing: Timing,
    pub owner: LocalId,
    pub action: Action,
    pub span: Span,
}

#[derive(Clone, Copy)]
pub enum Action {
    Free(LocalId),
    Call {
        function: usize,
        first: LocalId,
        second: Option<LocalId>,
    },
    Rust(crate::adr_0092_binding_generation::OwnerId),
}

impl Release {
    pub fn operation(&self, owner: LocalId) -> Op {
        match self.action {
            Action::Free(allocator) => Op::Free {
                buffer: owner,
                allocator,
            },
            Action::Call {
                function,
                first,
                second,
            } => Op::Call(
                crate::data::Target::Function(crate::effects::Call {
                    function,
                    providers: vec![],
                }),
                match second {
                    Some(other) => vec![owner, first, other],
                    None => vec![owner, first],
                },
                None,
            ),
            Action::Rust(id) => Op::Rust(
                crate::adr_0092_binding_generation::Operation::Release(id),
                vec![owner],
            ),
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

#[cfg(test)]
mod storage_swap {
    use crate::compiler::compile;

    #[test]
    fn both_operands_need_exclusive_access_and_the_same_storage_type() {
        let pair = "struct Pair<A> { first: Buffer<A>, second: Buffer<A> }";
        let src = format!(
            "{pair} fn rotate(x: Pair only {{ &mut first, &mut second }}, y: &mut Pair) -> Unit {{
            Buffer.swap(&mut x.first, &mut x.second);
        }}"
        );
        compile(&src).unwrap();
        for (src, why) in [
            (src.replace("x.second", "x.first"), "already borrowed"),
            (src.replace("&mut second", "&second"), "`&mut second` permission"),
            (src.replace("x.second", "y.first"), "same named allocator identity"),
            ("fn f<A, B>(a: &mut Buffer<A>, b: &mut Buffer<B>) -> Unit { Buffer.swap(a, b); }".into(), "expected A, found B"),
            ("fn f<A>(a: &mut Buffer<A>, b: &mut String<A>) -> Unit { Buffer.swap(a, b); }".into(), "two mutable Buffer"),
            ("fn f<A>(a: &mut Buffer<A>, b: &mut String<A>) -> Unit { String.swap(b, a); }".into(), "two mutable String"),
            ("fn f<A>(a: &mut Buffer<A>, b: &mut Buffer<A>) -> Unit { Buffer.swap(a, a); }".into(), "already borrowed"),
            ("fn f<A>(mut a: Buffer<A>, b: &mut Buffer<A>, s: &mut Allocator<A>) -> Unit needs Free<A> { Buffer.free(move a, s); Buffer.swap(b, &mut a); }".into(), "released buffer"),
        ] {
            let e = compile(&src).err().unwrap_or_else(|| panic!("accepted {src}"));
            assert!(e.message.contains(why), "{e:?} expected {why}");
        }
    }

    #[test]
    fn both_old_views_expire_but_other_fields_stay_live() {
        let stale = include_str!("../tests/programs/storage-swap-stale.alu");
        for name in ["first", "second"] {
            let src = stale.replace("second.bytes()", &format!("{name}.bytes()"));
            let e = compile(&src).err().unwrap();
            assert_eq!(&src[e.span.clone()], "Buffer.swap(first, second)");
            assert!(e.message.contains("invalidate borrowed bytes"));
            let start = src.find(&format!("{name}:")).unwrap();
            assert_eq!(
                e.labels()[2],
                (start..start + name.len(), "owner declared here".into())
            );
        }
        let src = "struct Row<A> { a: Buffer<A>, b: Buffer<A>, c: Buffer<A> }
            fn f(row: &mut Row) -> Unit needs Stdout {
                let v = row.c.bytes();
                let a = &mut row.a;
                let b = &mut row.b;
                Buffer.swap(&mut a.*, &mut b.*);
                discard Stdout.line(v);
            }";
        compile(src).unwrap();
        for name in ["row.a", "row.b"] {
            let e = compile(&src.replace("row.c", name)).err().unwrap();
            assert!(e.message.contains("invalidate borrowed bytes"), "{e:?}");
        }
        let e = compile(&src.replace("&mut b.*", "&mut row.a"))
            .err()
            .unwrap();
        assert!(e.message.contains("already borrowed"));
    }
}

#[cfg(test)]
#[path = "../tests/support/deferred_parcel.rs"]
mod deferred_parcel;

#[cfg(test)]
mod parcel_tests {
    use super::deferred_parcel::{SOURCE, programs};
    use crate::{
        allocation::{Allocator, Fixed},
        compiler::compile,
        effects::FailingLine,
        stream::Failure,
    };
    use std::{cell::RefCell, io};

    #[test]
    fn deferred_parcel_frees_current_blocks_in_their_own_arenas() {
        struct Pool<'a> {
            arena: Fixed,
            released: &'a RefCell<Vec<String>>,
        }

        impl Allocator for Pool<'_> {
            fn allocate(&mut self, size: usize) -> Result<Vec<u8>, Failure> {
                (&self.arena).allocate(size)
            }

            fn free(&mut self, block: Vec<u8>) {
                self.released
                    .borrow_mut()
                    .push(String::from_utf8(block.clone()).unwrap());
                (&self.arena).free(block);
            }
        }

        let all = &["data", "label", "label!", "data+"][..];
        for source in programs() {
            let program = compile(&source).unwrap();
            for (first, second, fail_write, result, order) in [
                (12, 15, 0, Ok(true), all),
                (3, 15, 0, Ok(true), &["label", "label!", "+"]),
                (12, 4, 0, Ok(true), &["data", "!", "data+"]),
                (0, 15, 0, Err(Failure::OutOfMemory), &["label"]),
                (12, 0, 0, Err(Failure::OutOfMemory), &["data", "data+"]),
                (0, 0, 0, Err(Failure::OutOfMemory), &[]),
                (4, 15, 0, Err(Failure::OutOfMemory), &["label", "data"]),
                (
                    12,
                    5,
                    0,
                    Err(Failure::OutOfMemory),
                    &["data", "label", "data+"],
                ),
                (
                    12,
                    15,
                    2,
                    Err(Failure::Write(io::ErrorKind::BrokenPipe)),
                    all,
                ),
            ] {
                let released = RefCell::new(vec![]);
                let pool = |size| Pool {
                    arena: Fixed::new(size),
                    released: &released,
                };
                let mut left = pool(first);
                let mut right = pool(second);
                assert_eq!(
                    program.stream_with_allocators(
                        b"+",
                        &mut io::empty(),
                        &mut FailingLine(0, fail_write, vec![]),
                        &mut [&mut left, &mut right],
                    ),
                    Some(result)
                );
                assert_eq!(*released.borrow(), order);
                left.arena.reset();
                right.arena.reset();
            }
        }
    }

    fn reject(source: &str, reason: &str) {
        let err = compile(source)
            .err()
            .unwrap_or_else(|| panic!("accepted {source}"));
        assert!(err.message.contains(reason), "{err:?} expected {reason}");
    }

    #[test]
    fn deferred_parcel_checks_both_exclusive_arguments_and_free_effects() {
        let call = "release(move parcel, left, right)";
        for (replacement, reason) in [
            ("release(move parcel, right, left)", "expected X, found Y"),
            ("release(move parcel, left, left)", "already borrowed"),
            ("release(parcel, left, right)", "infallible release"),
            ("release(move parcel, left)", "infallible release"),
        ] {
            reject(&SOURCE.replace(call, replacement), reason);
        }

        reject(
            "fn free<X, Y>(b: Buffer<X>, x: &mut Allocator<X>, y: &mut Allocator<Y>) -> Unit needs Free<X> {
                Buffer.free(move b, x);
            }
            fn bad<X, Y>(b: Buffer<X>, x: &mut Allocator<X>, y: &mut Allocator<Y>) -> Unit needs Free<X> {
                defer free(move b, x, y);
            }",
            "infallible release",
        );

        let caller = format!("{SOURCE}
            fn cleanup<A, B, C>(p: Parcel<A, B>, a: &mut Allocator<A>, b: &mut Allocator<B>, c: &mut Allocator<C>)
                -> Unit needs Free<A>, Free<B> {{
                defer release(move p, a, b);
            }}");
        compile(&caller).unwrap();
        reject(
            &caller.replace("move p, a, b", "move p, a, c"),
            "expected B, found C",
        );
        for (only, missing) in [("Free<A>", "Free<B>"), ("Free<B>", "Free<A>")] {
            reject(
                &caller.replace("Free<A>, Free<B>", only),
                &format!("release requires {missing}"),
            );
        }
    }

    #[test]
    fn deferred_parcel_rejects_fallible_releases() {
        let fallible = SOURCE
            .replace("-> Unit needs", "-> Result<Unit, WriteError> needs")
            .replace(
                "Buffer.free(move data, left);",
                "Buffer.free(move data, left); Ok(())",
            );
        reject(&fallible, "infallible release");
        reject(
            &SOURCE.replace("-> Unit needs", "-> Unit needs Panic,"),
            "infallible release",
        );
    }

    #[test]
    fn deferred_parcel_rejects_competing_moves_and_escaping_field_views() {
        let declaration = "defer release(move parcel, left, right);";
        for competing in [
            "let { data, label } = move parcel;",
            "release(move parcel, left, right);",
            declaration,
        ] {
            reject(
                &SOURCE.replace(declaration, &format!("{declaration} {competing}")),
                "reserved by defer",
            );
        }
        for view in ["parcel.data.bytes()", "bytes(parcel.label.asStr())"] {
            let escaped = format!("{SOURCE}
                fn show<X, Y>(parcel: Parcel<X, Y>, left: &mut Allocator<X>, right: &mut Allocator<Y>)
                    -> Unit needs Free<X>, Free<Y>, Stdout {{
                    let view = -> Bytes {{ {declaration} {view} }};
                    discard Stdout.line(view);
                }}");
            reject(&escaped, "invalidate borrowed bytes");
        }
    }

    #[test]
    fn deferred_parcel_requires_a_live_owner_on_error_and_a_transfer_on_success() {
        let on_error = SOURCE.replace("defer release", "errdefer release");
        reject(&on_error, "without releasing or transferring");
        reject(
            &on_error.replace(
                "Stdout.line(bytes(parcel.label.asStr()))?;",
                "release(move parcel, left, right); Stdout.line(suffix)?;",
            ),
            "moved struct",
        );
    }
}
