have join{block} (j : Nat) (lower : i1 ≤ j)
    (upper : match ({bytes} : Value) with | .bytes xs => j ≤ xs.length | _ => False)
    ({other} : Option Value) :
    finishes (.running ⟨⟨{function}, {block}, 0, [{slots}]⟩, [{callers}], [], []⟩) := by
{proof}
