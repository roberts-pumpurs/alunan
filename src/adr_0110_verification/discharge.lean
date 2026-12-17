  all_goals cbv
  all_goals repeat' first
    | rw [Nat.ble_eq]; try simp only [Nat.sub_eq, Nat.add_eq, Nat.mul_eq]
      first | omega | split <;> omega
    | omega
    | rw [ite_eq_left (by first | omega | (simp only [Nat.sub_eq, Nat.add_eq, Nat.mul_eq]; omega))] <;> cbv
    | rw [ite_eq_right (by first | omega | (simp only [Nat.sub_eq, Nat.add_eq, Nat.mul_eq]; omega))] <;> cbv
    | rw [← Bool.not_not (Nat.ble _ _)]
      cases h : Nat.ble _ _ <;> try rw [Bool.eq_false_iff, ne_eq] at h
      all_goals rw [Nat.ble_eq] at h
      all_goals cbv
    | rw [← Bool.not_not (Nat.beq _ _)]
      cases h : Nat.beq _ _ <;> try rw [Bool.eq_false_iff, ne_eq] at h
      all_goals rw [Nat.beq_eq] at h
      all_goals cbv
end Obligations
