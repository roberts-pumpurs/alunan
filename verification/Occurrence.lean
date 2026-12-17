import Alunan
open Alunan.V3

namespace Occurrence

-- Mathematical offsets, independent of the matcher's stopping condition.
def agrees (line pat : List Nat) (offset count : Nat) : Prop :=
  ∀ i, i < count → line[offset + i]? = pat[i]?

def contains (line pat : List Nat) : Prop :=
  ∃ offset, offset + pat.length ≤ line.length ∧ agrees line pat offset pat.length

-- A finite return, the same result after every reachable prefix, and no infinite run.
def returns (p : Program) (m : Machine) (v : Value) (trace : List Event) : Prop :=
  (∃ n, explore p n (.running m) = .returned v trace) ∧
  (∀ state, Steps p (.running m) state → Steps p state (.returned v trace)) ∧
  ¬ Diverges p m

def valid (p : Program) (xs : List Nat) := (Value.bytes xs).valid p.bits .bytes = true

def matcher (p : Program) (index : Nat) : Prop :=
  p.wellFormed = true ∧ p.assumptions = [] ∧
  ∃ body, p.lookup index = some body ∧ body.params = [.bytes, .bytes] ∧ body.result = .bool ∧
    ∀ line pat, valid p line → valid p pat →
      ∃ hit : Bool, (hit = true ↔ contains line pat) ∧
        returns p ⟨body.start index [.bytes line, .bytes pat], [], [], []⟩
          (.scalar .bool (if hit then 1 else 0)) []

def response (broken hit : Bool) : Value :=
  if broken && hit then .error (.write .BrokenPipe)
  else .ok (.scalar .bool (if hit then 1 else 0))

def site (broken : Bool) : Site :=
  ⟨if broken then 1 else 2, 1, 0, "Output.line".toList.map Char.toNat, if broken then 4 else 5⟩

def answer (broken : Bool) : Value :=
  if broken then .error (.write .BrokenPipe) else .ok (.scalar .unit 0)

def exchange (line : List Nat) (broken hit : Bool) : List Event :=
  if hit then [.request (site broken) [.bytes line], .reply (site broken) (answer broken)] else []

def installed (p : Program) : Prop :=
  p.wellFormed = true ∧ p.assumptions = [] ∧
  ∀ (line pat : List Nat) (broken : Bool), valid p line → valid p pat →
    ∃ (m : Machine) (hit : Bool),
      p.entry [.bytes line, .bytes pat, .scalar .bool (if broken then 1 else 0)] [] = some m ∧
      (hit = true ↔ contains line pat) ∧ returns p m (response broken hit) (exchange line broken hit)

def runs (p : Program) : Prop :=
  ∀ (line pat : List Nat) (broken : Bool), valid p line → valid p pat →
    ∃ (hit : Bool) (budget : Nat), (hit = true ↔ contains line pat) ∧
      ∀ n, budget ≤ n →
        p.run n [.bytes line, .bytes pat, .scalar .bool (if broken then 1 else 0)] =
          some (.returned (response broken hit) (exchange line broken hit))

end Occurrence
