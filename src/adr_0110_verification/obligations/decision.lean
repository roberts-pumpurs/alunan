simp only [show ∀ b : Bool, Nat.beq (if b then 1 else 0) 1 = b by decide]
cases decision : {cmp} _ _ <;> cbv
all_goals try rw [Bool.eq_false_iff, ne_eq] at decision
all_goals rw [{cmp}_eq] at decision
all_goals try simp only [Nat.add_eq, Nat.sub_eq] at decision
