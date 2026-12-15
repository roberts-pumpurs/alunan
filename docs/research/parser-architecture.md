# Who decides where an Alunan statement ends?

[ADR 0062](../adr/0062-parser-architecture.md) adopts semicolons and a
[generated parser](../../src/adr_0062_parser_architecture/grammar.lalrpop).
Search for `Item` and `Block` to see which expressions need a terminator.
The [original probe](parser/src/pilot.lalrpop) and [Lark audit](complexity/pilot.lark)
use the [earlier newline draft](complexity/grep-before-semicolons.txt)
so the experiments below remain reproducible.

## Cost of switching parsers

I compared the handwritten compiler at `3405f9a` with the first generated
version on Apple silicon with Rust 1.96.1. Each read its own version of
[the matcher](../../examples/line.alu). The two functions differed only
in semicolons. The dumps matched on resolved signatures, typed instructions,
source excerpts for the instructions and block exits. Absolute byte offsets
shifted as expected.

| Measurement | Handwritten | Generated |
| --- | ---: | ---: |
| Clean debug build including Z3, one run each | 113.5 s | 114.8 s |
| Debug rebuild after editing the parser or grammar | 284 ms | 544 ms |
| Lex, parse and resolve the two signatures, debug | 32.2 µs | 94.6 µs |
| Same work with the Alunan crate at optimization level 3 | 3.0 µs | 10.3 µs |

For each clean build I used a fresh target directory and Cargo directly.
The rebuild numbers are medians of five comment edits after a warmup.
For parsing I timed five batches of 5,000 in-memory calls with
`std::hint::black_box` and report the median per file. These measurements
exclude the solver and file reads. The optimized test changed only the
Alunan crate's optimization level. One file cannot predict a project build.
The generated version also separates signature resolution and collects
multiple errors, so the timings include those changes.

## What other compilers generate

| Project | Where to look for syntax | Consequence for Alunan |
| --- | --- | --- |
| [Rust](https://rustc-dev-guide.rust-lang.org/overview.html#lexing-and-parsing) | Recursive descent functions build the syntax tree. They recognize some invalid forms to diagnose them and continue. | A handwritten parser can recover too. Our first one stops at the first error. |
| [Zig](https://ziglang.org/documentation/master/#Grammar) | The reference publishes a grammar designed for a handwritten parser that looks ahead a bounded number of tokens. | A readable grammar and the implementation can live separately. Then we have to detect disagreements. |
| [CPython](https://peps.python.org/pep-0617/) | A generator reads an ordered grammar. Earlier alternatives take precedence. Python [derives the reference grammar](https://docs.python.org/3/reference/grammar.html) from it and retries failed parses with extra error rules. | We can publish the rules we build with. The order of alternatives can decide what a program means. |
| [Solang](https://github.com/hyperledger-solang/solang/blob/main/solang-parser/src/solidity.lalrpop) | The Solidity compiler pairs LALRPOP rules with a Rust lexer, source locations and explicit recovery actions. | We can generate the parser while keeping control over tokens and diagnostic spans. |
| [Lean](https://lean-lang.org/doc/reference/latest/Elaboration-and-Compilation/) | Declarations can extend parsing rules. If two longest parses tie, later elaboration can resolve the choice. | An agent may have to read imports and open namespaces to interpret one line. Keep Alunan's grammar fixed across files. |

### What an editor needs

[SwiftParser](https://github.com/swiftlang/swift-syntax/blob/main/Sources/SwiftParser/SwiftParser.docc/SwiftParser.md)
keeps unexpected text and records missing tokens. A separate pass diagnoses
them. A tool can reproduce even a broken file byte for byte.
[rust-analyzer](https://rust-analyzer.github.io/blog/2020/10/24/introducing-ungrammar.html)
uses a handwritten parser and generates accessors for syntax trees from
Ungrammar. A tree description alone cannot decide which source files are valid.

[Tree-sitter](https://tree-sitter.github.io/tree-sitter/using-parsers/3-advanced-parsing.html)
can reuse a tree after an edit. Its [error and missing nodes](https://tree-sitter.github.io/tree-sitter/using-parsers/queries/1-syntax.html#special-nodes)
matter when checking whether a parse succeeded. A future editor grammar
would need the same valid and invalid examples as the compiler.
[ADR 0037](../adr/0037-incremental-compilation.md) starts with reparsing an
edited file and reusing checks per function.

## Original newline experiment

Run these commands from the repository root.

```sh
cargo test --locked --manifest-path docs/research/parser/Cargo.toml
uv run --script docs/research/complexity/audit.py
```

The [four Rust tests](parser/tests/pilot.rs) use [LALRPOP 0.23.2](parser/Cargo.toml).
The generator uses [LR(1) by default](https://github.com/lalrpop/lalrpop).
It builds tables that choose an action from the parser state and the next
token. The [build script](parser/build.rs) runs only in the research crate.

The prototype accepted both the last two functions and the entire draft.
It recorded the names of all six top-level functions
in grep and the exact byte ranges of all six `?` operators. The last
operand spans `Output.line(line)`, including the call. The probe records
events only. It does not construct the compiler's tree, check effects or
execute grep. The measurements above use the production implementation.

### Damage two lines and keep the next function

Replace `Output.line(line)?` in the matcher with these lines.

```alunan
let n =
Output.line(line?
```

The handwritten `alunan check` continued the initializer on the next line.
It reported one missing comma at the following `Ok(true)`. The generated
parser reported two errors, one at each newline, and still found
`matches`. Its first error listed 15 possible tokens. A reader needs a
shorter message such as "expected a value after `=`".

We supplied the [recovery rule](https://lalrpop.github.io/lalrpop/tutorial/008_error_recovery.html)
in `Line`. LALRPOP returned success **and** recorded errors. The driver
has to inspect both. Replacing `?` with `@` stopped the built-in lexer
before that rule could help.

| Edit to the matcher | Handwritten compiler | Newline experiment |
| --- | --- | --- |
| Put `?` on a line by itself after `Output.line(line)` | Accepts | Error at `?` |
| Put `Output.line(line)? Ok(true)` on one line | Accepts | Error at `Ok` |
| Keep the original line breaks | Accepts | Accepts |

The separator rule explains the difference. Either parser could implement
either policy. [Go](https://go.dev/ref/spec#Semicolons) uses the last
token on a line to decide when to insert a separator. Alunan also has
multiline signatures. The experiment explicitly permits a break before
`->` and `needs`. The production grammar allows line breaks inside argument lists.

### Which syntax changes fail during generation?

I made each edit separately to the [probe grammar](parser/src/pilot.lalrpop)
and rebuilt it. The checked-in version contains the original rules.

| Edit | Result |
| --- | --- |
| Add `ID "<" List<ID> ">" "(" Expr ")"` to `Atom` | Conflict at the generic call syntax. |
| Insert `"::"` after `ID` in that alternative | Parser generation succeeded. |
| Let a refinement use `Ty` in place of `Base` before the bar | Conflict at `\|`. The parser could continue a union or start a predicate. |
| Replace the block contents with `Stmt*` and remove `Line` | Conflict at `(`. It could start the next statement or call the previous expression. |

A conflict tells us the generator cannot decide with these rules.
The [Lark audit](../complexity-audit.md#what-the-formal-checks-found)
found two actual readings of `send(f<T,U>(x))` and only one for its
inline union example. The two cases need different design work.
