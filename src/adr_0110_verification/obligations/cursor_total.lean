  obtain ⟨v, path, valid⟩ := (scan x0).finite
  obtain ⟨fuel, steps⟩ := path.finite
  refine ⟨fuel, ?_⟩
  unfold start at steps
  rw [steps]
  exact valid
end Obligations
