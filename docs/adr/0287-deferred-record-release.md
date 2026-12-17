# 0287. Defer a record release with two allocators

Accepted for [error cleanup](0051-error-cleanup.md),
[defer](0052-defer.md) and [record allocators](0216-record-allocators.md).

## Question

If the label fails to grow, which blocks does `run` release and in what order?

```sh
rg -n 'Parcel|pack\(|defer|appendGrowing|move parcel|\.free\(|with allocator' tests/programs/deferred-parcel.alu
```

In [the example](../../tests/programs/deferred-parcel.alu), give the
second arena five bytes. Both initial allocations fit. Growth replaces
`data` and frees its original block. The label still holds `"label"`
when its growth fails. The `?` exits `run` through the scheduled call.

The declaration names both allocators. To find the release order, read
the helper body. It frees the original label with `right`, then the new
`"data+"` block with `left`. Follow `Parcel<X, Y>` in the signature to
connect `data: Buffer<X>` to `left` and `label: String<Y>` to `right`.
The helper can free the fields in either order.

## Decision

Allow `defer release(move parcel, left, right)` and the same call under
`errdefer` when the record has two live allocator parameters. The helper
must consume the record, return `Unit` and require only `Free` effects.
The caller needs both `Free<X>` and `Free<Y>` for this helper.

Check allocator identities as for a direct call. Reordering the helper's
allocator parameters works if the caller reorders its arguments too.
Check both exclusive borrows together so the same handle cannot fill
both positions. End those borrows at the declaration. The caller can
still grow either field.

At each applicable exit, move the current record and pass the allocator
handles in call order. A competing move or a view that outlives the
release fails the ownership check. On success, `errdefer` skips the call
and the caller must still transfer or release the record. A record with
both allocator parameters still cannot travel inside a `Result`.

## Check

Run `cargo test --locked --bin alunan --test native_grep deferred_parcel`.
The [second version](../../tests/support/deferred_parcel.rs) uses
`errdefer`, reverses the allocator arguments and calls the helper
explicitly on success. Both engines check the release order, allocator
identity and absence of live blocks at reset.
