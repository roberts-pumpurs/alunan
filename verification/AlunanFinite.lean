import Veil.Core.Tools.ModelChecker.Concrete.Checker
import Veil.Core.Tools.LivenessMC.LivenessMC

open Lean Veil Veil.ModelChecker
namespace AlunanFinite

structure Event where
  actor : String
  «action» : String
  input : String
  effect : String
  site : String
  deriving ToJson

inductive Stop where
  | cancelWait | cancelRead | timeoutRead | eof | cancelWrite | timeoutWrite | writeZero
  deriving ToJson

-- A terminal alternative at a byte boundary within one exchange.
structure Interruption where
  stop : Stop
  after : Nat
  reply : List Nat
  deriving ToJson

structure Exchange where
  input : List Nat
  output : List Nat
  interruptions : List Interruption := []
  deriving ToJson

structure Schedule where
  read : Nat
  write : Nat
  deriving ToJson

structure StreamPlan where
  setup : Exchange
  finish : Exchange
  schedules : List Schedule
  deriving ToJson

-- A finite deterministic action table. Include each choice in the action arguments.
structure Case {ρ : Type} (σ κ : Type) (th : ρ) where
  spec : Name
  system : EnumerableTransitionSystem ρ (List ρ) σ (List σ) Int κ (Transitions κ Int σ) th
  picks : Unit → PickSource σ κ
  initial : σ
  labels : List κ
  reference : σ → κ → Option σ
  terminal : σ → Bool
  observe : σ → κ → σ → Event
  witness : List κ
  accepts : σ → Bool
  assumptions : List String
  bounds : List String
  cutoff : Option Nat := none
  weakFair : List κ := []
  stream : Option (StreamPlan × (σ → κ → σ → Exchange)) := none

structure Edge where
  label : String
  event : Event
  destination : Nat
  wire : Option Exchange
  deriving ToJson

structure Node where
  summary : String
  safe : Bool
  accepted : Bool
  pending : Option Bool
  edges : Array Edge
  deriving ToJson

variable {ρ σ κ : Type} {th : ρ}
  [BEq σ] [Hashable σ] [Repr σ] [BEq κ] [Repr κ]

-- Every pending obligation must eventually clear. A continuously enabled
-- action in weakFair must occur, including its exact argument.
private def temporal [LawfulBEq σ] [Hashable κ] (c : Case σ κ th)
    (name : Name) (pending : σ → Bool) : IO Json := do
  letI : Inhabited σ := ⟨c.initial⟩
  let fair := c.weakFair.map fun a =>
    let label := Name.mkSimple (reprStr a)
    let enabled : Lasso.Formula (LivenessMC.LivenessAtom ρ σ κ) :=
      .atom (.enabled label (· == a))
    let taken := Lasso.Formula.atom (LivenessMC.LivenessAtom.taken (ρ := ρ) (σ := σ) label (· == a))
    Lasso.Formula.always (.eventually (.or (.not enabled) taken))
  let clear : Lasso.Formula (LivenessMC.LivenessAtom ρ σ κ) :=
    .not (.atom (.state { name, property := fun _ s => pending s = true }))
  let spec := LivenessMC.LivenessProperty.ofFormula name
    (.implies (Lasso.Formula.conj fair) (.always (.eventually clear)))
  let result := match LivenessMC.checkFair c.system spec with
    | .empty n => Json.mkObj [("kind", "exhausted"), ("product_states", toJson n)]
    | .nonEmpty _ _ => Json.mkObj [("kind", "violation")]
  return Json.mkObj [("predicate", toJson name.toString),
    ("formula", "always eventually not pending"), ("safety", "established"),
    ("weak_fair", toJson (c.weakFair.map reprStr)), ("result", result)]

private def graph (c : Case σ κ th) (p : SafetyProperty ρ σ)
    (progress : Option (Name × (σ → Bool))) : IO (Array Node) := do
  unless c.system.initStates == [c.initial] do throw <| IO.userError "unexpected initial states"
  let mut seen : Std.HashMap σ Nat := ({} : Std.HashMap σ Nat).insert c.initial 0
  let mut work := #[c.initial]
  let mut nodes := #[]
  while h : nodes.size < work.size do
    let s := work[nodes.size]
    let out := c.system.tr th s
    unless out.failures.isEmpty do throw <| IO.userError s!"assertion failed at {repr s}"
    let expected := c.labels.filterMap fun a => (c.reference s a).map (a, ·)
    unless expected.length == out.successes.length && expected.all out.successes.contains do
      throw <| IO.userError s!"transition mismatch at {repr s}"
    if out.successes.isEmpty && !c.terminal s then throw <| IO.userError s!"deadlock at {repr s}"
    let mut edges := #[]
    for (a, next) in expected do
      let dest := seen.getD next work.size
      if dest == work.size then
        seen := seen.insert next dest
        work := work.push next
      edges := edges.push (Edge.mk (reprStr a) (c.observe s a next) dest
        (c.stream.map fun (_, project) => project s a next))
    nodes := nodes.push (Node.mk (reprStr s) (p.holdsOn th s) (c.accepts s)
      (progress.map fun (_, pending) => pending s) edges)
  return nodes

def run [LawfulBEq σ] [Hashable κ] {T : Type → Type} [Concrete.LabelTable κ T] [Display κ]
    (c : Case σ κ th) (p : SafetyProperty ρ σ)
    (progress : Option (Name × (σ → Bool)) := none) : IO Unit := do
  if progress.isNone && !c.weakFair.isEmpty then throw <| IO.userError "fairness requires a progress claim"
  unless c.weakFair.all c.labels.contains do throw <| IO.userError "unknown fair action"
  unless c.spec == p.name do throw <| IO.userError s!"wrong property, expected {c.spec}"
  let opts : SearchParameters ρ σ := {
    invariants := [p]
    terminating := { property := fun _ s => c.terminal s = true }
    earlyTerminationConditions := [.foundViolatingState, .assertionFailed, .deadlockOccurred] ++
      c.cutoff.toList.map .reachedDepthBound
  }
  let result ← Concrete.findReachable (σₕ := UInt64) (ShardOf := fun α => Std.HashMap UInt64 α)
    c.system c.picks opts none 0 (← IO.CancelToken.new)
  let (search, nodes) ← match result with
    | .noViolationFound n .exploredAllReachableStates =>
      pure (Json.mkObj [("kind", "exhausted"), ("states", toJson n)], ← graph c p progress)
    | .foundViolation _ (.safetyFailure [name]) (some tr) _ =>
      unless name == p.name && tr.initialState == c.initial && tr.failingStep.isNone do
        throw <| IO.userError "wrong property or initial state in counterexample"
      let mut s := c.initial
      for edge in tr.steps do
        unless c.reference s edge.transitionLabel == some edge.nextState do
          throw <| IO.userError "invalid counterexample step"
        s := edge.nextState
      if p.holdsOn th s then throw <| IO.userError "trace does not violate the property"
      pure (Json.mkObj [("kind", "violation"),
        ("path", toJson (tr.steps.map fun e => reprStr e.transitionLabel))], ← graph c p progress)
    | .cancelled | .noViolationFound _ (.earlyTermination _) =>
      pure (Json.mkObj [("kind", "unknown")], #[])
    | _ => throw <| IO.userError "unexpected Veil outcome"
  let live ← match progress, result with
    | some (name, pending), .noViolationFound _ .exploredAllReachableStates =>
      temporal c name pending
    | _, _ => pure Json.null
  let report := Json.mkObj [("version", toJson 1), ("property", toJson p.name.toString),
    ("assumptions", toJson c.assumptions), ("bounds", toJson c.bounds),
    ("progress", live), ("stream", toJson (c.stream.map Prod.fst)),
    ("initial", toJson (reprStr c.initial)), ("nodes", toJson nodes),
    ("witness", toJson (c.witness.map reprStr)), ("search", search)]
  IO.FS.writeFile "graph.json" report.compress

end AlunanFinite
