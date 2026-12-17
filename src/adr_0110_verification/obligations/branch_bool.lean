@[local cbv_eval] theorem branchBool (b : Bool) :
    ((if b then 1 else 0) == (1 : Nat)) = b := by cases b <;> rfl
