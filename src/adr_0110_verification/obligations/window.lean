apply resume {entry}
cbv
cases oversized : Nat.ble _ _ <;> cbv
case true =>
{reject}
case false =>
    rw [Bool.eq_false_iff, ne_eq, Nat.ble_eq] at oversized
{outer}
