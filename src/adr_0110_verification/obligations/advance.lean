apply resume {steps}
cbv
rw [ite_eq_left (by simp only [Nat.add_eq]; omega)]
cbv
apply ih{depth} <;> first | omega | split <;> omega
