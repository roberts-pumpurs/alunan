    all_goals cbv
    all_goals rw [nonzero] <;> cbv
{bound}    all_goals first
      | apply Scan.finish; rfl
      | rw [ite_eq_left (show 1 ≤ n.succ from Nat.succ_pos n)]; cbv
    all_goals first
      | rw [← Bool.not_not (Nat.beq _ _)]
        cases byte : Nat.beq _ _ <;> cbv
      | cases byte : Nat.ble _ _ <;> cbv
