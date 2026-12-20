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
  pending : List Nat := []
  accepted : List Nat := []
  taken : List Nat := []
  dropped : List Nat := []

inductive Event where
  | post (word : Nat)
  | take
  | close

def step (h : History) : Event → History
  | .post w =>
    if h.live && w != 0 && !h.pending.contains w && h.pending.length < 256 then
      {h with pending := h.pending ++ [w], accepted := h.accepted ++ [w]}
    else h
  | .take =>
    match h.pending with
    | [] => h
    | w :: rest => {h with pending := rest, taken := h.taken ++ [w]}
  | .close => {h with live := false, pending := [], dropped := h.dropped ++ h.pending}

def accounted (h : History) : Prop :=
  h.accepted = h.taken ++ h.dropped ++ h.pending ∧
  (h.live = true → h.dropped = []) ∧ (h.live = false → h.pending = [])

theorem preserves (h : History) (ok : accounted h) (event : Event) :
    accounted (step h event) := by
  obtain ⟨eq, yes, no⟩ := ok
  cases event with
  | post w =>
    simp only [step]
    split
    · rename_i test
      have live : h.live = true := by
        cases status : h.live <;> simp_all
      simp [accounted, eq, live, yes live]
    · exact ⟨eq, yes, no⟩
  | take =>
    cases pending : h.pending with
    | nil => simpa [step, pending] using (show accounted h from ⟨eq, yes, no⟩)
    | cons w rest =>
      have live : h.live = true := by
        cases status : h.live
        · have := no status
          simp [pending] at this
        · rfl
      simp [accounted, step, eq, live, yes live, pending]
  | close => simp [accounted, step, eq]

theorem balance (events : List Event) : accounted (events.foldl step {}) := by
  suffices ∀ h, accounted h → accounted (events.foldl step h) from
    this {} (by simp [accounted])
  induction events with
  | nil => exact fun _ ok => ok
  | cons ev _ ih => exact fun h ok => ih _ (preserves h ok ev)

theorem full (h : History) (w : Nat) (busy : h.pending.length ≥ 256) :
    step h (.post w) = h := by simp [step, Nat.not_lt_of_ge busy]

theorem duplicate (h : History) (w : Nat) (present : w ∈ h.pending) :
    step h (.post w) = h := by simp [step, present]

theorem queued (h : History) (w : Nat) (live : h.live) (empty : h.pending = [])
    (valid : w ≠ 0) :
    (step (step h (.post w)) .take).taken = h.taken ++ [w] := by
  simp [step, live, empty, valid]

end Inbox

namespace Slot

def encode (generation slot : Nat) := generation * 65536 + slot

theorem distinct (g g' s s' : Nat) (a : s < 65536) (b : s' < 65536)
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
#print axioms Inbox.duplicate
#print axioms Inbox.queued
#print axioms Slot.distinct
#print axioms Slot.cancelled
#print axioms Slot.coalesced
#print axioms Slot.selfWake
