import MachineRoot

open Alunan.V3 Subject Subject.MachineView
namespace MachineChecks

private def input := [Value.bytes [97], .bytes [97], .scalar .bool 0]
private def edges := ((machine 128 input []).map Prod.fst).getD []

-- Equal payloads, different request sites. Keep the two replies in order.
private def observed := edges.flatMap Edge.events

theorem duplicate :
    (match observed with
    | [.request a xs, .reply b v, .request c ys, .reply d w] =>
      decide (a = b ∧ c = d ∧ a ≠ c ∧ xs = [.bytes [97]] ∧ xs = ys ∧ v = w)
    | _ => false) = true := by decide +kernel

theorem requestOrigins :
    (edges.all fun e => match e.events with
      | [.request s _] => decide (e.origin = (s.caller, s.block, s.offset))
      | _ => true) = true := by decide +kernel

theorem suspended :
    (match machine 1 input [] with
    | some ([_], .running _) => true
    | _ => false) = true := by decide +kernel

end MachineChecks
