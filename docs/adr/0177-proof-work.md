# 0177. Bound solver work per function

Status: Accepted

## Question

Why could a cold check reject the first IPv6 index even though
[the parser](../../src/library/uri.alu) checks the length first?

```sh
rg -n 'fn ipv6|data\[0\]' src/library/uri.alu
rg -n 'with_z3_config|rlimit|remaining|work\(' src/adr_00{54,61}*.rs
(cd examples/websocket && HOME=$(mktemp -d) ../../target/debug/alunan check --locked --trace)
```

Look for `_ipv6` in the trace. Follow the combined query through the
loop and the final slice. If the combined query consumes the budget,
the first individual check has no budget left. Its location identifies
the first unproved operation. The solver may have spent most of its
work on a different operation.

## Decision

Give each function 16 million Z3 resource units. For each uncached
borrow query, subtract the change in the thread context's counter.
Use the balance for [arithmetic](0061-constraint-checking.md), loop
progress and event loop queries in one fresh context. Set `rlimit`
to the balance before each query. Skip the query at zero because Z3
interprets zero as unlimited. An unknown answer supplies no proof.
Check, build and run share this rule and the proof cache key includes
the limit.

The previous five seconds included time waiting to run. A cold debug
check failed under load at `data[0]`. On macOS arm64, four copies of
the loop took 2.35 to 3.76 seconds apiece and each used 4,396,850 units.
The limit leaves room for more than three such queries in one function.
The counter bounds solver work, with no promise about elapsed time.
Different solver versions can count work differently.

## Checks

Run `cargo test --locked budget` and
`cargo test --locked websocket_package_proves_decimal_ports`.
Limits of zero and one must reject an unproved write and an unproved
sum. Compare the work counts for the four cold copies of each loop.
The second check must reuse the IPv6 proof.
