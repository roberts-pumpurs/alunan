# 0164. Borrow a slice of Copy structs

Status: Accepted for the prototype

## Question

Can changing `tail.tag` change the second element of `parts`?
When can the caller write to `buffer[0]` again?

```sh
rg -n 'let parts|tail.tag|buffer\[0\]|throughLocalList|fn first' tests/programs/record-slice.alu
rg -n 'SliceLiteral|RecordSlice|local_list' src/adr_0036_compiler_architecture/lower.rs src/adr_0060_loan_analysis.rs src/adr_0039_native_backend/mod.rs
```

In [the program](../../tests/programs/record-slice.alu), `copy tail`
stores the tag 42 in the list. Changing the original tag to 11 leaves
that copy alone. The first element contains a view of `buffer`. Follow
that field through `first` and `throughLocalList` to the last read of
`saved`. A write before that read would invalidate borrowed bytes.

## Decision

Allow a shared slice `&[Part]` when `Part` is a struct that implements
`Copy`. A literal takes its element type from the expected slice type
or its first element. With neither, `&[]` keeps its existing type
`&[&str]`. A named struct still needs `copy` or `move` in the literal.

Indexing copies one struct. The compiler must prove the index is
less than the slice length. This decision covers shared indexing and
`len()`. It excludes mutable struct slices and range indexing.

Track the storage of the list separately from the sources borrowed
by its elements. A function cannot return its local list. It can
return an element's byte view when the declared source outlives the
call. The checker retains the loans of all possible elements through
the last use of that view. It can reject a write to a different
element's source even when the reader knows which one was picked.

The interpreter holds the list in the current frame. The native
backend emits a local array and passes a pointer to constant elements
and a length. Copying a descriptor copies its fields. The bytes
behind a view stay in their original storage.

## Checks

```sh
cargo test --locked record_slice
cargo test --locked spi_validates
```

The [loan tests](../../src/adr_0060_loan_analysis.rs) reject a local
list escaping, a non-Copy element, mismatched types, an unproved
index and writes during a loan. The [SPI driver](../../tests/library/spi.alu)
passes four descriptors in one call. The [package tests](../../tests/packages.rs)
check that the outgoing bytes cannot overlap the mutable reply.
