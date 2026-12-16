# 0084. Keep a trait method's declared effects at every call

Status: Accepted for the prototype

Scope: [Language guarantees](README.md#language-guarantees)

## Question

Does a quiet writer need output permission if its implementation
declares the same set as a terminal writer?

```sh
rg -n 'Writer<|fn flag|fn forward' tests/trait-sets.alu
rg -n 'fn readCode|impl I2cWriteRead' examples/weather
rg -n 'receiver_effects|substitute' src/adr_0036_compiler_architecture/{resolve,lower}/traits.rs
```

Follow the bound to the receiver type, then find its implementation.
A method body alone cannot answer the question. Changing a body to
skip output must leave the public calling contract intact.

## Decision

Keep the subset rule from [ADR 0006](0006-traits-and-effects.md).
This replaces the equality requirement in the
[ADR 0079 proposal](0079-trait-method-effects.md#checking-declarations).

Select an implementation by trait and receiver type. Reject overlapping
implementations even when their effect arguments differ. Expand aliases
in the fixed argument. Substitute that set in each method that names
the parameter. The result is the caller's obligation, including at a
direct call on a concrete receiver. A method body can require fewer
services. Reject an additional service outside the substituted contract.

Can a method promise `forbids Stdout` if its effect argument includes
Stdout? Search for `fixed_effects_cannot` in the
[package tests](../../tests/packages.rs). Check the method's
`needs` clause. A method that requests the argument would contradict
its own promise, even with an empty body. Reject that implementation.
A second method that omits the argument can keep the promise. Apply
the same check when a helper requests the receiver's effect argument.
The [checker](../../src/adr_0081_execution_restrictions.rs) uses
the expanded effects, so an alias cannot hide the conflict.

In the [test](../../tests/trait-sets.alu), Quiet implements Writer with
the empty set. Changing its argument to Output also changes the caller's
obligation, even if the body still writes nothing. In the
[station](../../examples/weather/station/src/lib.alu), a script supplies
the empty set. The ARM port supplies ProbeRead and ProbeWrite. Both
programs call the same readCode helper.

A trait method can borrow a mutable byte slice alongside its receiver.
Check the receiver and all arguments as one call. Keep the loans live
through the call and reject overlapping input and output buffers.
[The I2C trait](../../src/library/i2c.alu) borrows both a command and
a destination. The driver can inspect its destination again after
writeRead returns. Trait method results still exclude borrowed views.

Each receiver binds one argument per trait effect parameter.
[Duplex](../../tests/duplex.alu) has independent read and write sets.
Calling capacity requires neither. Two receivers can bind separate
sets. If they share a parameter, compare their complete sets after
alias expansion, regardless of which methods the helper calls.
Reject disagreement at the call and identify both binding sites.
Check generic forwarding before specialization. A fixed argument cannot
contain an escaping raise or panic. Declare those exits on the method.
An inferred callback parameter can collect requirements from several
callbacks. Reject reuse of that parameter as a fixed trait argument.
Use separate parameters when those requirements differ.

This rule can leave a caller with a service that a particular body
never requests. It lets a reviewer establish the upper bound without
inspecting every branch of an implementation. Each receiver type variable still names one
borrowed parameter. The compiler specializes the ordered tuple of
receiver types and supplies only the selected methods' services.
