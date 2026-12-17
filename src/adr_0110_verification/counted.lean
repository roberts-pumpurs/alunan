  have reached : finishes (.running ⟨program.root.start 0 [{args}], [], [], []⟩) := by
{proof}
  obtain ⟨v, path, valid⟩ := reached
  obtain ⟨fuel, steps⟩ := path.finite
  refine ⟨fuel, ?_⟩
  rw [steps]
  exact valid
end Obligations
