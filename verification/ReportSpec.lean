import Alunan
open Alunan.V3

namespace Report

private def matcher := Boundary.function ("matches".toList.map Char.toNat)
private def output := Boundary.operation ("Output.line".toList.map Char.toNat)

private def answer : Option WriteError → Value
  | none => .ok (.scalar .unit 0)
  | some e => .error (.write e)

private def expected (line pattern : List Nat) (hit : Bool) (reply : Option WriteError) : State :=
  let check := Event.assumed matcher [.bytes line, .bytes pattern] (.scalar .bool (if hit then 1 else 0))
  let write := Event.assumed output [.bytes line] (answer reply)
  if !hit then .returned (.ok (.scalar .bool 0)) [check]
  else match reply with
  | none => .returned (.ok (.scalar .bool 1)) [check, write]
  | some e => .returned (.error (.write e)) [check, write]

-- Both the Boolean match and the output reply are parameters of this claim.
def contract (program : Program) : Prop :=
  ∀ (line pattern : List Nat) (hit : Bool) (reply : Option WriteError)
    (_hl : (Value.bytes line).valid program.bits .bytes = true)
    (_hp : (Value.bytes pattern).valid program.bits .bytes = true),
    program.run 7 [.bytes line, .bytes pattern]
      [.scalar .bool (if hit then 1 else 0), answer reply] =
      some (expected line pattern hit reply)

end Report
