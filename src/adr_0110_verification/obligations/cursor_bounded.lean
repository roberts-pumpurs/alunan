def scanFuel := {steps}

theorem boundedScan (x0 : Nat) : advances scanFuel (start x0) none = true ∧
    (match some (explore program scanFuel (start x0)) with
    | some (.returned v []) => v.valid program.bits program.root.result
    | _ => false) = true := by
  iterate {cases}
    cases x0
    · exact ⟨rfl, rfl⟩
    rename_i x0
  exact ⟨rfl, rfl⟩
