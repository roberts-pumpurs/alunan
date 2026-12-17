import MachineRoot
open Alunan.V3 Subject Subject.MachineView

namespace ResetChecks

private def restored (edge : Edge) : Option (Value × Value) := do
  let caller :: rest := edge.before.callers | none
  let .running next := edge.after | none
  guard (next.callers.length == rest.length)
  let owner := program.root.locals.idxOf .cursor
  let slot := if rest.isEmpty then owner else 0
  guard (caller.frame.read slot).isNone
  guard (rest.all fun outer => (outer.frame.read owner).isNone)
  return (← next.active.read caller.dest, ← next.active.read slot)

private def outcome (start : Nat) (keep : Bool) (expected : Nat) :
    Option (Value × List (Value × Value)) := do
  let args := [Value.scalar .usize start, .scalar .bool keep.toNat, .scalar .usize expected]
  let (edges, .returned answer []) ← machine 96 args [] | none
  return (answer, edges.filterMap restored)

private def abc := [97, 98, 99]
private def second : Value := .optionalBytes (some [98, 99])

theorem kept : outcome 1 true 2 = some (.scalar .bool 1, [
    (second, .cursor abc 2), (second, .cursor abc 2)]) := by decide +kernel

theorem discarded : outcome 1 false 0 = some (.scalar .bool 1, [
    (second, .cursor abc 2), (.optionalBytes none, .cursor abc 0)]) := by decide +kernel

theorem exhausted : outcome 2 true 0 = some (.scalar .bool 1, [
    (.optionalBytes none, .cursor abc 2), (.optionalBytes none, .cursor abc 0)]) := by decide +kernel

end ResetChecks
