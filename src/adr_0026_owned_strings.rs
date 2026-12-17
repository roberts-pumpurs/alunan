use crate::{
    adr_0035_library_policies::Record,
    aliases::Aliases,
    data::{Ty, View},
    diagnostic::{Error, Result},
    identity,
    syntax::TypeName,
};

// Only Copy records without loans or owners can enter a sequence.
// Do not carry allocator and file scopes in every View.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SequenceElement {
    id: usize,
    width: usize,
}

impl SequenceElement {
    pub fn record(self) -> Record {
        Record {
            id: self.id,
            width: self.width,
            borrowed: false,
            brands: [None; 2],
            files: [None; 2],
        }
    }
}

/// The allocator identity and the type of the initialized prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Storage {
    pub brand: usize,
    pub view: View,
}

impl Storage {
    pub fn resolve(t: &TypeName, brands: &[String], aliases: &Aliases) -> Result<Self> {
        let view = match t.name.as_str() {
            "String" | "&mut String" => View::Text,
            "Buffer" | "&mut Buffer" => View::Bytes,
            "Sequence" | "&mut Sequence" => {
                let [item, allocator] = t.args.as_slice() else {
                    return Err(Error::new(
                        t.span.clone(),
                        "Sequence requires a Copy struct and an allocator identity",
                    ));
                };
                let brand = identity::declared(allocator, brands).ok_or_else(|| {
                    Error::new(
                        allocator.span.clone(),
                        "Sequence requires a declared allocator identity",
                    )
                })?;
                let Ty::Record(record) = aliases.result_type(item, brands)? else {
                    return Err(Error::new(
                        item.span.clone(),
                        "Sequence elements must be Copy structs",
                    ));
                };
                if !aliases.records.get(record).copy
                    || record.borrowed
                    || Ty::Record(record).owns_resource()
                {
                    return Err(Error::new(
                        item.span.clone(),
                        "Sequence elements must implement Copy and contain no borrowed views or owned resources",
                    ));
                }
                return Ok(Self {
                    brand,
                    view: View::Records(SequenceElement {
                        id: record.id,
                        width: record.width,
                    }),
                });
            }
            _ => unreachable!("checked owner type"),
        };
        Ok(Self {
            brand: identity::brand(t, brands)?,
            view,
        })
    }

    pub fn name(self) -> &'static str {
        self.view.owner_name()
    }
}

impl View {
    pub fn owner_name(self) -> &'static str {
        match self {
            View::Text => "String",
            View::Bytes => "Buffer",
            View::Records(_) => "Sequence",
        }
    }

    pub fn read_method(self) -> &'static str {
        match self {
            View::Text => "asStr",
            View::Bytes => "bytes",
            View::Records(_) => "items",
        }
    }
}

pub fn total(
    mut lengths: impl Iterator<Item = usize>,
) -> std::result::Result<usize, crate::stream::Failure> {
    lengths
        .try_fold(0usize, usize::checked_add)
        .ok_or(crate::stream::Failure::OutOfMemory)
}

#[cfg(test)]
mod tests {
    use crate::{compiler::compile, stream::Failure};

    #[test]
    fn owned_strings_check_the_whole_sum_before_allocating() {
        assert_eq!(
            super::total([usize::MAX - 5, 5].into_iter()),
            Ok(usize::MAX)
        );
        assert_eq!(
            super::total([usize::MAX - 5, 5, 1].into_iter()),
            Err(Failure::OutOfMemory)
        );
    }

    fn reject(src: &str, reason: &str) {
        let err = compile(src)
            .err()
            .unwrap_or_else(|| panic!("accepted {src}"));
        assert!(
            err.message.contains(reason),
            "{err:?} expected {reason}\n{src}"
        );
    }

    #[test]
    fn owned_strings_check_raw_access_through_functions_and_handlers() {
        let raw = include_str!("../tests/programs/string-raw.alu");
        reject(raw, "expected Buffer, found String");
        reject(
            &raw.replace(
                "corrupt(&mut message)",
                "discard appendWithinCapacity(&mut message, b\"bad\")",
            ),
            "raw writes require a Buffer",
        );
        reject(
            &raw.replace(
                "corrupt(&mut message)",
                "discard message.appendWithinCapacity(b\"bad\")",
            ),
            "expected &str, found Bytes",
        );
        reject(
            &raw.replace("corrupt(&mut message)", "discard message.bytes()"),
            "invalid String method",
        );
        reject(
            &raw.replace("corrupt(&mut message)", "let other = copy message"),
            "cannot copy a String",
        );
        reject(
            &raw.replace(
                "corrupt(&mut message)",
                "discard message.appendWithinCapacity(message.asStr())",
            ),
            "borrow",
        );
        let handler = include_str!("../tests/programs/callback-allocator.alu")
            .replace(
                "buffer: Buffer<A> = Buffer.empty()",
                "buffer: String<A> = String.empty()",
            )
            .replace("Buffer.free", "String.free")
            .replace("buffer.bytes()", "bytes(buffer.asStr())");
        reject(&handler, "expected Buffer, found String");
        let consume="fn take<A>(data: Buffer<A>, a: &mut Allocator<A>) -> Unit needs Free<A> { Buffer.free(move data, a); }
        fn call<A>(a: &mut Allocator<A>) -> Unit needs Free<A> { let s = String.empty(); take(move s,a); }";
        reject(consume, "expected Buffer, found String");
        reject(
            &consume.replace("Buffer", "String").replace(
                "let s = String.empty()",
                "let s: Buffer<A> = Buffer.empty()",
            ),
            "expected String, found Buffer",
        );
    }

    #[test]
    fn owned_strings_require_a_matching_allocator_and_all_permissions() {
        let grow = include_str!("../tests/programs/string-append.alu");
        reject(
            &grow.replacen("Alloc<A>, Free<A>", "Alloc<A>", 1),
            "requires Free",
        );
        reject(
            &grow.replacen("Alloc<A>, Free<A>", "Free<A>", 1),
            "requires Alloc",
        );
        reject(
            &grow.replace("String.free", "Buffer.free"),
            "use String.free",
        );
        reject(
            &grow.replace("let mut message", "let message"),
            "requires a mutable String",
        );
        reject(
            "fn leak<A>(a:&mut Allocator<A>) -> Unit { let x = String.empty(); }",
            "without String.free",
        );
        reject(
            "fn bad<A,B>(a:&mut Allocator<A>,b:&mut Allocator<B>) -> Unit needs Free<B> {
            let x: String<A> = String.empty(); String.free(move x,b);
        }",
            "expected A, found B",
        );
        let join = include_str!("../tests/programs/string-concat.alu");
        reject(&join.replacen(" needs Alloc<A>", "", 1), "requires Alloc");
        reject(
            &join
                .replace(
                    "let written = Stdout.line(bytes(message.asStr()));",
                    "Stdout.line(bytes(message.asStr()))?;",
                )
                .replace("return move written;", "Ok(())"),
            "without String.free",
        );
    }

    #[test]
    fn owned_strings_keep_the_array_and_element_lifetimes_separate() {
        reject(
            "fn bad(text:&str) -> &[&str] from text { &[text] }",
            "escape",
        );
        reject("fn bad(parts:&[&str]) -> &str { parts[0] }", "index");
        compile("fn keep(text:&str) -> &str from text { &[text][0] }").unwrap();
        let stale = include_str!("../tests/programs/string-stale.alu");
        reject(
            &stale.replace(
                "message.appendGrowing(\"é\", alloc)?",
                "discard message.appendWithinCapacity(\"é\")",
            ),
            "invalidate",
        );
        reject(
            &stale
                .replace(
                    "defer String.free(move message, alloc);",
                    "errdefer String.free(move message, alloc);",
                )
                .replace(
                    "message.appendGrowing(\"é\", alloc)?",
                    "String.free(move message, alloc)",
                )
                .replace(
                    "Stdout.line(bytes(saved))?",
                    "discard Stdout.line(bytes(saved))",
                ),
            "invalidate",
        );
        reject(
            &stale
                .replace(
                    "let saved = message.asStr()",
                    "let saved = &[message.asStr()]",
                )
                .replace("bytes(saved)", "bytes(saved[0])"),
            "invalidate",
        );
        reject(
            &stale
                .replace(
                    "let saved = message.asStr()",
                    "let saved = &[message.asStr()]",
                )
                .replace(
                    "Stdout.line(bytes(saved))?",
                    "let other = String.concat(saved, alloc)?; String.free(move other, alloc)",
                ),
            "invalidate",
        );
    }
}
