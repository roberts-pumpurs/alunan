-- A successful compare-exchange reserves one slot. Both failed setup
-- and task retirement return the reservation with fetch-add.
namespace Admission

abbrev Slot := Nat × Nat

structure Change where
  reserve : Bool
  slot : Slot
  old : Nat

structure Budget where
  free : Nat
  held : List Slot

def Budget.valid (limit : Nat) (s : Budget) : Prop :=
  s.free + s.held.length = limit ∧ s.held.Nodup

def update (s : Budget) (c : Change) : Option Budget :=
  if c.reserve then
    if c.old = s.free ∧ s.free > 0 ∧ c.slot ∉ s.held then
      some ⟨s.free - 1, c.slot :: s.held⟩
    else none
  else
    if c.old = s.free ∧ c.slot ∈ s.held then
      some ⟨s.free + 1, s.held.erase c.slot⟩
    else none

theorem preserves {limit : Nat} {s t : Budget} {c : Change}
    (valid : s.valid limit) (step : update s c = some t) : t.valid limit := by
  obtain ⟨total, unique⟩ := valid
  cases h : c.reserve <;> simp [update, h] at step
  · obtain ⟨⟨_, mem⟩, rfl⟩ := step
    refine ⟨?_, unique.erase _⟩
    simp only [List.length_erase_of_mem mem]
    have := List.length_pos_of_mem mem
    omega
  · obtain ⟨⟨_, pos, fresh⟩, rfl⟩ := step
    exact ⟨by simp; omega, List.nodup_cons.mpr ⟨fresh, unique⟩⟩

def replay (s : Budget) : List Change → Option Budget
  | [] => some s
  | c :: rest => (update s c).bind fun next => replay next rest

-- Every prefix, including one that ends between reserve and accept.
theorem prefixes {limit : Nat} {s t : Budget} {xs ys : List Change}
    (valid : s.valid limit) (run : replay s (xs ++ ys) = some t) :
    ∃ middle, replay s xs = some middle ∧ middle.valid limit := by
  induction xs generalizing s with
  | nil => exact ⟨s, rfl, valid⟩
  | cons c rest ih =>
    cases h : update s c with
    | none => simp [replay, h] at run
    | some next =>
      simp [replay, h] at run
      simpa [replay, h] using ih (preserves valid h) run

def balanced (limit final : Nat) (events : List Change) : Bool :=
  match replay ⟨limit, []⟩ events with
  | none => false
  | some s => s.free == final && final == limit

theorem restored {limit final : Nat} {events : List Change}
    (ok : balanced limit final events) :
    ∃ s, replay ⟨limit, []⟩ events = some s ∧ s.free = final ∧ s.held = [] := by
  unfold balanced at ok
  split at ok
  · contradiction
  next s run =>
    simp at ok
    have start : Budget.valid limit ⟨limit, []⟩ := by simp [Budget.valid]
    obtain ⟨middle, h, valid⟩ := prefixes (xs := events) (ys := []) start (by simpa using run)
    rw [run] at h
    cases h
    exact ⟨s, run, ok.1, List.length_eq_zero_iff.mp (by have := valid.1; omega)⟩

end Admission
