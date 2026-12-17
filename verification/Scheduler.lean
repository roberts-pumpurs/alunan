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
  | trying (expected : Nat)
  | reserved
  | live (id fd : Nat)
  | read (id fd : Nat)
  | done (id : Nat)
  | freed (id : Nat)
  deriving DecidableEq

def Phase.loaded (old : Nat) : Phase := if old = 0 then .idle else .trying old

def Phase.charged : Phase → Bool
  | .idle | .trying _ => false
  | _ => true

def Phase.pending : Phase → Option Nat
  | .trying expected => some expected
  | _ => none

-- Only this slot's previous phase and the operation's result are visible here.
def advance : Phase → Event → Option Phase
  | .idle, .count ⟨.observe, _, old⟩ => some (.loaded old)
  | .trying n, .count ⟨.retry expected, _, old⟩ =>
    if expected = n then some (.loaded old) else none
  | .trying n, .count ⟨.reserve, _, old⟩ =>
    if old = n ∧ old > 0 then some .reserved else none
  | .reserved, .count ⟨.rollback, _, _⟩ => some .idle
  | .reserved, .start _ i fd => some (.live i fd)
  | .live i fd, .frame b =>
    if i = b.admission ∧ fd = b.fd then some (.read i fd) else none
  | .read i fd, .park _ j other => if i = j ∧ fd = other then some (.live i fd) else none
  | .live i fd, .done _ j other | .read i fd, .done _ j other =>
    if i = j ∧ fd = other then some (.done i) else none
  | .done i, .free _ j => if i = j then some (.freed i) else none
  | .freed i, .count ⟨.retire j, _, _⟩ => if i = j then some .idle else none
  | _, _ => none

def slotTrace (events : List Event) (slot : Slot) :=
  events.filter (·.slot == slot)

def phaseAt (xs : List Event) (slot : Slot) :=
  (slotTrace xs slot).foldlM advance .idle

def lifetimes (order : List Event) : Bool :=
  (order.map Event.slot).eraseDups.all fun s =>
    decide (phaseAt order s = some .idle)

theorem everySlot {order : List Event} (ok : lifetimes order) (s : Slot) :
    phaseAt order s = some .idle := by
  by_cases seen : s ∈ (order.map Event.slot).eraseDups
  · exact of_decide_eq_true (List.all_eq_true.mp ok s seen)
  have empty : slotTrace order s = [] := by
    apply List.filter_eq_nil_iff.mpr
    intro e mem hit
    exact seen (List.mem_eraseDups.mpr (List.mem_map.mpr ⟨e, mem, eq_of_beq hit⟩))
  rw [phaseAt, empty]; rfl

theorem frameLive {order : List Event} (ok : lifetimes order)
    {before after : List Event} {b : Binding}
    (atFrame : slotTrace order (b.worker, b.slot) = before ++ .frame b :: after) :
    before.foldlM advance .idle = some (.live b.admission b.fd) := by
  have run := everySlot ok (b.worker, b.slot)
  rw [phaseAt, atFrame, List.foldlM_append] at run
  cases h : before.foldlM advance Phase.idle with
  | none => simp [h] at run
  | some p =>
    cases p <;> simp [h, advance] at run
    split at run
    · next eq => rw [eq.1, eq.2]
    · contradiction

theorem phaseAppend (xs : List Event) (e : Event) (slot : Slot) :
    phaseAt (xs ++ [e]) slot =
      if e.slot = slot then (phaseAt xs slot).bind (advance · e) else phaseAt xs slot := by
  by_cases same : e.slot = slot <;> simp [phaseAt, slotTrace, List.foldlM_append, same]

-- The counter is signed. Neither the number of held slots nor any bound
-- on the next value is available to the worker.
def effect (code : Atomics) (e : Event) : Int :=
  match e.change with
  | some c => code.delta c.action
  | none => 0

inductive Steps (code : Atomics) (limit : Nat) : List Event → Int → Prop where
  | init : Steps code limit [] limit
  | step {xs value e p q}
      (prior : Steps code limit xs value)
      (here : phaseAt xs e.slot = some p)
      (enabled : advance p e = some q)
      (read : ∀ c, e.change = some c → (c.old : Int) = value) :
      Steps code limit (xs ++ [e]) (value + effect code e)

-- Only completed tasks have an admission number. A failed setup never started.
def returnEvents (paths : ReturnPaths) (slot : Slot) (id : Option Nat) (old : Nat) :=
  let ops := if id.isSome then paths.completed else paths.failed
  ops.map fun
    | .rollback => Event.count ⟨.rollback, slot, old⟩
    | .free => .free slot (id.getD 0)
    | .retire => .count ⟨.retire (id.getD 0), slot, old⟩

theorem Steps.afterReturn {code : Atomics} {limit old : Nat} {xs : List Event} {slot : Slot}
    (compiled : code = requiredAtomics) (prior : Steps code limit xs old)
    (id : Option Nat) (here : phaseAt xs slot = some (id.elim .reserved Phase.done)) :
    let ys := xs ++ returnEvents code.paths slot id old
    Steps code limit ys (↑old + 1) ∧ phaseAt ys slot = some .idle := by
  subst code
  cases id with
  | none =>
    have step := prior.step (e := .count ⟨.rollback, slot, old⟩) here
      (q := .idle) rfl (by intro c h; cases h; rfl)
    exact ⟨step, by simp [returnEvents, requiredAtomics, phaseAppend, Event.slot, here, advance]⟩
  | some i =>
    have free := prior.step (e := .free slot i) here (q := .freed i)
      (by simp [advance]) (by simp [Event.change])
    have freed : phaseAt (xs ++ [.free slot i]) slot = some (.freed i) := by
      simp [phaseAppend, Event.slot, here, advance]
    have step := free.step (e := .count ⟨.retire i, slot, old⟩) freed (q := .idle)
      (by simp [advance]) (by intro c h; cases h; simp [effect, Event.change])
    constructor
    · simpa [returnEvents, requiredAtomics, effect, Event.change, Atomics.delta] using step
    · have idle : phaseAt (xs ++ [.free slot i] ++ [.count ⟨.retire i, slot, old⟩]) slot =
          some .idle := by rw [phaseAppend]; simp [Event.slot, freed, advance]
      simpa [returnEvents, requiredAtomics] using idle

def Matches (s : Budget) (slot : Slot) (p : Phase) : Prop :=
  (slot ∈ s.held ↔ p.charged = true) ∧ s.pending.lookup slot = p.pending

private theorem loadedMatches {s : Budget} {slot : Slot} (mem : slot ∉ s.held) :
    Matches (expect s slot s.free) slot (.loaded s.free) := by
  rw [Matches, pendingHere]
  by_cases zero : s.free = 0 <;> simp [Phase.loaded, zero, Phase.charged, Phase.pending, expect, mem]

private theorem countStep {s : Budget} {c : Change} {p q : Phase}
    (unique : s.held.Nodup) (before : Matches s c.slot p)
    (enabled : advance p (.count c) = some q) (old : c.old = s.free) :
    ∃ t, update s c = some t ∧ Matches t c.slot q := by
  rcases c with ⟨action, slot, oldValue⟩
  simp only at old
  subst oldValue
  cases action <;> cases p <;> simp [advance] at enabled
  all_goals
    obtain ⟨mem, pending⟩ := before
    simp only [Phase.charged, Phase.pending, Bool.false_eq_true, iff_false, iff_true] at mem pending
  · subst q
    refine ⟨expect s slot s.free, by simp [update, mem, pending], ?_⟩
    exact loadedMatches mem
  · obtain ⟨rfl, rfl⟩ := enabled
    refine ⟨expect s slot s.free, by simp [update, pending], ?_⟩
    exact loadedMatches mem
  · obtain ⟨⟨eq, pos⟩, rfl⟩ := enabled
    rw [← eq] at pending
    refine ⟨⟨s.free - 1, slot :: s.held, (expect s slot 0).pending⟩,
      by simp [update, pending, pos, mem], ?_⟩
    exact ⟨by simp [Phase.charged], pendingHere s slot 0⟩
  all_goals
    first | subst q | obtain ⟨_, rfl⟩ := enabled
    refine ⟨⟨s.free + 1, s.held.erase slot, s.pending⟩, by simp [update, mem], ?_⟩
    exact ⟨by simp [Phase.charged, unique.not_mem_erase], pending⟩

private theorem unchanged {s t : Budget} {c : Change} {slot : Slot} {p : Phase}
    (other : slot ≠ c.slot) (before : Matches s slot p) (step : update s c = some t) :
    Matches t slot p := by
  cases h : c.action <;> simp [update, h] at step <;> obtain ⟨_, rfl⟩ := step
  all_goals
    simp [Matches, pendingElsewhere other, other, List.mem_erase_of_ne other] at *
    exact before

private theorem taskStep {e : Event} {s : Budget} {p q : Phase}
    (task : e.change = none) (before : Matches s e.slot p) (enabled : advance p e = some q) :
    Matches s e.slot q := by
  cases e <;> cases p <;> simp [Event.change, advance] at task enabled
  all_goals
    try obtain ⟨_, rfl⟩ := enabled
    try subst q
    exact before

def Agreement (xs : List Event) (s : Budget) : Prop :=
  ∀ slot, ∃ p, phaseAt xs slot = some p ∧ Matches s slot p

private theorem extend {limit : Nat} {xs : List Event} {e : Event} {s : Budget} {p q : Phase}
    (valid : s.valid limit) (agree : Agreement xs s)
    (here : phaseAt xs e.slot = some p) (enabled : advance p e = some q)
    (read : ∀ c, e.change = some c → c.old = s.free) :
    ∃ t, Admission.replay s ([e].filterMap Event.change) = some t ∧
      t.valid limit ∧ Agreement (xs ++ [e]) t := by
  obtain ⟨_, eq, before⟩ := agree e.slot
  rw [here] at eq
  cases eq
  cases change : e.change with
  | none =>
    refine ⟨s, by simp [change, Admission.replay], valid, ?_⟩
    intro slot
    by_cases same : e.slot = slot
    · subst slot
      exact ⟨q, by simp [phaseAppend, here, enabled], taskStep change before enabled⟩
    · simpa [phaseAppend, same] using agree slot
  | some c =>
    cases e <;> simp [Event.change] at change
    subst c
    obtain ⟨t, step, after⟩ := countStep valid.2 before enabled (read _ rfl)
    refine ⟨t, by simp [Event.change, Admission.replay, step], preserves valid step, ?_⟩
    intro slot
    rename_i c
    by_cases same : c.slot = slot
    · subst slot
      simp only [Event.slot] at here
      exact ⟨q, by simp [phaseAppend, Event.slot, here, enabled], after⟩
    · obtain ⟨r, phase, prev⟩ := agree slot
      exact ⟨r, by simp [phaseAppend, Event.slot, same, phase], unchanged (Ne.symm same) prev step⟩

theorem Steps.counter {code limit xs value} (steps : Steps code limit xs value) :
    code.counter limit (xs.filterMap Event.change) = some value := by
  induction steps with
  | init => rfl
  | @step xs value e p q prior here enabled read ih =>
    rw [List.filterMap_append, Atomics.counterAppend, ih]
    cases change : e.change with
    | none => simp [change, effect, Atomics.counter]
    | some c => simp [change, effect, Atomics.counter, read c change]

theorem Steps.conserves {code limit xs value}
    (compiled : code = requiredAtomics) (fits : limit < 2 ^ 63)
    (steps : Steps code limit xs value) :
    ∃ s, Admission.replay ⟨limit, [], []⟩ (xs.filterMap Event.change) = some s ∧
      s.valid limit ∧ Agreement xs s ∧ value = s.free ∧ s.free < 2 ^ 63 := by
  induction steps with
  | init =>
    refine ⟨⟨limit, [], []⟩, rfl, by simp [Budget.valid], ?_, rfl, fits⟩
    exact fun _ => ⟨.idle, rfl, by simp [Matches, Phase.charged, Phase.pending]⟩
  | @step xs value e p q prior here enabled read ih =>
    obtain ⟨s, run, valid, agree, rfl, _⟩ := ih
    obtain ⟨t, step, ts, after⟩ := extend valid agree here enabled
      (fun c h => Int.ofNat_inj.mp (read c h))
    have full : Admission.replay ⟨limit, [], []⟩
        ((xs ++ [e]).filterMap Event.change) = some t := by
      rw [List.filterMap_append, replayAppend, run]
      exact step
    have result := counterAgrees compiled full
    rw [(Steps.step prior here enabled read).counter] at result
    exact ⟨t, full, ts, after, Option.some.inj result, by have := ts.1; omega⟩

private theorem phasePrefix {xs ys : List Event}
    (slots : ∀ slot, ∃ p, phaseAt (xs ++ ys) slot = some p) :
    ∀ slot, ∃ p, phaseAt xs slot = some p := by
  intro slot
  obtain ⟨_, phase⟩ := slots slot
  simp only [phaseAt, slotTrace, List.filter_append, List.foldlM_append] at phase
  obtain ⟨p, here, _⟩ := Option.bind_eq_some_iff.mp phase
  exact ⟨p, here⟩

-- Connect the executable slot and counter checks to the step relation.
theorem Steps.ofOrder {code : Atomics} {limit : Nat} {xs : List Event} {value : Int}
    (slots : ∀ slot, ∃ p, phaseAt xs slot = some p)
    (reads : code.counter limit (xs.filterMap Event.change) = some value) :
    Steps code limit xs value := by
  generalize eq : xs.reverse = rev
  induction rev generalizing xs value with
  | nil =>
    simp at eq
    subst xs
    simp [Atomics.counter] at reads
    subst value
    exact .init
  | cons e rev ih =>
    have split : xs = rev.reverse ++ [e] := by simpa using congrArg List.reverse eq
    subst xs
    rw [List.filterMap_append, Atomics.counterAppend] at reads
    obtain ⟨v, earlier, last⟩ := Option.bind_eq_some_iff.mp reads
    have prior := ih (phasePrefix slots) earlier (by simp)
    obtain ⟨q, phase⟩ := slots e.slot
    rw [phaseAppend, ite_eq_left rfl] at phase
    obtain ⟨p, here, enabled⟩ := Option.bind_eq_some_iff.mp phase
    cases change : e.change with
    | none =>
      simp [change, Atomics.counter] at last
      subst value
      simpa [effect, change] using Steps.step prior here enabled (by simp [change])
    | some c =>
      simp [change, Atomics.counter] at last
      obtain ⟨old, rfl⟩ := last
      simpa [effect, change] using Steps.step prior here enabled (by simp [change, old])

theorem Steps.capacity {code limit xs ys value}
    (compiled : code = requiredAtomics) (fits : limit < 2 ^ 63)
    (steps : Steps code limit (xs ++ ys) value) :
    ∃ s, Admission.replay ⟨limit, [], []⟩ (xs.filterMap Event.change) = some s ∧
      s.valid limit ∧ Agreement xs s ∧ s.free < 2 ^ 63 ∧
      code.counter limit (xs.filterMap Event.change) = some s.free := by
  obtain ⟨_, _, _, agree, _⟩ := steps.conserves compiled fits
  have reads := steps.counter
  rw [List.filterMap_append, Atomics.counterAppend] at reads
  obtain ⟨v, earlier, _⟩ := Option.bind_eq_some_iff.mp reads
  have prior := Steps.ofOrder (phasePrefix fun slot =>
    let ⟨p, eq, _⟩ := agree slot
    ⟨p, eq⟩) earlier
  obtain ⟨s, run, valid, phases, rfl, bound⟩ := prior.conserves compiled fits
  exact ⟨s, run, valid, phases, bound, earlier⟩

theorem Steps.restored {code limit xs value}
    (compiled : code = requiredAtomics) (fits : limit < 2 ^ 63)
    (steps : Steps code limit xs value) (idle : ∀ slot, phaseAt xs slot = some .idle) :
    ∃ s, Admission.replay ⟨limit, [], []⟩ (xs.filterMap Event.change) = some s ∧
      value = s.free ∧ s.free = limit ∧ s.held = [] ∧ s.pending = [] := by
  obtain ⟨s, run, valid, agree, result, _⟩ := steps.conserves compiled fits
  have empty (slot : Slot) : slot ∉ s.held ∧ s.pending.lookup slot = none := by
    obtain ⟨p, eq, h⟩ := agree slot
    rw [idle] at eq
    cases eq
    simpa [Matches, Phase.charged, Phase.pending] using h
  have held := List.eq_nil_iff_forall_not_mem.mpr fun slot => (empty slot).1
  refine ⟨s, run, result, by simpa [held] using valid.1, held, ?_⟩
  apply List.eq_nil_iff_forall_not_mem.mpr
  intro pair mem
  have := List.lookup_eq_none_iff.mp (empty pair.1).2 pair mem
  simp at this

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
  decide (h.code.counter h.limit (h.order.filterMap Event.change) = some h.final) &&
  decide (tasks h.log = tasks h.order ∧ withoutParks (tasks h.order) = expected)

structure Certified (h : History) (expected : List Event) : Prop where
  compiled : h.code = requiredAtomics
  workers : ∀ w, workerTrace h.log w = workerTrace h.order w
  slots : ∀ s, (slotTrace h.order s).foldlM advance .idle = some .idle
  live : ∀ {before after b}, slotTrace h.order (b.worker, b.slot) =
    before ++ .frame b :: after → before.foldlM advance .idle = some (.live b.admission b.fd)
  capacity : ∀ xs ys, h.order = xs ++ ys →
    ∃ s, Admission.replay ⟨h.limit, [], []⟩ (xs.filterMap Event.change) = some s ∧
      s.valid h.limit ∧ Agreement xs s ∧ s.free < 2 ^ 63 ∧
      h.code.counter h.limit (xs.filterMap Event.change) = some s.free
  restored : ∃ s, Admission.replay ⟨h.limit, [], []⟩ (h.order.filterMap Event.change) = some s ∧
    s.free = h.final ∧ h.final = h.limit ∧ s.held = [] ∧ s.pending = []
  observations : tasks h.log = tasks h.order ∧ withoutParks (tasks h.order) = expected

theorem certified {h : History} {expected : List Event} (ok : checks h expected) :
    Certified h expected := by
  simp only [checks, Bool.and_eq_true, decide_eq_true_eq] at ok
  obtain ⟨⟨⟨⟨⟨compiled, fits⟩, workers⟩, slots⟩, reads⟩, seen⟩ := ok
  have steps := Steps.ofOrder (fun slot => ⟨.idle, everySlot slots slot⟩) reads
  obtain ⟨s, run, result, total, held, pending⟩ :=
    steps.restored compiled fits (everySlot slots)
  have final := Int.ofNat_inj.mp result
  refine ⟨compiled, preservesWorkers workers, everySlot slots, frameLive slots, ?_,
    ⟨s, run, final.symm, final.trans total, held, pending⟩, seen⟩
  intro xs ys split
  rw [split] at steps
  exact steps.capacity compiled fits

theorem Certified.frameHeld {h expected} (cert : Certified h expected)
    {before after : List Event} {b : Binding}
    (atFrame : h.order = before ++ .frame b :: after) :
    ∃ s, Admission.replay ⟨h.limit, [], []⟩ (before.filterMap Event.change) = some s ∧
      (b.worker, b.slot) ∈ s.held ∧
      (slotTrace before (b.worker, b.slot)).foldlM advance .idle = some (.live b.admission b.fd) := by
  obtain ⟨s, run, _, agree, _⟩ := cert.capacity _ _ atFrame
  have live := cert.live (b := b) (before := slotTrace before (b.worker, b.slot))
    (after := slotTrace after (b.worker, b.slot))
    (by simp [atFrame, slotTrace, Event.slot])
  obtain ⟨p, eq, mem, _⟩ := agree (b.worker, b.slot)
  rw [phaseAt, live] at eq
  cases eq
  exact ⟨s, run, mem.mpr rfl, live⟩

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
