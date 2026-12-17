have loop{depth} : ∀ i{depth} : Nat, i{depth} < 2^{bits} →
    {invariant}∀ {other} : Option Value,
    finishes (.running ⟨⟨{function}, {block}, 0, [{slots}]⟩, [{callers}], [], []⟩) := by
  refine {induction} ?_
  intro i{depth} bound{depth} ih{depth}{intro} {other}
  apply resume {head}
  cbv
{branches}
apply resume {start}
cbv
apply loop{depth} <;> omega
