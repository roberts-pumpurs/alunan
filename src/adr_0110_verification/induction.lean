attribute [local cbv_opaque] byteAt?

@[local cbv_opaque] def finishes (s : State) : Prop :=
  ∃ v, Steps program s (.returned v []) ∧ v.valid program.bits program.root.result

theorem resume (n : Nat) {s : State} (h : finishes (explore program n s)) : finishes s := by
  obtain ⟨v, path, valid⟩ := h
  exact ⟨v, (explore_steps program n s).trans path, valid⟩

theorem finish {v} (h : v.valid program.bits program.root.result) : finishes (.returned v []) :=
  ⟨v, .refl _, h⟩

theorem increasing {limit : Nat} {pred : Nat → Prop}
    (next : ∀ i, i < limit → (∀ j, i+1 ≤ j → j < limit → pred j) → pred i)
    (i : Nat) (lt : i < limit) : pred i := by
  apply next i lt
  intro j progress bound
  exact increasing next j bound
termination_by limit - i
decreasing_by omega

theorem descending {limit : Nat} {pred : Nat → Prop}
    (next : ∀ i, i < limit → (0 < i → pred (i-1)) → pred i)
    (i : Nat) (lt : i < limit) : pred i := by
  apply next i lt
  intro h
  exact descending next (i-1) (by omega)
termination_by i
decreasing_by omega

theorem approaching (value : Value) {target : Nat} (h : value = .scalar .usize target)
    {limit : Nat} {pred : Nat → Prop}
    (next : ∀ i, i < limit → (∀ j, j < limit →
      j - target + (target - j) < i - target + (target - i) → pred j) → pred i)
    (i : Nat) (lt : i < limit) : pred i := by
  apply next i lt
  intro j bound closer
  exact approaching value h next j bound
termination_by i - target + (target - i)
decreasing_by exact closer
