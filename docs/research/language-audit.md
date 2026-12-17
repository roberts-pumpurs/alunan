# Wave 8 language audit

The parser repeated the comma rule for enum variants and match arms.
[ADR 1001](../adr/1001-language-audit.md) consolidates the shared rule.
The 91 enum declarations and 206 matches in this search need no edits.

The largest deletion in the original audit replaced `componentEnd` and
its three calls with `fieldEnd`, saving seven lines and 193 bytes.
[Search filters](../../examples/search-filters/src/glob.alu) now import
`fieldEnd` from the [byte_fields package](../adr/1105-byte-fields.md).
The extra import leaves the shipped version six lines and 176 bytes
shorter. The script now skips that edit and checks the five remaining
packages.

## Reproduce the audit

Run these commands at the repository root with Python 3 and a native
C toolchain. Set `A` to an existing Alunan executable. The scripts use
private home and temporary directories and delete their copies on exit.

```sh
A="$PWD/target/debug/alunan"
python3 -B scripts/language-audit/callers.py "$A"
python3 -B scripts/language-audit/compiler.py "$A"
python3 -B scripts/language-audit/scheduler.py "$A"
```

The tables below record the original audit. To reproduce them, use the
scripts from `ef229816`, before the package migration, with its compiler.
The reference run used source revision
`6020f7282f9d5670e911aedf73e2cce31a135273` and its debug compiler with
SHA256 `e612b883aaa853919156a233148fe964afbb42c31b209ab14e702a96c25dc376`.
Each script runs serially. The counts measure source edits and outcomes.
They say nothing about elapsed repair time or agent performance.

[The caller script](../../scripts/language-audit/callers.py) lists the
files, line numbers and columns for each pattern. The original run covered 98 Alunan
files in sorted order, 7,788 physical lines including blanks. The file
set includes the six applications, related packages, two standalone
search programs and the store reader. See `FAMILIES` and `census` for
the exact set. One site means one pattern match on a line. A site can
match several patterns. Multiline spellings can escape the search.
Counts do not establish why someone wrote the code.

## Rank caller edits by reach and repair cost

The table ranks patterns by matches changed, then by net lines removed.
The caller script prints diffs without context so a reviewer can check
the expressions and imports in each hunk.

| Changed | Found | Edit and boundary |
| ---: | ---: | --- |
| 9 | 21 | Shorten identical local and field names in [fetch](../../examples/fetch/src/lib.alu#L124) and the [HTTP codec](../../examples/http-codec/src/head.alu#L150). Keep explicit moves and renames. |
| 8 | 8 | Use [fieldEnd and splitField](../../examples/byte-fields/src/lib.alu) for four offset calculations and four prefix slices. Both stop at the delimiter or the end. |
| 4 | 11 | Read [task entry bounds](../../examples/task-command/src/lib.alu#L19) directly. Remove four locals and keep the same checks before slicing. |
| 4 | 12 | Change four final `copy` operations to `move` in [ordered bytes](../../examples/ordered-bytes/src/lib.alu#L64). This saves zero bytes of source. The append at line 70 still needs the entry later. |
| 1 | 7 | Delete the private `componentEnd` loop. Its three callers already establish the start bound. The other six private names ending in `End` are search hits only. |
| 1 | 1 | Construct [Route.Edit](../../examples/issue-api/src/routes.alu#L68) directly after the version and field checks. The temporary has no other use. |
| 0 | 35 | Leave `copyBytes` calls alone. For example, [issue JSON](../../examples/issue-api/src/json.alu#L28) stages output so a short destination stays untouched. |

Each package runs once before and once after all its edits, in the order
below. Tests in different packages use the original dependencies. The
five test commands returned identical output on both sides, with 84
passing test results per side. The [ordered collection caller](../../examples/ordered-bytes/tests/caller/src/main.alu)
also checked allocation failure, replacement, deletion and reuse.
Using the borrowed items again after the write failed on both sides with
`exclusive access would invalidate borrowed items`.

| Package | Diff hunks | Lines before / after | Bytes saved | Checks per side |
| --- | ---: | ---: | ---: | --- |
| fetch | 8 | 414 / 414 | 47 | 11 |
| http-codec | 8 | 358 / 358 | 56 | 27 |
| issue-api | 1 | 70 / 69 | 26 | 20 |
| ordered-bytes | 4 | 98 / 98 | 0 | One executable |
| search-filters | 5 | 89 / 82 | 193 | 18 |
| task-command | 4 | 72 / 68 | 68 | 8 |

The eight edited files total 42,034 bytes before and 41,644 after.
The 30 hunks remove 44 lines and add 32. The tests do not cover every
changed binary path, a live network or a combined application migration.

## Compare the rules

The ranking uses the number of sites that share a rule, then the
number of required migration edits. The comma rule covers 297 sites and
requires zero edits. Removing the inner return-borrow spelling reaches
no application site in this search and needs three test edits. Replacing
explicit error conversions would change which errors callers handle.

[The compiler script](../../scripts/language-audit/compiler.py) runs 18
accepted programs and 18 rejected mutations. Each case runs `check`,
`check --json`, `build` and `run`. The script executes each successful
native build and compares the generated C for the four header cases.
It runs `fmt` last. For each rejection it checks the reason and requires
identical terminal diagnostics across `check`, `build` and `run`.
It round-trips 28 primary and related byte ranges through the
[editor mapper](../../editors/diagnostics.py). It does not launch Vim or Lean.

* **Comma lists.** The [header](../../examples/issue-http/src/header.alu#L4)
  has no final comma on `Status` and one on the last match arm. All four
  combinations produced identical C and the exact 201 and 400 headers in
  order in both engines. The formatter kept the final commas. A missing
  separator and a doubled comma each cost one token to repair. Both
  stopped formatting before a write. Empty lists reached the checker,
  which required a variant or named the first missing arm. Removing
  `Stdout` or moving the result twice also failed.
* **Field shorthand.** The 21 repeated names include
  [`Session { phase: phase }`](../../examples/websocket/src/frames.alu#L409).
  Its short form needs a comma to distinguish a constructor from a
  block ending in `phase`. [ADR 0228](../adr/0228-syntax-conveniences.md)
  keeps both forms. The [checker](../../src/adr_0036_compiler_architecture/lower.rs#L1616)
  uses `FieldLocal` to reject a bare `None` and suggest an explicit
  move for an owner. Treating every bare field as an ordinary name
  would lose that distinction.
* **Return borrows.** Twelve single-line generic returns use outer
  `from`, including [Pieces.next](../../examples/search/src/scanner.alu#L124).
  None use inner `from`. The [parser](../../src/adr_0062_parser_architecture/grammar.lalrpop#L85)
  accepts both for a single type argument. Both pass a source list to
  [permission checking](../../src/adr_0024_permission_aliases.rs#L150).
  Both preserved output and rejected the same loan conflict. Retiring
  inner `from` would break [mixed fields](../../tests/programs/mixed-fields.alu#L10),
  [permission aliases](../../tests/programs/permission-aliases.alu#L7) and
  [an incremental test](../../tests/incremental.rs#L1271), one line each.
  [ADR 0024](../adr/0024-permission-aliases.md) also uses that spelling.
  Keep both for now. Combining a named lifetime and `from` fails.
* **Error propagation.** Six single-line `formatInto` calls bind success
  with `let Ok` and choose an error in `else`. Adding `?` in
  [CSV](../../examples/document-records/src/csv.alu#L20) forwards the error
  before the pattern can match. Delete that token. Replacing the whole
  [JSON binding](../../examples/issue-api/src/json.alu#L58) with `?`
  cannot convert `Full` to `JsonError`. Restore the explicit conversion.
  In [fetch](../../examples/fetch/src/main.alu#L60), a match distinguishes
  cancellation, timeout and other read errors. A single fallback would
  erase those distinctions.

## Trace loans and failed bounds

[The scheduler script](../../scripts/language-audit/scheduler.py) checks
the locked task graph through its executable caller. The source search
found 18 full views written as `&x[0..x.len()]`. Seventeen occur in call
arguments. [The issue tracker](../../examples/issues/src/main.alu#L58)
binds the other one to a local. These views borrow bytes.

At [claim](../../examples/task-graph/src/schedule.alu#L39), shortening
the view to `&state` already puts it in a direct argument. At the baseline, the diagnostic
asked for a direct call argument. The compiler now suggests the full
slice for a byte array or passing an existing `Bytes` view without `&`. The [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop#L486)
produces `Shared` for the short form. The [argument checker](../../src/adr_0036_compiler_architecture/lower.rs#L2539)
expects `Slice` for `Bytes`. Restoring `[0..state.len()]` repairs this
one caller. The audit does not assume all 18 sites need that repair.

The other mutations separate a live loan from an invalid range.

| Mutation | What the tools report | Repair |
| --- | --- | --- |
| Save the view and write `state[task]` before `ready` | The [loan checker](../../src/adr_0060_loan_analysis.rs#L90) marks the write, `&state[0..state.len()]` and the call that still needs it. The audit originally missed the owner. [ADR 1002](../adr/1002-loan-origins.md) adds the `state` parameter in `claim`. Follow [storage at line 57](../../examples/task-graph/tests/caller/src/main.alu#L57) through `step` at line 80 and `claim` at line 46. | Delete the inserted write. |
| Extend the end to `state.len() + 1` | The range and sum each fail. The end must fit `usize` and stay within the slice. | Delete `+ 1`. |
| Overwrite [data](../../tests/programs/permission-aliases.alu#L20) at index 2 | The loan starts at line 23. The write conflicts at 27. The last use is `move hit` at 28. Read line 29 for the payload use. With CRLF and `é🌊`, terminal line 27 column 21, JSON bytes `[782,789)` and editor position `26:21` identify the same write. | Change the index back to 0. |
| Drop the [task status guard](../../examples/tasks/src/lib.alu#L251) | The compiler marks `toInt(status)` alone. It lacks the fact that the status fits `Int`. | Restore the expression that maps values above 255 to 2. |
| Pass one byte to [readShort](../../examples/store-log/src/decode.alu#L17) | The compiler marks the argument and the declaration requiring two bytes. | Restore the second byte. |
| Weaken the [version guard](../../examples/websocket/src/handshake.alu#L49) | The compiler marks `value[2]` at line 51. A two-byte value can now reach that read. The diagnostic omits the guard. | Replace 2 with 3 in the guard. |

All three scheduler mutations failed in `check`, `build` and `run`. Restoring
the source passed a three-task chain and a failed prerequisite history.
These are compiler obligations. A failed external proof follows the
[separate proof reporting path](../adr/0700-check-diagnostics.md).

## Boundaries that still matter

* [The planner](../../examples/task-index/src/lib.alu#L63) supplies element
  and allocator types for empty sequences. [Generic fold](../adr/0301-copy-record-slices.md)
  infers the element type from the slice parameter and requires
  `Copy`. The callers give no evidence for a new associated type rule.
* [Task preview](../../examples/tasks/src/bin/compare.alu#L16) captures
  `argv` with `bind`. [The callback](../../examples/tasks/src/lib.alu#L61)
  carries its effects through `E: NoRaise`. [Search](../../examples/search/src/scanner.alu#L101)
  pulls one borrowed piece at a time. Its empty final piece lets
  `assemble` flush an unfinished line. Removing that step changes EOF.
* [Issue API exports](../../examples/issue-api/src/lib.alu) expose the
  JSON entry points and keep the writer private. [Store policy](../../examples/store/src/bin/policy/mod.alu#L3)
  names the file with a constant. Neither requires broader visibility
  or a new compile-time expression.

The audit covers the shipped source and disposable mutations only.
It does not establish a language ranking or complete Wave 8.
