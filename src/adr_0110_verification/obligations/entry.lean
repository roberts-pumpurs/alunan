apply resume {steps}
cbv
{decision}
case {outcome} =>
    apply resume {early}
    cbv
    repeat'
        rw [ite_eq_left (by (try simp only [Nat.add_eq, Nat.sub_eq]); omega)]
        cbv
{on_exit}
