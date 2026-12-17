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

end Storage
