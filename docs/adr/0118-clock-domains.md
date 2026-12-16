# 0118. Separate wall time from monotonic marks

Status: Accepted for the prototype

## Question

Can a backward wall clock adjustment turn an elapsed interval into a
large positive duration? Does comparing two readings request the clock?

```sh
rg -n 'Mark|WallInstant|fn now' src/adr_0071_host_environments/services.alu
rg -n 'elapsed|MonoNow' src/library/elapsed*.alu tests/library/streams.alu
```

The [elapsed](../../src/library/elapsed.alu) signature accepts two
borrowed marks and declares no effect. Only
[elapsedSince](../../src/library/elapsedSince.alu) asks for another
reading. To find the origin of a mark passed into a function, follow
the caller to `MonoNow.now()`. The prototype has one monotonic clock
per command instance.

## Decision

Import each service explicitly from `std::time`. The two services
return different [record types](0117-signed-record-results.md).
Only the provider can construct them. Callers can copy a reading.

| Request | Successful value | Interpretation |
| --- | --- | --- |
| WallNow.now() | WallInstant | `seconds()` gives signed Unix seconds. `nanoseconds()` gives the nonnegative fraction below one billion. |
| MonoNow.now() | Mark | `ticks()` gives unsigned nanoseconds since the instance clock's origin. |

One nanosecond before the epoch has seconds −1 and fraction 999,999,999.
Wall time may move backward. Keep both fields to preserve the entire
signed range. Reject invalid fractions with `ClockError.BindingError`.
The [WASI adapter](../../src/adr_0071_host_environments/wasi.c) rejects
0.2 seconds above the signed maximum with `ClockError.Range`. The 0.3
world already supplies signed seconds.

The [native adapter](../../src/adr_0071_host_environments/native.c)
checks the monotonic seconds and fraction before combining them.
Equal marks give zero elapsed nanoseconds. A decreasing pair returns
`ClockError.Reversed`. Only subtract after the order check.

The type distinction adds no clock identifier to a reading. A second
monotonic source would require a way to distinguish origins. The
prototype supplies no way to restore a mark from persisted ticks.

## Evidence

Run `cargo test --locked clock_kinds` and
`cargo test --locked provider_failures`. The [native fixture](../../tests/library/provider-errors.c)
supplies pre-epoch values, negative fractions, extreme seconds and
the first nanosecond beyond the monotonic limit.

Run `python3 tests/wasi.py` with the [command tools](0087-wasi-commands.md)
and Node.js. The [clock test](../../tests/wasi-clocks.mjs) instantiates
the compiled core module with controlled input. A fourth request
occurs only when the high bit represents a negative second. The
[stream program](../../tests/library/streams.alu) exercises both live
clocks in the complete component.
