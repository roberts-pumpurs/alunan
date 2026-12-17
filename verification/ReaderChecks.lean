import MachineRoot
open Alunan.V3 Subject Subject.MachineView

namespace ReaderChecks

private def reads : List Event → Option (List Value)
  | [] => some []
  | .request site [.bytes [0]] :: .reply origin value :: rest => do
    guard (site = origin)
    guard (site.operation == "Input.read".toUTF8.data.toList.map UInt8.toNat)
    return value :: (← reads rest)
  | _ => none

private structure Pull where
  answer : Value
  ended : Value
  calls : Nat
  deriving DecidableEq

private def pull (edge : Edge) : Option Pull := do
  let .running next := edge.after | none
  let caller :: rest := edge.before.callers | none
  guard (rest.length == next.callers.length)
  let d ← program.lookup edge.before.active.function
  guard (d.result == .result .optionalByte .read)
  let ended ← edge.before.active.read (d.params.length - 1)
  return ⟨← next.active.read caller.dest, ended, (← reads next.trace).length⟩

private structure Observation where
  answer : Value
  ended : Value
  calls : Value
  replies : List Value
  pulls : List Pull
  deriving DecidableEq

private def outcome (mode : Nat) : Option Observation := do
  let (edges, .returned answer trace) ← machine 192 [.cell 0, .cell 0, .scalar .usize mode] [] | none
  let frame := (← edges.getLast?).before.active
  return ⟨answer, ← frame.read 0, ← frame.read 1, ← reads trace, edges.filterMap pull⟩

private def count (n : Nat) : Value := .ok (.scalar .usize n)
private def byte (n : Nat) : Value := .ok (.optionalByte (some n))
private def eof : Value := .ok (.optionalByte none)
private def cancelled : Value := .error (.read .Cancelled)

theorem latched : outcome 1 = some ⟨.ok (.scalar .bool 0), .cell 1, .cell 1, [count 0],
    [⟨eof, .cell 1, 1⟩, ⟨eof, .cell 1, 1⟩]⟩ := by decide +kernel

theorem zero : outcome 2 = some ⟨.ok (.scalar .bool 1), .cell 0, .cell 2, [count 1, count 1],
    [⟨byte 0, .cell 0, 1⟩, ⟨byte 0, .cell 0, 2⟩]⟩ := by decide +kernel

theorem high : outcome 3 = some ⟨.ok (.scalar .bool 0), .cell 0, .cell 2, [count 1, count 1],
    [⟨byte 255, .cell 0, 1⟩, ⟨byte 255, .cell 0, 2⟩]⟩ := by decide +kernel

theorem propagatesCancellation : outcome 0 = some ⟨cancelled, .cell 0, .cell 2, [count 1, cancelled],
    [⟨byte 255, .cell 0, 1⟩, ⟨cancelled, .cell 0, 2⟩]⟩ := by decide +kernel

end ReaderChecks
