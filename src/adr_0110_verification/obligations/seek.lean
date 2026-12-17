  cases guard{depth} : Nat.beq i{depth} _ <;> cbv
  case true =>
{on_exit}
  case false =>
    rw [Bool.eq_false_iff, ne_eq, Nat.beq_eq] at guard{depth}
    apply resume {test}
    cbv
    cases direction : Nat.ble _ _ <;> cbv
    case' true =>
      rw [Nat.ble_eq] at direction
      apply resume {yes}
    case' false =>
      rw [Bool.eq_false_iff, ne_eq, Nat.ble_eq] at direction
      apply resume {no}
    all_goals
        cbv
{update}
        apply ih{depth} <;> (try simp only [Nat.add_eq, Nat.sub_eq]) <;> omega
