import FalseRoot
import MatchModel
open Alunan.V3 Subject

-- This implication holds vacuously for a matcher that always returns false.
theorem forwardOnly (line pat : List Nat)
    (hl : Occurrence.valid program line) (hp : Occurrence.valid program pat)
    (hit : program.run 2 [.bytes line, .bytes pat] =
      some (.returned (.scalar .bool 1) [])) : Occurrence.contains line pat := by
  have params : program.root.params = [.bytes, .bytes] := rfl
  unfold Occurrence.valid at hl hp
  simp [Program.run, checked, Program.entry, params, hl, hp, guard] at hit
  cbv at hit
  cases hit

theorem disagrees : ¬ MatchModel.agreesWith program 0 := by
  rintro ⟨body, lookup, run⟩
  have root : body = program.root := (Option.some.inj lookup).symm
  subst body
  obtain ⟨_, remaining, _⟩ := run [97] [97] (by rfl) (by rfl)
  have impossible := remaining _ (explore_steps program 2 _)
  cbv at impossible
  cases impossible
