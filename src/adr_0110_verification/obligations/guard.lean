  cases guard{depth} : Nat.ble _ _ <;> cbv
  case false =>
{on_exit}
  case true =>
    rw [Nat.ble_eq] at guard{depth}
{on_entry}
