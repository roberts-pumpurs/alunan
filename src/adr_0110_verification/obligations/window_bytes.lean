  {check}
  cases inside : Nat.ble _ _ <;> cbv
  case' true =>
    rw [Nat.ble_eq] at inside
{compare}
    cases equal : Nat.beq _ _ <;> cbv
    case true =>
{next_byte}
  all_goals apply join{block} <;> omega
