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

theorem firstText {p q waiting r : State} {b : Binding} {s : Sample} {recipient gap}
    (inv : Invariant p) (admit : step p (.admit b) = some q)
    (between : replay q gap = some waiting) (other : ∀ e ∈ gap, ¬ e.affects b.admission)
    (read : step waiting (.frame s recipient) = some r)
    (id : s.actor = b.admission) (text : s.frame = .StartText) :
    s.storage = b ∧ b ∈ waiting.live ∧ waiting.pool b.admission = emptyMessage ∧
    s.entry.active = 0 ∧ s.entry.used = 0 ∧ s.entry.validated = 0 ∧
    (r.pool s.actor).data = s.chunk := by
  obtain ⟨_, fresh, same, live⟩ := admission inv admit
  obtain ⟨still, kept⟩ := untouched between live other
  rw [same, fresh] at kept
  obtain ⟨here, actor, _, next, _, bytes, rfl⟩ := frameStep read
  have bound : s.storage = b := by
    by_contra diff
    exact (disjoint (checked (inv.preserve admit) between) here still diff).1 (actor.symm.trans id)
  have entry : represents s.entry (waiting.pool s.actor) := by
    simp only [matchesStep, matchesInput, Bool.and_eq_true] at bytes
    exact bytes.1.1.1.2
  rw [id, kept] at entry
  change (s.entry.active == 0 && s.entry.used == 0 && s.entry.validated == 0) = true at entry
  simp at entry
  exact ⟨bound, still, kept, entry.1.1, entry.1.2, entry.2, by simp [Sample.update, text]⟩

def Isolated (before intervening gap : List Action) (old peer fresh : Binding)
    (invalid : Option (Sample × Nat)) (s : Sample) (dest : Option Nat) : Prop :=
  ∃ p closed available admitted waiting q, replay initial before = some p ∧
    step p (.retire old invalid) = some closed ∧ replay closed intervening = some available ∧
    step available (.admit fresh) = some admitted ∧ replay admitted gap = some waiting ∧
    step waiting (.frame s dest) = some q ∧
    q.retired old.admission ∧ q.pool old.admission = p.pool old.admission ∧
    peer ∈ closed.live ∧ closed.pool peer.admission = p.pool peer.admission ∧
    (peer ∈ admitted.live ↔ peer ∈ available.live) ∧
    admitted.pool peer.admission = available.pool peer.admission ∧
    q.live = waiting.live ∧ q.pool peer.admission = waiting.pool peer.admission ∧
    s.storage = fresh ∧ fresh ∈ waiting.live ∧ waiting.pool fresh.admission = emptyMessage ∧
    s.entry.active = 0 ∧ s.entry.used = 0 ∧ s.entry.validated = 0 ∧
    (q.pool s.actor).data = s.chunk

theorem Verified.replacement {h log xs before intervening gap after old peer fresh invalid s dest}
    (ok : Verified h log xs)
    (shape : xs = before ++ .retire old invalid ::
      (intervening ++ .admit fresh :: (gap ++ .frame s dest :: after)))
    (live : (replay initial before).any (fun p => peer ∈ p.live))
    (other : peer.admission ≠ old.admission)
    (quiet : ∀ e ∈ gap, ¬ e.affects fresh.admission)
    (id : s.actor = fresh.admission) (text : s.frame = .StartText) :
    Isolated before intervening gap old peer fresh invalid s dest := by
  obtain ⟨_, run, _⟩ := ok.ended
  rw [shape] at run
  obtain ⟨p, first, inv, rest⟩ := prefixes run
  simp [first] at live
  simp only [replay, List.foldlM_cons, List.foldlM_append] at rest
  obtain ⟨closed, close, rest⟩ := Option.bind_eq_some_iff.mp rest
  obtain ⟨available, prior, rest⟩ := Option.bind_eq_some_iff.mp rest
  obtain ⟨admitted, admit, rest⟩ := Option.bind_eq_some_iff.mp rest
  obtain ⟨waiting, between, rest⟩ := Option.bind_eq_some_iff.mp rest
  obtain ⟨q, read, _⟩ := Option.bind_eq_some_iff.mp rest
  have later : replay closed (intervening ++ .admit fresh :: (gap ++ [.frame s dest])) = some q := by
    simp [replay, List.foldlM_append, prior, admit, between, read]
  obtain ⟨retired, unchanged⟩ := retirement inv close
  obtain ⟨still, frozen⟩ := staysRetired retired later
  have present : peer ∈ closed.live := by
    simp [step] at close
    rw [← close.2]
    exact List.mem_filter.mpr ⟨live, bne_iff_ne.mpr other⟩
  have ready := checked (inv.preserve close) prior
  have seen : peer.admission ∈ available.seen := by
    rcases liveOrRetired (inv.preserve close) present prior with here | gone
    · exact (ready.storage _ here).2
    · exact gone.1
  obtain ⟨unseen, _, kept, _⟩ := admission ready admit
  have distinct : peer.admission ≠ fresh.admission := fun eq => unseen (eq ▸ seen)
  have peers : peer ∈ admitted.live ↔ peer ∈ available.live := by
    simp [step] at admit
    rw [← admit.2]
    simp [show peer ≠ fresh from fun eq => distinct (congrArg Binding.admission eq)]
  have start := firstText ready admit between quiet read id text
  obtain ⟨_, _, _, _, _, _, rfl⟩ := frameStep read
  exact ⟨p, closed, available, admitted, waiting, _, first, close, prior, admit, between, read,
    still, by rw [frozen, unchanged], present, by rw [unchanged], peers, by rw [kept],
    rfl, ite_eq_right (id.symm ▸ distinct : peer.admission ≠ s.actor), start⟩

end Storage
