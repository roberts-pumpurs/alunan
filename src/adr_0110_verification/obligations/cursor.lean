def advances : Nat → State → Option Value → Bool
  | _, .returned _ [], _ => true
  | fuel+1, .running m, before =>
    match step program m with
    | .running n =>
      match m.callers, n.callers with
      | [], [_] => advances fuel (.running n) (m.active.read 0)
      | [c], [] =>
        let valid := match n.active.read c.dest with
          | some (.ok (.optionalByte (some _))) =>
            match before, m.active.read 0, n.active.read 0 with
            | some (.cell old), some (.cell final), some (.cell restored) =>
              (c.frame.read 0).isNone && final == restored && restored < old
            | _, _, _ => false
          | some (.ok (.optionalByte none)) | some (.error _) => true
          | _ => false
        valid && advances fuel (.running n) none
      | [], [] | [_], [_] => advances fuel (.running n) before
      | _, _ => false
    | s => advances fuel s before
  | _, _, _ => false

def start (x : Nat) : State :=
  .running ⟨program.root.start 0 [.cell x], [], [], []⟩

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
