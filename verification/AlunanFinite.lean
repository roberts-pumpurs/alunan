import Veil.Core.Tools.ModelChecker.Concrete.Checker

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
  edges : Array Edge
  deriving ToJson

variable {ρ σ κ : Type} {th : ρ}
  [BEq σ] [Hashable σ] [Repr σ] [BEq κ] [Repr κ]

private def graph (c : Case σ κ th) (p : SafetyProperty ρ σ) : IO (Array Node) := do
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
    nodes := nodes.push (Node.mk (reprStr s) (p.holdsOn th s) (c.accepts s) edges)
  return nodes

def run {T : Type → Type} [Concrete.LabelTable κ T] [Display κ]
    (c : Case σ κ th) (p : SafetyProperty ρ σ) : IO Unit := do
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
      pure (Json.mkObj [("kind", "exhausted"), ("states", toJson n)], ← graph c p)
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
        ("path", toJson (tr.steps.map fun e => reprStr e.transitionLabel))], ← graph c p)
    | .cancelled | .noViolationFound _ (.earlyTermination _) =>
      pure (Json.mkObj [("kind", "unknown")], #[])
    | _ => throw <| IO.userError "unexpected Veil outcome"
  let report := Json.mkObj [("version", toJson 1), ("property", toJson p.name.toString),
    ("assumptions", toJson c.assumptions), ("bounds", toJson c.bounds),
    ("stream", toJson (c.stream.map Prod.fst)),
    ("initial", toJson (reprStr c.initial)), ("nodes", toJson nodes),
    ("witness", toJson (c.witness.map reprStr)), ("search", search)]
  IO.FS.writeFile "graph.json" report.compress

end AlunanFinite
