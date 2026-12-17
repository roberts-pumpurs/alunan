# 0104. State machine extraction

Status: Proposed

[Machine paths](../0181-machine-paths.md) expose every step and prove
correspondence for the single actor Lean export.
[Selectors](../0185-operation-selectors.md) check installed call coverage.
[Local arrays](../0191-local-byte-arrays.md) expose byte stores before and after each step.
[Internal calls](../0196-mutable-call-loans.md) can borrow whole arrays
or [disjoint ranges](../0197-mutable-ranges.md) exclusively.
[Read handlers](../0198-mutable-handler-input.md) return changed bytes on the reply edge.
[Bounded replies](../0202-read-count.md) check the count against the borrowed slice.
[Handler captures](../0206-handler-captures.md) keep a cursor and bytes across repeated requests.
[Stream growth](../0218-stream-buffer-growth.md) records allocation, failed replacement and release in the exported search.
[Partial writes](../0234-partial-writes.md) show which suffix the library offers after a short write.
[Suspended writes](../0240-write-all-when-ready.md) keep the same suffix pending until the task resumes or receives cancellation.
[Two writers](../0250-two-suspended-writers.md) preserve separate confirmed byte counts when shutdown cancels both or only the remaining writer.
[Fallible byte cursors](../0260-fallible-cursor-machine.md) keep the remaining count across calls and distinguish a zero byte from exhaustion.
[A reader with an EOF flag](../0265-reader-eof.md) returns `None` twice after a single empty read, even across a generic call.
[The full scan](../0270-scan-cleanup.md) checks that cancellation releases the inner buffer before the next read and the outer buffer after the line request.
[A lending cursor](../0272-lending-cursor.md) returns overlapping byte views. Check the contents and the restored offset together.
[A nested loan](../0276-lending-cursor-reborrow.md) restores the cursor to `nextOrReset` before the helper decides whether to reset its offset.
[The original caller](../0280-lending-cursor-caller.md) keeps the argument list and a subslice of the returned view across a call.

[The report prototype](../0139-report-refinement.md) observes requests
and replies at distinct steps and keeps both sites of a repeated write.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

## Context

Can reading two chunks lose the line spanning them? Search
`rg -n 'Input.read|pending|report\(' examples/stream.alu`.
Follow the final read with n equal to zero. A diagram with a single
read followed by a write hides a pending suffix and the EOF flush.

## Decision

Derive the concrete machine directly from [steps](0101-semantics.md).
A state includes the program counter, live data, suspended continuations,
environment and observation history required by the property. Distinguish
repeated equal events by order. Event identity includes actor, operation,
resource identity, arguments, stage, outcome and origin. History can use
a proved monitor such as a saturating count when only duplication matters.

First expose every step. Then mark entry, returns, errors, loop headers,
effect stages, shared accesses, scheduling and crash points. Compress a
region between marks only after proving that every internal step is
invisible to all selected observers, other actors cannot distinguish the
region, and the summary preserves all exits and possible divergence.
Keep an expansion map. A source statement or block gives no atomicity
guarantee. Unknown interactions keep the boundary.

Generate candidate actions and live fields mechanically. Let authors
name stable actions and choose a projection in a separate module.
Resolve selectors against definition and operation identities. A new
matching call requires a coverage decision. Never silently assign it to
an existing action by line number.

## First observable contract

For [report](../../../examples/line.alu), observe Output.line requests
and responses before interpreting the handler.

| Condition | Request trace | Return |
| --- | --- | --- |
| Miss | Empty | Ok false |
| Hit and success | One request with the entire line | Ok true |
| Hit and broken pipe | One request with the entire line | Original error |

First condition this theorem on the result of matches. Compose it with
[occurrence](0103-obligations.md) for a claim about actual bytes.
An outcome-only proof would miss duplicated writes.

## Acceptance

Insert a second write on success. A trace check must fail even when the
return value agrees. For the later stream case split the same line at
every byte, include an unterminated suffix and compare reports with a
whole-input reference under successful reads, allocation and output.
Keep a read error distinct from EOF.
