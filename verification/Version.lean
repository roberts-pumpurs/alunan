import Subject
open Alunan.V1 Subject

-- Every representable header value with at least four bytes fails the syntax check.
theorem rejectLongVersion (a b c d : Nat) (rest : List Nat)
    (valid : (Value.bytes (a :: b :: c :: d :: rest)).valid program.bits .bytes = true) :
    program.run 10 [.bytes (a :: b :: c :: d :: rest)] = some (.returned (.scalar .bool 0)) := by
  have params : program.params = [.bytes] := rfl
  simp [Program.run, checked, Program.entry, params, valid, guard]
  rfl

#print axioms rejectLongVersion
