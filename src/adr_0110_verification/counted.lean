  have loop : ∀ i : Nat, i < 2^{bits} →
      {invariant}∀ {other} : Option Value,
      finishes (.running ⟨⟨0, 1, 0, [{slots}]⟩, [], [], []⟩) := by
    refine increasing ?_
    intro i bound ih{intro} {other}
    apply resume {head}
    cbv
    cases h : Nat.ble _ _ <;> cbv
    · apply resume {exit}
      cbv
      apply finish
      cbv <;> (rw [Nat.ble_eq] <;> omega)
    · rw [Nat.ble_eq] at h
{search}      apply resume {body}
      cbv
      rw [ite_eq_left (by simp only [Nat.add_eq]; omega)]
      cbv
      apply ih <;> first | omega | split <;> omega
  have reached : finishes (.running ⟨program.root.start 0 [{args}], [], [], []⟩) := by
    apply resume {start}
    cbv
    apply loop <;> omega
  obtain ⟨v, path, valid⟩ := reached
  obtain ⟨fuel, steps⟩ := path.finite
  refine ⟨fuel, ?_⟩
  rw [steps]
  exact valid
end Obligations
