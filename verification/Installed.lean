import Matcher
open Alunan.V3 Subject Occurrence

namespace Installation

def arguments (line pat : List Nat) (broken : Bool) : List Value :=
  [.bytes line, .bytes pat, .scalar .bool (if broken then 1 else 0)]

def launch (line pat : List Nat) (broken : Bool) : Machine :=
  ⟨program.root.start 0 (arguments line pat broken), [], [], []⟩

-- Return to report's branch, then to the selected arm in installed.
def stack (line pat : List Nat) (broken : Bool) : Matcher.Stack :=
  let arm := if broken then 1 else 2
  let selected := if broken then program.helpers[0] else program.helpers[1]
  let report := selected.start arm [.bytes line, .bytes pat]
  let root := program.root.start 0 (arguments line pat broken)
  [⟨{report with offset := 1}, 2, none⟩, ⟨{root with block := arm, offset := 1}, arm + 2, none⟩]

theorem installedCorrect : installed program := by
  refine ⟨checked, rfl, ?_⟩
  intro line pat broken hl hp
  obtain ⟨hit, spec, loop⟩ := Matcher.search line pat (stack line pat broken) hl
  refine ⟨launch line pat broken, hit, ?_, spec, ?_⟩
  · have params : program.root.params = [.bytes, .bytes, .bool] := rfl
    unfold valid at hl hp
    cases broken <;> simp [Program.entry, params, hl, hp, guard] <;> rfl
  · have enter : explore program 3 (.running (launch line pat broken)) =
        Matcher.start line pat (stack line pat broken) := by
      cases broken <;> cbv
    have finish : explore program 20 (Matcher.done (stack line pat broken) hit) =
        .returned (response broken hit) (exchange line broken hit) := by
      cases broken <;> cases hit <;> cbv
    exact Matcher.total ((Steps.of_explore enter).trans (loop.trans (Steps.of_explore finish)))

theorem runCorrect : runs program := by
  intro line pat broken hl hp
  obtain ⟨m, hit, entry, spec, ⟨budget, run⟩, _⟩ :=
    installedCorrect.2.2 line pat broken hl hp
  refine ⟨hit, budget, spec, ?_⟩
  intro n enough
  simp [Program.run, checked, guard, entry, explore.stable run n enough]

-- The same six calls run in both Alunan engines in handlers.alu.in.
private def check (line pat : List Nat) (broken hit : Bool) : Prop :=
  program.run 256 (arguments line pat broken) = some (.returned (response broken hit) (exchange line broken hit))

example : check [97] [97] false true := by unfold check; decide +kernel
example : check [97, 98, 99] [98, 99] true true := by unfold check; decide +kernel
example : check [97, 98, 99] [98, 99] false true := by unfold check; decide +kernel
example : check [97, 98, 99] [100] true false := by unfold check; decide +kernel
example : check [] [] true true := by unfold check; decide +kernel
example : check [97, 98, 99] [97] true true := by unfold check; decide +kernel

end Installation
