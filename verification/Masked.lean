import ReportAction
import MaskedRoot

open Alunan.V3 ReportAction Occurrence Subject

namespace Masked

private def args := [Value.bytes [97], .bytes [97], .scalar .bool 0]
private def start := (program.entry args []).get (by decide +kernel)

-- The request and final answer are unchanged. Only the handler reply differs.
private def events : List Event :=
  [.request (site false) [.bytes [97]], .reply (site false) (.error (.write .BrokenPipe))]

theorem sameAnswer :
    program.run 128 args = some (.returned (Action.accepted [97]).result events) := by
  decide +kernel

theorem violates : ¬ refines program := by
  intro sim
  obtain ⟨m, entry, _, _, _, legal, _⟩ :=
    sim.2.2 [97] [97] false (by rfl) (by rfl)
  have init : program.entry args [] = some start := by rfl
  have eq : m = start := Option.some.inj (entry.symm.trans init)
  subst m
  have ran : explore program 128 (.running start) =
      .returned (Action.accepted [97]).result events := by decide +kernel
  have allowed := legal _ (Steps.of_explore ran)
  have wrong : events ≠ (select [97] [97] false).events := by decide +kernel
  exact wrong allowed.2

end Masked
