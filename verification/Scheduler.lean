import Admission
import Dispatch

namespace Scheduler

open Admission Dispatch

inductive Event where
  | count (change : Change)
  | start (slot : Slot) (id fd : Nat)
  | frame (storage : Binding)
  | park (slot : Slot) (id fd : Nat)
  | done (slot : Slot) (id fd : Nat)
  | free (slot : Slot) (id : Nat)
  deriving DecidableEq

def Event.slot : Event → Slot
  | .count c => c.slot
  | .start s .. | .park s .. | .done s .. | .free s .. => s
  | .frame b => (b.worker, b.slot)

def Event.change : Event → Option Change
  | .count c => some c
  | _ => none

def workerTrace (events : List Event) (worker : Nat) :=
  events.filter (·.slot.1 == worker)

def faithful (log order : List Event) : Bool :=
  ((log ++ order).map (·.slot.1)).eraseDups.all fun w =>
    decide (workerTrace log w = workerTrace order w)

theorem preservesWorkers {log order : List Event} (ok : faithful log order) (w : Nat) :
    workerTrace log w = workerTrace order w := by
  by_cases seen : w ∈ ((log ++ order).map (·.slot.1)).eraseDups
  · exact of_decide_eq_true (List.all_eq_true.mp ok w seen)
  simp only [List.mem_eraseDups, List.map_append, List.mem_append, not_or] at seen
  have empty (xs : List Event) (h : w ∉ xs.map (·.slot.1)) : workerTrace xs w = [] := by
    apply List.filter_eq_nil_iff.mpr
    intro e mem hit
    exact h (List.mem_map.mpr ⟨e, mem, eq_of_beq hit⟩)
  rw [empty log seen.1, empty order seen.2]

inductive Phase where
  | idle
  | reserved
  | live (id fd : Nat)
  | read (id fd : Nat)
  | done (id : Nat)
  | freed (id : Nat)
  deriving DecidableEq

-- The slot projection keeps the same worker and local index throughout.
def advance : Phase → Event → Option Phase
  | .idle, .count ⟨.observe, _, _⟩ | .idle, .count ⟨.retry _, _, _⟩ => some .idle
  | .idle, .count ⟨.reserve, _, _⟩ => some .reserved
  | .reserved, .count ⟨.rollback, _, _⟩ => some .idle
  | .reserved, .start _ i fd => some (.live i fd)
  | .live i fd, .frame b =>
    if i = b.admission ∧ fd = b.fd then some (.read i fd) else none
  | .read i fd, .park _ j other => if i = j ∧ fd = other then some (.live i fd) else none
  | .read i fd, .done _ j other => if i = j ∧ fd = other then some (.done i) else none
  | .done i, .free _ j => if i = j then some (.freed i) else none
  | .freed i, .count ⟨.retire j, _, _⟩ => if i = j then some .idle else none
  | _, _ => none

def slotTrace (events : List Event) (slot : Slot) :=
  events.filter (·.slot == slot)

def lifetimes (order : List Event) : Bool :=
  (order.map Event.slot).eraseDups.all fun s =>
    decide ((slotTrace order s).foldlM advance .idle = some .idle)

theorem everySlot {order : List Event} (ok : lifetimes order) (s : Slot) :
    (slotTrace order s).foldlM advance .idle = some .idle := by
  by_cases seen : s ∈ (order.map Event.slot).eraseDups
  · exact of_decide_eq_true (List.all_eq_true.mp ok s seen)
  have empty : slotTrace order s = [] := by
    apply List.filter_eq_nil_iff.mpr
    intro e mem hit
    exact seen (List.mem_eraseDups.mpr (List.mem_map.mpr ⟨e, mem, eq_of_beq hit⟩))
  rw [empty]; rfl

theorem frameLive {order : List Event} (ok : lifetimes order)
    {before after : List Event} {b : Binding}
    (atFrame : slotTrace order (b.worker, b.slot) = before ++ .frame b :: after) :
    before.foldlM advance .idle = some (.live b.admission b.fd) := by
  have run := everySlot ok (b.worker, b.slot)
  rw [atFrame, List.foldlM_append] at run
  cases h : before.foldlM advance Phase.idle with
  | none => simp [h] at run
  | some p =>
    cases p <;> simp [h, advance] at run
    split at run
    · next eq => rw [eq.1, eq.2]
    · contradiction

-- Occupied slots stay charged through done and free, until the fetch-add.
private theorem charged {xs : List Event} {slot : Slot} {p q : Phase} {s t : Budget}
    (initial : p ≠ .idle → slot ∈ s.held)
    (budget : Admission.replay s (xs.filterMap Event.change) = some t)
    (phases : (slotTrace xs slot).foldlM advance p = some q) :
    q ≠ .idle → slot ∈ t.held := by
  induction xs generalizing p s with
  | nil =>
    simp [slotTrace] at phases
    simp [Admission.replay] at budget
    subst q t
    exact initial
  | cons e xs ih =>
    simp only [slotTrace, List.filter_cons, beq_iff_eq] at phases
    by_cases same : e.slot = slot
    · rw [ite_eq_left same, List.foldlM_cons] at phases
      obtain ⟨next, step, rest⟩ := Option.bind_eq_some_iff.mp phases
      cases e with
      | count c =>
        simp only [List.filterMap_cons, Event.change, Admission.replay] at budget
        obtain ⟨u, change, tail⟩ := Option.bind_eq_some_iff.mp budget
        refine ih ?_ tail rest
        subst slot
        cases c with
        | mk action slot old =>
          cases action <;> simp [update] at change <;> obtain ⟨_, rfl⟩ := change
          all_goals
            cases p <;> simp [advance] at step
            simp_all [Event.slot]
      | _ =>
        refine ih ?_ (by simpa only [List.filterMap_cons, Event.change] using budget) rest
        exact fun _ => initial (by intro eq; subst p; simp [advance] at step)
    · rw [ite_eq_right same] at phases
      cases e with
      | count c =>
        simp only [List.filterMap_cons, Event.change, Admission.replay] at budget
        obtain ⟨u, change, tail⟩ := Option.bind_eq_some_iff.mp budget
        refine ih ?_ tail phases
        change c.slot ≠ slot at same
        cases h : c.action <;> simp [update, h] at change <;> obtain ⟨_, rfl⟩ := change
        all_goals simpa [expect, same.symm, List.mem_erase_of_ne same.symm] using initial
      | _ => exact ih initial (by simpa only [List.filterMap_cons, Event.change] using budget) phases

structure History where
  code : Atomics
  limit : Nat
  final : Nat
  log : List Event
  order : List Event

def tasks (events : List Event) := events.filter (·.change.isNone)

-- The first two workers can park in either order. Preserve the observed
-- order and compare the frame schedule independently of these returns.
def withoutParks (events : List Event) := events.filter fun
  | .park .. => false
  | _ => true

def checks (h : History) (expected : List Event) : Bool :=
  decide (h.code = requiredAtomics ∧ h.limit < 2 ^ 63) &&
  faithful h.log h.order && lifetimes h.order &&
  balanced h.limit h.final (h.order.filterMap Event.change) &&
  decide (tasks h.log = tasks h.order ∧ withoutParks (tasks h.order) = expected)

structure Certified (h : History) (expected : List Event) : Prop where
  compiled : h.code = requiredAtomics
  workers : ∀ w, workerTrace h.log w = workerTrace h.order w
  slots : ∀ s, (slotTrace h.order s).foldlM advance .idle = some .idle
  live : ∀ {before after b}, slotTrace h.order (b.worker, b.slot) =
    before ++ .frame b :: after → before.foldlM advance .idle = some (.live b.admission b.fd)
  capacity : ∀ xs ys, h.order = xs ++ ys →
    ∃ s, Admission.replay ⟨h.limit, [], []⟩ (xs.filterMap Event.change) = some s ∧
      s.valid h.limit ∧ s.free < 2 ^ 63 ∧
      h.code.counter h.limit (xs.filterMap Event.change) = some s.free
  restored : ∃ s, Admission.replay ⟨h.limit, [], []⟩ (h.order.filterMap Event.change) = some s ∧
    s.free = h.final ∧ s.held = [] ∧ s.pending = []
  observations : tasks h.log = tasks h.order ∧ withoutParks (tasks h.order) = expected

theorem certified {h : History} {expected : List Event} (ok : checks h expected) :
    Certified h expected := by
  simp only [checks, Bool.and_eq_true, decide_eq_true_eq] at ok
  obtain ⟨⟨⟨⟨⟨compiled, fits⟩, workers⟩, slots⟩, budget⟩, seen⟩ := ok
  have endState := Admission.restored budget
  refine ⟨compiled, preservesWorkers workers, everySlot slots, frameLive slots, ?_, endState, seen⟩
  intro xs ys split
  obtain ⟨s, run, _⟩ := endState
  rw [split, List.filterMap_append] at run
  obtain ⟨middle, prefixRun, valid⟩ :=
    prefixes (limit := h.limit) (by simp [Budget.valid]) run
  have total := valid.1
  exact ⟨middle, prefixRun, valid, by omega, counterAgrees compiled prefixRun⟩

theorem Certified.frameHeld {h expected} (cert : Certified h expected)
    {before after : List Event} {b : Binding}
    (atFrame : h.order = before ++ .frame b :: after) :
    ∃ s, Admission.replay ⟨h.limit, [], []⟩ (before.filterMap Event.change) = some s ∧
      (b.worker, b.slot) ∈ s.held ∧
      (slotTrace before (b.worker, b.slot)).foldlM advance .idle = some (.live b.admission b.fd) := by
  obtain ⟨s, run, _⟩ := cert.capacity _ _ atFrame
  have live := cert.live (b := b) (before := slotTrace before (b.worker, b.slot))
    (after := slotTrace after (b.worker, b.slot))
    (by simp [atFrame, slotTrace, Event.slot])
  exact ⟨s, run, charged (by simp) run live (by simp), live⟩

def start (b : Binding) : Event := .start (b.worker, b.slot) b.admission b.fd

-- The close frame uses the same storage. It is outside the fragment model.
def close (b : Binding) : List Event :=
  [.frame b, .done (b.worker, b.slot) b.admission b.fd, .free (b.worker, b.slot) b.admission]

def frames (samples : List Sample) := samples.map fun s => Event.frame s.storage

def opening (a b : Binding) (samples : List Sample) :=
  [start a] ++ frames (samples.take 1) ++ [start b] ++ frames (samples.drop 1)

def pair (h : History) (a b : Binding) (samples : List Sample) : Bool :=
  checks h (opening a b samples ++ close a ++ close b) && accepts a b samples

def Paired (h : History) (a b : Binding) (samples : List Sample) : Prop :=
  Certified h (opening a b samples ++ close a ++ close b) ∧ Verified a b samples

theorem pairRefines {h a b samples} (ok : pair h a b samples) : Paired h a b samples := by
  obtain ⟨history, run⟩ := Bool.and_eq_true_iff.mp ok
  exact ⟨certified history, refines run⟩

def replacement (a b c : Binding) (earlier later : List Sample) :=
  opening a b earlier ++ close a ++ [start c] ++ frames later ++ close c ++ close b

def recycle (h : History) (a b c : Binding) (earlier later : List Sample) : Bool :=
  checks h (replacement a b c earlier later) && reuse a b c earlier later

def Recycled (h : History) (a b c : Binding) (earlier later : List Sample) : Prop :=
  Certified h (replacement a b c earlier later) ∧ Reused a b c earlier later

theorem recycleRefines {h a b c earlier later} (ok : recycle h a b c earlier later) :
    Recycled h a b c earlier later := by
  obtain ⟨history, run⟩ := Bool.and_eq_true_iff.mp ok
  exact ⟨certified history, reused run⟩

end Scheduler
