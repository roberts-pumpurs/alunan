# Ideas to explore

## Formal proofs

Generate proofs from Alunan's IR and check them in Lean and Veil. For a first
example, can we prove that a cancelled job can never start running? What does
the author need to specify, and what can we infer from the IR?

## High-level diagrams

Generate a state diagram from the same IR so people can review the job
lifecycle without reading every instruction. Let an agent check that the
diagram accounts for every possible transition and point to the IR behind
any missing edge.

## Rust crates

How close can we get to adding a dependency and calling a function by its
Rust path? Try calling a checksum function that takes a borrowed byte slice.
Can we do that without copying the bytes or writing a wrapper by hand?

## Foreign function interface

Should we start by calling C libraries from Alunan, exporting Alunan functions
to C, or both? A useful first case is a function that returns a buffer.
How does the caller know its length and who frees it?
