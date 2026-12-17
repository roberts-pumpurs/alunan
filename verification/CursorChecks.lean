import MachineRoot
open Alunan.V3 Subject Subject.MachineView

namespace CursorChecks

private def name (s : String) := s.toUTF8.data.toList.map UInt8.toNat
private def broken : Value := .error (.variant (name "Fault") [name "Broken"] 0)

private def scan (left : Nat) := machine 128 [.cell left] []

private def outcome (left : Nat) : Option (Value × Value) := do
  let (edges, .returned result []) ← scan left | none
  let last ← edges.getLast?
  return (result, ← last.before.active.read 0)

theorem exhausted : outcome 0 = some (.ok (.scalar .bool 0), .cell 0) := by decide +kernel
theorem zero : outcome 1 = some (.ok (.scalar .bool 0), .cell 0) := by decide +kernel
theorem accepted : outcome 2 = some (.ok (.scalar .bool 1), .cell 0) := by decide +kernel
theorem failed : outcome 3 = some (broken, .cell 3) := by decide +kernel

private def replies (left : Nat) := ((scan left).map Prod.fst).getD [] |>.filterMap fun edge => do
  let [caller] := edge.before.callers | none
  let .running next := edge.after | none
  guard next.callers.isEmpty
  guard (caller.frame.read 0).isNone
  return (← next.active.read caller.dest, ← next.active.read 0)

theorem progress : replies 2 = [
    (.ok (.optionalByte (some 255)), .cell 1),
    (.ok (.optionalByte (some 0)), .cell 0),
    (.ok (.optionalByte none), .cell 0)] := by decide +kernel

private def moved (edge : Edge) : Option (Option Value × Option Value × Option Value) := do
  let f := edge.before.active
  let d ← program.lookup f.function
  let block ← d.blocks[f.block]?
  let ⟨dest, .take src⟩ ← block.code[f.offset]? | none
  let .running next := edge.after | none
  return (f.read src, next.active.read src, next.active.read dest)

theorem consumed :
    (((scan 2).map Prod.fst).getD []).filterMap moved =
      [(some (.optionalByte (some 255)), none, some (.optionalByte (some 255)))] := by
  decide +kernel

end CursorChecks
