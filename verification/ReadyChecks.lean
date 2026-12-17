import MachineRoot
open Alunan.V3 Subject

namespace ReadyChecks

inductive Outcome where
  | success | broken | cancelled

private def input : List Nat := [97, 98, 99, 100, 101, 102]
private def second : List Nat := [99, 100, 101, 102]
private def third : List Nat := [100, 101, 102]

private def observe (outcome : Outcome) : Option (Value × List Event) := do
  let last : List HostReply := match outcome with
    | .success => [.wakeWrite .ready, .writePrefix (.count 3)]
    | .broken => [.wakeWrite .ready, .writePrefix (.error .BrokenPipe)]
    | .cancelled => [.wakeWrite .cancelled]
  let entry := program.hostEntry [.bytes input] ([
    .writePrefix (.count 2), .writePrefix (.error .WouldBlock), .wakeWrite .ready,
    .writePrefix (.count 1), .writePrefix (.error .WouldBlock)] ++ last)
  let (_, .returned value events) ← MachineView.extract program 128 entry | none
  return (value, events)

private def agrees (outcome : Outcome) (result : Value) : Bool := Id.run do
  let [site] := MachineView.candidates program ("Output.write".toUTF8.data.toList.map UInt8.toNat)
    | return false
  let last : List Event := match outcome with
    | .success => [.wakeWrite .ready, .writePrefix third (.count 3),
        .reply site (.ok (.scalar .usize 3))]
    | .broken => [.wakeWrite .ready, .writePrefix third (.error .BrokenPipe),
        .reply site (.error (.write .BrokenPipe))]
    | .cancelled => [.wakeWrite .cancelled, .reply site (.error (.write .Cancelled))]
  return decide (observe outcome = some (result, [
    .request site [.bytes input], .writePrefix input (.count 2), .reply site (.ok (.scalar .usize 2)),
    .request site [.bytes second], .parkWrite second, .wakeWrite .ready,
    .writePrefix second (.count 1), .reply site (.ok (.scalar .usize 1)),
    .request site [.bytes third], .parkWrite third] ++ last))

theorem success : agrees .success (.ok (.scalar .unit 0)) = true := by decide +kernel
theorem broken : agrees .broken (.error (.uncertain 3 .BrokenPipe)) = true := by decide +kernel
theorem cancelled : agrees .cancelled (.error (.uncertain 3 .Cancelled)) = true := by decide +kernel

-- Even a valid count cannot resume the pending request without a wake.
theorem requiresWake :
    (match MachineView.extract program 128 (program.hostEntry [.bytes input]
        [.writePrefix (.count 2), .writePrefix (.error .WouldBlock), .writePrefix (.count 4)]) with
      | some (_, .stuck events) => events.getLast? == some (.parkWrite second)
      | _ => false) = true := by decide +kernel

-- The native probe sees syscall arguments, dispatcher visits and the caller's result.
private def bytes (xs : List Nat) := String.ofList (xs.map Char.ofNat)

private def render : Event → String
  | .writePrefix xs (.count n) => s!"{bytes xs} {n} "
  | .writePrefix xs (.error .BrokenPipe) => s!"{bytes xs} pipe "
  | .parkWrite xs => s!"{bytes xs} block park "
  | .wakeWrite .ready => "ready "
  | .wakeWrite .cancelled => "stop "
  | .request .. | .reply .. => ""
  | _ => "unexpected event"

private def renderRun (run : Option (Value × List Event)) : String := Id.run do
  let some (result, events) := run | return "incomplete run"
  let status := match result with
    | .ok (.scalar .unit 0) => "ok"
    | .error (.uncertain n .BrokenPipe) => s!"broken {n}"
    | .error (.uncertain n .Cancelled) => s!"cancelled {n}"
    | _ => "unexpected result"
  return String.join (events.map render) ++ status

def trace (outcome : Outcome) := renderRun (observe outcome)

private def untilPark : Nat → State → Option Machine
  | fuel+1, .running m =>
    if m.answers.isEmpty then
      match m.trace.getLast? with
      | some (.parkWrite _) => some m
      | _ => none
    else untilPark fuel (step program m)
  | _, _ => none

private def park (count : Nat) : Option Machine := do
  let m ← program.hostEntry [.bytes input]
    [.writePrefix (.count count), .writePrefix (.error .WouldBlock)]
  untilPark 64 (.running m)

private def resume (m : Machine) (wake : WriteWake) (remaining : Nat) :
    Option (Value × List Event) := do
  let answers := match wake with
    | .ready => [.host (.wakeWrite .ready), .host (.writePrefix (.count remaining))]
    | .cancelled => [.host (.wakeWrite .cancelled)]
  let (_, .returned value events) ← MachineView.extract program 64 (some {m with answers}) | none
  return (value, events)

private def pair (wakeA wakeB : WriteWake) := do
  let a ← park 2
  let b ← park 3
  return (← resume a wakeA 4, ← resume b wakeB 3)

private def pairAgrees (wakeA wakeB : WriteWake) : Bool := Id.run do
  let [site] := MachineView.candidates program ("Output.write".toUTF8.data.toList.map UInt8.toNat)
    | return false
  let expected := fun (wake : WriteWake) (n : Nat) (suffix : List Nat) =>
    let before : List Event := [
      .request site [.bytes input], .writePrefix input (.count n), .reply site (.ok (.scalar .usize n)),
      .request site [.bytes suffix], .parkWrite suffix, .wakeWrite wake]
    match wake with
    | .ready => (Value.ok (.scalar .unit 0), before ++ [
        .writePrefix suffix (.count suffix.length), .reply site (.ok (.scalar .usize suffix.length))])
    | .cancelled => (Value.error (.uncertain n .Cancelled),
        before ++ [.reply site (.error (.write .Cancelled))])
  return decide (pair wakeA wakeB = some (expected wakeA 2 second, expected wakeB 3 third))

theorem bothReady : pairAgrees .ready .ready = true := by decide +kernel
theorem bothCancelled : pairAgrees .cancelled .cancelled = true := by decide +kernel
theorem onlyAReady : pairAgrees .ready .cancelled = true := by decide +kernel
theorem onlyBReady : pairAgrees .cancelled .ready = true := by decide +kernel

def pairTrace (wakeA wakeB : WriteWake) : String := Id.run do
  let some (a, b) := pair wakeA wakeB | return "incomplete pair"
  return renderRun (some a) ++ "\n" ++ renderRun (some b)

end ReadyChecks
