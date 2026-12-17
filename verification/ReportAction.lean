import MatchModel

open Alunan.V3 Occurrence

namespace ReportAction

-- One report has three possible outcomes. The two handlers are local test installations.
inductive Action where
  | miss
  | accepted (line : List Nat)
  | brokenPipe (line : List Nat)

def select (line pat : List Nat) (broken : Bool) : Action :=
  if MatchModel.find line pat then
    if broken then .brokenPipe line else .accepted line
  else .miss

def Action.events : Action → List Event
  | .miss => []
  | .accepted line =>
    [.request (site false) [.bytes line], .reply (site false) (.ok (.scalar .unit 0))]
  | .brokenPipe line =>
    [.request (site true) [.bytes line], .reply (site true) (.error (.write .BrokenPipe))]

def Action.result : Action → Value
  | .miss => .ok (.scalar .bool 0)
  | .accepted _ => .ok (.scalar .bool 1)
  | .brokenPipe _ => .error (.write .BrokenPipe)

-- A prefix can wait for a reply or for the caller to return after the reply.
inductive View where
  | pending (events : List Event)
  | complete (result : Value) (events : List Event)
  | stuck

def project : State → View
  | .running m => .pending m.trace
  | .returned v events => .complete v events
  | .stuck _ => .stuck

def Action.allows (a : Action) : View → Prop
  | .pending events => events <+: a.events
  | .complete result events => result = a.result ∧ events = a.events
  | .stuck => False

inductive Move (a : Action) : View → View → Prop where
  | silent (before) : Move a (.pending before) (.pending before)
  | emit (before e) : before ++ [e] <+: a.events →
      Move a (.pending before) (.pending (before ++ [e]))
  | finish : Move a (.pending a.events) (.complete a.result a.events)

def requestCount (events : List Event) : Nat :=
  (events.filter fun e => match e with | .request .. => true | _ => false).length

theorem singleRequest (a : Action) : requestCount a.events ≤ 1 := by
  cases a <;> simp [requestCount, Action.events]

theorem noEarlyReply (a : Action) (origin : Site) (v : Value) :
    ¬a.allows (.pending [.reply origin v]) := by
  cases a <;> simp [Action.allows, Action.events, List.prefix_iff_eq_take]

def refines (p : Program) : Prop :=
  p.wellFormed = true ∧ p.assumptions = [] ∧
  ∀ (line pat : List Nat) (broken : Bool), valid p line → valid p pat →
    let a := select line pat broken
    ∃ start,
      p.entry [.bytes line, .bytes pat, .scalar .bool (if broken then 1 else 0)] [] = some start ∧
      project (.running start) = .pending [] ∧
      Steps p (.running start) (.returned a.result a.events) ∧ ¬ Diverges p start ∧
      (∀ s, Steps p (.running start) s → a.allows (project s)) ∧
      (∀ m, Steps p (.running start) (.running m) →
        Move a (.pending m.trace) (project (step p m)))

def atMostOnce (p : Program) : Prop :=
  ∀ (line pat : List Nat) (broken : Bool) (start : Machine),
    valid p line → valid p pat →
    p.entry [.bytes line, .bytes pat, .scalar .bool (if broken then 1 else 0)] [] = some start →
    ∀ s, Steps p (.running start) s → requestCount s.history ≤ 1

theorem transfer {p : Program} (sim : refines p) : atMostOnce p := by
  intro line pat broken start hl hp entry s reach
  obtain ⟨m, initial, _, _, _, legal, _⟩ := sim.2.2 line pat broken hl hp
  rw [entry] at initial
  cases initial
  have allowed := legal s reach
  have pref : s.history <+: (select line pat broken).events := by
    cases s with
    | running => exact allowed
    | stuck => exact False.elim allowed
    | returned v events =>
      change v = _ ∧ events = _ at allowed
      exact ⟨[], by simp [State.history, allowed.2]⟩
  exact Nat.le_trans (List.IsPrefix.length_le (pref.filter _)) (singleRequest _)

end ReportAction
