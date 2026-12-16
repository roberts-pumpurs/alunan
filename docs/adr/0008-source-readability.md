# 0008. Design for agents that search and read source

Status: Accepted

## Decision

The first question for every Alunan design decision is what an agent can
learn by searching and reading the checked-in source. Prefer the design
that lets a reader find the relevant code and predict its behavior with
the fewest assumptions about other files, generated code or editor state.

## Why this comes first

An agent often starts an edit with a search and a few lines of context.
If a private helper can start writing to a file without a change to its
signature, a reader reviewing its callers can miss the new I/O. Requiring
[explicit effects](0007-explicit-effects.md) makes that change visible in
the diff and gives the reader a name to search for.

## How to compare designs

Give each candidate the same small program and the same question. Show
what a text search finds, which declarations the reader must follow and
where the answer still depends on the compiler or runtime. If another
constraint outweighs readability, record the cost and the reason in the ADR.

For example, can grep allocate while processing a match? Search for
`Alloc` to find declarations that mention allocation. A search for `scan`
also reveals [`needs Input, Stall, E`](0001-typed-effects.md). Follow the callback
at the call site to see whether `E` includes `Alloc`. A search for `Alloc`
alone would miss that connection.

The compiler checks the guarantee. The source should tell a reader where
to look for the evidence. Editor hints can shorten the search.

## Cross-file edits

Two readers found the private predicate behind `reportLine` and the
owner behind `FinishError.Both` using text search. Both also found
the implementation of `partition`. See [the prompts, searches and
scoring method](../research/pilot-baseline.md#finding-and-editing-code-across-imports).
