import FragmentCases

open FragmentCases

namespace Dispatch

-- Two live connections on the same worker, from acceptance to the first
-- complete message on each. A new admission needs a new binding.
structure Binding where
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
  a.valid && b.valid && a.slot != b.slot && a.fd != b.fd &&
  (a.limit ≤ b.base || b.limit ≤ a.base)

structure Sample where
  actor : Nat
  storage : Binding
  frame : Frame
  input : List Nat
  output : List Nat
  active : Nat
  used : Nat

def tag : Kind → Nat
  | .Idle => 0
  | .Text => 1
  | .Binary => 2

def matchesStep (before after : Snapshot) (s : Sample) : Bool :=
  match interleaved.stream with
  | none => false
  | some (_, encode) =>
    let bytes := encode before s.frame after
    bytes.input == s.input && bytes.output == s.output &&
      s.active == tag after.active && s.used == (if after.active == .Idle then 0 else 1)

abbrev Pool := Nat → Snapshot

def bound (a b : Binding) (s : Sample) : Bool :=
  decide (s.actor < 2 ∧ s.storage = (if s.actor = 0 then a else b))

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
      (bound : s.actor < 2 ∧ s.storage = (if s.actor = 0 then a else b))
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

def accepts (a b : Binding) (samples : List Sample) : Bool :=
  separate a b && match replay a b initial samples with
    | none => false
    | some q => (q 0).delivered != .Idle && (q 1).delivered != .Idle

def Verified (a b : Binding) (samples : List Sample) : Prop :=
    separate a b ∧ ∃ q, Follows a b initial samples q ∧
      ∀ i, i < 2 → (q i).delivered = (q i).expected ∧ (q i).delivered ≠ .Idle

theorem refines {a b : Binding} {samples : List Sample} (h : accepts a b samples) :
    Verified a b samples := by
  unfold accepts at h
  obtain ⟨apart, done⟩ := Bool.and_eq_true_iff.mp h
  cases result : replay a b initial samples with
  | none => simp [result] at done
  | some q =>
    have run := checked result
    refine ⟨apart, q, run, ?_⟩
    intro i hi
    have same := sameTypeAcrossSessions (sessions .start run) i
    change (q i).delivered = .Idle ∨ (q i).delivered = (q i).expected at same
    simp [result] at done
    have delivered : (q i).delivered ≠ .Idle := by
      have : i = 0 ∨ i = 1 := by omega
      rcases this with rfl | rfl <;> simp_all
    exact ⟨same.resolve_left delivered, delivered⟩

end Dispatch
