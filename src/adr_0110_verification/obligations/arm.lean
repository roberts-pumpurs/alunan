have arm{block} : ∀ {temps} : Option Value,
    finishes (.running ⟨⟨{caller}, {block}, 0, [{slots}]⟩, [{callers}], [], []⟩) := by
    intro {temps}
{proof}
