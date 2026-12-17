import FragmentCases

open FragmentCases

namespace Dispatch

-- Slots are local to each worker. Admission numbers span the test run.
structure Binding where
  admission : Nat
  worker : Nat
  slot : Nat
  fd : Nat
  base : Nat
  message : Nat
  stack : Nat
  fragment : Nat
  limit : Nat
  deriving DecidableEq, BEq

def Binding.valid (b : Binding) : Bool :=
  b.base ≤ b.message && b.message + 1048576 ≤ b.stack &&
  b.stack ≤ b.fragment && b.fragment < b.limit

def separate (a b : Binding) : Bool :=
  a.valid && b.valid && a.admission != b.admission && a.fd != b.fd &&
  (a.worker != b.worker || a.slot != b.slot) &&
  (a.limit ≤ b.base || b.limit ≤ a.base)

def tag : Kind → Nat
  | .Idle => 0
  | .Text => 1
  | .Binary => 2

structure Progress where
  active : Nat
  used : Nat
  validated : Nat

def represents (p : Progress) (s : Snapshot) : Bool :=
  p.active == tag s.active && p.used == (if s.active == .Idle then 0 else 1) &&
  p.validated == (if s.active == .Text then 1 else 0)

structure Sample where
  actor : Nat
  storage : Binding
  frame : Frame
  input : List Nat
  output : List Nat
  entry : Progress
  result : Progress

def matchesStep (before after : Snapshot) (s : Sample) : Bool :=
  match interleaved.stream with
  | none => false
  | some (_, encode) =>
    let bytes := encode before s.frame after
    bytes.input == s.input && bytes.output == s.output &&
      represents s.entry before && represents s.result after

abbrev Pool := Nat → Snapshot

def bound (a b : Binding) (s : Sample) : Bool :=
  decide (s.actor = s.storage.admission ∧ (s.storage = a ∨ s.storage = b))

def replay (a b : Binding) (pool : Pool) : List Sample → Option Pool
  | [] => some pool
  | s :: rest => do
    guard (bound a b s)
    let next ← interleaved.reference (pool s.actor) s.frame
    guard (matchesStep (pool s.actor) next s)
    replay a b (fun i => if i = s.actor then next else pool i) rest

inductive Follows (a b : Binding) : Pool → List Sample → Pool → Prop where
  | stop (p) : Follows a b p [] p
  | advance {p q : Pool} {s : Sample} {rest : List Sample} {next : Snapshot}
      (bound : s.actor = s.storage.admission ∧ (s.storage = a ∨ s.storage = b))
      (step : interleaved.reference (p s.actor) s.frame = some next)
      (bytes : matchesStep (p s.actor) next s)
      (tail : Follows a b (fun i => if i = s.actor then next else p i) rest q) :
      Follows a b p (s :: rest) q

theorem checked {a b : Binding} {p q : Pool} {samples : List Sample}
    (result : replay a b p samples = some q) : Follows a b p samples q := by
  induction samples generalizing p with
  | nil => simp [replay] at result; subst q; exact .stop _
  | cons s rest ih =>
    by_cases valid : bound a b s
    · cases h : interleaved.reference (p s.actor) s.frame with
      | none => simp [replay, valid, h] at result
      | some next =>
        by_cases bytes : matchesStep (p s.actor) next s
        · simp [replay, valid, h, bytes] at result
          exact .advance (of_decide_eq_true valid) h bytes (ih result)
        · simp [replay, guard, failure, valid, h, bytes] at result
    · simp [replay, guard, valid] at result

theorem sessions {a b : Binding} {p q : Pool} {samples : List Sample}
    (history : Sessions p) (run : Follows a b p samples q) : Sessions q := by
  induction run with
  | stop => exact history
  | advance _ step _ _ ih => exact ih (.advance _ _ history step)

def initial : Pool := fun _ => interleaved.initial

theorem untouched {a b : Binding} {p q : Pool} {samples : List Sample}
    (run : Follows a b p samples q) {i : Nat}
    (ha : i ≠ a.admission) (hb : i ≠ b.admission) : q i = p i := by
  induction run with
  | stop => rfl
  | @advance p q s rest next live _ _ _ ih =>
    have other : i ≠ s.actor := by
      rcases live with ⟨eq, rfl | rfl⟩ <;> simp_all
    simpa [other] using ih

def complete (q : Pool) (a b : Binding) : Bool :=
  (q a.admission).delivered != .Idle && (q b.admission).delivered != .Idle

def Delivered (q : Pool) (a b : Binding) : Prop :=
  ∀ i, i = a.admission ∨ i = b.admission →
    (q i).delivered = (q i).expected ∧ (q i).delivered ≠ .Idle

theorem delivered {q : Pool} {a b : Binding} (history : Sessions q)
    (done : complete q a b) : Delivered q a b := by
  intro i hi
  have same := sameTypeAcrossSessions history i
  change (q i).delivered = .Idle ∨ (q i).delivered = (q i).expected at same
  simp [complete] at done
  have sent : (q i).delivered ≠ .Idle := by rcases hi with rfl | rfl <;> simp_all
  exact ⟨same.resolve_left sent, sent⟩

def accepts (a b : Binding) (samples : List Sample) : Bool :=
  separate a b && match replay a b initial samples with
    | none => false
    | some q => complete q a b

def Verified (a b : Binding) (samples : List Sample) : Prop :=
  separate a b ∧ ∃ q, Follows a b initial samples q ∧ Delivered q a b

theorem refines {a b : Binding} {samples : List Sample} (h : accepts a b samples) :
    Verified a b samples := by
  obtain ⟨apart, done⟩ := Bool.and_eq_true_iff.mp h
  cases result : replay a b initial samples with
  | none => simp [result] at done
  | some q =>
    have run := checked result
    exact ⟨apart, q, run, delivered (sessions .start run) (by simpa [result] using done)⟩

-- The dispatcher retires a and admits c in its slot. Only b stays live.
def replaces (a b c : Binding) : Prop :=
  separate a b ∧ separate c b ∧ a.worker = c.worker ∧ a.slot = c.slot ∧
  a.admission < b.admission ∧ b.admission < c.admission

instance (a b c : Binding) : Decidable (replaces a b c) := by unfold replaces; infer_instance

def reuse (a b c : Binding) (earlier later : List Sample) : Bool :=
  decide (replaces a b c) && match replay a b initial earlier with
    | none => false
    | some p => pending (p a.admission) && pending (p b.admission) &&
      match replay c b p later with
      | none => false
      | some q => complete q c b

def Reused (a b c : Binding) (earlier later : List Sample) : Prop :=
  replaces a b c ∧ ∃ p q, Follows a b initial earlier p ∧
    pending (p a.admission) ∧ pending (p b.admission) ∧
    p c.admission = interleaved.initial ∧ Follows c b p later q ∧
    q a.admission = p a.admission ∧ Delivered q c b

theorem reused {a b c : Binding} {earlier later : List Sample}
    (h : reuse a b c earlier later) : Reused a b c earlier later := by
  obtain ⟨slots, done⟩ := Bool.and_eq_true_iff.mp h
  have live := of_decide_eq_true slots
  obtain ⟨_, _, _, _, ab, bc⟩ := live
  cases first : replay a b initial earlier with
  | none => simp [first] at done
  | some p =>
    cases second : replay c b p later with
    | none => simp [first, second] at done
    | some q =>
      simp only [first, second, Bool.and_eq_true] at done
      have left := checked first
      have right := checked second
      exact ⟨of_decide_eq_true slots, p, q, left, done.1.1, done.1.2,
        untouched left (by omega) (by omega), right, untouched right (by omega) (by omega),
        delivered (sessions (sessions .start left) right) done.2⟩

end Dispatch
