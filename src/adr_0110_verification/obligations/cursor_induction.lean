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

attribute [local cbv_opaque] Nat.ble Nat.beq
theorem nonzero (n : Nat) : Nat.beq n.succ 0 = false := rfl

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
    apply Scan.resume {cycle}
{split}
    all_goals try solve
      | apply ih <;> decide
      | simp [decreases]
      | apply Scan.resume {extra} <;> cbv <;> apply ih <;> decide

theorem scan (x : Nat) : Scan (start x) := by
  cases x with
  | zero => exact Scan.resume {exit} rfl (.finish (v := .ok (.scalar .bool 0)) rfl)
  | succ n =>
    apply Scan.resume {prefix}
{split}
    all_goals try solve
      | apply loop <;> decide
      | apply Scan.finish <;> rfl
      | simp [decreases]
      | apply Scan.resume {extra} <;> cbv <;> first
        | apply loop <;> decide
        | apply Scan.finish <;> rfl
