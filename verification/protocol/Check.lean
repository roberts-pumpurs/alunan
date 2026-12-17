import Guard

open Retry Veil Veil.ModelChecker
deriving instance BEq for Retry.Theory

abbrev Snapshot := Retry.State (FieldConcreteType Worker Phase Key)
abbrev Action := Retry.Label Worker Phase Key

abbrev Result := ModelCheckingResult Config Snapshot Action UInt64

def check (th : Config) (bound : Option Nat := none) : IO Result := do
  let opts : SearchParameters Config Snapshot := {
    invariants := [{ name := `atMostOnce, property := fun t s => atMostOnce t s }]
    terminating := { name := `finished, property := fun t s => finished t s }
    earlyTerminationConditions := [.foundViolatingState, .assertionFailed, .deadlockOccurred] ++
      bound.toList.map .reachedDepthBound
  }
  let sys := (letI : LogSwitch := ⟨false⟩; enumerableTransitionSystem Worker Phase Key th)
  let picks := fun _ : Unit => (letI : LogSwitch := ⟨true⟩; pickSource Worker Phase Key th)
  Concrete.findReachable (σₕ := UInt64) (ShardOf := fun α => Std.HashMap UInt64 α)
    sys picks opts none 0 (← IO.CancelToken.new)

def workers : List Worker := [.First, .Second]
def epochs : List (Fin 3) := [0, 1, 2]

-- Compare the two guard examples with the concrete tables Veil generates.
def tables (s : Abstract) : Snapshot := {
  attempts := s.attempts, leased := s.leased, expired := s.expired, intent := s.intent
  paid := s.paid, exhausted := s.exhausted, crashed := s.crashed, lost := s.lost
  phase := Std.ExtTreeMap.ofList (workers.map fun w => (w, s.phase w))
  ticket := Std.ExtTreeMap.ofList (workers.map fun w => (w, s.ticket w))
  captured := Std.ExtTreeMap.ofList (workers.map fun w => (w, s.captured w))
  request := Std.ExtTreeMap.ofList (epochs.map fun e => (e, s.request e))
  reply := Std.ExtTreeSet.ofList (epochs.filter s.reply)
  receipt := Std.ExtTreeSet.ofList ([Key_IndT.Absent, .A, .B].filter s.receipt)
  commits := s.commits
}

def initial := tables start

-- Enumerate arguments independently, including impossible requests for epoch zero.
def allActions : List Action :=
  [.Expire, .Reap, .Exhaust, .Postpone] ++
  (workers.flatMap fun w =>
    [.Acquire w, .Prepare w, .Send w, .Crash w, .Restart w, .Timeout w, .Finish w, .RetryLocal w]) ++
  (epochs.flatMap fun e => [.Commit e, .Lose e, .Acknowledge e])

-- Pure reference relation for the transition table in ADR 0108.
def step (th : Config) (s : Snapshot) (a : Action) : Option Snapshot := do
  let current := fun (e : Fin 3) => s.leased && !s.expired && e == s.attempts
  let retire := fun (w : Worker) (phase : Phase) =>
    { s with phase := s.phase.insert w phase, ticket := s.ticket.insert w 0,
             captured := s.captured.insert w .Absent }
  match a with
  | .Postpone =>
    guard (th.mayDelay && s.attempts != 0 && !s.paid && !s.exhausted)
    return s
  | .RetryLocal w =>
    guard (th.maySpin && s.phase[w]! == .Prepared && !s.paid)
    return s
  | .Acquire w =>
    guard (!s.paid && !current s.attempts && s.attempts < 2 && s.phase[w]! == .Idle)
    let e := s.attempts + 1
    return { s with attempts := e, leased := true, expired := false,
                    phase := s.phase.insert w .Held, ticket := s.ticket.insert w e }
  | .Prepare w =>
    guard (s.phase[w]! == .Held && current s.ticket[w]!)
    let key : Key := if th.freshKey && s.intent != .Absent then .B else .A
    return { s with intent := .A, captured := s.captured.insert w key,
                    phase := s.phase.insert w .Prepared }
  | .Send w =>
    guard (s.phase[w]! == .Prepared)
    return { s with request := s.request.insert s.ticket[w]! s.captured[w]!,
                    phase := s.phase.insert w .Waiting }
  | .Commit e =>
    let k := s.request[e]!
    guard (k != .Absent)
    let billed := th.deduplicate && s.receipt.contains k
    return { s with commits := s.commits + (if billed then 0 else 1),
                    receipt := s.receipt.insert k, reply := s.reply.insert e,
                    request := s.request.insert e .Absent }
  | .Lose e =>
    guard (!s.lost && s.reply.contains e)
    return { s with lost := true, reply := s.reply.erase e }
  | .Acknowledge e =>
    guard (s.reply.contains e)
    let consumed := { s with reply := s.reply.erase e }
    let some w := workers.find? (fun w => s.ticket[w]! == e && s.phase[w]! == .Waiting)
      | return consumed
    return { consumed with phase := s.phase.insert w .Done,
                           paid := s.paid || (current e && th.allowSuccess) }
  | .Expire =>
    guard (current s.attempts)
    return { s with expired := true }
  | .Crash w =>
    guard (!s.crashed && s.phase[w]! != .Idle && s.phase[w]! != .Offline)
    return { retire w .Offline with crashed := true }
  | .Restart w =>
    guard (s.phase[w]! == .Offline)
    return { s with phase := s.phase.insert w .Idle }
  | .Timeout w =>
    guard (s.phase[w]! == .Waiting)
    return { s with phase := s.phase.insert w .Done }
  | .Finish w =>
    guard (s.phase[w]! == .Done || (s.phase[w]! == .Held && !current s.ticket[w]!))
    let released := retire w .Idle
    if s.ticket[w]! != s.attempts then return released
    return { released with leased := false, expired := false }
  | .Reap =>
    guard (s.expired && workers.all (fun w => s.ticket[w]! != s.attempts))
    return { s with leased := false, expired := false }
  | .Exhaust =>
    guard (!s.exhausted && !s.paid && !s.leased && s.attempts == 2 && s.reply.isEmpty)
    guard (workers.all (fun w => s.phase[w]! == .Idle))
    guard (epochs.all (fun e => s.request[e]! == .Absent))
    return { s with exhausted := true }

structure Coverage where
  states : Nat
  edges : Nat
  duplicates : Nat
  paid : Nat
  exhausted : Nat
  deriving Repr

-- A second traversal stores entire states, so a fingerprint collision cannot
-- turn a missing transition or a duplicate charge into a pass.
def compareGraph (th : Config) : IO Coverage := do
  let sys := enumerableTransitionSystem Worker Phase Key th
  unless sys.initStates == [initial] do throw <| IO.userError "unexpected initial states"
  unless (sys.tr th initial).successes.contains (.Acquire .First, tables held) &&
      !(sys.tr th (tables held)).successes.any (fun edge => edge.1 == .Acquire .Second) do
    throw <| IO.userError "the executable lease guard disagrees with NextTr"
  let mut seen : Std.HashSet Snapshot := {initial}
  let mut work := [initial]
  let mut edges := 0
  let mut duplicates := 0
  let mut paid := 0
  let mut exhausted := 0
  while !work.isEmpty do
    let s := work.head!
    work := work.tail!
    let out := sys.tr th s
    unless out.failures.isEmpty do throw <| IO.userError s!"assertion failure at {repr s}"
    let expected := allActions.filterMap (fun a => (step th s a).map (a, ·))
    unless expected.length == out.successes.length && expected.all out.successes.contains do
      throw <| IO.userError s!"transition mismatch at {repr s}\nexpected {repr expected}\ngot {repr out.successes}"
    if s.commits > 1 then duplicates := duplicates + 1
    if s.paid then paid := paid + 1
    if s.exhausted then exhausted := exhausted + 1
    if out.successes.isEmpty && !s.paid && !s.exhausted then
      throw <| IO.userError s!"deadlock at {repr s}"
    if s.exhausted && !out.successes.isEmpty then
      throw <| IO.userError "exhaustion did not terminate"
    for (_, next) in out.successes do
      edges := edges + 1
      unless seen.contains next do
        seen := seen.insert next
        work := next :: work
  return ⟨seen.size, edges, duplicates, paid, exhausted⟩

inductive Verdict where
  | safeForAtMostOnce (count : Nat)
  | duplicate (path : List Action)
  | unknown
  | malformed
  deriving Repr, BEq

def classify (th : Config) (result : Result) : Verdict := Id.run do
  match result with
  | .noViolationFound n .exploredAllReachableStates =>
    return if n > 0 then .safeForAtMostOnce n else .malformed
  | .cancelled | .noViolationFound _ (.earlyTermination (.reachedDepthBound _))
  | .noViolationFound _ (.earlyTermination .cancelled) => return .unknown
  | .foundViolation fp (.safetyFailure [`atMostOnce]) (some tr) _ =>
    unless tr.initialState == initial && tr.theory == th && tr.failingStep.isNone do
      return .malformed
    let mut s := initial
    for edge in tr.steps do
      unless step th s edge.transitionLabel == some edge.nextState do return .malformed
      s := edge.nextState
    if s.commits != 2 || hash s != fp then return .malformed
    return .duplicate (tr.steps.toList.map (·.transitionLabel))
  | _ => return .malformed

def replay (th : Config) (path : List Action) : IO Snapshot := do
  let sys := enumerableTransitionSystem Worker Phase Key th
  let mut s := initial
  for a in path do
    let some (_, next) := (sys.tr th s).successes.find? (fun edge => edge.1 == a)
      | throw <| IO.userError s!"disabled {repr a} in {repr path}"
    s := next
  return s

def firstSend : List Action := [.Acquire .First, .Prepare .First, .Send .First]
def retry : List Action := [.Acquire .Second, .Prepare .Second, .Send .Second, .Commit 2]
def lostReply : List Action :=
  firstSend ++ [.Commit 1, .Lose 1, .Timeout .First, .Finish .First] ++
  retry ++ [.Acknowledge 2, .Finish .Second]

def baseline : Config := { freshKey := false, deduplicate := true, allowSuccess := true,
                           mayDelay := false, maySpin := false }
def fresh : Config := { baseline with freshKey := true }
def noDedup : Config := { baseline with deduplicate := false }
def noSuccess : Config := { baseline with allowSuccess := false }

def hasWitness (s : Snapshot) : Bool :=
  s.lost && s.attempts == 2 && s.paid && s.commits == 1 && !s.leased

def checkRecovery : IO Unit := do
  let crash := firstSend ++ [.Commit 1, .Crash .First, .Expire] ++ retry
  for th in [baseline, fresh] do
    let after := ← replay th (crash ++ [.Acknowledge 1])
    unless !after.paid && after.commits == (if th.freshKey then 2 else 1) do
      throw <| IO.userError "crash recovery charged incorrectly or accepted a stale reply"
  let takeover := firstSend ++ [.Commit 1, .Expire] ++ retry
  let stale := ← replay baseline (takeover ++ [.Acknowledge 1, .Finish .First])
  unless !stale.paid && stale.leased && stale.reply.contains 2 do
    throw <| IO.userError "a stale worker disturbed the new lease"
  let before := ← replay baseline [.Acquire .First, .Prepare .First, .Crash .First, .Restart .First]
  unless before.intent == .A && before.commits == 0 && before.captured[Worker_IndT.First]! == .Absent &&
      epochs.all (fun e => before.request[e]! == .Absent) do
    throw <| IO.userError "crash before send did not preserve just the intent"
  let late := ← replay baseline (firstSend ++ [.Crash .First, .Commit 1])
  unless late.commits == 1 && late.reply.contains 1 do
    throw <| IO.userError "crash recalled an outstanding request"
  let drained := ← replay baseline (firstSend ++ [.Expire] ++ retry ++
    [.Timeout .Second, .Finish .Second, .Timeout .First, .Finish .First,
     .Commit 1, .Acknowledge 2, .Acknowledge 1, .Exhaust])
  unless drained.exhausted && !drained.paid && drained.commits == 1 do
    throw <| IO.userError "exhaustion lost the outstanding charge"

def main : IO Unit := do
  let limited ← check baseline (some 2)
  unless classify baseline limited == .unknown && classify baseline .cancelled == .unknown do
    throw <| IO.userError "incomplete search accepted"
  for (name, th) in [("reuse", baseline), ("fresh", fresh), ("no dedup", noDedup),
                     ("no success", noSuccess)] do
    let coverage ← compareGraph th
    let result ← check th
    let verdict := classify th result
    let witness ← replay th lostReply
    IO.println s!"{name} {repr coverage}\n{repr verdict}"
    unless coverage.exhausted > 0 do throw <| IO.userError "no exhaustion state"
    if th == fresh || th == noDedup then
      let .duplicate path := verdict | throw <| IO.userError "missing duplicate trace"
      unless coverage.duplicates > 0 && (← replay th path).commits == 2 && witness.commits == 2 do
        throw <| IO.userError "expected two charges after retry"
      let .foundViolation fp violation (some tr) picks := result
        | throw <| IO.userError "missing counterexample"
      let broken := { tr with steps := tr.steps.pop }
      unless classify th (.foundViolation fp violation (some broken) picks) == .malformed do
        throw <| IO.userError "truncated trace accepted"
    else
      unless verdict == .safeForAtMostOnce coverage.states && coverage.duplicates == 0 do
        throw <| IO.userError "expected an exhaustive safety result"
      if th == noSuccess then
        unless coverage.paid == 0 && !hasWitness witness do
          throw <| IO.userError "missing-success mutation still reached paid"
        IO.println "Rejected the retry claim because no path reaches paid"
      else
        unless hasWitness witness do throw <| IO.userError "lost reply never recovered"
        IO.println s!"paid after lost reply {repr lostReply}"
  checkRecovery
  IO.println "Recovery, stale replies, exhaustion and negative checks passed"
