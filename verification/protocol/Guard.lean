import Retry

open Retry Classical

abbrev Worker := Worker_IndT
abbrev Phase := Phase_IndT
abbrev Key := Key_IndT
abbrev Config := Theory Worker Phase Key
abbrev Abstract := Retry.State (FieldAbstractType Worker Phase Key)

def start : Abstract := {
  attempts := 0, leased := false, expired := false, intent := .Absent
  paid := false, exhausted := false, crashed := false, lost := false
  phase := fun _ => .Idle, ticket := fun _ => 0, captured := fun _ => .Absent
  request := fun _ => .Absent, reply := fun _ => false, receipt := fun _ => false, commits := 0
}

def held : Abstract := {
  start with attempts := 1, leased := true
             phase := fun w => if w = .First then .Held else .Idle
             ticket := fun w => if w = .First then 1 else 0
}

noncomputable def direct :=
  Retry.NextTr Config Abstract Worker Phase Key (FieldAbstractType Worker Phase Key)

theorem firstAcquires (th : Config) : direct th start (.Acquire .First) held := by
  refine ⟨rfl, rfl, ?_, Or.inl rfl, ?_⟩
  · exact (by decide : (0 : Fin 3) < 2)
  · apply Retry.State.ext <;> first | rfl | (funext w; cases w <;> rfl)

theorem secondBlocked (th : Config) (s : Abstract) : ¬direct th held (.Acquire .Second) s := by
  intro h
  rcases h.2.2.2.1 with h | h <;> contradiction

#print axioms firstAcquires
#print axioms secondBlocked
