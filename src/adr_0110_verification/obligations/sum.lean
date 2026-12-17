have loop : ∀ (n : Nat) {{{names} : Nat}}, {rank} = n →{bounds}
    ∀ {other} : Option Value,
    finishes (.running ⟨⟨{function}, {header}, 0, [{slots}]⟩, [{callers}], [], []⟩) := by
  intro n
  induction n using Nat.strongRecOn with
  | ind n ih =>
    intro {names} total{intro} {other}
    iterate {steps}
      all_goals try
        change finishes (.running ⟨⟨{function}, _, _, _⟩, _, _, _⟩)
        apply resume 1
        cbv
        try first
        | apply ih _ _ rfl
        | rw [ite_eq_left (by (try simp only [Nat.add_eq, Nat.sub_eq]); omega)]; cbv
        | rw [← Bool.not_not (Nat.ble _ _)]
          cases h : Nat.ble _ _ <;> try rw [Bool.eq_false_iff, ne_eq] at h
          all_goals rw [Nat.ble_eq] at h
          all_goals cbv
    all_goals try
{on_exit}
    all_goals (try simp only [Nat.add_eq, Nat.sub_eq]) <;> omega
apply resume {start}
cbv
apply loop _ rfl <;> omega
