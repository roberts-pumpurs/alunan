import Scheduler

namespace Storage

open Dispatch Scheduler

-- Allocation and unmapping supply bounds independently of readFrame.
inductive Observation where
  | allocate (worker slot fd base stack limit : Nat)
  | read (b : Binding)
  | release (worker slot base limit : Nat)
  deriving DecidableEq

def memory : Action → List Observation
  | .admit b => [.allocate b.worker b.slot b.fd b.base b.stack b.limit]
  | .frame s _ => [.read s.storage]
  | .retire b _ => [.read b, .release b.worker b.slot b.base b.limit]

def schedule : Action → List Event
  | .admit b => [start b]
  | .frame s _ => [.frame s.storage]
  | .retire b _ => close b

def accepts (h : History) (log : List Observation) (xs : List Action) : Bool :=
  checks h (xs.flatMap schedule) && decide (log = xs.flatMap memory) &&
    match replay initial xs with
    | none => false
    | some q => q.live.isEmpty

structure Verified (h : History) (log : List Observation) (xs : List Action) : Prop where
  scheduler : Certified h (xs.flatMap schedule)
  storage : log = xs.flatMap memory
  ended : ∃ q, replay initial xs = some q ∧ q.live = []
  each : ∀ before e after, xs = before ++ e :: after →
    ∃ p r, replay initial before = some p ∧ Invariant p ∧ step p e = some r ∧ Invariant r

theorem refines {h log xs} (ok : accepts h log xs) : Verified h log xs := by
  simp only [accepts, Bool.and_eq_true, decide_eq_true_eq] at ok
  obtain ⟨⟨sched, observations⟩, done⟩ := ok
  cases run : replay initial xs with
  | none => simp [run] at done
  | some q =>
    refine ⟨certified sched, observations, ⟨q, run, by simpa [run] using done⟩, ?_⟩
    intro before e after eq
    rw [eq] at run
    obtain ⟨p, first, inv, rest⟩ := prefixes run
    rw [replay, List.foldlM_cons] at rest
    obtain ⟨r, action, _⟩ := Option.bind_eq_some_iff.mp rest
    exact ⟨p, r, first, inv, action, inv.preserve action⟩

-- Even when a worker reuses a slot, the new admission starts with no prefix.
theorem firstText {p q r : State} {b : Binding} {s : Sample} {recipient}
    (inv : Invariant p) (admit : step p (.admit b) = some q)
    (read : step q (.frame s recipient) = some r)
    (bound : s.storage = b) (text : s.frame = .StartText) :
    s.entry.active = 0 ∧ s.entry.used = 0 ∧ s.entry.validated = 0 ∧
    (r.pool s.actor).data = s.chunk := by
  obtain ⟨_, fresh, same⟩ := admission inv admit
  obtain ⟨_, actor, _, next, _, bytes, rfl⟩ := frameStep read
  have entry : represents s.entry (q.pool s.actor) := by
    simp only [matchesStep, matchesInput, Bool.and_eq_true] at bytes
    exact bytes.1.1.1.2
  rw [same, actor, bound, fresh] at entry
  change (s.entry.active == 0 && s.entry.used == 0 && s.entry.validated == 0) = true at entry
  simp at entry
  exact ⟨entry.1.1, entry.1.2, entry.2, by simp [Sample.update, text]⟩

def Isolated (before : List Action) (old peer fresh : Binding)
    (invalid : Option (Sample × Nat)) (s : Sample) (dest : Option Nat) : Prop :=
  ∃ p q, replay initial before = some p ∧
    replay p [.retire old invalid, .admit fresh, .frame s dest] = some q ∧
    q.retired old.admission ∧ peer ∈ q.live ∧ q.pool peer.admission = p.pool peer.admission ∧
    s.entry.active = 0 ∧ s.entry.used = 0 ∧ s.entry.validated = 0 ∧
    (q.pool s.actor).data = s.chunk

theorem Verified.replacement {h log xs before after old peer fresh invalid s dest}
    (ok : Verified h log xs)
    (shape : xs = before ++ .retire old invalid :: .admit fresh :: .frame s dest :: after)
    (live : (replay initial before).any (fun p => peer ∈ p.live))
    (other : peer.admission ≠ old.admission)
    (bound : s.storage = fresh) (text : s.frame = .StartText) :
    Isolated before old peer fresh invalid s dest := by
  obtain ⟨_, run, _⟩ := ok.ended
  rw [shape] at run
  obtain ⟨p, first, inv, rest⟩ := prefixes run
  simp [first] at live
  simp only [replay, List.foldlM_cons] at rest
  obtain ⟨r, close, rest⟩ := Option.bind_eq_some_iff.mp rest
  obtain ⟨t, admit, rest⟩ := Option.bind_eq_some_iff.mp rest
  obtain ⟨q, read, _⟩ := Option.bind_eq_some_iff.mp rest
  have retired := (retirement inv close).1
  have later : replay r [.admit fresh, .frame s dest] = some q := by
    simp [replay, admit, read]
  have through : replay p [.retire old invalid, .admit fresh, .frame s dest] = some q := by
    simp [replay, close, admit, read]
  have distinct : s.actor ≠ peer.admission := by
    rw [(frameStep read).2.1, bound]
    have seen := (inv.storage peer live).2
    have unseen := (admission (inv.preserve close) admit).1
    simp [step] at close
    rw [← close.2] at unseen
    exact fun eq => unseen (eq.symm ▸ seen)
  have kept := untouched through live (by simp [Action.affects, Ne.symm other, distinct])
  exact ⟨p, q, first, through, (staysRetired retired later).1, kept.1, kept.2,
    firstText (inv.preserve close) admit read bound text⟩

end Storage
