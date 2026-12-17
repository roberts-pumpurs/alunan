import MachineRoot
open Alunan.V3 Subject

namespace LoanChecks

-- observe lends both slots to forward, which reverses their order for store.
theorem exclusive :
    (match machine 4 [.scalar .u8 91] [] with
    | some (_, .running ⟨active, [middle, root], _, _⟩) =>
      decide (active.read 0 = some (.bytes [2, 2]) ∧ active.read 1 = some (.bytes [1, 1]) ∧
        middle.frame.read 0 = none ∧ middle.frame.read 1 = none ∧
        root.frame.read 1 = none ∧ root.frame.read 2 = none)
    | _ => false) = true := by decide +kernel

theorem restored (byte : Nat) (fits : byte < 256) :
    program.run 48 [.scalar .u8 byte] = some (.returned (.scalar .u8 byte) []) := by
  have valid : (Value.scalar .u8 byte).valid 64 .u8 := by
    simp [Value.valid, Ty.limit, fits]
    rfl
  unfold Program.run
  rw [checked]
  simp only [Program.entry, program, List.length_cons, List.length_nil, List.zip_cons_cons,
    List.zip_nil_left, List.all_cons, List.all_nil, valid]
  cbv

end LoanChecks
