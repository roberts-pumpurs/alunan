  rw [ite_eq_left (by omega)]
  cbv
  cases fits : Nat.ble _ _ <;> cbv
  case false =>
{exhausted}
  case true =>
    rw [Nat.ble_eq, Nat.sub_eq] at fits
{inner}
