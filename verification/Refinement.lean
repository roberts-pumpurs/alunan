import Installed
import ReportAction

open Alunan.V3 Occurrence Subject ReportAction

namespace Refinement

-- The history stored in any earlier state survives in every later state.
theorem historyPrefix {p : Program} {s t : State} (run : Steps p s t) :
    s.history <+: t.history := by
  induction run with
  | refl => exact ⟨[], List.append_nil _⟩
  | next m _ _ rest =>
    change m.trace <+: _
    rcases step_history p m with same | ⟨e, emit⟩
    · rwa [same] at rest
    · rw [emit] at rest
      exact (List.prefix_append _ [e]).trans rest

theorem legal {p : Program} {s : State} {a : Action}
    (remaining : Steps p s (.returned a.result a.events)) : a.allows (project s) := by
  cases s with
  | running => exact historyPrefix remaining
  | returned => cases remaining; exact ⟨rfl, rfl⟩
  | stuck => cases remaining

theorem simulate {p : Program} {m : Machine} {a : Action}
    (remaining : Steps p (.running m) (.returned a.result a.events)) :
    Move a (.pending m.trace) (project (step p m)) := by
  have reached : Steps p (.running m) (step p m) := .next _ _ (.refl _)
  have allowed := legal (remaining.remaining reached)
  have extension := step_history p m
  generalize hnext : step p m = next at allowed extension ⊢
  cases next with
  | stuck => exact False.elim allowed
  | running next =>
    change next.trace = m.trace ∨ ∃ e, next.trace = m.trace ++ [e] at extension
    change next.trace <+: a.events at allowed
    change Move a _ (.pending next.trace)
    rcases extension with same | ⟨e, emit⟩
    · rw [same]; exact .silent _
    · rw [emit] at allowed ⊢
      exact .emit _ _ allowed
  | returned v events =>
    change v = a.result ∧ events = a.events at allowed
    have unchanged : events = m.trace := by
      unfold step at hnext
      split at hnext
      · rename_i t _
        cases t with
        | resume _ _ e => cases e <;> cases hnext
        | finish => cases hnext; rfl
      · cases hnext
    change Move a _ (.complete v events)
    rw [← unchanged, allowed.1, allowed.2]
    exact .finish

theorem fromInstalled {p : Program} (contract : installed p) : refines p := by
  refine ⟨contract.1, contract.2.1, ?_⟩
  intro line pat broken hl hp
  obtain ⟨m, hit, entry, spec, _, remaining, finite⟩ := contract.2.2 line pat broken hl hp
  have empty : m.trace = [] := by
    simp only [Program.entry, bind, Option.bind_eq_some_iff] at entry
    obtain ⟨_, _, _, _, _, _, last⟩ := entry
    cases last
    rfl
  have agree : MatchModel.find line pat = hit :=
    Bool.eq_iff_iff.mpr ((MatchModel.correct line pat).trans spec.symm)
  let a := select line pat broken
  have finish : State.returned (response broken hit) (exchange line broken hit) =
      .returned a.result a.events := by
    unfold a select
    rw [agree]
    cases hit <;> cases broken <;> rfl
  rw [finish] at remaining
  exact ⟨m, entry, congrArg View.pending empty, remaining _ (.refl _), finite,
    fun s reach => legal (remaining s reach), fun _ reach => simulate (remaining _ reach)⟩

theorem reportRefines : refines program := fromInstalled Installation.installedCorrect

theorem oneRequest : atMostOnce program := transfer reportRefines

end Refinement
