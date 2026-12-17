-- A successful compare-exchange reserves one slot. Both failed setup
-- and task retirement return the reservation with fetch-add.
namespace Admission

abbrev Slot := Nat × Nat

inductive Action where
  | observe
  | retry (expected : Nat)
  | reserve
  | rollback
  | retire (admission : Nat)
  deriving DecidableEq

structure Change where
  action : Action
  slot : Slot
  old : Nat
  deriving DecidableEq

structure Budget where
  free : Nat
  held : List Slot
  pending : List (Slot × Nat)

def Budget.valid (limit : Nat) (s : Budget) : Prop :=
  s.free + s.held.length = limit ∧ s.held.Nodup

-- Zero exits the native retry loop. Otherwise the next compare-exchange
-- must use the value loaded or written back by the last failed attempt.
def expect (s : Budget) (slot : Slot) (old : Nat) : Budget :=
  let rest := s.pending.filter (·.1 != slot)
  {s with pending := if old = 0 then rest else (slot, old) :: rest}

theorem pendingHere (s : Budget) (slot : Slot) (old : Nat) :
    (expect s slot old).pending.lookup slot = if old = 0 then none else some old := by
  by_cases h : old = 0
  · simp [expect, h, List.lookup_eq_none_iff, ne_comm]
  · simp [expect, h]

theorem pendingElsewhere {slot other : Slot} (ne : other ≠ slot) (s : Budget) (old : Nat) :
    (expect s slot old).pending.lookup other = s.pending.lookup other := by
  have rest (xs : List (Slot × Nat)) :
      (xs.filter (·.1 != slot)).lookup other = xs.lookup other := by
    induction xs with
    | nil => rfl
    | cons pair xs ih =>
      rcases pair with ⟨key, value⟩
      by_cases h : key = slot <;> simp [h, beq_eq_false_iff_ne.mpr ne, List.lookup_cons, ih]
  by_cases h : old = 0 <;> simp [expect, h, List.lookup_cons, beq_eq_false_iff_ne.mpr ne, rest]

def update (s : Budget) (c : Change) : Option Budget :=
  let attempt := s.pending.lookup c.slot
  match c.action with
  | .observe =>
    if c.old = s.free ∧ attempt = none ∧ c.slot ∉ s.held then
      some (expect s c.slot c.old)
    else none
  | .retry expected =>
    if c.old = s.free ∧ attempt = some expected then
      some (expect s c.slot c.old)
    else none
  | .reserve =>
    if c.old = s.free ∧ attempt = some c.old ∧ s.free > 0 ∧ c.slot ∉ s.held then
      some ⟨s.free - 1, c.slot :: s.held, (expect s c.slot 0).pending⟩
    else none
  | .rollback | .retire _ =>
    if c.old = s.free ∧ c.slot ∈ s.held then
      some ⟨s.free + 1, s.held.erase c.slot, s.pending⟩
    else none

theorem preserves {limit : Nat} {s t : Budget} {c : Change}
    (valid : s.valid limit) (step : update s c = some t) : t.valid limit := by
  obtain ⟨total, unique⟩ := valid
  cases h : c.action <;> simp [update, h] at step
  · obtain ⟨_, rfl⟩ := step
    exact ⟨total, unique⟩
  · obtain ⟨_, rfl⟩ := step
    exact ⟨total, unique⟩
  · obtain ⟨⟨_, _, pos, fresh⟩, rfl⟩ := step
    exact ⟨by simp; omega, List.nodup_cons.mpr ⟨fresh, unique⟩⟩
  all_goals
    obtain ⟨⟨_, mem⟩, rfl⟩ := step
    refine ⟨?_, unique.erase _⟩
    simp only [List.length_erase_of_mem mem]
    have := List.length_pos_of_mem mem
    omega

def replay (s : Budget) : List Change → Option Budget
  | [] => some s
  | c :: rest => (update s c).bind fun next => replay next rest

theorem replayAppend (s : Budget) (xs ys : List Change) :
    replay s (xs ++ ys) = (replay s xs).bind fun t => replay t ys := by
  induction xs generalizing s with
  | nil => rfl
  | cons c xs ih => simp [replay, Option.bind_assoc, ih]

inductive MemoryOrder where
  | monotonic | acquire | release | acq_rel | seq_cst
  deriving DecidableEq

inductive ReturnOp where
  | rollback | free | retire
  deriving DecidableEq

structure ReturnPaths where
  failed : List ReturnOp
  started : List ReturnOp
  completed : List ReturnOp
  parked : List ReturnOp
  deriving DecidableEq

structure Atomics where
  store : MemoryOrder
  poll : MemoryOrder
  load : MemoryOrder
  success : MemoryOrder
  failure : MemoryOrder
  desiredDelta : Int
  rollback : MemoryOrder × Int
  retire : MemoryOrder × Int
  paths : ReturnPaths
  deriving DecidableEq

def requiredAtomics : Atomics :=
  ⟨.seq_cst, .seq_cst, .seq_cst, .seq_cst, .seq_cst, -1, (.seq_cst, 1), (.seq_cst, 1),
    ⟨[.rollback], [], [.free, .retire], []⟩⟩

def Atomics.delta (code : Atomics) : Action → Int
  | .observe | .retry _ => 0
  | .reserve => code.desiredDelta
  | .rollback => code.rollback.2
  | .retire _ => code.retire.2

-- Each old value must see the preceding write in the proposed order.
-- A failed weak compare-exchange can read its own expected value.
def Atomics.counter (code : Atomics) (value : Int) : List Change → Option Int
  | [] => some value
  | c :: rest =>
    if c.old = value then
      code.counter (value + code.delta c.action) rest
    else none

theorem Atomics.counterAppend (code : Atomics) (value : Int) (xs ys : List Change) :
    code.counter value (xs ++ ys) = (code.counter value xs).bind fun v => code.counter v ys := by
  induction xs generalizing value with
  | nil => rfl
  | cons c xs ih =>
    by_cases h : (c.old : Int) = value <;> simp [Atomics.counter, h, ih]

theorem counterAgrees {code : Atomics} {s t : Budget} {xs : List Change}
    (compiled : code = requiredAtomics) (run : replay s xs = some t) :
    code.counter s.free xs = some t.free := by
  subst code
  induction xs generalizing s with
  | nil => simp [replay] at run; subst t; rfl
  | cons c xs ih =>
    obtain ⟨u, step, tail⟩ := Option.bind_eq_some_iff.mp run
    have next := ih tail
    cases h : c.action <;> simp [update, h] at step
    all_goals
      obtain ⟨⟨old, conditions⟩, rfl⟩ := step
      simp [Atomics.counter, Atomics.delta, h, old, requiredAtomics, expect] at next ⊢
      try exact next
    rw [show (s.free : Int) + -1 = ↑(s.free - 1) by omega]
    exact next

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
  match replay ⟨limit, [], []⟩ events with
  | none => false
  | some s => s.free == final && final == limit && s.pending.isEmpty

theorem restored {limit final : Nat} {events : List Change}
    (ok : balanced limit final events) :
    ∃ s, replay ⟨limit, [], []⟩ events = some s ∧ s.free = final ∧ s.held = [] ∧ s.pending = [] := by
  unfold balanced at ok
  split at ok
  · contradiction
  next s run =>
    simp at ok
    have start : Budget.valid limit ⟨limit, [], []⟩ := by simp [Budget.valid]
    obtain ⟨middle, h, valid⟩ := prefixes (xs := events) (ys := []) start (by simpa using run)
    rw [run] at h
    cases h
    exact ⟨s, run, ok.1.1, List.length_eq_zero_iff.mp (by have := valid.1; omega), ok.2⟩

end Admission
