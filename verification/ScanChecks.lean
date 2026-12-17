import MachineRoot
import HostTrace
open Alunan.V3 Subject Subject.MachineView

namespace ScanChecks

private def bytes (s : String) := s.toUTF8.data.toList.map UInt8.toNat

private def read (site : Site) (answer : Value) : List Event :=
  [.request site [.bytes [0]], .reply site answer]

private def count (n : Nat) := Value.ok (.scalar .usize n)
private def growth := Event.growth 2 true none
private def inner := Event.cleanup (some ⟨2, 2, bytes "ii"⟩)
private def outer := Event.cleanup (some ⟨1, 2, bytes "oo"⟩)

structure Case where
  mode : Nat
  status : Int
  ended : Nat
  events : Site → List Event

def cancellation : Case := ⟨0, 1, 0, fun site =>
  [growth] ++ read site (count 1) ++ [growth, inner] ++ read site (.error (.read .Cancelled)) ++
    [.output (bytes "cancelled") none, outer]⟩

def exhaustion : Case := ⟨1, 0, 1, fun site =>
  [growth] ++ read site (count 0) ++ [.output (bytes "end") none, outer]⟩

def bodyFailure : Case := ⟨2, 2, 0, fun site =>
  [growth] ++ read site (count 1) ++ [growth, inner, .output (bytes "body") none, outer]⟩

def outerRefused : Case := ⟨0, 1, 0, fun site =>
  [.growth 2 false none] ++ read site (count 1) ++ [growth, inner] ++
    read site (.error (.read .Cancelled)) ++ [.output (bytes "cancelled") none, .cleanup none]⟩

def innerRefused : Case := ⟨2, 3, 0, fun site =>
  [growth] ++ read site (count 1) ++ [.growth 2 false none, .cleanup none, outer]⟩

def brokenPipe : Case := ⟨1, 0, 1, fun site =>
  [growth] ++ read site (count 0) ++ [.output (bytes "end") (some .BrokenPipe), outer]⟩

private def observe (c : Case) : Option (Value × Value × List Event) := do
  let [site] := candidates program (bytes "Input.read") | none
  let replies := (c.events site).filterMap fun e => match e with
    | .growth _ ok _ => some (HostReply.allocate ok)
    | .output _ w => some (.write w)
    | _ => none
  let entry := program.hostEntry [.cell 0, .scalar .usize c.mode, .allocator] replies
  let (edges, .returned status events) ← extract program 256 entry | none
  return (status, ← (← edges.getLast?).before.active.read 0, events)

def checks (c : Case) : Bool := Id.run do
  let [site] := candidates program (bytes "Input.read") | return false
  return decide (observe c = some (.signed c.status, .cell c.ended, c.events site))

-- The native and interpreter probes see host calls. The kernel also checks
-- the installed handler's requests and replies, and cleanup of empty buffers.
def trace (c : Case) : String := Id.run do
  let some (.signed status, _, events) := observe c | return "incomplete run"
  let host := events.filter fun e => match e with
    | .request .. | .reply .. => false
    | _ => true
  return String.join (host.map HostTrace.render) ++ s!" {status}"

theorem cancelled : checks cancellation = true := by decide +kernel
theorem exhausted : checks exhaustion = true := by decide +kernel
theorem failed : checks bodyFailure = true := by decide +kernel
theorem ignoredAllocation : checks outerRefused = true := by decide +kernel
theorem failedAllocation : checks innerRefused = true := by decide +kernel
theorem failedOutput : checks brokenPipe = true := by decide +kernel

end ScanChecks
