import Subject
open Alunan.V3 Subject Subject.MachineView

-- Record entry into each helper from the root, in order. The empty
-- input and the zero byte give the same answer via different paths.
private def calls (data : List Nat) :=
  ((machine 128 [.bytes data] []).map Prod.fst).getD [] |>.filterMap fun edge =>
    match edge.after with
    | .running m =>
      if edge.before.active.function == 0 && m.active.function != 0 then
        some m.active.function
      else none
    | _ => none

example : calls [] = [1] := by decide +kernel
example : calls [0] = [1, 2] := by decide +kernel
example : calls [7] = [1, 2] := by decide +kernel
