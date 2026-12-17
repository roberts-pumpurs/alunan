import ReportAction
import DuplicateRoot

open Alunan.V3 ReportAction Subject

namespace Duplicate

private def args := [Value.bytes [97], .bytes [97], .scalar .bool 0]
private def start := (program.entry args []).get (by decide +kernel)

-- The return value still agrees with the model on an exact match.
theorem sameAnswer :
    ∃ events, program.run 128 args = some (.returned (Action.accepted [97]).result events) ∧
      requestCount events = 2 := by
  refine ⟨(explore program 128 (.running start)).history, ?_, ?_⟩ <;> decide +kernel

theorem violates : ¬ refines program := by
  intro sim
  have bound := transfer sim [97] [97] false start (by rfl) (by rfl) (by rfl)
    _ (explore_steps program 128 _)
  have count : requestCount (explore program 128 (.running start)).history = 2 := by decide +kernel
  rw [count] at bound
  contradiction

end Duplicate
