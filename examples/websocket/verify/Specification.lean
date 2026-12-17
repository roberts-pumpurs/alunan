import Alunan
open Alunan.V3

-- Every representable header value with at least four bytes fails the syntax check.
def Specification.rejectLongVersion (p : Program) : Prop :=
  ∀ (a b c d : Nat) (rest : List Nat),
    (Value.bytes (a :: b :: c :: d :: rest)).valid p.bits .bytes = true →
    p.run 10 [.bytes (a :: b :: c :: d :: rest)] = some (.returned (.scalar .bool 0) [])
