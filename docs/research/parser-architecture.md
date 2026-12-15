# Who decides where an Alunan statement ends?

Can an agent tell which call a `?` belongs to by reading one line of
[grep](../../examples/grep.alu)?

```sh
rg -n 'Output\.line|\?' examples/grep.alu
rg -n 'is_ascii_whitespace|fn arguments|fn expr' src/adr_0036_compiler_architecture/parse.rs
rg -n 'Line:|Postfix:|questions' docs/research/parser/src/pilot.lalrpop
```

All six operators in grep follow a closing parenthesis on the same line.
The [compiler](../../src/adr_0036_compiler_architecture/parse.rs) discards
line breaks before it parses expressions. The [LALRPOP experiment](parser/src/pilot.lalrpop)
uses line breaks to separate statements, as the [earlier Lark grammar](complexity/pilot.lark)
does. That choice changes both the accepted programs and the errors a reader sees.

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

## What the experiment found

Run these commands from the repository root.

```sh
cargo test --locked --manifest-path docs/research/parser/Cargo.toml
uv run --script docs/research/complexity/audit.py
```

The [four Rust tests](parser/tests/pilot.rs) use [LALRPOP 0.23.2](parser/Cargo.toml).
The generator uses [LR(1) by default](https://github.com/lalrpop/lalrpop).
It builds tables that choose an action from the parser state and the next
token. The [build script](parser/build.rs) runs only in the research crate.

The generated parser accepted both [the matcher](../../examples/line.alu)
and the full draft. It recorded the names of all six top-level functions
in grep and the exact byte ranges of all six `?` operators. The last
operand spans `Output.line(line)`, including the call. The probe records
events only. It does not construct the compiler's tree, check effects or
execute grep. No speed comparison would be fair yet.

### Damage two lines and keep the next function

Replace `Output.line(line)?` in the matcher with these lines.

```alunan
let n =
Output.line(line?
```

The current `alunan check` continued the initializer on the next line.
It reported one missing comma at the following `Ok(true)`. The generated
parser reported two errors, one at each newline, and still found
`matches`. Its first error listed 15 possible tokens. A reader needs a
shorter message such as "expected a value after `=`".

We supplied the [recovery rule](https://lalrpop.github.io/lalrpop/tutorial/008_error_recovery.html)
in `Line`. LALRPOP returned success **and** recorded errors. The driver
has to inspect both. Replacing `?` with `@` stopped the built-in lexer
before that rule could help.

| Edit to the matcher | Current compiler | Experiment |
| --- | --- | --- |
| Put `?` on a line by itself after `Output.line(line)` | Accepts | Error at `?` |
| Put `Output.line(line)? Ok(true)` on one line | Accepts | Error at `Ok` |
| Keep the original line breaks | Accepts | Accepts |

The separator rule explains the difference. Either parser could implement
either policy. [Go](https://go.dev/ref/spec#Semicolons) uses the last
token on a line to decide when to insert a separator. Alunan also has
multiline signatures. The experiment explicitly permits a break before
`->` and `needs`. Multiline argument lists still need a rule.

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

[The parser proposal](../adr/0062-parser-architecture.md) describes the
checks required before replacing the current parser.
