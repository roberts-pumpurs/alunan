import MachineRoot
open Alunan.V3 Subject Subject.MachineView

namespace CallerChecks

set_option maxRecDepth 8192

private def atPause (args : Value) (tail : Nat) (edge : Edge) : Option (Value × Value) := do
  let [caller] := edge.before.callers | none
  let .running next := edge.after | none
  guard next.callers.isEmpty
  let .scalar .unit 0 ← next.active.read caller.dest | none
  guard (caller.frame.read 0 == some args && next.active.read 0 == some args)
  return (← caller.frame.read tail, ← next.active.read tail)

private def outcome (argv : List (List Nat)) : Option (Value × List (Value × Value)) := do
  let slices := (program.root.blocks.flatMap Block.code).filterMap fun i =>
    match i.op with
    | .slice .. => some i.dest
    | _ => none
  let [tail] := slices | none
  let args := Value.arguments argv
  let (edges, .returned status []) ← machine 512 [args] [] | none
  return (status, edges.filterMap (atPause args tail))

theorem empty : program.run 512 [.arguments []] =
    some (.returned (.signed 0) []) := by decide +kernel

theorem noExtras : program.run 512 [.arguments [[112]]] =
    some (.returned (.signed 0) []) := by decide +kernel

theorem supplied : outcome [[112], [], [97, 98]] =
    some (.signed 0, [(.bytes [98], .bytes [98])]) := by decide +kernel

example : program.run 0 [] = none := by decide +kernel
example : program.run 0 [.bytes []] = none := by decide +kernel
example : program.run 0 [.arguments [[112], [256]]] = none := by decide +kernel

end CallerChecks
