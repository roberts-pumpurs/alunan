  cases inside : Nat.ble _ _ <;> cbv
  case' true =>
    rw [Nat.ble_eq] at inside
{compare}
    cases equal : Nat.beq _ _ <;> cbv
    case' true =>
{next_byte}
  all_goals
    apply resume {check}
    cbv
    cases complete : Nat.beq _ _ <;> cbv
    case true =>
{hit}
    case false =>
        rw [Bool.eq_false_iff, ne_eq, Nat.beq_eq] at complete
        simp at complete
{next_window}
