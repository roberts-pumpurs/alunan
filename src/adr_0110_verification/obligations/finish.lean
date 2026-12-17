apply finish
cbv <;> rw [Nat.ble_eq]
all_goals try simp only [Nat.add_eq, Nat.sub_eq]
all_goals first | omega | split <;> omega
