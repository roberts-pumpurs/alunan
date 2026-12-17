have loop{depth} : ∀ i{depth} : Nat, i{depth} < 2^{bits} →
    {invariant}∀ {other} : Option Value,
    finishes (.running ⟨⟨0, {block}, 0, [{slots}]⟩, [], [], []⟩) := by
  refine increasing ?_
  intro i{depth} bound{depth} ih{depth}{intro} {other}
  apply resume {head}
  cbv
  cases guard{depth} : Nat.ble _ _ <;> cbv
  case false =>
{on_exit}
  case true =>
    rw [Nat.ble_eq] at guard{depth}
{on_entry}
apply resume {start}
cbv
apply loop{depth} <;> omega
