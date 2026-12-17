import Check
import AlunanFinite

open Retry Veil AlunanFinite

namespace RetryCases

private def event (before : Snapshot) (a : Action) (after : Snapshot) : Event :=
  let worker := fun (w : Worker) name result =>
    Event.mk (reprStr w) name (toString before.ticket[w]!) result s!"Retry.lean::action {name}"
  let provider := fun (e : Fin 3) name result =>
    Event.mk "provider" name (toString e) result s!"Retry.lean::action {name}"
  let clock := fun name result =>
    Event.mk "scheduler" name "" result s!"Retry.lean::action {name}"
  match a with
  | .Postpone => clock "Postpone" "defer every ready action"
  | .RetryLocal w => worker w "RetryLocal" "retry without submitting"
  | .Acquire w => worker w "Acquire" s!"lease {after.ticket[w]!}"
  | .Prepare w => worker w "Prepare" (reprStr after.captured[w]!)
  | .Send w => worker w "Send" (reprStr before.captured[w]!)
  | .Commit e => provider e "Commit" (if before.commits < after.commits then
      s!"charge {after.commits} with {reprStr before.request[e]!}" else "reuse receipt")
  | .Lose e => provider e "Lose" "lost acknowledgement"
  | .Acknowledge e => provider e "Acknowledge" (if after.paid then "paid" else "ignored")
  | .Timeout w => worker w "Timeout" "no reply"
  | .Finish w => worker w "Finish" "idle"
  | .Crash w => worker w "Crash" "offline"
  | .Restart w => worker w "Restart" "idle"
  | .Expire => clock "Expire" "expired"
  | .Reap => clock "Reap" "released"
  | .Exhaust => clock "Exhaust" "exhausted"

private def scenario (th : Config) : Case Snapshot Action th := {
  spec := ``Retry.atMostOnce
  system := (letI : LogSwitch := ⟨false⟩; enumerableTransitionSystem Worker Phase Key th)
  picks := fun _ => (letI : LogSwitch := ⟨true⟩; pickSource Worker Phase Key th)
  initial := initial
  labels := allActions
  reference := step th
  terminal := fun s => s.paid || s.exhausted
  observe := event
  witness := lostReply
  accepts := hasWitness
  assumptions := ["Atomic steps", "Durable receipts",
    s!"freshKey={th.freshKey} deduplicate={th.deduplicate} allowSuccess={th.allowSuccess}",
    s!"mayDelay={th.mayDelay} maySpin={th.maySpin}"]
  bounds := ["1 payment", "2 workers", "2 keys", "2 attempts", "1 crash", "1 lost reply"]
}

def twoWorkers := scenario baseline
def freshKeyRetry := scenario fresh
def missingDedup := scenario noDedup
def missingSuccess := scenario noSuccess
def limited := { twoWorkers with cutoff := some 2 }

def pending (s : Snapshot) : Bool := s.attempts != 0 && !s.paid && !s.exhausted

private def workersAndClock : List Action :=
  -- Expiry can release an unprepared lease. One acquirer suffices once
  -- both workers have recovered and retired their previous tickets.
  [.Acquire .First, .Expire, .Reap, .Exhaust] ++ workers.flatMap fun w =>
    [.Send w, .Restart w, .Timeout w, .Finish w]

private def provider : List Action :=
  [.Commit 1, .Commit 2, .Acknowledge 1, .Acknowledge 2]

def delayed := scenario { baseline with mayDelay := true }
def fair := { delayed with weakFair := workersAndClock ++ provider }
def noProvider := { delayed with weakFair := workersAndClock }
def spinning := { (scenario { baseline with maySpin := true }) with weakFair := provider }

end RetryCases
