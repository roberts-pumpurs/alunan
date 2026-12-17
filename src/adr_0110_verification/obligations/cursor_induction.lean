inductive Scan : State → Prop where
  | finish {{v}} (h : v.valid program.bits program.root.result) : Scan (.returned v [])
  | resume (steps : Nat) {{s}} (h : advances steps s none)
      (tail : Scan (explore program steps s)) : Scan s

theorem Scan.finite {{s}} (h : Scan s) :
    ∃ v, Steps program s (.returned v []) ∧ v.valid program.bits program.root.result := by
  induction h with
  | finish h => exact ⟨_, .refl _, h⟩
  | resume steps _ _ ih =>
    obtain ⟨v, path, valid⟩ := ih
    exact ⟨v, (explore_steps program steps _).trans path, valid⟩

theorem loop (n : Nat) (z : Nat) (hz : z < 2)
    ({other} : Option Value) :
    Scan (.running ⟨⟨0, {header}, 0, [{slots}]⟩, [], [], []⟩) := by
  induction n generalizing z {other} with
  | zero =>
    apply Scan.resume {exit}
    · cbv
    · cbv
      apply Scan.finish
      exact decide_eq_true hz
  | succ n ih =>
    cases n <;> apply Scan.resume {cycle}
    all_goals cbv
    all_goals first | apply ih <;> decide | simp [decreases]

theorem scan (x : Nat) : Scan (start x) := by
  match x with
  | 0 | 1 => exact Scan.resume {exit} rfl (.finish (v := .ok (.scalar .bool 0)) rfl)
  | n+2 =>
    apply Scan.resume {prefix}
    · cbv
      simp [decreases]
    · cbv
      apply loop
      decide
