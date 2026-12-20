import Subject
open Alunan.V3 Subject
set_option maxRecDepth 8192
set_option maxHeartbeats 1500000
def matchesWord (expected word : Nat) : Bool := word != 0 && word == expected

theorem filterGraph (e w : Nat) (he : e < 2^64) (hw : w < 2^64) :
    program.run 12 [.scalar .usize e, .scalar .usize w] =
      some (.returned (.scalar .bool (if matchesWord e w then 1 else 0)) []) := by
  have params : program.root.params = [.usize, .usize] := rfl
  have bits : program.bits = 64 := rfl
  have ass : program.assumptions = [] := rfl
  simp [Program.run, checked, Program.entry, params, bits, ass, Value.valid, Ty.limit, he, hw, guard]
  cases w with
  | zero => rfl
  | succ n => rfl
#print axioms filterGraph

namespace Inbox

-- One receiver, with operations ordered by acquisition of the group mutex.
structure History where
  live : Bool := true
  cell : Option Nat := none
  accepted : List Nat := []
  taken : List Nat := []
  dropped : List Nat := []

inductive Event where
  | post (word : Nat)
  | take
  | close

def step (h : History) : Event → History
  | .post w =>
    if h.live && h.cell.isNone && w != 0 then
      {h with cell := some w, accepted := h.accepted ++ [w]}
    else h
  | .take => {h with cell := none, taken := h.taken ++ h.cell.toList}
  | .close => {h with live := false, cell := none, dropped := h.dropped ++ h.cell.toList}

def accounted (h : History) : Prop :=
  h.accepted = h.taken ++ h.dropped ++ h.cell.toList ∧
  (h.live = true → h.dropped = []) ∧ (h.live = false → h.cell = none)

theorem preserves (h : History) (ok : accounted h) (event : Event) :
    accounted (step h event) := by
  obtain ⟨eq, yes, no⟩ := ok
  cases event with
  | post w =>
    simp only [step]
    split
    · rename_i test
      simp only [Bool.and_eq_true, Option.isNone_iff_eq_none] at test
      simp [accounted, eq, test.1.1, test.1.2, yes test.1.1]
    · exact ⟨eq, yes, no⟩
  | take =>
    cases status : h.live
    · simp [accounted, step, eq, no status, status]
    · simp [accounted, step, eq, yes status, status]
  | close => simp [accounted, step, eq]

theorem balance (events : List Event) : accounted (events.foldl step {}) := by
  suffices ∀ h, accounted h → accounted (events.foldl step h) from
    this {} (by simp [accounted])
  induction events with
  | nil => exact fun _ ok => ok
  | cons ev _ ih => exact fun h ok => ih _ (preserves h ok ev)

theorem full (h : History) (w v : Nat) (busy : h.cell = some v) :
    step h (.post w) = h := by simp [step, busy]

theorem queued (h : History) (w : Nat) (live : h.live) (empty : h.cell = none)
    (valid : w ≠ 0) :
    (step (step h (.post w)) .take).taken = h.taken ++ [w] := by
  simp [step, live, empty, valid]

end Inbox

namespace Slot

def encode (generation slot : Nat) := generation * 32 + slot

theorem distinct (g g' s s' : Nat) (a : s < 32) (b : s' < 32)
    (different : g ≠ g' ∨ s ≠ s') :
    matchesWord (encode g s) (encode g' s') = false := by
  have ne : encode g' s' ≠ encode g s := by unfold encode; omega
  simp [matchesWord, ne]

-- The two readiness masks projected onto one registered slot.
structure State where
  expected : Nat
  current : Bool
  pending : Bool
  deriving DecidableEq

inductive Event where
  | deliver (word : Nat)
  | cancel
  | beginRound
  | consume

def step (s : State) : Event → State
  | .deliver w => {s with pending := s.pending || matchesWord s.expected w}
  | .cancel => ⟨0, false, false⟩
  | .beginRound => {s with current := s.pending, pending := false}
  | .consume => {s with current := false}

theorem cancelled (s : State) (events : List Event) :
    events.foldl step (step s .cancel) = ⟨0, false, false⟩ := by
  induction events with
  | nil => rfl
  | cons ev _ ih =>
    have inert : step (step s .cancel) ev = step s .cancel := by
      cases ev with
      | deliver w => cases w <;> rfl
      | _ => rfl
    rw [List.foldl_cons, inert, ih]

theorem coalesced (s : State) (w : Nat) :
    step (step s (.deliver w)) (.deliver w) = step s (.deliver w) := by
  cases b : matchesWord s.expected w <;> simp [step, b]

theorem selfWake (s : State) (live : s.expected ≠ 0) :
    (step (step (step s .consume) (.deliver s.expected)) .beginRound).current = true := by
  simp [step, matchesWord, live]

end Slot

#print axioms Inbox.balance
#print axioms Inbox.full
#print axioms Inbox.queued
#print axioms Slot.distinct
#print axioms Slot.cancelled
#print axioms Slot.coalesced
#print axioms Slot.selfWake
