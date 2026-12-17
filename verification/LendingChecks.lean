import MachineRoot
open Alunan.V3 Subject Subject.MachineView

namespace LendingChecks

private def scan (data : List Nat) (expected : Nat) :=
  machine 192 [.bytes data, .scalar .usize expected] []

private def pull (owner : Nat) (edge : Edge) : Option (Value × Value) := do
  let [caller] := edge.before.callers | none
  let .running next := edge.after | none
  guard next.callers.isEmpty
  guard (caller.frame.read owner).isNone
  return (← next.active.read caller.dest, ← next.active.read owner)

private def outcome (data : List Nat) (expected : Nat) :
    Option (Value × List (Value × Value)) := do
  let (edges, .returned answer []) ← scan data expected | none
  let owner := program.root.locals.idxOf .cursor
  return (answer, edges.filterMap (pull owner))

private def abc := [97, 98, 99]
private def abd := [97, 98, 100]

theorem empty : outcome [] 0 = some (.scalar .bool 1, [
    (.optionalBytes none, .cursor [] 0)]) := by decide +kernel

theorem single : outcome [97] 0 = some (.scalar .bool 1, [
    (.optionalBytes none, .cursor [97] 0)]) := by decide +kernel

private def overlap : List (Value × Value) := [
  (.optionalBytes (some [97, 98]), .cursor abc 1),
  (.optionalBytes (some [98, 99]), .cursor abc 2),
  (.optionalBytes none, .cursor abc 2)]

theorem accepted : outcome abc 2 = some (.scalar .bool 1, overlap) := by decide +kernel

theorem wrongOffset : outcome abc 1 = some (.scalar .bool 0, overlap) := by decide +kernel

theorem mismatch : outcome abd 2 = some (.scalar .bool 0, [
    (.optionalBytes (some [97, 98]), .cursor abd 1),
    (.optionalBytes (some [98, 100]), .cursor abd 2)]) := by decide +kernel

end LendingChecks
