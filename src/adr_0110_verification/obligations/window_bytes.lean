  cases inside : Nat.ble _ _ <;> cbv
  case' true =>
    rw [Nat.ble_eq] at inside
    apply resume {compare}
    cbv
    iterate 2
      first
      | rw [byteAt?]
      | rw [ite_eq_left (by simp only [Nat.add_eq]; omega)]
        cbv
        rw [byteAt?]
      rw [List.getElem?_eq_getElem (by (try simp only [Nat.add_eq]); omega)]
      cbv
    cases equal : Nat.beq _ _ <;> cbv
    case true =>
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
