import TaskLaunch

open TaskLaunch Subject
namespace TaskClaim

structure Case where
  graph : String
  initial : List Nat
  decision : Decision
  final : List Nat

def cases : List Case := [
  ⟨"a b;b", [0, 0], .start 1, [0, 1]⟩,
  ⟨"a b;b", [0, 1], .wait, [0, 1]⟩,
  ⟨"a b;b", [0, 2], .start 0, [1, 2]⟩,
  ⟨"a b;b", [0, 3], .done, [0, 3]⟩,
  ⟨"a b;b", [0, 4], .done, [0, 4]⟩,
  ⟨"a b;b", [4, 1], .wait, [4, 1]⟩,
  ⟨"a b;b", [4, 2], .done, [4, 2]⟩,
  ⟨"a b c;b;c", [0, 2, 3], .done, [0, 2, 3]⟩,
  ⟨"a b c;b;c", [0, 2, 2], .start 0, [1, 2, 2]⟩,
  ⟨"a z;b", [0, 2], .missing 2, [0, 2]⟩]

set_option maxRecDepth 16384

theorem eligible : program.assumptions = [] ∧ ∀ c ∈ cases,
    observe c.graph c.initial = some (c.decision, c.final) := by decide +kernel

def observations := cases.mapM fun c => do
  let (decision, final) ← observe c.graph c.initial
  let header := match decision with
    | .start task => [0, task]
    | .wait => [1, 0]
    | .done => [2, 0]
    | .missing offset => [3, offset]
  return [bytes c.graph, c.initial, header ++ final]

end TaskClaim
